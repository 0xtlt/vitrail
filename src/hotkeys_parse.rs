//! Hotkey strings (`"alt+1"`, `"cmd+shift+k"`): parsing, display and the
//! macOS virtual key codes they map to.
//!
//! Pure Rust so the configurator, the HUD and the global hotkey registration
//! all agree on one definition.

use std::fmt;

/// Modifier keys of a hotkey.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Modifiers {
    pub control: bool,
    pub option: bool,
    pub shift: bool,
    pub command: bool,
}

impl Modifiers {
    pub const NONE: Self = Self {
        control: false,
        option: false,
        shift: false,
        command: false,
    };

    pub fn is_empty(&self) -> bool {
        !(self.control || self.option || self.shift || self.command)
    }

    /// Carbon `RegisterEventHotKey` modifier mask
    /// (`cmdKey` 0x100, `shiftKey` 0x200, `optionKey` 0x800, `controlKey` 0x1000).
    pub fn carbon_mask(&self) -> u32 {
        let mut mask = 0;
        if self.command {
            mask |= 0x0100;
        }
        if self.shift {
            mask |= 0x0200;
        }
        if self.option {
            mask |= 0x0800;
        }
        if self.control {
            mask |= 0x1000;
        }
        mask
    }

    /// From `NSEvent.modifierFlags` / `CGEventFlags` raw bits
    /// (shift 1<<17, control 1<<18, option 1<<19, command 1<<20).
    pub fn from_event_flags(flags: u64) -> Self {
        Self {
            shift: flags & (1 << 17) != 0,
            control: flags & (1 << 18) != 0,
            option: flags & (1 << 19) != 0,
            command: flags & (1 << 20) != 0,
        }
    }

    /// Config tokens in canonical order: `ctrl`, `alt`, `shift`, `cmd`.
    pub fn config_tokens(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.control {
            out.push("ctrl");
        }
        if self.option {
            out.push("alt");
        }
        if self.shift {
            out.push("shift");
        }
        if self.command {
            out.push("cmd");
        }
        out
    }

    /// Symbols in macOS menu order: `⌃⌥⇧⌘`.
    pub fn symbols(&self) -> String {
        let mut out = String::new();
        if self.control {
            out.push('⌃');
        }
        if self.option {
            out.push('⌥');
        }
        if self.shift {
            out.push('⇧');
        }
        if self.command {
            out.push('⌘');
        }
        out
    }
}

/// The non-modifier key of a hotkey.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyKey {
    /// `0`–`9`
    Digit(u8),
    /// `a`–`z` (lowercase)
    Letter(char),
    Space,
    Tab,
    Return,
}

/// Escape cancels hotkey recording.
pub const KEY_CODE_ESCAPE: u16 = 53;

/// ANSI virtual key codes (`kVK_ANSI_*`) for `0`–`9`.
const DIGIT_CODES: [u16; 10] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25];
/// ANSI virtual key codes for `a`–`z`.
const LETTER_CODES: [u16; 26] = [
    0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6,
];

impl HotkeyKey {
    /// Every supported key (for tests and pickers).
    pub fn all() -> Vec<HotkeyKey> {
        let mut keys: Vec<_> = (0..=9).map(HotkeyKey::Digit).collect();
        keys.extend(('a'..='z').map(HotkeyKey::Letter));
        keys.extend([HotkeyKey::Space, HotkeyKey::Tab, HotkeyKey::Return]);
        keys
    }

