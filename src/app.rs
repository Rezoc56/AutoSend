//! egui UI and application orchestration.
//!
//! Threading model (the Python version's biggest weakness was calling Tk from
//! worker threads):
//! * the UI thread owns all state and is the only one that touches egui;
//! * the keyboard hook, the sender worker and the update checker only send
//!   `AppEvent`s through an unbounded channel and call `ctx.request_repaint()`
//!   (thread-safe in egui) to wake the UI loop;
//! * `poll_events()` drains the channel at the start of every frame.
//!
//! UI-only actions (typing, hotkey capture, paste, undo/redo, context menu)
//! are handled by egui/winit natively.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui::{
    self, Align, Button, Color32, Context, FontFamily, FontId, Frame, Key, Layout, Margin,
    RichText, Sense, Slider, Stroke, TextEdit, Ui, ViewportCommand, WindowLevel,
};
use egui::Modifiers as EguiModifiers;

use crate::core::cancel::CancelToken;
use crate::core::engine::{InputMethod, MAX_DELAY_SECS, Rng, SendMode, SenderEngine};
use crate::core::settings::{self, LoadedSettings, Settings};
use crate::events::{
    AbortReason, AppEvent, Emitter, SendJob, UpdateEvent, WorkerEvent, WorkerRequest,
};
use crate::platform::hook::{self, HookHandle, SharedState};
use crate::platform::hotkey::{self, Hotkey, TOGGLE_HOTKEY};
use crate::platform::input;
use crate::theme;
use crate::update;
use crate::worker;

/// Autosave kicks in this long after the last edit (debounce).
const AUTOSAVE_DELAY: Duration = Duration::from_secs(1);
/// While a timed notice is visible or an autosave is pending, wake the UI at
/// least this often.
const TIMED_REPAINT: Duration = Duration::from_millis(50);
/// How long a held activation key may stay silent before the hold-to-repeat
/// loop stops by itself. Windows' longest auto-repeat delay is 1 s, so a
/// genuinely held key sends heartbeats well within this window; silence means
/// the key-up was lost (e.g. Win+L).
const HOLD_TIMEOUT: Duration = Duration::from_millis(1500);
/// How long the activation key must be held before hold-to-repeat starts. A
/// shorter tap sends the text exactly once; only holding longer begins the
/// continuous repeat loop.
const HOLD_START_DELAY: Duration = Duration::from_millis(500);

const NOTICE_SHORT: Duration = Duration::from_millis(2500);
const NOTICE_NORMAL: Duration = Duration::from_secs(4);
const NOTICE_LONG: Duration = Duration::from_secs(6);
const NOTICE_VERY_LONG: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq)]
enum UpdateState {
    Checking,
    UpToDate,
    Available(String),
    HttpError,
    Offline,
}

struct Notice {
    text: String,
    color: Color32,
    until: Instant,
}

/// One "run": from pressing Start (or F8) until Stop (or F8).
struct Session {
    generation: u64,
    engine: SenderEngine,
}

pub struct AutoSendApp {
    // ---- settings-backed UI state ----
    text: String,
    hotkey: Option<Hotkey>,
    delay: f32,
    /// Pause between repeated sends while the activation key is held, seconds.
    hold_interval: f32,
    mode: SendMode,
    input: InputMethod,
    sequential: bool,
    humanize: bool,
    topmost: bool,

    // ---- cached counters ----
    char_count: usize,
    line_count: usize,

    // ---- runtime ----
    running: bool,
    capturing: bool,
    in_flight: bool,
    /// Activation key is being held down; the worker keeps sending while true.
    trigger_held: bool,
    /// Time of the last press/auto-repeat of the activation key (hold heartbeat).
    last_trigger_signal: Option<Instant>,
    /// When the continuous repeat may begin (press time + `HOLD_START_DELAY`).
    repeat_start_at: Option<Instant>,
    /// When the next repeat send is due; `None` while waiting for the worker or
    /// when repeat is not pending.
    next_repeat_at: Option<Instant>,
    /// Target window fixed when the activation key was pressed.
    trigger_target: isize,
    /// Cancellation token of the job currently in the worker.
    active_job_cancel: Option<Arc<CancelToken>>,
    /// True if the in-flight job was started by the hold-to-repeat loop (such a
    /// job is cancelled when the key is released; the initial press job is not,
    /// so a quick tap still sends exactly once).
    active_is_continuation: bool,
    session: Option<Session>,
    sent_display: usize,
    notice: Option<Notice>,
    update: UpdateState,
    applied_topmost: Option<bool>,

    // ---- persistence ----
    settings_dir: PathBuf,
    dirty_since: Option<Instant>,
    last_save_error: Option<String>,

    // ---- threads & channels ----
    events_rx: Receiver<AppEvent>,
    worker_tx: Option<Sender<WorkerRequest>>,
    shared: Arc<SharedState>,
    cancel: Arc<CancelToken>,
    hook: Option<HookHandle>,
    worker_thread: Option<std::thread::JoinHandle<()>>,
    rng: Rng,
    version_short: String,
}

