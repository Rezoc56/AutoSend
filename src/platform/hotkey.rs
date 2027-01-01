//! Hotkey model, parsing, formatting and display names.
//!
//! Settings store the same canonical lowercase strings the Python version used
//! (`"f8"`, `"enter"`, `"a"`, and now also combinations like `"ctrl+shift+a"`),
//! so existing `settings.json` files keep working.

/// Modifier keys held together with the main key. Matching is exact: a hotkey
/// `a` does not fire on Shift+A.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub win: bool,
}

impl Modifiers {
    pub const NONE: Self = Self {
        ctrl: false,
        shift: false,
        alt: false,
        win: false,
    };

    pub fn is_empty(self) -> bool {
        !(self.ctrl || self.shift || self.alt || self.win)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    /// Windows virtual-key code.
    pub vk: u16,
    pub mods: Modifiers,
}

impl Hotkey {
    pub const fn new(vk: u16, mods: Modifiers) -> Self {
        Self { vk, mods }
    }

    /// Exact match against a physical key press with the given modifiers.
    pub fn matches(&self, vk: u16, mods: Modifiers) -> bool {
        self.vk == vk && self.mods == mods
    }
}

/// Fixed toggle hotkey, same as the original AutoSend (`keyboard.add_hotkey('f8', ...)`).
/// It cannot be rebound and cannot be selected as the activation key.
pub const TOGGLE_HOTKEY: Hotkey = Hotkey::new(0x77, Modifiers::NONE); // VK_F8

// Virtual-key codes used here (kept local so the pure module does not depend on `windows`).
pub const VK_BACK: u16 = 0x08;
pub const VK_TAB: u16 = 0x09;
pub const VK_RETURN: u16 = 0x0D;
pub const VK_SHIFT: u16 = 0x10;
pub const VK_CONTROL: u16 = 0x11;
pub const VK_MENU: u16 = 0x12;
pub const VK_PAUSE: u16 = 0x13;
pub const VK_CAPITAL: u16 = 0x14;
pub const VK_ESCAPE: u16 = 0x1B;
pub const VK_SPACE: u16 = 0x20;
pub const VK_PRIOR: u16 = 0x21;
pub const VK_NEXT: u16 = 0x22;
pub const VK_END: u16 = 0x23;
pub const VK_HOME: u16 = 0x24;
pub const VK_LEFT: u16 = 0x25;
pub const VK_UP: u16 = 0x26;
pub const VK_RIGHT: u16 = 0x27;
pub const VK_DOWN: u16 = 0x28;
pub const VK_SNAPSHOT: u16 = 0x2C;
pub const VK_INSERT: u16 = 0x2D;
pub const VK_DELETE: u16 = 0x2E;
pub const VK_LWIN: u16 = 0x5B;
pub const VK_RWIN: u16 = 0x5C;
pub const VK_APPS: u16 = 0x5D;
pub const VK_NUMPAD0: u16 = 0x60;
pub const VK_MULTIPLY: u16 = 0x6A;
pub const VK_ADD: u16 = 0x6B;
pub const VK_SEPARATOR: u16 = 0x6C;
pub const VK_SUBTRACT: u16 = 0x6D;
pub const VK_DECIMAL: u16 = 0x6E;
pub const VK_DIVIDE: u16 = 0x6F;
pub const VK_NUMLOCK: u16 = 0x90;
pub const VK_SCROLL: u16 = 0x91;
pub const VK_LSHIFT: u16 = 0xA0;
pub const VK_RSHIFT: u16 = 0xA1;
pub const VK_LCONTROL: u16 = 0xA2;
pub const VK_RCONTROL: u16 = 0xA3;
pub const VK_LMENU: u16 = 0xA4;
pub const VK_RMENU: u16 = 0xA5;
pub const VK_OEM_1: u16 = 0xBA;
pub const VK_OEM_PLUS: u16 = 0xBB;
pub const VK_OEM_COMMA: u16 = 0xBC;
pub const VK_OEM_MINUS: u16 = 0xBD;
pub const VK_OEM_PERIOD: u16 = 0xBE;
pub const VK_OEM_2: u16 = 0xBF;
pub const VK_OEM_3: u16 = 0xC0;
pub const VK_OEM_4: u16 = 0xDB;
pub const VK_OEM_5: u16 = 0xDC;
pub const VK_OEM_6: u16 = 0xDD;
pub const VK_OEM_7: u16 = 0xDE;
pub const VK_VOLUME_MUTE: u16 = 0xAD;
pub const VK_VOLUME_DOWN: u16 = 0xAE;
pub const VK_VOLUME_UP: u16 = 0xAF;
pub const VK_MEDIA_NEXT_TRACK: u16 = 0xB0;
pub const VK_MEDIA_PREV_TRACK: u16 = 0xB1;
pub const VK_MEDIA_STOP: u16 = 0xB2;
pub const VK_MEDIA_PLAY_PAUSE: u16 = 0xB3;
pub const VK_LAUNCH_MAIL: u16 = 0xB4;
pub const VK_LAUNCH_MEDIA_SELECT: u16 = 0xB5;
pub const VK_LAUNCH_APP1: u16 = 0xB6;
pub const VK_LAUNCH_APP2: u16 = 0xB7;

struct NamedKey {
    vk: u16,
    /// Canonical lowercase name written to settings.json.
    name: &'static str,
    /// Extra spellings accepted when parsing old settings.
    aliases: &'static [&'static str],
    /// Human-friendly label for the UI.
    display: &'static str,
}

