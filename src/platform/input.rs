//! Keyboard text injection via `SendInput`.
//!
//! Two delivery methods are supported (`InputMethod`):
//! * **Paste / instant** (default, `"paste"` in settings): every character is converted to
//!   `SendInput` events (real scan codes where the layout has them, Unicode
//!   packets otherwise) and the whole batch is submitted in one go — the text
//!   appears instantly, without touching the clipboard.
//! * **Type** (`"type"`): the same events are sent one character at a time with
//!   a 2 ms pause between characters, keeping the worker responsive to focus
//!   changes and cancellation during long messages.
//!
//! For every character the input layer first tries to find the key on the
//! current keyboard layout (`VkKeyScanExW`) and sends real scan codes — this is
//! what games reading raw/DirectInput input expect (and what the Python
//! `keyboard.write` did). Characters that are not on the layout (emoji, other
//! scripts, AltGr-only symbols) are sent as `KEYEVENTF_UNICODE` packets, which
//! every normal Win32 app accepts.
//!
//! Before sending (and before every character when typing) the foreground window
//! and the cancellation token are checked, so switching windows during a long
//! message (or pressing Stop) never leaks text into a wrong window.

use std::ffi::c_void;
use std::time::Duration;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, HKL, INPUT, INPUT_KEYBOARD,
    KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE,
    KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC_EX, MapVirtualKeyExW, SendInput, VIRTUAL_KEY, VK_CAPITAL,
    VkKeyScanExW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::core::cancel::CancelToken;
use crate::events::AbortReason;
use crate::platform::hotkey::{VK_LWIN, VK_RWIN};

/// Small pause after each character while typing: gives the target app time to
/// process the input and keeps the worker responsive to the cancel flag.
const PER_CHAR_PAUSE: Duration = Duration::from_millis(2);

/// Scan code of the left Shift key.
const SCAN_LSHIFT: u16 = 0x2A;
/// Scan code of Enter (main block).
const SCAN_ENTER: u16 = 0x1C;
/// Scan code of Tab.
const SCAN_TAB: u16 = 0x0F;
/// Events per `SendInput` call when doing instant bulk input. Keeps each
/// syscall reasonably small and lets a huge message notice cancellation.
const BULK_CHUNK_EVENTS: usize = 1024;

/// True if either Windows key is currently held down. Used for Win+... hotkeys
/// coming from egui events, because egui-winit does not expose the Super key.
pub fn win_key_down() -> bool {
    let down = |vk: u16| (unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0;
    down(VK_LWIN) || down(VK_RWIN)
}

/// Raw handle of the current foreground window (0 if there is none).
pub fn foreground_window() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// True if the window belongs to this process (i.e. it is our own AutoSend UI).
pub fn is_own_process_window(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(HWND(hwnd as *mut c_void), Some(&mut pid));
    }
    pid != 0 && pid == unsafe { GetCurrentProcessId() }
}

fn keyboard_input(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    // `INPUT` is a tagged union larger than `KEYBDINPUT`; zero the whole struct
    // first so no padding/unused union bytes are left uninitialized.
    let mut input = INPUT {
        r#type: INPUT_KEYBOARD,
        ..Default::default()
    };
    input.Anonymous.ki = KEYBDINPUT {
        wVk: VIRTUAL_KEY(vk),
        wScan: scan,
        dwFlags: flags,
        time: 0,
        dwExtraInfo: 0,
    };
    input
}

fn scancode_event(scan: u16, extended: bool, up: bool) -> INPUT {
    let mut flags = KEYEVENTF_SCANCODE.0;
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY.0;
    }
    if up {
        flags |= KEYEVENTF_KEYUP.0;
    }
    keyboard_input(0, scan, KEYBD_EVENT_FLAGS(flags))
}

fn send_events(events: &[INPUT]) -> Result<(), AbortReason> {
    let mut remaining = events;
    while !remaining.is_empty() {
        let sent = unsafe { SendInput(remaining, std::mem::size_of::<INPUT>() as i32) } as usize;
        if sent == 0 {
            // Typically ERROR_ACCESS_DENIED: the foreground window belongs to an
            // elevated process and UIPI blocks our injected input.
            return Err(AbortReason::InputBlocked);
        }
        remaining = &remaining[sent.min(remaining.len())..];
    }
    Ok(())
}

fn enter_events() -> Vec<INPUT> {
    vec![
        scancode_event(SCAN_ENTER, false, false),
        scancode_event(SCAN_ENTER, false, true),
    ]
}

/// Tries to build scan-code events for `ch` using the given layout.
/// Returns `None` if the character cannot be typed with plain keys + Shift on
/// this layout (caller then falls back to Unicode packets).
fn scancode_events_for_char(ch: char, layout: HKL) -> Option<Vec<INPUT>> {
    let mut buf = [0u16; 2];
    let units = ch.encode_utf16(&mut buf);
    if units.len() != 1 {
        return None; // surrogate pair: not representable on a keyboard layout
    }
    let mapped = unsafe { VkKeyScanExW(units[0], layout) };
    if mapped == -1 {
        return None;
    }
    let mapped = mapped as u16;
    let vk = mapped & 0xFF;
    let state = (mapped >> 8) as u8;
    if vk == 0 || vk == 0xFF || state & 0xF8 != 0 {
        return None;
    }
    let need_ctrl = state & 0x02 != 0;
    let need_alt = state & 0x04 != 0;
    // AltGr characters are safer as Unicode packets.
    if need_ctrl || need_alt {
        return None;
    }
    let mut need_shift = state & 0x01 != 0;
    // CapsLock inverts Shift for alphabetic keys (works for any layout that
    // keeps letters on the VK_A..VK_Z key positions, including Cyrillic).
    let caps_on = (unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 1) != 0;
    if caps_on && (0x41..=0x5A).contains(&vk) {
        need_shift = !need_shift;
    }
    let raw_scan = unsafe { MapVirtualKeyExW(vk as u32, MAPVK_VK_TO_VSC_EX, Some(layout)) };
    let scan = (raw_scan & 0xFF) as u16;
    if scan == 0 {
        return None;
    }
    let extended = (raw_scan & 0xFF00) == 0xE000;

    let mut events = Vec::with_capacity(4);
    if need_shift {
        events.push(scancode_event(SCAN_LSHIFT, false, false));
    }
    events.push(scancode_event(scan, extended, false));
    events.push(scancode_event(scan, extended, true));
    if need_shift {
        events.push(scancode_event(SCAN_LSHIFT, false, true));
    }
    Some(events)
}

