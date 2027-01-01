//! Pure sending logic, completely independent from the UI and from Windows APIs.
//! Everything here is unit-testable: message selection, round-robin index,
//! delay calculation and the "humanize" random factor.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Delay slider upper bound (seconds).
pub const MAX_DELAY_SECS: f32 = 5.0;

/// How the text is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendMode {
    /// Type the text and press Enter afterwards ("Текст + Enter").
    Enter,
    /// Type the text only ("Только текст").
    Paste,
}

impl SendMode {
    /// Value stored in settings.json — compatible with the Python version.
    pub fn as_setting(self) -> &'static str {
        match self {
            SendMode::Enter => "enter",
            SendMode::Paste => "paste",
        }
    }

    pub fn from_setting(value: &str) -> Option<Self> {
        match value {
            "enter" => Some(SendMode::Enter),
            "paste" => Some(SendMode::Paste),
            _ => None,
        }
    }

    pub fn press_enter(self) -> bool {
        matches!(self, SendMode::Enter)
    }
}

/// How the prepared text is delivered to the target window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InputMethod {
    /// Send all characters at once in a single `SendInput` batch — instant, the
    /// default. The settings value is still `"paste"` for compatibility with
    /// v2.0 builds that implemented this mode through the clipboard.
    #[default]
    Paste,
    /// Type character by character with `SendInput` (the previous behaviour).
    Type,
}

impl InputMethod {
    /// Value stored in settings.json under `"input"`.
    pub fn as_setting(self) -> &'static str {
        match self {
            InputMethod::Paste => "paste",
            InputMethod::Type => "type",
        }
    }

    pub fn from_setting(value: &str) -> Option<Self> {
        match value {
            "paste" => Some(InputMethod::Paste),
            "type" | "typing" | "chars" => Some(InputMethod::Type),
            _ => None,
        }
    }
}

/// Tiny xorshift64* PRNG: the app needs a single random number per key press,
/// so pulling in the `rand` crate would be overkill.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    pub fn from_entropy() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x1234_5678_9ABC_DEF0);
        let stack_marker = &nanos as *const u64 as u64;
        Self::new(nanos ^ stack_marker.rotate_left(17) ^ (std::process::id() as u64) << 32)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform value in `[0, 1)`.
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Splits the text into messages the same way the Python version did:
/// * sequential mode: every non-blank line is a separate message, sent round-robin;
/// * normal mode: the whole text is a single message.
pub fn split_messages(text: &str, sequential: bool) -> Vec<String> {
    if sequential {
        let lines: Vec<String> = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(str::to_owned)
            .collect();
        if !lines.is_empty() {
            return lines;
        }
    }
    vec![text.to_owned()]
}

/// Delay before sending. With `humanize` the base delay is multiplied by a random
/// factor in `[0.7, 1.3)`, exactly like the Python version.
pub fn delay_for(base_secs: f32, humanize: bool, rng: &mut Rng) -> Duration {
    let base = if base_secs.is_finite() {
        base_secs.clamp(0.0, MAX_DELAY_SECS) as f64
    } else {
        0.0
    };
    if base <= 0.0 {
        return Duration::ZERO;
    }
    let factor = if humanize {
        0.7 + rng.next_f64() * 0.6
    } else {
        1.0
    };
    Duration::from_secs_f64(base * factor)
}

/// State of one "run" (from pressing Start until Stop).
pub struct SenderEngine {
    messages: Vec<String>,
    index: usize,
    sent: usize,
    press_enter: bool,
    delay_secs: f32,
    humanize: bool,
}

impl SenderEngine {
    pub fn new(
        text: &str,
        sequential: bool,
        mode: SendMode,
        delay_secs: f32,
        humanize: bool,
    ) -> Self {
        // The Python version did `text.rstrip('\n')`: trailing line breaks are
        // never sent (pressing Enter is controlled by the send mode).
        let text = text.trim_end_matches('\n');
        Self {
            messages: split_messages(text, sequential),
            index: 0,
            sent: 0,
            press_enter: mode.press_enter(),
            delay_secs,
            humanize,
        }
    }

    #[cfg(test)]
    pub fn message_count(&self) -> usize {
        self.messages.len()
    }

    pub fn sent(&self) -> usize {
        self.sent
    }