impl AutoSendApp {
    pub fn new(cc: &eframe::CreationContext<'_>, loaded: LoadedSettings) -> Self {
        let ctx = cc.egui_ctx.clone();
        theme::apply(&ctx);

        let (events_tx, events_rx) = unbounded::<AppEvent>();
        let emitter = Emitter::new(events_tx, move || ctx.request_repaint());
        let (worker_tx, worker_rx) = unbounded::<WorkerRequest>();
        let cancel = Arc::new(CancelToken::new());
        let shared = Arc::new(SharedState::new(emitter.clone()));

        // Soft problems (bad saved hotkey, corrupt settings) are only shown if
        // nothing more important (failed hook/worker) happened.
        let mut soft_notice: Option<String> = None;

        // Parse the saved hotkey leniently: sentinel strings from the Python
        // build ("Выберите клавишу", "Нажмите клавишу...") mean "no key".
        let raw_key = loaded.settings.key.trim();
        let mut hotkey = Hotkey::parse(raw_key);
        if let Some(hk) = hotkey {
            if hk == TOGGLE_HOTKEY {
                hotkey = None;
                soft_notice = Some(
                    "Клавиша F8 из сохранённых настроек зарезервирована — выберите другую"
                        .to_owned(),
                );
            } else if hotkey::hotkey_setting_string(&hk).is_none() {
                hotkey = None;
                soft_notice =
                    Some("Сохранённая клавиша не поддерживается — выберите другую".to_owned());
            }
        } else if !raw_key.is_empty() && !is_python_placeholder_key(raw_key) {
            soft_notice =
                Some("Сохранённая клавиша не поддерживается — выберите другую".to_owned());
        }
        shared.set_activation(hotkey);

        let mut hard_notice: Option<String> = None;
        let worker_thread = match worker::spawn(worker_rx, emitter.clone()) {
            Ok(handle) => Some(handle),
            Err(e) => {
                hard_notice = Some(format!("Не удалось запустить поток отправки: {e}"));
                None
            }
        };

        let hook = match hook::spawn(shared.clone()) {
            Ok(handle) => Some(handle),
            Err(e) => {
                let short: String = e.chars().take(90).collect();
                hard_notice = Some(format!("{short} — горячие клавиши недоступны"));
                None
            }
        };

        // Fire-and-forget update check; the result arrives as an AppEvent.
        let update = if update::spawn_check(emitter.clone()).is_ok() {
            UpdateState::Checking
        } else {
            UpdateState::HttpError
        };

        let version_short = crate::core::version::Version::parse(crate::APP_VERSION)
            .map(|v| v.short())
            .unwrap_or_else(|| crate::APP_VERSION.to_owned());

        let (notice_text, notice_color) = if let Some(text) = hard_notice {
            (Some(text), theme::RED)
        } else if let Some(text) = soft_notice.or(loaded.warning) {
            (Some(text), theme::ORANGE)
        } else {
            (None, theme::ORANGE)
        };

        let s = &loaded.settings;
        let mut app = Self {
            text: s.text.clone(),
            hotkey,
            delay: settings::clamp_delay(s.delay),
            hold_interval: settings::clamp_delay(s.hold_interval),
            mode: s.mode,
            input: s.input,
            sequential: s.sequential,
            humanize: s.humanize,
            topmost: s.topmost,
            char_count: 0,
            line_count: 0,
            running: false,
            capturing: false,
            in_flight: false,
            trigger_held: false,
            last_trigger_signal: None,
            repeat_start_at: None,
            next_repeat_at: None,
            trigger_target: 0,
            active_job_cancel: None,
            active_is_continuation: false,
            session: None,
            sent_display: 0,
            notice: None,
            update,
            applied_topmost: None,
            settings_dir: loaded.dir,
            dirty_since: None,
            last_save_error: None,
            events_rx,
            worker_tx: Some(worker_tx),
            shared,
            cancel,
            hook,
            worker_thread,
            rng: Rng::from_entropy(),
            version_short,
        };
        app.recount();

        if let Some(text) = notice_text {
            app.set_notice(text, notice_color, NOTICE_VERY_LONG);
        }
        if loaded.migrated_from_legacy {
            // Persist the migrated settings as JSON right away, so the old
            // settings.txt is only read once.
            let _ = app.save_now();
        }
        app
    }

    // ----------------------------------------------------------------------
    // State helpers
    // ----------------------------------------------------------------------

    fn set_notice(&mut self, text: impl Into<String>, color: Color32, ttl: Duration) {
        self.notice = Some(Notice {
            text: text.into(),
            color,
            until: Instant::now() + ttl,
        });
    }

    fn recount(&mut self) {
        self.char_count = self.text.chars().count();
        self.line_count = self.text.lines().filter(|l| !l.trim().is_empty()).count();
    }

    fn mark_dirty(&mut self) {
        self.dirty_since = Some(Instant::now());
    }

    fn build_settings(&self) -> Settings {
        Settings {
            key: self
                .hotkey
                .and_then(|hk| hotkey::hotkey_setting_string(&hk))
                .unwrap_or_default(),
            text: self.text.clone(),
            delay: settings::clamp_delay(self.delay),
            hold_interval: settings::clamp_delay(self.hold_interval),
            mode: self.mode,
            input: self.input,
            sequential: self.sequential,
            humanize: self.humanize,
            topmost: self.topmost,
        }
    }