fn unicode_events_for_char(ch: char) -> Vec<INPUT> {
    let mut buf = [0u16; 2];
    let mut events = Vec::with_capacity(4);
    for unit in ch.encode_utf16(&mut buf) {
        events.push(keyboard_input(0, *unit, KEYEVENTF_UNICODE));
        events.push(keyboard_input(
            0,
            *unit,
            KEYBD_EVENT_FLAGS(KEYEVENTF_UNICODE.0 | KEYEVENTF_KEYUP.0),
        ));
    }
    events
}

/// Input events for one character (not including `\r`, which is skipped by the caller).
pub fn char_events(ch: char, layout: HKL) -> Vec<INPUT> {
    match ch {
        '\n' => return enter_events(),
        '\t' => {
            return vec![
                scancode_event(SCAN_TAB, false, false),
                scancode_event(SCAN_TAB, false, true),
            ];
        }
        c if (c as u32) < 0x20 || c == '\u{7F}' => return Vec::new(),
        _ => {}
    }
    if let Some(events) = scancode_events_for_char(ch, layout) {
        return events;
    }
    unicode_events_for_char(ch)
}

/// Builds all `SendInput` events for `text` (plus Enter when `press_enter` is
/// set) for the given keyboard layout.
pub fn text_events(text: &str, press_enter: bool, layout: HKL) -> Vec<INPUT> {
    let mut events = Vec::with_capacity(text.len() * 2 + 2);
    for ch in text.chars() {
        if ch == '\r' {
            continue;
        }
        events.extend(char_events(ch, layout));
    }
    if press_enter {
        events.extend(enter_events());
    }
    events
}

/// Instantly sends the whole `text` in one go (no clipboard, no per-character
/// pauses): all characters are converted to scan-code/Unicode events and
/// submitted to `SendInput` back to back.
///
/// The message is only sent if the window that must still be `target` is in the
/// foreground and the job is not cancelled. Very large texts are split into
/// chunks between which cancellation is re-checked; each chunk still goes out
/// in a single `SendInput` call, so the text appears all at once.
pub fn instant_text(
    text: &str,
    target: isize,
    press_enter: bool,
    cancel: &CancelToken,
    generation: u64,
) -> Result<(), AbortReason> {
    if cancel.is_cancelled(generation) {
        return Err(AbortReason::Cancelled);
    }
    if foreground_window() != target {
        return Err(AbortReason::FocusLost);
    }
    if text.is_empty() && !press_enter {
        return Ok(());
    }

    let target_thread = unsafe { GetWindowThreadProcessId(HWND(target as *mut c_void), None) };
    let layout = unsafe { GetKeyboardLayout(target_thread) };
    let events = text_events(text, press_enter, layout);

    for chunk in events.chunks(BULK_CHUNK_EVENTS) {
        if cancel.is_cancelled(generation) {
            return Err(AbortReason::Cancelled);
        }
        if foreground_window() != target {
            return Err(AbortReason::FocusLost);
        }
        send_events(chunk)?;
    }
    Ok(())
}

/// Types `text` into the window that must still be `target` (raw HWND).
///
/// `\r` is ignored (`\r\n` therefore becomes a single Enter), `\n` presses Enter,
/// `\t` presses Tab. Other control characters are skipped.
pub fn type_text(
    text: &str,
    target: isize,
    press_enter: bool,
    cancel: &CancelToken,
    generation: u64,
) -> Result<(), AbortReason> {
    if cancel.is_cancelled(generation) {
        return Err(AbortReason::Cancelled);
    }
    if foreground_window() != target {
        return Err(AbortReason::FocusLost);
    }

    let target_thread = unsafe { GetWindowThreadProcessId(HWND(target as *mut c_void), None) };

    for ch in text.chars() {
        if cancel.is_cancelled(generation) {
            return Err(AbortReason::Cancelled);
        }
        // Focus is re-checked before every character: a long message can take
        // a few seconds and the user may switch windows in the middle.
        if foreground_window() != target {
            return Err(AbortReason::FocusLost);
        }
        if ch == '\r' {
            continue;
        }
        let layout = unsafe { GetKeyboardLayout(target_thread) };
        let events = char_events(ch, layout);
        if events.is_empty() {
            continue;
        }
        send_events(&events)?;
        if !cancel.wait(PER_CHAR_PAUSE, generation) {
            return Err(AbortReason::Cancelled);
        }
    }

    if press_enter {
        if cancel.is_cancelled(generation) {
            return Err(AbortReason::Cancelled);
        }
        if foreground_window() != target {
            return Err(AbortReason::FocusLost);
        }
        send_events(&enter_events())?;
    }
    Ok(())
}