    pub fn press_enter(&self) -> bool {
        self.press_enter
    }

    /// Takes the next message and advances the round-robin index.
    /// The index advances before the message is actually typed (same as the
    /// Python version), even if the send is later aborted by focus loss.
    pub fn next_message(&mut self) -> String {
        let msg = self.messages[self.index % self.messages.len()].clone();
        self.index += 1;
        msg
    }

    /// Marks the message taken by `next_message` as successfully sent.
    pub fn mark_sent(&mut self) {
        self.sent += 1;
    }

    /// Delay before the next send (randomized when "humanize" is enabled).
    pub fn delay(&self, rng: &mut Rng) -> Duration {
        delay_for(self.delay_secs, self.humanize, rng)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_sequential_sends_whole_text() {
        let msgs = split_messages("привет\nмир\n\n", false);
        assert_eq!(msgs, vec!["привет\nмир\n\n"]);
    }

    #[test]
    fn sequential_skips_blank_lines_and_keeps_content() {
        let msgs = split_messages("первая\n\n   \n  вторая  \nтретья\r\n", true);
        assert_eq!(msgs, vec!["первая", "  вторая  ", "третья"]);
    }

    #[test]
    fn sequential_with_only_blank_lines_falls_back_to_whole_text() {
        assert_eq!(split_messages("  \n\n", true), vec!["  \n\n"]);
    }

    #[test]
    fn engine_cycles_messages_and_counts_sent() {
        let mut e = SenderEngine::new("a\nb\nc", true, SendMode::Enter, 0.0, false);
        assert_eq!(e.message_count(), 3);
        assert!(e.press_enter());
        assert_eq!(e.next_message(), "a");
        assert_eq!(e.next_message(), "b");
        e.mark_sent();
        assert_eq!(e.sent(), 1);
        assert_eq!(e.next_message(), "c");
        assert_eq!(e.next_message(), "a"); // wraps around forever
        assert_eq!(e.sent(), 1);
    }

    #[test]
    fn trailing_newlines_are_not_sent() {
        let mut e = SenderEngine::new("привет\n\n", false, SendMode::Paste, 0.0, false);
        assert_eq!(e.next_message(), "привет");
        let mut e = SenderEngine::new("привет\n\n", true, SendMode::Enter, 0.0, false);
        assert_eq!(e.message_count(), 1);
        assert_eq!(e.next_message(), "привет");
        // Inner line breaks are preserved.
        let mut e = SenderEngine::new("a\nb\n", false, SendMode::Paste, 0.0, false);
        assert_eq!(e.next_message(), "a\nb");
    }

    #[test]
    fn engine_paste_mode_does_not_press_enter() {
        let e = SenderEngine::new("text", false, SendMode::Paste, 1.0, false);
        assert!(!e.press_enter());
        assert_eq!(e.message_count(), 1);
    }

    #[test]
    fn zero_delay_is_always_zero() {
        let mut rng = Rng::new(42);
        assert_eq!(delay_for(0.0, false, &mut rng), Duration::ZERO);
        assert_eq!(delay_for(0.0, true, &mut rng), Duration::ZERO);
        assert_eq!(delay_for(-1.0, true, &mut rng), Duration::ZERO);
        assert_eq!(delay_for(f32::NAN, true, &mut rng), Duration::ZERO);
    }

    #[test]
    fn fixed_delay_is_exact_and_clamped() {
        let mut rng = Rng::new(42);
        assert_eq!(delay_for(1.5, false, &mut rng), Duration::from_millis(1500));
        assert_eq!(delay_for(50.0, false, &mut rng), Duration::from_secs(5));
    }

    #[test]
    fn humanized_delay_stays_within_range() {
        let mut rng = Rng::new(7);
        for _ in 0..1000 {
            let d = delay_for(2.0, true, &mut rng).as_secs_f64();
            assert!(
                (1.4 - 1e-9..=2.6 + 1e-9).contains(&d),
                "delay {d} out of range"
            );
        }
    }

    #[test]
    fn rng_is_deterministic_for_same_seed() {
        let mut a = Rng::new(123);
        let mut b = Rng::new(123);
        for _ in 0..10 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        let mut r = Rng::new(1);
        for _ in 0..100 {
            let v = r.next_f64();
            assert!((0.0..1.0).contains(&v));
        }
    }
}