    /// Writes settings atomically. Returns `true` on success.
    fn save_now(&mut self) -> bool {
        match settings::save_to_dir(&self.settings_dir, &self.build_settings()) {
            Ok(()) => {
                self.dirty_since = None;
                self.last_save_error = None;
                true
            }
            Err(e) => {
                if self.last_save_error.as_deref() != Some(e.as_str()) {
                    self.last_save_error = Some(e.clone());
                    let short: String = e.chars().take(48).collect();
                    self.set_notice(
                        format!("Не удалось сохранить настройки: {short}"),
                        theme::ORANGE,
                        NOTICE_NORMAL,
                    );
                }
                self.dirty_since = None;
                false
            }
        }
    }

    fn flush_save(&mut self) {
        if self.dirty_since.is_some() {
            let _ = self.save_now();
        }
    }

    // ----------------------------------------------------------------------
    // Hotkey capture
    // ----------------------------------------------------------------------

    fn begin_capture(&mut self) {
        if self.running {
            return;
        }
        self.notice = None;
        self.capturing = true;
        self.shared.capture_active.store(true, Ordering::SeqCst);
    }

    fn cancel_capture(&mut self) {
        self.capturing = false;
        self.shared.capture_active.store(false, Ordering::SeqCst);
    }

    fn reset_key(&mut self) {
        self.hotkey = None;
        self.shared.set_activation(None);
        self.cancel_capture();
        self.mark_dirty();
    }

    fn on_captured(&mut self, hk: Hotkey) {
        if !self.capturing {
            return;
        }
        if hk == TOGGLE_HOTKEY {
            self.set_notice(
                "F8 зарезервирована для запуска и остановки — выберите другую клавишу",
                theme::ORANGE,
                NOTICE_NORMAL,
            );
            // Keep waiting for a key.
            self.shared.capture_active.store(true, Ordering::SeqCst);
            return;
        }
        if hotkey::hotkey_setting_string(&hk).is_none() {
            self.set_notice(
                "Эта клавиша не поддерживается — выберите другую",
                theme::ORANGE,
                NOTICE_NORMAL,
            );
            self.shared.capture_active.store(true, Ordering::SeqCst);
            return;
        }
        self.capturing = false;
        // In the hook path the flag was already cleared; in the egui path
        // (own window focused) it must be cleared here.
        self.shared.capture_active.store(false, Ordering::SeqCst);
        self.hotkey = Some(hk);
        self.shared.set_activation(Some(hk));
        self.mark_dirty();
    }

    // ----------------------------------------------------------------------
    // Running / stopping
    // ----------------------------------------------------------------------

    fn toggle(&mut self) {
        // While waiting for a new hotkey, F8/Ctrl+Enter must not start a session.
        if self.capturing {
            return;
        }
        if self.running {
            self.stop_script();
        } else {
            self.start_script();
        }
    }

    fn start_script(&mut self) {
        if self.running {
            return;
        }
        if self.capturing {
            self.set_notice(
                "Сначала выберите клавишу (Esc — отмена)",
                theme::ORANGE,
                NOTICE_NORMAL,
            );
            return;
        }

        let Some(hk) = self.hotkey else {
            self.set_notice(
                "Пожалуйста, выберите клавишу активации",
                theme::RED,
                NOTICE_NORMAL,
            );
            return;
        };
        if hk == TOGGLE_HOTKEY {
            self.set_notice(
                "Клавиша активации совпадает с F8 — выберите другую",
                theme::RED,
                NOTICE_NORMAL,
            );
            return;
        }
        if self.text.trim().is_empty() {
            self.set_notice("Введите текст для отправки", theme::ORANGE, NOTICE_NORMAL);
            return;
        }
        if self.worker_tx.is_none() {
            self.set_notice("Поток отправки недоступен", theme::RED, NOTICE_NORMAL);
            return;
        }

        // Flush pending edits before running so a crash during a session
        // cannot lose the text.
        self.flush_save();

        let generation = self.cancel.bump();
        let engine = SenderEngine::new(
            &self.text,
            self.sequential,
            self.mode,
            self.delay,
            self.humanize,
        );
        self.sent_display = 0;
        self.session = Some(Session { generation, engine });
        self.in_flight = false;
        self.trigger_held = false;
        self.last_trigger_signal = None;
        self.repeat_start_at = None;
        self.next_repeat_at = None;
        self.trigger_target = 0;
        self.active_job_cancel = None;
        self.active_is_continuation = false;
        self.running = true;
        self.notice = None;
        // Publish `running` only after the session exists: the hook can fire
        // Trigger as soon as it sees the flag.
        self.shared.running.store(true, Ordering::SeqCst);
    }

    fn stop_script(&mut self) {
        if !self.running {
            return;
        }
        self.running = false;
        self.shared.running.store(false, Ordering::SeqCst);
        self.trigger_held = false;
        self.last_trigger_signal = None;
        self.repeat_start_at = None;
        self.next_repeat_at = None;
        self.active_is_continuation = false;
        // Cancels a pending delay and aborts typing/input in progress at once.
        self.cancel.bump();
        if let Some(token) = self.active_job_cancel.take() {
            token.bump();
        }
        self.in_flight = false;
        self.flush_save();
    }

