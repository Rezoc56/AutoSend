//! Types exchanged between threads. All background threads (keyboard hook,
//! sender worker, update checker) talk to the UI exclusively through
//! `Emitter` — there are no cross-thread Tk/Win32/egui calls.

use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::Sender;

use crate::core::cancel::CancelToken;
use crate::core::engine::InputMethod;
use crate::platform::hotkey::Hotkey;

/// Why a send was aborted before/while typing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbortReason {
    /// The user pressed Stop, closed the app, or a new session started.
    Cancelled,
    /// The foreground window changed (or was not the target) — nothing is typed.
    FocusLost,
    /// `SendInput` was blocked by Windows (target window runs elevated / UIPI).
    InputBlocked,
}

/// Result of a single send job, produced by the worker thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerEvent {
    Sent {
        generation: u64,
    },
    Aborted {
        generation: u64,
        reason: AbortReason,
    },
}

/// One "type this text" job. `generation` ties the job to a session; `cancel.bump()`
/// invalidates it immediately.
#[derive(Debug, Clone)]
pub struct SendJob {
    pub generation: u64,
    pub text: String,
    pub press_enter: bool,
    /// Instant bulk input or per-character typing.
    pub input: InputMethod,
    pub delay: Duration,
    /// Raw `HWND` of the window that was in the foreground when the activation
    /// hotkey was pressed. The worker re-checks it before/during typing.
    pub target_window: isize,
    /// Per-job cancellation token. Stop/shutdown bump it, and releasing a held
    /// activation key bumps it to cancel a pending hold-repeat job.
    pub job_cancel: Arc<CancelToken>,
    /// Generation of this job inside `job_cancel`.
    pub job_generation: u64,
}

#[derive(Debug, Clone)]
pub enum WorkerRequest {
    Send(SendJob),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateEvent {
    Available(String),
    UpToDate,
    /// Non-2xx HTTP status or an unparsable version body.
    HttpError,
    /// Network failure / timeout.
    Offline,
}

/// Events delivered to the UI thread by the keyboard hook, the worker and the
/// update checker.
#[derive(Debug, Clone)]
pub enum AppEvent {
    /// Activation hotkey pressed (or auto-repeated while held) while the script
    /// is running. Repeats act as a heartbeat for the hold-to-spam loop.
    Trigger,
    /// Activation hotkey released.
    TriggerReleased,
    /// F8 pressed.
    Toggle,
    /// Key capture was cancelled with Esc.
    CaptureCancelled,
    /// The user pressed this key combo while capture mode was active.
    Captured(Hotkey),
    Worker(WorkerEvent),
    Update(UpdateEvent),
}

/// Cloneable "send event + wake the UI" handle. egui's `Context` is `Send + Sync`
/// and `request_repaint` is explicitly thread-safe, so wrapping it in a boxed
/// closure keeps this module free of an egui dependency.
#[derive(Clone)]
pub struct Emitter {
    tx: Sender<AppEvent>,
    repaint: Arc<dyn Fn() + Send + Sync>,
}

impl Emitter {
    pub fn new(tx: Sender<AppEvent>, repaint: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            tx,
            repaint: Arc::new(repaint),
        }
    }

    pub fn emit(&self, event: AppEvent) {
        // Unbounded channel: send never blocks, which matters inside the
        // low-level keyboard hook (hook callbacks must return quickly).
        let _ = self.tx.send(event);
        (self.repaint)();
    }
}
