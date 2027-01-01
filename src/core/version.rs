//! Version parsing/comparison and update-check decision.
//!
//! Unlike the Python version (`ver != latest`), versions are compared
//! semantically: `1.10 > 1.9`, a remote older version is not offered as an
//! update, and a malformed remote answer is reported as a check error.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    parts: [u32; 4],
}

impl Version {
    /// Parses `"2.0"`, `"v2.0.2"`, `"2.0.0-beta"`, `"2.0.0+build"`.
    /// Pre-release/build suffixes are ignored for comparison purposes.
    pub fn parse(raw: &str) -> Option<Self> {
        let text = raw.trim();
        let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
        let core = text
            .split(['-', '+', ' ', '\t', '\r', '\n'])
            .next()
            .unwrap_or("");
        if core.is_empty() {
            return None;
        }
        let mut parts = [0u32; 4];
        let mut count = 0usize;
        for (i, piece) in core.split('.').enumerate() {
            if i >= parts.len() || piece.is_empty() || !piece.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            parts[i] = piece.parse().ok()?;
            count += 1;
        }
        (count > 0).then_some(Self { parts })
    }

    /// `2.0.0` -> `"2.0"`, `2.0.2` -> `"2.0.2"`, `0.1.0` -> `"0.1"`.
    pub fn short(self) -> String {
        let mut last = self.parts.len() - 1;
        while last > 1 && self.parts[last] == 0 {
            last -= 1;
        }
        self.parts[..=last]
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(".")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateDecision {
    UpToDate,
    Available(String),
    Invalid,
}

/// Decides what to show for the text fetched from `version.txt`.
pub fn evaluate(local: &str, remote_raw: &str) -> UpdateDecision {
    let remote_text = remote_raw.trim();
    let (Some(local_v), Some(remote_v)) = (Version::parse(local), Version::parse(remote_text))
    else {
        return UpdateDecision::Invalid;
    };
    if remote_v > local_v {
        UpdateDecision::Available(remote_v.short())
    } else {
        UpdateDecision::UpToDate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_forms() {
        assert_eq!(Version::parse("2.0").unwrap().short(), "2.0");
        assert_eq!(Version::parse("  v2.1.0\n").unwrap().short(), "2.1");
        assert_eq!(Version::parse("2.0.2").unwrap().short(), "2.0.2");
        assert_eq!(Version::parse("2.0.2-beta").unwrap().parts, [2, 0, 2, 0]);
        assert_eq!(Version::parse("v2").unwrap().short(), "2.0");
        assert_eq!(Version::parse("2.10.0").unwrap().short(), "2.10");
    }

    #[test]
    fn rejects_garbage() {
        for bad in [
            "",
            "   ",
            "abc",
            "1..2",
            "1.2.x",
            "v",
            "1.2.3.4.5",
            "-1.0",
            "1.6.",
        ] {
            assert!(Version::parse(bad).is_none(), "should reject {bad:?}");
        }
    }

    #[test]
    fn semantic_compare_is_not_string_compare() {
        // 1.10 > 1.9 even though "1.10" < "1.9" as strings.
        assert_eq!(
            evaluate("1.9", "1.10"),
            UpdateDecision::Available("1.10".into())
        );
        assert_eq!(evaluate("1.10", "1.9"), UpdateDecision::UpToDate);
    }

    #[test]
    fn newer_remote_is_offered() {
        assert_eq!(
            evaluate("2.0.0", "2.1\n"),
            UpdateDecision::Available("2.1".into())
        );
        assert_eq!(
            evaluate("2.0.0", "v2.0.1"),
            UpdateDecision::Available("2.0.1".into())
        );
        assert_eq!(
            evaluate("2.0.0", "2.1.0"),
            UpdateDecision::Available("2.1".into())
        );
    }

    #[test]
    fn same_or_older_remote_is_up_to_date() {
        assert_eq!(evaluate("2.0.0", "2.0"), UpdateDecision::UpToDate);
        assert_eq!(evaluate("2.0.0", "2.0.0"), UpdateDecision::UpToDate);
        assert_eq!(evaluate("2.0.0", "1.5"), UpdateDecision::UpToDate);
        assert_eq!(evaluate("2.0.0", "1.9.9"), UpdateDecision::UpToDate);
    }

    #[test]
    fn malformed_remote_is_invalid() {
        assert_eq!(
            evaluate("2.0.0", "<html>404</html>"),
            UpdateDecision::Invalid
        );
        assert_eq!(evaluate("2.0.0", ""), UpdateDecision::Invalid);
        assert_eq!(evaluate("garbage", "2.1"), UpdateDecision::Invalid);
    }
}