    /// Activation hotkey pressed (or auto-repeated while held).
    ///
    /// A fresh press sends the text once for the current foreground window and
    /// arms the repeat timer (`HOLD_START_DELAY`). If the key is released before
    /// that, nothing else happens. If it is still held, auto-repeat events act
    /// as heartbeats and the repeat loop starts sending again (with the
    /// configured hold interval) until release.
    fn on_trigger(&mut self) {
        if !self.running || self.capturing {
            return;
        }
        let fresh_press = !self.trigger_held;
        self.trigger_held = true;
        let now = Instant::now();
        self.last_trigger_signal = Some(now);
        if !fresh_press {
            // Auto-repeat of a held key: only refreshes the heartbeat.
            return;
        }
        let target = input::foreground_window();
        if target == 0 || input::is_own_process_window(target) {
            // The user pressed the activation key while the AutoSend window
            // itself was focused: never type into ourselves.
            self.trigger_held = false;
            self.last_trigger_signal = None;
            self.repeat_start_at = None;
            self.next_repeat_at = None;
            self.set_notice(
                "Автоотправка не срабатывает, когда активно окно AutoSend",
                theme::ORANGE,
                NOTICE_SHORT,
            );
            return;
        }
        self.trigger_target = target;
        self.repeat_start_at = Some(now + HOLD_START_DELAY);
        self.next_repeat_at = None;
        if self.in_flight {
            // A previous job is still running; the repeat timer starts after it.
            return;
        }
        self.send_next_job(false);
    }

    /// Activation hotkey released: stop starting new jobs. A pending repeat job
    /// is aborted right away; the initial press job is allowed to finish so a
    /// quick tap always sends exactly once.
    fn on_trigger_released(&mut self) {
        if self.trigger_held {
            self.stop_hold();
        }
    }

    fn stop_hold(&mut self) {
        self.trigger_held = false;
        self.last_trigger_signal = None;
        self.repeat_start_at = None;
        self.next_repeat_at = None;
        if self.active_is_continuation
            && let Some(token) = self.active_job_cancel.take()
        {
            token.bump();
        }
        self.active_is_continuation = false;
    }

    /// Queues the next message for the held activation key. `continuation` is
    /// true for jobs started by the hold loop after the initial press job.
    fn send_next_job(&mut self, continuation: bool) {
        if self.capturing {
            return;
        }
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if self.cancel.is_cancelled(session.generation) {
            return;
        }
        let text = session.engine.next_message();
        let press_enter = session.engine.press_enter();
        // The configured delay applies to a normal press; repeats while the key
        // is held are paced by the separate hold-interval slider instead.
        let delay = if continuation {
            Duration::ZERO
        } else {
            session.engine.delay(&mut self.rng)
        };
        let generation = session.generation;

        let job_cancel = Arc::new(CancelToken::new());
        let job_generation = job_cancel.bump();
        let Some(worker_tx) = self.worker_tx.as_ref() else {
            self.stop_hold();
            self.set_notice("Поток отправки недоступен", theme::RED, NOTICE_NORMAL);
            return;
        };
        let job = SendJob {
            generation,
            text,
            press_enter,
            input: self.input,
            delay,
            target_window: self.trigger_target,
            job_cancel: job_cancel.clone(),
            job_generation,
        };
        if worker_tx.send(WorkerRequest::Send(job)).is_ok() {
            self.in_flight = true;
            self.active_job_cancel = Some(job_cancel);
            self.active_is_continuation = continuation;
        } else {
            self.stop_hold();
            self.set_notice("Поток отправки недоступен", theme::RED, NOTICE_NORMAL);
        }
    }

    fn hold_heartbeat_alive(&self, now: Instant) -> bool {
        self.last_trigger_signal
            .is_some_and(|t| now.saturating_duration_since(t) <= HOLD_TIMEOUT)
    }

    fn hold_interval_duration(&self) -> Duration {
        Duration::from_secs_f32(self.hold_interval.clamp(0.0, MAX_DELAY_SECS))
    }

    /// Called after a successful send: if the key is still held (and still
    /// sending heartbeats), schedule the next repeat. The first repeat waits
    /// until `HOLD_START_DELAY` has passed since the press; later repeats wait
    /// the configured hold interval. With interval 0 the next job is queued
    /// immediately.
    fn schedule_hold_repeat(&mut self, was_continuation: bool) {
        if !self.running || !self.trigger_held {
            return;
        }
        let now = Instant::now();
        if !self.hold_heartbeat_alive(now) {
            self.stop_hold();
            return;
        }
        let at = if was_continuation {
            now + self.hold_interval_duration()
        } else {
            self.repeat_start_at.map_or(now, |start| start.max(now))
        };
        if at <= now {
            self.next_repeat_at = None;
            self.send_next_job(true);
        } else {
            self.next_repeat_at = Some(at);
        }
    }

    /// Runs every frame: starts a due repeat send (after the hold-start delay
    /// or the hold interval has elapsed).
    fn maybe_start_repeat(&mut self) {
        if !self.running || !self.trigger_held || self.in_flight || self.capturing {
            return;
        }
        let now = Instant::now();
        if !self.hold_heartbeat_alive(now) {
            self.stop_hold();
            return;
        }
        let Some(at) = self.next_repeat_at else {
            return;
        };
        if now >= at {
            self.next_repeat_at = None;
            self.send_next_job(true);
        }
    }