const NAMED_KEYS: &[NamedKey] = &[
    NamedKey {
        vk: VK_RETURN,
        name: "enter",
        aliases: &["return"],
        display: "Enter",
    },
    NamedKey {
        vk: VK_SPACE,
        name: "space",
        aliases: &["spacebar"],
        display: "Space",
    },
    NamedKey {
        vk: VK_TAB,
        name: "tab",
        aliases: &[],
        display: "Tab",
    },
    NamedKey {
        vk: VK_ESCAPE,
        name: "esc",
        aliases: &["escape"],
        display: "Esc",
    },
    NamedKey {
        vk: VK_BACK,
        name: "backspace",
        aliases: &["bksp"],
        display: "Backspace",
    },
    NamedKey {
        vk: VK_DELETE,
        name: "delete",
        aliases: &["del"],
        display: "Delete",
    },
    NamedKey {
        vk: VK_INSERT,
        name: "insert",
        aliases: &["ins"],
        display: "Insert",
    },
    NamedKey {
        vk: VK_HOME,
        name: "home",
        aliases: &[],
        display: "Home",
    },
    NamedKey {
        vk: VK_END,
        name: "end",
        aliases: &[],
        display: "End",
    },
    NamedKey {
        vk: VK_PRIOR,
        name: "page up",
        aliases: &["pgup", "prior"],
        display: "Page Up",
    },
    NamedKey {
        vk: VK_NEXT,
        name: "page down",
        aliases: &["pgdn", "next"],
        display: "Page Down",
    },
    NamedKey {
        vk: VK_UP,
        name: "up",
        aliases: &["arrow up"],
        display: "↑",
    },
    NamedKey {
        vk: VK_DOWN,
        name: "down",
        aliases: &["arrow down"],
        display: "↓",
    },
    NamedKey {
        vk: VK_LEFT,
        name: "left",
        aliases: &["arrow left"],
        display: "←",
    },
    NamedKey {
        vk: VK_RIGHT,
        name: "right",
        aliases: &["arrow right"],
        display: "→",
    },
    NamedKey {
        vk: VK_CAPITAL,
        name: "caps lock",
        aliases: &["capslock", "capital"],
        display: "Caps Lock",
    },
    NamedKey {
        vk: VK_NUMLOCK,
        name: "num lock",
        aliases: &["numlock"],
        display: "Num Lock",
    },
    NamedKey {
        vk: VK_SCROLL,
        name: "scroll lock",
        aliases: &["scrolllock"],
        display: "Scroll Lock",
    },
    NamedKey {
        vk: VK_PAUSE,
        name: "pause",
        aliases: &["break"],
        display: "Pause",
    },
    NamedKey {
        vk: VK_SNAPSHOT,
        name: "print screen",
        aliases: &["printscreen", "prtsc", "snapshot"],
        display: "Print Screen",
    },
    NamedKey {
        vk: VK_APPS,
        name: "menu",
        aliases: &["apps", "context menu"],
        display: "Menu",
    },
    NamedKey {
        vk: VK_MULTIPLY,
        name: "multiply",
        aliases: &["num *"],
        display: "Num *",
    },
    NamedKey {
        vk: VK_ADD,
        name: "add",
        aliases: &["num +"],
        display: "Num +",
    },
    NamedKey {
        vk: VK_SEPARATOR,
        name: "separator",
        aliases: &["num ,"],
        display: "Num ,",
    },
    NamedKey {
        vk: VK_SUBTRACT,
        name: "subtract",
        aliases: &["num -"],
        display: "Num -",
    },
    NamedKey {
        vk: VK_DECIMAL,
        name: "decimal",
        aliases: &["num ."],
        display: "Num .",
    },
    NamedKey {
        vk: VK_DIVIDE,
        name: "divide",
        aliases: &["num /"],
        display: "Num /",
    },
    NamedKey {
        vk: VK_VOLUME_MUTE,
        name: "volume mute",
        aliases: &["mute"],
        display: "Mute",
    },
    NamedKey {
        vk: VK_VOLUME_DOWN,
        name: "volume down",
        aliases: &[],
        display: "Volume −",
    },
    NamedKey {
        vk: VK_VOLUME_UP,
        name: "volume up",
        aliases: &[],
        display: "Volume +",
    },
    NamedKey {
        vk: VK_MEDIA_NEXT_TRACK,
        name: "media next",
        aliases: &["next track"],
        display: "Next Track",
    },
    NamedKey {
        vk: VK_MEDIA_PREV_TRACK,
        name: "media previous",
        aliases: &["previous track"],
        display: "Prev Track",
    },
    NamedKey {
        vk: VK_MEDIA_STOP,
        name: "media stop",
        aliases: &[],
        display: "Stop Media",
    },
    NamedKey {
        vk: VK_MEDIA_PLAY_PAUSE,
        name: "media play",
        aliases: &["play/pause", "media play/pause"],
        display: "Play/Pause",
    },
    NamedKey {
        vk: VK_LAUNCH_MAIL,
        name: "launch mail",
        aliases: &[],
        display: "Mail",
    },
    NamedKey {
        vk: VK_LAUNCH_MEDIA_SELECT,
        name: "launch media",
        aliases: &[],
        display: "Media Select",
    },
    NamedKey {
        vk: VK_LAUNCH_APP1,
        name: "launch app 1",
        aliases: &[],
        display: "App 1",
    },
    NamedKey {
        vk: VK_LAUNCH_APP2,
        name: "launch app 2",
        aliases: &[],
        display: "App 2",
    },
    NamedKey {
        vk: VK_OEM_1,
        name: ";",
        aliases: &["semicolon"],
        display: ";",
    },
    NamedKey {
        vk: VK_OEM_PLUS,
        name: "=",
        aliases: &["equals", "plus"],
        display: "=",
    },
    NamedKey {
        vk: VK_OEM_COMMA,
        name: ",",
        aliases: &["comma"],
        display: ",",
    },
    NamedKey {
        vk: VK_OEM_MINUS,
        name: "-",
        aliases: &["minus"],
        display: "-",
    },
    NamedKey {
        vk: VK_OEM_PERIOD,
        name: ".",
        aliases: &["period"],
        display: ".",
    },
    NamedKey {
        vk: VK_OEM_2,
        name: "/",
        aliases: &["slash"],
        display: "/",
    },
    NamedKey {
        vk: VK_OEM_3,
        name: "`",
        aliases: &["grave"],
        display: "`",
    },
    NamedKey {
        vk: VK_OEM_4,
        name: "[",
        aliases: &["left bracket"],
        display: "[",
    },
    NamedKey {
        vk: VK_OEM_5,
        name: "\\",
        aliases: &["backslash"],
        display: "\\",
    },
    NamedKey {
        vk: VK_OEM_6,
        name: "]",
        aliases: &["right bracket"],
        display: "]",
    },
    NamedKey {
        vk: VK_OEM_7,
        name: "'",
        aliases: &["quote", "apostrophe"],
        display: "'",
    },
];