    /// Parses a config token (`1`, `k`, `space`, `tab`, `return` / `enter`).
    pub fn parse(token: &str) -> Option<Self> {
        let token = token.trim().to_ascii_lowercase();
        match token.as_str() {
            "space" => return Some(Self::Space),
            "tab" => return Some(Self::Tab),
            "return" | "enter" => return Some(Self::Return),
            _ => {}
        }
        let mut chars = token.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            return None;
        };
        match c {
            '0'..='9' => Some(Self::Digit(c as u8 - b'0')),
            'a'..='z' => Some(Self::Letter(c)),
            _ => None,
        }
    }

    /// The token written to the config.
    pub fn config_token(&self) -> String {
        match self {
            Self::Digit(d) => d.to_string(),
            Self::Letter(c) => c.to_string(),
            Self::Space => "space".into(),
            Self::Tab => "tab".into(),
            Self::Return => "return".into(),
        }
    }

    /// What a keycap shows: `1`, `K`, `Space`, `Tab`, `↩`.
    pub fn display(&self) -> String {
        match self {
            Self::Digit(d) => d.to_string(),
            Self::Letter(c) => c.to_ascii_uppercase().to_string(),
            Self::Space => "Space".into(),
            Self::Tab => "Tab".into(),
            Self::Return => "↩".into(),
        }
    }

    /// macOS virtual key code (layout-independent, like `NSEvent.keyCode`).
    pub fn key_code(&self) -> u16 {
        match *self {
            Self::Digit(d) => DIGIT_CODES[d as usize],
            Self::Letter(c) => LETTER_CODES[(c as u8 - b'a') as usize],
            Self::Space => 49,
            Self::Tab => 48,
            Self::Return => 36,
        }
    }

    /// The key for a virtual key code, if Vitrail supports it.
    pub fn from_key_code(code: u16) -> Option<Self> {
        match code {
            49 => return Some(Self::Space),
            48 => return Some(Self::Tab),
            36 => return Some(Self::Return),
            _ => {}
        }
        if let Some(d) = DIGIT_CODES.iter().position(|&c| c == code) {
            return Some(Self::Digit(d as u8));
        }
        LETTER_CODES
            .iter()
            .position(|&c| c == code)
            .map(|i| Self::Letter((b'a' + i as u8) as char))
    }
}

/// A parsed hotkey: at least one modifier plus one key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HotkeySpec {
    pub modifiers: Modifiers,
    pub key: HotkeyKey,
}

impl HotkeySpec {
    /// From a recorded key event; `None` without modifiers or for an
    /// unsupported key (the recorder ignores those).
    pub fn from_key_event(key_code: u16, modifiers: Modifiers) -> Option<Self> {
        if modifiers.is_empty() {
            return None;
        }
        Some(Self {
            modifiers,
            key: HotkeyKey::from_key_code(key_code)?,
        })
    }

    /// Canonical config string: `ctrl+alt+shift+cmd+key` order.
    pub fn to_config_string(&self) -> String {
        let mut parts: Vec<String> = self
            .modifiers
            .config_tokens()
            .into_iter()
            .map(String::from)
            .collect();
        parts.push(self.key.config_token());
        parts.join("+")
    }

    /// `⌃⌥⇧⌘K` style.
    pub fn display(&self) -> String {
        format!("{}{}", self.modifiers.symbols(), self.key.display())
    }

    pub fn key_code(&self) -> u16 {
        self.key.key_code()
    }
}

impl fmt::Display for HotkeySpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_config_string())
    }
}

/// Parses `"alt+1"`, `"cmd+shift+K"`, `"option + space"`. Needs at least one
/// modifier (`alt`/`option`/`opt`, `cmd`/`command`, `ctrl`/`control`, `shift`).
pub fn parse_hotkey(s: &str) -> Option<HotkeySpec> {
    let parts: Vec<String> = s
        .split('+')
        .map(|p| p.trim().to_ascii_lowercase())
        .collect();
    let (key, mods) = parts.split_last()?;
    if mods.is_empty() {
        return None;
    }
    let mut modifiers = Modifiers::NONE;
    for part in mods {
        match part.as_str() {
            "alt" | "option" | "opt" => modifiers.option = true,
            "cmd" | "command" => modifiers.command = true,
            "ctrl" | "control" => modifiers.control = true,
            "shift" => modifiers.shift = true,
            _ => return None,
        }
    }
    Some(HotkeySpec {
        modifiers,
        key: HotkeyKey::parse(key)?,
    })
}

/// The symbol for each `+`-separated part, in the order written
/// (`"alt+1"` → `["⌥", "1"]`). Works on any string, valid or not, like the
/// configurator's hotkey field.
pub fn key_tokens(s: &str) -> Vec<String> {
    if s.trim().is_empty() {
        return Vec::new();
    }
    s.split('+')
        .map(|part| {
            let part = part.trim();
            match part.to_ascii_lowercase().as_str() {
                "alt" | "option" | "opt" => "⌥".into(),
                "cmd" | "command" => "⌘".into(),
                "ctrl" | "control" => "⌃".into(),
                "shift" => "⇧".into(),
                "space" => "Space".into(),
                "tab" => "Tab".into(),
                "return" | "enter" => "↩".into(),
                _ => part.to_uppercase(),
            }
        })
        .collect()
}

