//! Global low-level keyboard hook (`WH_KEYBOARD_LL`) running on its own thread.
//!
//! It handles three things, all inside the hook callback (which must return fast):
//! * capturing the next key combination for the "Клавиша активации" button;
//! * firing `AppEvent::Trigger` when the activation hotkey is pressed while running
//!   (auto-repeat events while the key is held are forwarded as heartbeats for the
//!   hold-to-repeat loop) and `AppEvent::TriggerReleased` on key-up;
//! * firing `AppEvent::Toggle` on F8.
//!
//! Bug fixes compared to the Python version:
//! * events injected by our own `SendInput` (`LLKHF_INJECTED`) are ignored, so
//!   typing a message that contains the activation key never re-triggers it;
//! * consumed hotkeys are swallowed on key-down *and* key-up, so the trigger key
//!   does not leak into the target app / game chat;
//! * auto-repeat never machine-guns the hotkey;
//! * capture mode supports modifiers (Ctrl+Shift+A) and cancels on Esc;
//! * a stale "pressed" entry after a lost key-up (e.g. Win+L lock) is pruned
//!   automatically, so a key can never get stuck as swallowed;
//! * the hook never calls `GetAsyncKeyState` for a key it swallowed (Windows
//!   does not update the async state for rejected input, so that would make a
//!   held trigger key look released and fire again on the next auto-repeat).

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Sender, bounded};
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG,
    PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::events::{AppEvent, Emitter};
use crate::platform::hotkey::{
    Hotkey, Modifiers, TOGGLE_HOTKEY, VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT,
    VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, is_modifier_vk,
};

/// State shared between the UI thread and the hook thread.
pub struct SharedState {
    /// True while the UI waits for the user to press a new activation key.
    pub capture_active: AtomicBool,
    /// True while the script is running (activation hotkey fires `Trigger`).
    pub running: AtomicBool,
    /// Currently selected activation hotkey.
    activation: Mutex<Option<Hotkey>>,
    pub emitter: Emitter,
}

impl SharedState {
    pub fn new(emitter: Emitter) -> Self {
        Self {
            capture_active: AtomicBool::new(false),
            running: AtomicBool::new(false),
            activation: Mutex::new(None),
            emitter,
        }
    }

    pub fn set_activation(&self, hotkey: Option<Hotkey>) {
        *self.activation.lock().unwrap_or_else(|e| e.into_inner()) = hotkey;
    }

    pub fn activation(&self) -> Option<Hotkey> {
        *self.activation.lock().unwrap_or_else(|e| e.into_inner())
    }
}

thread_local! {
    static HOOK_CTX_PTR: Cell<*mut HookCtx> = const { Cell::new(std::ptr::null_mut()) };
}

/// The keyboard hook thread is the only thread touching `HookCtx` and hook
/// callbacks are delivered one at a time, so `&mut` access from the callback is
/// exclusive. No RefCell is used: a borrow panic inside a hook callback would
/// unwind across the Win32 boundary.
struct HookCtx {
    shared: Arc<SharedState>,
    /// Keys currently held down (as far as the hook has seen).
    pressed: HashMap<u32, KeyInfo>,
}

struct KeyInfo {
    /// Time of the last key-down (or auto-repeat) for this key.
    last_down: Instant,
    /// True if the key-down was swallowed; its key-up must be swallowed too.
    swallowed: bool,
    /// True if this key press triggered the activation hotkey (its repeats are
    /// forwarded as hold heartbeats and its key-up must be reported).
    trigger: bool,
}

/// How long a swallowed key may stay silent before its entry counts as stale.
/// A held key auto-repeats at least every second (the longest Windows repeat
/// delay is 1 s), so silence for longer means the key-up was lost (Win+L,
/// desktop switch, ...). Passed-through keys use `GetAsyncKeyState` instead.
const STALE_SWALLOWED: Duration = Duration::from_millis(1500);