    fn on_worker_event(&mut self, event: WorkerEvent) {
        let (generation, sent, reason) = match event {
            WorkerEvent::Sent { generation } => (generation, true, None),
            WorkerEvent::Aborted { generation, reason } => (generation, false, Some(reason)),
        };
        {
            let Some(session) = self.session.as_mut() else {
                return;
            };
            if session.generation != generation {
                // Result of a session that has already been stopped/replaced.
                return;
            }
            if sent {
                session.engine.mark_sent();
                self.sent_display = session.engine.sent();
            }
        }
        let was_continuation = self.active_is_continuation;
        self.in_flight = false;
        self.active_job_cancel = None;
        self.active_is_continuation = false;
        if sent {
            self.schedule_hold_repeat(was_continuation);
        } else if self.running {
            // A failure that raced with Stop must not show a stale notice once
            // the script is already stopped.
            match reason {
                Some(AbortReason::Cancelled) | None => {
                    // A repeat job cancelled on release, while the user has
                    // already pressed the key again: re-arm the repeat timer.
                    if self.running && self.trigger_held && self.next_repeat_at.is_none() {
                        self.schedule_hold_repeat(false);
                    }
                }
                Some(AbortReason::FocusLost) => {
                    self.stop_hold();
                    self.set_notice(
                        "Окно потеряло фокус — отправка отменена",
                        theme::ORANGE,
                        NOTICE_NORMAL,
                    );
                }
                Some(AbortReason::InputBlocked) => {
                    self.stop_hold();
                    self.set_notice(
                        "Ввод заблокирован: запустите AutoSend от имени администратора",
                        theme::RED,
                        NOTICE_LONG,
                    );
                }
            }
        }
    }

    fn on_update_event(&mut self, event: UpdateEvent) {
        self.update = match event {
            UpdateEvent::Available(v) => UpdateState::Available(v),
            UpdateEvent::UpToDate => UpdateState::UpToDate,
            UpdateEvent::HttpError => UpdateState::HttpError,
            UpdateEvent::Offline => UpdateState::Offline,
        };
    }

    fn poll_events(&mut self, ctx: &Context) {
        // Bounded per frame so a flood of events can never freeze the UI.
        for _ in 0..64 {
            let Ok(event) = self.events_rx.try_recv() else {
                break;
            };
            match event {
                AppEvent::Toggle => self.toggle(),
                AppEvent::Trigger => self.on_trigger(),
                AppEvent::TriggerReleased => self.on_trigger_released(),
                AppEvent::CaptureCancelled => {
                    self.capturing = false;
                    self.shared.capture_active.store(false, Ordering::SeqCst);
                }
                AppEvent::Captured(hk) => self.on_captured(hk),
                AppEvent::Worker(ev) => self.on_worker_event(ev),
                AppEvent::Update(ev) => self.on_update_event(ev),
            }
        }
        if !self.events_rx.is_empty() {
            ctx.request_repaint();
        }
    }

