//! Global shortcuts the app registers itself (Windows), written like the overlay shortcuts:
//! `ctrl-shift-printscreen`, `alt-s`, `super-f9`.
#![cfg_attr(not(windows), allow(dead_code))]

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Accelerator {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The Windows or Super key.
    pub super_key: bool,
    pub key: String,
}

impl Accelerator {
    pub fn parse(text: &str) -> Option<Self> {
        // The key itself may be "-", as in "ctrl--".
        let (modifiers, key) = match text.strip_suffix("--") {
            Some(rest) => (rest, "-"),
            None => text.rsplit_once('-').unwrap_or(("", text)),
        };
        if key.is_empty() {
            return None;
        }
        let mut accelerator = Self {
            key: key.to_lowercase(),
            ..Self::default()
        };
        for modifier in modifiers.split('-').filter(|m| !m.is_empty()) {
            match modifier {
                "ctrl" | "control" => accelerator.ctrl = true,
                "alt" => accelerator.alt = true,
                "shift" => accelerator.shift = true,
                "super" | "win" | "cmd" | "platform" => accelerator.super_key = true,
                _ => return None,
            }
        }
        Some(accelerator)
    }

    /// The Windows virtual-key code for keys that are the same on every keyboard layout.
    /// Punctuation depends on the layout and is looked up at runtime instead.
    pub fn fixed_virtual_key(&self) -> Option<u16> {
        let key = self.key.as_str();
        let mut chars = key.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && c.is_ascii_alphanumeric()
        {
            return Some(c.to_ascii_uppercase() as u16);
        }
        if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<u16>().ok())
            && (1..=24).contains(&n)
        {
            return Some(0x70 + n - 1);
        }
        Some(match key {
            "backspace" => 0x08,
            "tab" => 0x09,
            "enter" => 0x0d,
            "pause" => 0x13,
            "escape" => 0x1b,
            "space" => 0x20,
            "pageup" => 0x21,
            "pagedown" => 0x22,
            "end" => 0x23,
            "home" => 0x24,
            "left" => 0x25,
            "up" => 0x26,
            "right" => 0x27,
            "down" => 0x28,
            "printscreen" => 0x2c,
            "insert" => 0x2d,
            "delete" => 0x2e,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modifiers_and_key() {
        let a = Accelerator::parse("ctrl-shift-printscreen").unwrap();
        assert!(a.ctrl && a.shift && !a.alt && !a.super_key);
        assert_eq!(a.key, "printscreen");
        assert_eq!(a.fixed_virtual_key(), Some(0x2c));

        let a = Accelerator::parse("super-alt-s").unwrap();
        assert!(a.super_key && a.alt);
        assert_eq!(a.fixed_virtual_key(), Some(b'S' as u16));

        let a = Accelerator::parse("ctrl--").unwrap();
        assert_eq!(a.key, "-");
        assert_eq!(a.fixed_virtual_key(), None);

        assert_eq!(
            Accelerator::parse("f9").unwrap().fixed_virtual_key(),
            Some(0x78)
        );
        assert_eq!(
            Accelerator::parse("f24").unwrap().fixed_virtual_key(),
            Some(0x87)
        );
        assert_eq!(Accelerator::parse("f25").unwrap().fixed_virtual_key(), None);
        assert_eq!(
            Accelerator::parse("7").unwrap().fixed_virtual_key(),
            Some(b'7' as u16)
        );
    }

    #[test]
    fn rejects_unknown_modifiers_and_empty_keys() {
        assert_eq!(Accelerator::parse("hyper-s"), None);
        assert_eq!(Accelerator::parse(""), None);
        assert_eq!(Accelerator::parse("ctrl-"), None);
    }
}