fn is_physically_down(vk: u32) -> bool {
    (unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0
}

impl HookCtx {
    /// Drops entries whose key-up was lost.
    ///
    /// Passed-through keys (modifiers etc.) are checked with `GetAsyncKeyState`.
    /// Swallowed keys never show up there: Windows does not update the async key
    /// state for input rejected by a low-level hook, and inside the callback the
    /// async state still belongs to the previous event anyway. They are pruned
    /// by time since the last key-down instead.
    fn prune_stale(&mut self, now: Instant, current: u32) {
        if self.pressed.is_empty() {
            return;
        }
        self.pressed.retain(|&vk, info| {
            if vk == current {
                return true;
            }
            if info.swallowed {
                now.saturating_duration_since(info.last_down) <= STALE_SWALLOWED
            } else {
                is_physically_down(vk)
            }
        });
    }

    /// True if an existing entry for `vk` belongs to a press that already ended
    /// (its key-up was lost), so the current key-down must be treated as a new press.
    fn entry_is_stale(&self, vk: u32, now: Instant) -> bool {
        match self.pressed.get(&vk) {
            None => false,
            Some(info) if info.swallowed => {
                now.saturating_duration_since(info.last_down) > STALE_SWALLOWED
            }
            Some(_) => !is_physically_down(vk),
        }
    }

    fn modifiers(&self) -> Modifiers {
        let mut mods = Modifiers::NONE;
        for &vk in self.pressed.keys() {
            match vk as u16 {
                VK_SHIFT | VK_LSHIFT | VK_RSHIFT => mods.shift = true,
                VK_CONTROL | VK_LCONTROL | VK_RCONTROL => mods.ctrl = true,
                VK_MENU | VK_LMENU | VK_RMENU => mods.alt = true,
                VK_LWIN | VK_RWIN => mods.win = true,
                _ => {}
            }
        }
        mods
    }

    fn mark_swallowed(&mut self, vk: u32) {
        if let Some(info) = self.pressed.get_mut(&vk) {
            info.swallowed = true;
        }
    }

    fn mark_trigger(&mut self, vk: u32) {
        if let Some(info) = self.pressed.get_mut(&vk) {
            info.swallowed = true;
            info.trigger = true;
        }
    }

    /// Returns `true` if the event must not reach the target application.
    fn handle_key(&mut self, vk: u32, is_up: bool) -> bool {
        let now = Instant::now();

        if is_up {
            let info = self.pressed.remove(&vk);
            let was_swallowed = info.as_ref().is_some_and(|i| i.swallowed);
            let was_trigger = info.as_ref().is_some_and(|i| i.trigger);
            self.prune_stale(now, vk);
            if was_trigger {
                self.shared.emitter.emit(AppEvent::TriggerReleased);
            }
            return was_swallowed;
        }

        self.prune_stale(now, vk);

        if self.pressed.contains_key(&vk) && !self.entry_is_stale(vk, now) {
            // Auto-repeat while the key is held: keep swallowing it the same way
            // as the initial press. For the activation hotkey the repeat is
            // forwarded as a heartbeat (never as a new press), so the UI's
            // hold-to-repeat loop knows the key is still down. Refreshing
            // `last_down` keeps a held, swallowed key from looking stale.
            let running = self.shared.running.load(Ordering::SeqCst);
            let info = self.pressed.get_mut(&vk).expect("checked above");
            info.last_down = now;
            let swallowed = info.swallowed;
            let trigger = info.trigger;
            if trigger && running {
                self.shared.emitter.emit(AppEvent::Trigger);
            }
            return swallowed;
        }

        let vk16 = vk as u16;
        self.pressed.insert(
            vk,
            KeyInfo {
                last_down: now,
                swallowed: false,
                trigger: false,
            },
        );
        if is_modifier_vk(vk16) {
            return false; // modifiers only update the pressed map
        }
        let mods = self.modifiers();

        // 1. Capture mode has priority over hotkeys.
        if self.shared.capture_active.load(Ordering::SeqCst) {
            self.shared.capture_active.store(false, Ordering::SeqCst);
            self.mark_swallowed(vk);
            if vk16 == VK_ESCAPE && mods.is_empty() {
                self.shared.emitter.emit(AppEvent::CaptureCancelled);
            } else {
                self.shared
                    .emitter
                    .emit(AppEvent::Captured(Hotkey::new(vk16, mods)));
            }
            return true;
        }

        // 2. Activation hotkey (only while the script is running).
        if self.shared.running.load(Ordering::SeqCst)
            && let Some(hotkey) = self.shared.activation()
            && hotkey.matches(vk16, mods)
        {
            self.mark_trigger(vk);
            self.shared.emitter.emit(AppEvent::Trigger);
            return true;
        }

        // 3. Fixed F8 toggle.
        if TOGGLE_HOTKEY.matches(vk16, mods) {
            self.mark_swallowed(vk);
            self.shared.emitter.emit(AppEvent::Toggle);
            return true;
        }

        false
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let msg = wparam.0 as u32;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        if is_up || is_down {
            let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let injected = (kb.flags.0 & LLKHF_INJECTED.0) != 0;
            if !injected {
                // The context lives on this thread and is only used here, so the
                // raw pointer gives exclusive access without any RefCell borrow
                // that could panic across the Win32 callback boundary.
                let swallow = HOOK_CTX_PTR.with(|cell| {
                    let ptr = cell.get();
                    if ptr.is_null() {
                        return false;
                    }
                    // SAFETY: the pointer is set before the hook is installed and
                    // cleared after it is removed; callbacks on this thread are
                    // serialized and the ctx is never accessed anywhere else.
                    let ctx = unsafe { &mut *ptr };
                    ctx.handle_key(kb.vkCode, is_up)
                });
                if swallow {
                    return LRESULT(1);
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn hook_thread(shared: Arc<SharedState>, ready: Sender<Result<u32, String>>) {
    // Boxed so the address stays stable; dropped at the end of the thread.
    let mut ctx = Box::new(HookCtx {
        shared,
        pressed: HashMap::new(),
    });
    let ctx_ptr: *mut HookCtx = &mut *ctx;
    HOOK_CTX_PTR.with(|cell| cell.set(ctx_ptr));

    let hmodule = unsafe { GetModuleHandleW(None) }
        .map(|m| HINSTANCE(m.0))
        .unwrap_or_default();
    // Some systems reject the module handle for low-level hooks; NULL is the
    // documented fallback when the proc lives in the current process image.
    let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), Some(hmodule), 0) }
        .or_else(|_| unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0) });
    let hook = match hook {
        Ok(hook) => hook,
        Err(e) => {
            HOOK_CTX_PTR.with(|cell| cell.set(std::ptr::null_mut()));
            let _ = ready.send(Err(format!(
                "Не удалось установить глобальный хук клавиатуры: {e}"
            )));
            return;
        }
    };

    // Create this thread's message queue before reporting readiness, so a
    // `PostThreadMessageW(WM_QUIT)` from `stop()` can never race with it.
    let mut msg = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
    }

    let thread_id = unsafe { GetCurrentThreadId() };
    if ready.send(Ok(thread_id)).is_err() {
        unsafe {
            let _ = UnhookWindowsHookEx(hook);
        }
        HOOK_CTX_PTR.with(|cell| cell.set(std::ptr::null_mut()));
        return;
    }

    // Low-level hooks are dispatched by the message loop of the installing thread.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = UnhookWindowsHookEx(hook);
    }
    HOOK_CTX_PTR.with(|cell| cell.set(std::ptr::null_mut()));
}

/// Handle to the hook thread. Dropping it stops the thread and removes the hook.
pub struct HookHandle {
    thread_id: u32,
    join: Option<JoinHandle<()>>,
}

impl HookHandle {
    pub fn stop(&mut self) {
        if let Some(join) = self.join.take() {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            let _ = join.join();
        }
    }
}

impl Drop for HookHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Installs the global keyboard hook on a dedicated thread.
pub fn spawn(shared: Arc<SharedState>) -> Result<HookHandle, String> {
    let (tx, rx) = bounded::<Result<u32, String>>(1);
    let join = thread::Builder::new()
        .name("autosend-hook".to_owned())
        .spawn(move || hook_thread(shared, tx))
        .map_err(|e| format!("Не удалось запустить поток хука: {e}"))?;

    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(thread_id)) => Ok(HookHandle {
            thread_id,
            join: Some(join),
        }),
        Ok(Err(e)) => {
            let _ = join.join();
            Err(e)
        }
        Err(_) => Err("Поток хука не ответил вовремя".to_owned()),
    }
}