/// [`key_tokens`] joined: `"alt+1"` → `"⌥1"`.
pub fn format_display(s: &str) -> String {
    key_tokens(s).concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hotkeys() {
        let spec = parse_hotkey("alt+1").unwrap();
        assert_eq!(
            spec.modifiers,
            Modifiers {
                option: true,
                ..Modifiers::NONE
            }
        );
        assert_eq!(spec.key, HotkeyKey::Digit(1));
        assert_eq!(spec.key_code(), 18);

        let spec = parse_hotkey("Cmd + Shift + K").unwrap();
        assert!(spec.modifiers.command && spec.modifiers.shift);
        assert_eq!(spec.key, HotkeyKey::Letter('k'));
        assert_eq!(spec.key_code(), 40);

        assert_eq!(parse_hotkey("option+enter").unwrap().key, HotkeyKey::Return);
        assert_eq!(parse_hotkey("ctrl+opt+space").unwrap().key_code(), 49);
        assert_eq!(parse_hotkey("control+command+tab").unwrap().key_code(), 48);
    }

    #[test]
    fn rejects_invalid_hotkeys() {
        for s in [
            "", "1", "alt", "alt+", "hyper+1", "alt+f1", "alt+12", "alt+é",
        ] {
            assert_eq!(parse_hotkey(s), None, "{s}");
        }
    }

    #[test]
    fn display_tokens() {
        assert_eq!(format_display("alt+1"), "⌥1");
        assert_eq!(key_tokens("alt+1"), vec!["⌥", "1"]);
        assert_eq!(format_display("cmd+shift+k"), "⌘⇧K");
        assert_eq!(format_display("ctrl+alt+return"), "⌃⌥↩");
        assert_eq!(format_display("option+space"), "⌥Space");
        assert_eq!(format_display("alt+tab"), "⌥Tab");
        assert!(key_tokens("").is_empty());
        assert_eq!(
            parse_hotkey("shift+cmd+alt+ctrl+z").unwrap().display(),
            "⌃⌥⇧⌘Z"
        );
    }

    #[test]
    fn canonical_config_string() {
        let spec = parse_hotkey("cmd+shift+ctrl+alt+a").unwrap();
        assert_eq!(spec.to_config_string(), "ctrl+alt+shift+cmd+a");
        assert_eq!(parse_hotkey(&spec.to_string()), Some(spec));
    }

    #[test]
    fn key_codes_round_trip() {
        let keys = HotkeyKey::all();
        assert_eq!(keys.len(), 39);
        let mut codes: Vec<u16> = keys.iter().map(HotkeyKey::key_code).collect();
        for key in &keys {
            assert_eq!(HotkeyKey::from_key_code(key.key_code()), Some(*key));
            assert_eq!(HotkeyKey::parse(&key.config_token()), Some(*key));
        }
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), keys.len(), "key codes must be unique");
        assert_eq!(HotkeyKey::from_key_code(KEY_CODE_ESCAPE), None);
        // Spot checks against kVK_ANSI_*.
        assert_eq!(HotkeyKey::Letter('a').key_code(), 0);
        assert_eq!(HotkeyKey::Letter('z').key_code(), 6);
        assert_eq!(HotkeyKey::Digit(0).key_code(), 29);
        assert_eq!(HotkeyKey::Digit(9).key_code(), 25);
    }

    #[test]
    fn recorded_events() {
        let alt = Modifiers::from_event_flags(1 << 19);
        assert_eq!(
            alt,
            Modifiers {
                option: true,
                ..Modifiers::NONE
            }
        );
        let spec = HotkeySpec::from_key_event(18, alt).unwrap();
        assert_eq!(spec.to_config_string(), "alt+1");
        assert_eq!(HotkeySpec::from_key_event(18, Modifiers::NONE), None);
        assert_eq!(HotkeySpec::from_key_event(KEY_CODE_ESCAPE, alt), None);
    }

    #[test]
    fn carbon_masks() {
        assert_eq!(
            parse_hotkey("alt+1").unwrap().modifiers.carbon_mask(),
            0x0800
        );
        assert_eq!(
            parse_hotkey("ctrl+shift+cmd+1")
                .unwrap()
                .modifiers
                .carbon_mask(),
            0x1300
        );
    }
}