/// True for keys that are modifiers and therefore cannot be a trigger on their own.
pub fn is_modifier_vk(vk: u16) -> bool {
    matches!(
        vk,
        VK_SHIFT
            | VK_CONTROL
            | VK_MENU
            | VK_LWIN
            | VK_RWIN
            | VK_LSHIFT
            | VK_RSHIFT
            | VK_LCONTROL
            | VK_RCONTROL
            | VK_LMENU
            | VK_RMENU
    )
}

fn fkey_number(vk: u16) -> Option<u32> {
    (0x70..=0x87).contains(&vk).then(|| (vk - 0x70) as u32 + 1)
}

fn vk_from_name(name: &str) -> Option<u16> {
    if name.chars().count() == 1 {
        let c = name.chars().next()?;
        if c.is_ascii_alphabetic() {
            return Some(c.to_ascii_uppercase() as u16);
        }
        if c.is_ascii_digit() {
            return Some(c as u16);
        }
    }
    if let Some(num) = name
        .strip_prefix("numpad ")
        .or_else(|| name.strip_prefix("num "))
        && let Ok(n) = num.parse::<u16>()
        && n <= 9
    {
        return Some(VK_NUMPAD0 + n);
    }
    if let Some(rest) = name.strip_prefix("numpad")
        && let Ok(n) = rest.parse::<u16>()
        && n <= 9
    {
        return Some(VK_NUMPAD0 + n);
    }
    if let Some(rest) = name.strip_prefix('f')
        && let Ok(n) = rest.parse::<u32>()
        && (1..=24).contains(&n)
    {
        return Some(0x70 + (n - 1) as u16);
    }
    NAMED_KEYS
        .iter()
        .find(|k| k.name == name || k.aliases.contains(&name))
        .map(|k| k.vk)
}