    /// Handles keyboard input received by the AutoSend window itself.
    ///
    /// winit registers raw input devices, and Windows does not call low-level
    /// keyboard hooks for input directed at the hooking process once raw input
    /// is registered. So while the AutoSend window is focused the global hook
    /// sees nothing; key capture, F8 and the "don't send into ourselves" hint
    /// are handled here from egui's input events instead. When another window
    /// is focused the global hook handles everything and swallows consumed keys,
    /// so the two paths never fire for the same key press.
    fn handle_window_keys(&mut self, ctx: &Context) {
        if self.capturing {
            let events = ctx.input(|i| i.events.clone());
            // Some(None) = cancelled with Esc, Some(Some(hk)) = captured key.
            let mut action: Option<Option<Hotkey>> = None;
            for ev in &events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } = ev
                    && let Some(vk) = hotkey::vk_from_egui_key(*key)
                {
                    let mods = hotkey_modifiers(*modifiers);
                    action = Some(if vk == hotkey::VK_ESCAPE && mods.is_empty() {
                        None
                    } else {
                        Some(Hotkey::new(vk, mods))
                    });
                    break;
                }
            }
            // Consume keyboard events while capturing so focused widgets do not
            // react to the key that selects the hotkey (Space/Enter/Tab/...).
            ctx.input_mut(|i| {
                i.events
                    .retain(|ev| !matches!(ev, egui::Event::Key { .. } | egui::Event::Text(_)));
            });
            match action {
                Some(Some(hk)) => self.on_captured(hk),
                Some(None) => self.cancel_capture(),
                None => {}
            }
            return;
        }

        // F8 and Ctrl+Enter inside the AutoSend window.
        if ctx.input_mut(|i| i.consume_key(EguiModifiers::NONE, Key::F8)) {
            self.toggle();
            return;
        }
        if ctx.input_mut(|i| i.consume_key(EguiModifiers::COMMAND, Key::Enter)) {
            self.toggle();
            return;
        }

        // Activation hotkey pressed while running and the AutoSend window is
        // focused: never send into ourselves, show the same hint as the hook.
        if self.running {
            let Some(hk) = self.hotkey else {
                return;
            };
            let mut hit = false;
            ctx.input_mut(|i| {
                i.events.retain(|ev| {
                    let matched = match ev {
                        egui::Event::Key {
                            key,
                            pressed: true,
                            repeat: false,
                            modifiers,
                            ..
                        } => hotkey::vk_from_egui_key(*key)
                            .is_some_and(|vk| hk.matches(vk, hotkey_modifiers(*modifiers))),
                        _ => false,
                    };
                    hit |= matched;
                    !matched
                });
            });
            if hit {
                self.set_notice(
                    "Автоотправка не срабатывает, когда активно окно AutoSend",
                    theme::ORANGE,
                    NOTICE_SHORT,
                );
            }
        }
    }

    fn tick(&mut self) {
        if let Some(notice) = &self.notice
            && Instant::now() >= notice.until
        {
            self.notice = None;
        }
        if let Some(since) = self.dirty_since
            && since.elapsed() >= AUTOSAVE_DELAY
        {
            let _ = self.save_now();
        }
        self.maybe_start_repeat();
    }

    fn shutdown(&mut self) {
        // 1. Stop producing new input events and cancel a pending send first.
        self.capturing = false;
        self.shared.capture_active.store(false, Ordering::SeqCst);
        self.shared.running.store(false, Ordering::SeqCst);
        self.running = false;
        self.trigger_held = false;
        self.last_trigger_signal = None;
        self.repeat_start_at = None;
        self.next_repeat_at = None;
        self.cancel.bump();
        if let Some(token) = self.active_job_cancel.take() {
            token.bump();
        }
        // 2. Remove the global hook.
        if let Some(mut hook) = self.hook.take() {
            hook.stop();
        }
        // 3. Close the worker channel and wait until it finishes (it aborts the
        //    current job within a few milliseconds thanks to the cancel token).
        self.worker_tx.take();
        if let Some(join) = self.worker_thread.take() {
            let _ = join.join();
        }
        // 4. Persist unsaved edits.
        self.flush_save();
    }

    // ----------------------------------------------------------------------
    // Drawing
    // ----------------------------------------------------------------------

    fn draw_status_strip(&self, root: &mut Ui) {
        let color = if self.running {
            theme::GREEN
        } else {
            theme::BG3
        };
        egui::Panel::top("status_strip")
            .exact_size(3.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(color))
            .show(root, |_ui| {});
    }

    fn draw_bottom_bar(&mut self, root: &mut Ui) {
        egui::Panel::bottom("bottom_bar")
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(theme::BG2)
                    .inner_margin(Margin::symmetric(10, 5)),
            )
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new(format!("v{}", self.version_short))
                            .size(12.0)
                            .color(theme::FG_DIM),
                    );

                    match &self.update {
                        UpdateState::Checking => {
                            ui.label(
                                RichText::new("Проверка обновлений...")
                                    .size(12.0)
                                    .color(theme::FG_DIM),
                            );
                        }
                        UpdateState::UpToDate => {
                            ui.label(
                                RichText::new("[ok] Актуальная")
                                    .size(12.0)
                                    .color(theme::GREEN),
                            );
                        }
                        UpdateState::Available(version) => {
                            let version = version.clone();
                            ui.label(
                                RichText::new(format!("Доступна v{version}"))
                                    .size(12.0)
                                    .color(theme::ORANGE),
                            );
                            if pill_button(ui, "Обновить", theme::ORANGE, theme::ORANGE_HOVER, 12.0)
                                .clicked()
                            {
                                ui.ctx()
                                    .open_url(egui::OpenUrl::new_tab(update::UPDATE_PAGE_URL));
                            }
                        }
                        UpdateState::HttpError => {
                            ui.label(
                                RichText::new("Ошибка проверки")
                                    .size(12.0)
                                    .color(theme::ORANGE),
                            );
                        }
                        UpdateState::Offline => {
                            ui.label(
                                RichText::new("Нет соединения")
                                    .size(12.0)
                                    .color(theme::FG_DIM),
                            );
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let status_color = if self.running {
                            theme::GREEN
                        } else {
                            theme::FG_DIM
                        };
                        ui.label(
                            RichText::new(if self.running {
                                "Активно"
                            } else {
                                "Остановлено"
                            })
                            .size(12.0)
                            .color(status_color),
                        );
                        status_dot(ui, status_color);
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!("Отправлено: {}", self.sent_display))
                                .size(12.0)
                                .color(theme::FG_DIM),
                        );
                    });
                });
            });
    }

    fn draw_central(&mut self, root: &mut Ui) {
        egui::CentralPanel::default()
            .frame(Frame::new().fill(theme::BG).inner_margin(Margin {
                left: 16,
                right: 16,
                top: 12,
                bottom: 8,
            }))
            .show(root, |ui| {
                let enabled = !self.running && !self.capturing;

                // --- header: label + char/line counter ---
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Текст для отправки")
                            .size(12.0)
                            .color(theme::FG_DIM),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let color = if self.char_count > 500 {
                            theme::ORANGE
                        } else {
                            theme::FG_DIM
                        };
                        ui.label(
                            RichText::new(format!(
                                "{} симв. · {} стр.",
                                self.char_count, self.line_count
                            ))
                            .size(12.0)
                            .color(color),
                        );
                    });
                });
                ui.add_space(1.0);

                // --- text area (accent border, same as the Python version) ---
                Frame::new()
                    .fill(theme::BG2)
                    .stroke(Stroke::new(1.0, theme::ACCENT))
                    .corner_radius(3)
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.add_enabled_ui(enabled, |ui| {
                            let resp = ui.add(
                                TextEdit::multiline(&mut self.text)
                                    .desired_rows(5)
                                    .desired_width(f32::INFINITY)
                                    .frame(Frame::NONE)
                                    .margin(Margin::ZERO)
                                    .font(FontId::new(15.0, FontFamily::Proportional))
                                    .text_color(theme::FG)
                                    .hint_text(
                                        RichText::new("Введите текст для отправки…")
                                            .color(theme::FG_FAINT),
                                    ),
                            );
                            if resp.changed() {
                                self.recount();
                                self.mark_dirty();
                            }
                        });
                    });

                divider(ui);

                // --- activation key ---
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(RichText::new("Клавиша активации:").color(theme::FG));

                    let (label, color) = if self.capturing {
                        ("Нажмите клавишу…".to_owned(), theme::ORANGE)
                    } else if let Some(hk) = self.hotkey {
                        (hotkey::hotkey_display(&hk), theme::ACCENT)
                    } else {
                        ("Выберите клавишу".to_owned(), theme::ACCENT)
                    };
                    // The key button stays clickable while capturing (click = cancel)
                    // and is disabled only while the script is running.
                    let key_btn = ui
                        .add_enabled_ui(!self.running, |ui| {
                            ui.scope(|ui| {
                                ui.spacing_mut().button_padding = egui::vec2(10.0, 4.0);
                                ui.add(Button::new(RichText::new(label).strong().color(color)))
                            })
                            .inner
                        })
                        .inner;
                    if key_btn.clicked() {
                        if self.capturing {
                            self.cancel_capture();
                        } else {
                            self.begin_capture();
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // Enabled while capturing (click = cancel + clear), disabled while running.
                        let reset = ui
                            .add_enabled_ui(!self.running, |ui| {
                                ui.scope(|ui| {
                                    ui.spacing_mut().button_padding = egui::vec2(7.0, 3.0);
                                    ui.add(Button::new(
                                        RichText::new("×  Сбросить")
                                            .size(12.0)
                                            .color(theme::FG_DIM),
                                    ))
                                })
                                .inner
                            })
                            .inner;
                        if reset.clicked() {
                            self.reset_key();
                        }
                    });
                });

                // --- delay ---
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Задержка перед отправкой:").color(theme::FG));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.1} с", self.delay))
                                .strong()
                                .color(theme::ACCENT),
                        );
                        ui.spacing_mut().slider_width = 150.0;
                        let resp = ui.add_enabled(
                            enabled,
                            Slider::new(&mut self.delay, 0.0..=MAX_DELAY_SECS)
                                .show_value(false)
                                .step_by(0.1)
                                .trailing_fill(true),
                        );
                        if resp.changed() {
                            self.delay = settings::clamp_delay(self.delay);
                            self.mark_dirty();
                        }
                    });
                });

                // --- hold repeat interval (speed of the infinite send while held) ---
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Интервал повтора:").color(theme::FG))
                        .on_hover_text(
                            "Пауза между повторными отправками, пока клавиша активации\n\
                             зажата дольше 0,5 с. 0 — максимально быстро.",
                        );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.1} с", self.hold_interval))
                                .strong()
                                .color(theme::ACCENT),
                        );
                        ui.spacing_mut().slider_width = 150.0;
                        let resp = ui
                            .add_enabled(
                                enabled,
                                Slider::new(&mut self.hold_interval, 0.0..=MAX_DELAY_SECS)
                                    .show_value(false)
                                    .step_by(0.1)
                                    .trailing_fill(true),
                            )
                            .on_hover_text(
                                "Пауза между повторными отправками, пока клавиша активации\n\
                                 зажата дольше 0,5 с. 0 — максимально быстро.",
                            );
                        if resp.changed() {
                            self.hold_interval = settings::clamp_delay(self.hold_interval);
                            self.mark_dirty();
                        }
                    });
                });

                divider(ui);

                // --- send mode ---
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(RichText::new("Режим отправки:").color(theme::FG));
                    ui.add_enabled_ui(enabled, |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui
                            .radio_value(&mut self.mode, SendMode::Enter, "Текст + Enter")
                            .changed()
                        {
                            self.mark_dirty();
                        }
                        if ui
                            .radio_value(&mut self.mode, SendMode::Paste, "Только текст")
                            .changed()
                        {
                            self.mark_dirty();
                        }
                    });
                });

                // --- input method (instant paste vs per-character typing) ---
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(RichText::new("Способ ввода:").color(theme::FG));
                    ui.add_enabled_ui(enabled, |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui
                            .radio_value(&mut self.input, InputMethod::Paste, "Вставка (мгновенно)")
                            .changed()
                        {
                            self.mark_dirty();
                        }
                        if ui
                            .radio_value(&mut self.input, InputMethod::Type, "По символам")
                            .changed()
                        {
                            self.mark_dirty();
                        }
                    });
                });

                // --- options ---
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(enabled, |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        if ui
                            .checkbox(
                                &mut self.sequential,
                                RichText::new("По очереди (строка = нажатие)").size(13.0),
                            )
                            .changed()
                        {
                            self.mark_dirty();
                        }
                        if ui
                            .checkbox(
                                &mut self.humanize,
                                RichText::new("Случайность задержки").size(13.0),
                            )
                            .changed()
                        {
                            self.mark_dirty();
                        }
                    });
                });

                // --- always on top (stays available while running, like in the original) ---
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut self.topmost, "Поверх всех окон").changed() {
                        self.mark_dirty();
                    }
                });

                divider(ui);

                // --- bottom-anchored group: the hotkey hint is the last line of
                // the window and the start/stop button sits directly above it. ---
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;

                    // Bottom line: temporary notice > capture hint > hotkey hint.
                    // Notices come first so that "F8 is reserved" or "key not
                    // supported" stay visible while capture mode is active.
                    let (text, color, size, align_right) = if let Some(n) = &self.notice {
                        (n.text.clone(), n.color, 12.0, false)
                    } else if self.capturing {
                        (
                            "Нажмите клавишу или комбинацию. Esc — отмена".to_owned(),
                            theme::FG_DIM,
                            11.0,
                            false,
                        )
                    } else {
                        (
                            format!(
                                "Ctrl+Enter / {} — запустить/остановить",
                                hotkey::hotkey_display(&TOGGLE_HOTKEY)
                            ),
                            theme::FG_DIM,
                            11.0,
                            true,
                        )
                    };
                    let line_layout = if align_right {
                        Layout::right_to_left(Align::Center)
                    } else {
                        Layout::left_to_right(Align::Center)
                    };
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), 16.0),
                        line_layout,
                        |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(text).size(size).color(color))
                                    .truncate(),
                            );
                        },
                    );

                    // --- start / stop, directly above the hint ---
                    let (caption, base, hover) = if self.running {
                        ("Остановить", theme::RED, theme::RED_HOVER)
                    } else {
                        ("Запустить", theme::GREEN, theme::GREEN_HOVER)
                    };
                    let clicked = ui
                        .scope(|ui| {
                            ui.spacing_mut().button_padding = egui::vec2(12.0, 8.0);
                            let w = &mut ui.style_mut().visuals.widgets;
                            for v in [&mut w.inactive, &mut w.hovered, &mut w.active] {
                                v.weak_bg_fill = base;
                                v.bg_fill = base;
                                v.bg_stroke = Stroke::NONE;
                                v.fg_stroke = Stroke::new(1.0, theme::WHITE);
                                v.corner_radius = egui::CornerRadius::same(4);
                            }
                            w.hovered.weak_bg_fill = hover;
                            w.hovered.bg_fill = hover;
                            w.active.weak_bg_fill = hover;
                            w.active.bg_fill = hover;
                            let width = ui.available_width();
                            ui.add(
                                Button::new(
                                    RichText::new(caption)
                                        .size(16.0)
                                        .strong()
                                        .color(theme::WHITE),
                                )
                                .min_size(egui::vec2(width, 38.0)),
                            )
                        })
                        .inner;
                    if clicked.clicked() {
                        if self.running {
                            self.stop_script();
                        } else {
                            self.start_script();
                        }
                    }
                });
            });
    }
}