/// Canonical lowercase name for settings.json / parsing round-trip.
pub fn vk_name(vk: u16) -> Option<String> {
    if (0x41..=0x5A).contains(&vk) {
        return Some(((vk as u8) as char).to_ascii_lowercase().to_string());
    }
    if (0x30..=0x39).contains(&vk) {
        return Some(((vk as u8) as char).to_string());
    }
    if let Some(n) = fkey_number(vk) {
        return Some(format!("f{n}"));
    }
    if (VK_NUMPAD0..=VK_NUMPAD0 + 9).contains(&vk) {
        return Some(format!("numpad {}", vk - VK_NUMPAD0));
    }
    NAMED_KEYS
        .iter()
        .find(|k| k.vk == vk)
        .map(|k| k.name.to_owned())
}

/// Human-friendly key label for the UI.
pub fn vk_display(vk: u16) -> String {
    if (0x41..=0x5A).contains(&vk) {
        return ((vk as u8) as char).to_string();
    }
    if (0x30..=0x39).contains(&vk) {
        return ((vk as u8) as char).to_string();
    }
    if let Some(n) = fkey_number(vk) {
        return format!("F{n}");
    }
    if (VK_NUMPAD0..=VK_NUMPAD0 + 9).contains(&vk) {
        return format!("Num {}", vk - VK_NUMPAD0);
    }
    if let Some(k) = NAMED_KEYS.iter().find(|k| k.vk == vk) {
        return k.display.to_owned();
    }
    format!("Key 0x{vk:02X}")
}

/// Canonical setting string (`"ctrl+shift+a"`), or `None` if the key is unknown.
pub fn hotkey_setting_string(hotkey: &Hotkey) -> Option<String> {
    let key = vk_name(hotkey.vk)?;
    let mut out = String::new();
    if hotkey.mods.ctrl {
        out.push_str("ctrl+");
    }
    if hotkey.mods.shift {
        out.push_str("shift+");
    }
    if hotkey.mods.alt {
        out.push_str("alt+");
    }
    if hotkey.mods.win {
        out.push_str("win+");
    }
    out.push_str(&key);
    Some(out)
}