impl eframe::App for AutoSendApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_events(&ctx);
        self.tick();
        // Key capture, F8, Ctrl+Enter and the activation-key hint for input
        // received by our own window (the global hook does not see it).
        self.handle_window_keys(&ctx);

        // Apply "always on top" when it differs from what the window currently has.
        if self.applied_topmost != Some(self.topmost) {
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if self.topmost {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            }));
            self.applied_topmost = Some(self.topmost);
        }

        self.draw_status_strip(ui);
        self.draw_bottom_bar(ui);
        self.draw_central(ui);

        // Wake up regularly only while something is time-based (notice expiry, autosave).
        if self.notice.is_some() || self.dirty_since.is_some() {
            ctx.request_repaint_after(TIMED_REPAINT);
        }
        // Wake up exactly when the next hold-repeat send is due.
        if let Some(at) = self.next_repeat_at {
            ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shutdown();
    }
}

impl Drop for AutoSendApp {
    fn drop(&mut self) {
        self.shutdown();
    }
}

// --------------------------------------------------------------------------
// Small drawing helpers
// --------------------------------------------------------------------------

/// Converts egui modifiers to our hotkey modifiers. The Windows key is not part
/// of egui's modifier state on Windows, so its physical state is queried.
fn hotkey_modifiers(modifiers: EguiModifiers) -> hotkey::Modifiers {
    hotkey::Modifiers {
        ctrl: modifiers.ctrl,
        shift: modifiers.shift,
        alt: modifiers.alt,
        win: input::win_key_down(),
    }
}