/// Pretty label for the UI: `"Ctrl + Shift + A"`, `"F8"`, `"Enter"`.
pub fn hotkey_display(hotkey: &Hotkey) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(5);
    if hotkey.mods.ctrl {
        parts.push("Ctrl".to_owned());
    }
    if hotkey.mods.shift {
        parts.push("Shift".to_owned());
    }
    if hotkey.mods.alt {
        parts.push("Alt".to_owned());
    }
    if hotkey.mods.win {
        parts.push("Win".to_owned());
    }
    parts.push(vk_display(hotkey.vk));
    parts.join(" + ")
}

/// Maps a key from egui's input events to a Windows virtual-key code.
///
/// Needed when the AutoSend window itself is focused: winit registers raw input,
/// and Windows then does not invoke low-level keyboard hooks for input directed
/// at the hooking process, so key capture/F8 in our own window comes from egui.
pub fn vk_from_egui_key(key: eframe::egui::Key) -> Option<u16> {
    use eframe::egui::Key;
    Some(match key {
        Key::ArrowDown => VK_DOWN,
        Key::ArrowLeft => VK_LEFT,
        Key::ArrowRight => VK_RIGHT,
        Key::ArrowUp => VK_UP,
        Key::Escape => VK_ESCAPE,
        Key::Tab => VK_TAB,
        Key::Backspace => VK_BACK,
        Key::Enter => VK_RETURN,
        Key::Space => VK_SPACE,
        Key::Insert => VK_INSERT,
        Key::Delete => VK_DELETE,
        Key::Home => VK_HOME,
        Key::End => VK_END,
        Key::PageUp => VK_PRIOR,
        Key::PageDown => VK_NEXT,

        Key::A => 0x41,
        Key::B => 0x42,
        Key::C => 0x43,
        Key::D => 0x44,
        Key::E => 0x45,
        Key::F => 0x46,
        Key::G => 0x47,
        Key::H => 0x48,
        Key::I => 0x49,
        Key::J => 0x4A,
        Key::K => 0x4B,
        Key::L => 0x4C,
        Key::M => 0x4D,
        Key::N => 0x4E,
        Key::O => 0x4F,
        Key::P => 0x50,
        Key::Q => 0x51,
        Key::R => 0x52,
        Key::S => 0x53,
        Key::T => 0x54,
        Key::U => 0x55,
        Key::V => 0x56,
        Key::W => 0x57,
        Key::X => 0x58,
        Key::Y => 0x59,
        Key::Z => 0x5A,

        Key::Num0 => 0x30,
        Key::Num1 => 0x31,
        Key::Num2 => 0x32,
        Key::Num3 => 0x33,
        Key::Num4 => 0x34,
        Key::Num5 => 0x35,
        Key::Num6 => 0x36,
        Key::Num7 => 0x37,
        Key::Num8 => 0x38,
        Key::Num9 => 0x39,

        Key::F1 => 0x70,
        Key::F2 => 0x71,
        Key::F3 => 0x72,
        Key::F4 => 0x73,
        Key::F5 => 0x74,
        Key::F6 => 0x75,
        Key::F7 => 0x76,
        Key::F8 => 0x77,
        Key::F9 => 0x78,
        Key::F10 => 0x79,
        Key::F11 => 0x7A,
        Key::F12 => 0x7B,
        Key::F13 => 0x7C,
        Key::F14 => 0x7D,
        Key::F15 => 0x7E,
        Key::F16 => 0x7F,
        Key::F17 => 0x80,
        Key::F18 => 0x81,
        Key::F19 => 0x82,
        Key::F20 => 0x83,
        Key::F21 => 0x84,
        Key::F22 => 0x85,
        Key::F23 => 0x86,
        Key::F24 => 0x87,

        Key::Colon | Key::Semicolon => VK_OEM_1,
        Key::Plus => VK_ADD,
        Key::Comma => VK_OEM_COMMA,
        Key::Minus => VK_OEM_MINUS,
        Key::Period => VK_OEM_PERIOD,
        Key::Slash | Key::Questionmark => VK_OEM_2,
        Key::Backtick => VK_OEM_3,
        Key::OpenBracket | Key::OpenCurlyBracket => VK_OEM_4,
        Key::Backslash | Key::Pipe => VK_OEM_5,
        Key::CloseBracket | Key::CloseCurlyBracket => VK_OEM_6,
        Key::Quote => VK_OEM_7,
        Key::Equals => VK_OEM_PLUS,
        Key::Exclamationmark => 0x31, // '1'

        Key::CapsLock => VK_CAPITAL,
        Key::NumLock => VK_NUMLOCK,
        Key::ScrollLock => VK_SCROLL,
        Key::PrintScreen => VK_SNAPSHOT,
        Key::Pause => VK_PAUSE,
        Key::Menu => VK_APPS,
        Key::AudioVolumeMute => VK_VOLUME_MUTE,
        Key::AudioVolumeDown => VK_VOLUME_DOWN,
        Key::AudioVolumeUp => VK_VOLUME_UP,
        Key::MediaTrackNext => VK_MEDIA_NEXT_TRACK,
        Key::MediaTrackPrevious => VK_MEDIA_PREV_TRACK,
        Key::MediaStop => VK_MEDIA_STOP,
        Key::MediaPlayPause => VK_MEDIA_PLAY_PAUSE,
        Key::LaunchMail => VK_LAUNCH_MAIL,
        Key::LaunchApp1 => VK_LAUNCH_APP1,
        Key::LaunchApp2 => VK_LAUNCH_APP2,

        // Modifiers, clipboard pseudo-keys and keys without a Windows VK name.
        _ => return None,
    })
}