/// Placeholder texts the Python build used to store in `settings.json` when no
/// key was selected. They are not keys and must not trigger a warning.
fn is_python_placeholder_key(raw: &str) -> bool {
    let lower = raw.trim().to_lowercase();
    lower.is_empty()
        || lower.starts_with("выберите клавишу")
        || lower.starts_with("нажмите клавишу")
}

fn divider(ui: &mut Ui) {
    ui.add_space(3.0);
    ui.separator();
    ui.add_space(3.0);
}

/// Filled circle used as the "●" status indicator (drawn manually so it does not
/// depend on glyphs being present in the bundled fonts).
fn status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(9.0, 9.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

/// Small filled button (used for "Обновить") with explicit normal/hover colors.
fn pill_button(
    ui: &mut Ui,
    text: &str,
    base: Color32,
    hover: Color32,
    font_size: f32,
) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(7.0, 2.0);
        let w = &mut ui.style_mut().visuals.widgets;
        for v in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            v.weak_bg_fill = base;
            v.bg_fill = base;
            v.bg_stroke = Stroke::NONE;
            v.fg_stroke = Stroke::new(1.0, theme::WHITE);
            v.corner_radius = egui::CornerRadius::same(3);
        }
        w.hovered.weak_bg_fill = hover;
        w.hovered.bg_fill = hover;
        w.active.weak_bg_fill = hover;
        w.active.bg_fill = hover;
        ui.add(
            Button::new(
                RichText::new(text)
                    .size(font_size)
                    .strong()
                    .color(theme::WHITE),
            )
            .frame(true),
        )
    })
    .inner
}