impl Hotkey {
    /// Parses `"f8"`, `"Enter"`, `"ctrl+shift+a"`, `"Ctrl + Alt + Delete"` (spaces allowed).
    /// Returns `None` for empty/sentinel strings, unknown names and lone modifiers.
    pub fn parse(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.is_empty() {
            return None;
        }
        let parts: Vec<&str> = lower.split('+').map(str::trim).collect();
        let (key_part, mod_parts) = parts.split_last()?;
        if key_part.is_empty() {
            return None;
        }
        let mut mods = Modifiers::NONE;
        for m in mod_parts {
            match *m {
                "ctrl" | "control" | "left ctrl" | "right ctrl" => mods.ctrl = true,
                "shift" | "left shift" | "right shift" => mods.shift = true,
                "alt" | "left alt" | "right alt" => mods.alt = true,
                "win" | "windows" | "left windows" | "right windows" | "cmd" | "super" | "meta" => {
                    mods.win = true
                }
                _ => return None,
            }
        }
        let vk = vk_from_name(key_part)?;
        if is_modifier_vk(vk) {
            return None;
        }
        Some(Hotkey { vk, mods })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(raw: &str) -> Hotkey {
        Hotkey::parse(raw).unwrap_or_else(|| panic!("failed to parse {raw:?}"))
    }

    #[test]
    fn parses_python_style_single_keys() {
        assert_eq!(parse("f8"), Hotkey::new(0x77, Modifiers::NONE));
        assert_eq!(parse("F8"), Hotkey::new(0x77, Modifiers::NONE));
        assert_eq!(parse("enter"), Hotkey::new(VK_RETURN, Modifiers::NONE));
        assert_eq!(parse("space"), Hotkey::new(VK_SPACE, Modifiers::NONE));
        assert_eq!(parse("a"), Hotkey::new(0x41, Modifiers::NONE));
        assert_eq!(parse("5"), Hotkey::new(0x35, Modifiers::NONE));
        assert_eq!(parse("page up"), Hotkey::new(VK_PRIOR, Modifiers::NONE));
        assert_eq!(parse("num 3"), Hotkey::new(VK_NUMPAD0 + 3, Modifiers::NONE));
        assert_eq!(parse("f24"), Hotkey::new(0x87, Modifiers::NONE));
    }

    #[test]
    fn parses_combinations_with_spaces_and_case() {
        let hk = parse(" Ctrl + Shift + A ");
        assert_eq!(hk.vk, 0x41);
        assert!(hk.mods.ctrl && hk.mods.shift && !hk.mods.alt && !hk.mods.win);
        assert_eq!(hotkey_setting_string(&hk).as_deref(), Some("ctrl+shift+a"));
        assert_eq!(hotkey_display(&hk), "Ctrl + Shift + A");
        let hk = parse("win+alt+f5");
        assert!(hk.mods.win && hk.mods.alt && !hk.mods.ctrl);
        assert_eq!(hotkey_setting_string(&hk).as_deref(), Some("alt+win+f5"));
    }

    #[test]
    fn rejects_invalid_input() {
        for bad in [
            "",
            "   ",
            "Выберите клавишу",
            "Нажмите клавишу...",
            "ctrl",
            "ctrl+shift",
            "ctrl+",
            "f25",
            "f0",
            "numpad 10",
            "ab",
            "ctrl+ab",
            "unknown",
        ] {
            assert!(Hotkey::parse(bad).is_none(), "should reject {bad:?}");
        }
    }

    #[test]
    fn setting_string_roundtrips_for_every_supported_key() {
        let mut vks: Vec<u16> = (0x30..=0x39)
            .chain(0x41..=0x5A)
            .chain(0x70..=0x87)
            .chain(VK_NUMPAD0..=VK_NUMPAD0 + 9)
            .collect();
        vks.extend(NAMED_KEYS.iter().map(|k| k.vk));
        for vk in vks {
            let hk = Hotkey::new(
                vk,
                Modifiers {
                    ctrl: true,
                    shift: false,
                    alt: false,
                    win: false,
                },
            );
            let s = hotkey_setting_string(&hk).unwrap_or_else(|| panic!("no name for vk {vk:#x}"));
            assert_eq!(Hotkey::parse(&s), Some(hk), "roundtrip failed for {s:?}");
        }
    }

    #[test]
    fn toggle_hotkey_is_f8_without_modifiers() {
        assert_eq!(TOGGLE_HOTKEY, Hotkey::new(0x77, Modifiers::NONE));
        assert_eq!(hotkey_setting_string(&TOGGLE_HOTKEY).as_deref(), Some("f8"));
        assert_eq!(hotkey_display(&TOGGLE_HOTKEY), "F8");
    }

    #[test]
    fn match_is_exact_including_modifiers() {
        let hk = parse("a");
        assert!(hk.matches(0x41, Modifiers::NONE));
        assert!(!hk.matches(
            0x41,
            Modifiers {
                shift: true,
                ..Modifiers::NONE
            }
        ));
        assert!(!hk.matches(0x42, Modifiers::NONE));
    }

    #[test]
    fn display_names_are_human_readable() {
        assert_eq!(hotkey_display(&parse("f8")), "F8");
        assert_eq!(hotkey_display(&parse("enter")), "Enter");
        assert_eq!(hotkey_display(&parse("ctrl+up")), "Ctrl + ↑");
        assert_eq!(hotkey_display(&parse("numpad 5")), "Num 5");
    }

    #[test]
    fn egui_keys_map_to_windows_vk() {
        use eframe::egui::Key;
        assert_eq!(vk_from_egui_key(Key::F8), Some(0x77));
        assert_eq!(vk_from_egui_key(Key::A), Some(0x41));
        assert_eq!(vk_from_egui_key(Key::Num5), Some(0x35));
        assert_eq!(vk_from_egui_key(Key::Enter), Some(VK_RETURN));
        assert_eq!(vk_from_egui_key(Key::Escape), Some(VK_ESCAPE));
        assert_eq!(vk_from_egui_key(Key::PageUp), Some(VK_PRIOR));
        // Every supported named key that has an egui counterpart still
        // round-trips through the settings format.
        for key in [Key::F1, Key::F24, Key::Space, Key::Tab, Key::Backspace] {
            let vk = vk_from_egui_key(key).unwrap();
            assert!(vk_name(vk).is_some());
        }
        // Modifier and pseudo keys must not complete capture on their own.
        assert_eq!(vk_from_egui_key(Key::ControlLeft), None);
        assert_eq!(vk_from_egui_key(Key::ShiftLeft), None);
        assert_eq!(vk_from_egui_key(Key::Copy), None);
    }
}
