//! Key combos as strings ("Ctrl+Shift+S"): parsing, matching Qt key events, user overrides.
//! Same canonical form as allwrite: modifiers in Ctrl, Alt, Shift order, key upper-cased.

use crate::commands::{Command, COMMANDS};
use std::collections::{BTreeMap, HashMap};

fn alias(part: &str) -> Option<&'static str> {
    Some(match part.to_lowercase().as_str() {
        "control" | "ctrl" | "mod" | "cmd" => "Ctrl",
        "shift" => "Shift",
        "alt" => "Alt",
        "plus" | "+" => "=",
        "esc" => "Escape",
        "return" => "Enter",
        "space" => "Space",
        "pgup" | "pageup" => "PageUp",
        "pgdn" | "pagedown" => "PageDown",
        "del" | "delete" => "Delete",
        _ => return None,
    })
}

pub fn normalize(combo: &str) -> String {
    let (mut ctrl, mut alt, mut shift) = (false, false, false);
    let mut key = String::new();
    let c = combo.trim();
    let c = if let Some(stripped) = c.strip_suffix("++") { format!("{stripped}+plus") } else { c.to_string() };
    for part in c.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        let p = alias(part).map(String::from).unwrap_or_else(|| part.to_string());
        match p.as_str() {
            "Ctrl" => ctrl = true,
            "Alt" => alt = true,
            "Shift" => shift = true,
            _ => {
                let mut ch = p.chars();
                key = if p.chars().count() == 1 {
                    p.to_uppercase()
                } else {
                    ch.next().map(|f| f.to_uppercase().collect::<String>() + ch.as_str()).unwrap_or_default()
                }
            }
        }
    }
    if key.is_empty() {
        return String::new();
    }
    format!("{}{}{}{}", if ctrl { "Ctrl+" } else { "" }, if alt { "Alt+" } else { "" }, if shift { "Shift+" } else { "" }, key)
}

/// Qt's modifier bits.
pub const SHIFT: u32 = 0x0200_0000;
pub const CTRL: u32 = 0x0400_0000;
pub const ALT: u32 = 0x0800_0000;
pub const META: u32 = 0x1000_0000;

/// Name for a Qt::Key that is not a printable character.
fn key_name(key: i32) -> Option<String> {
    let k = key as u32;
    if (0x0100_0030..0x0100_0053).contains(&k) {
        return Some(format!("F{}", k - 0x0100_002f));
    }
    Some(
        match k {
            0x0100_0000 => "Escape",
            0x0100_0001 | 0x0100_0002 => "Tab",
            0x0100_0003 => "Backspace",
            0x0100_0004 | 0x0100_0005 => "Enter",
            0x0100_0006 => "Insert",
            0x0100_0007 => "Delete",
            0x0100_0010 => "Home",
            0x0100_0011 => "End",
            0x0100_0012 => "Left",
            0x0100_0013 => "Up",
            0x0100_0014 => "Right",
            0x0100_0015 => "Down",
            0x0100_0016 => "PageUp",
            0x0100_0017 => "PageDown",
            0x20 => "Space",
            _ => return None,
        }
        .to_string(),
    )
}

/// What Shift makes of a symbol key on a US keyboard, and the key's own character.
const SHIFTED: &[(char, char)] = &[
    ('+', '='), ('_', '-'), ('?', '/'), ('<', ','), ('>', '.'), (':', ';'), ('"', '\''), ('~', '`'), ('{', '['), ('}', ']'), ('|', '\\'),
    ('!', '1'), ('@', '2'), ('#', '3'), ('$', '4'), ('%', '5'), ('^', '6'), ('&', '7'), ('*', '8'), ('(', '9'), (')', '0'),
];

/// Combos a key press can mean, best first; empty for bare modifiers. Qt reports the character
/// a key produced ("?"), not the key: undo Shift for US symbols, and drop Shift for a symbol
/// that only another layout needs it for (German "/" is Shift+7).
pub fn combos(key: i32, mods: u32) -> Vec<String> {
    if mods & META != 0 {
        return Vec::new();
    }
    let shift = mods & SHIFT != 0;
    let make = |shift: bool, key: &str| {
        format!("{}{}{}{key}", if mods & CTRL != 0 { "Ctrl+" } else { "" }, if mods & ALT != 0 { "Alt+" } else { "" }, if shift { "Shift+" } else { "" })
    };
    if let Some(n) = key_name(key) {
        return vec![make(shift, &n)];
    }
    let Some(ch) = char::from_u32(key as u32).filter(|c| (*c as u32) > 0x20 && (*c as u32) < 0x0100_0000) else { return Vec::new() };
    if ch.is_alphabetic() {
        return vec![make(shift, &ch.to_uppercase().collect::<String>())];
    }
    match SHIFTED.iter().find(|(s, _)| *s == ch) {
        // "+" typed without Shift (keypad, German layout) means the "=" key's zoom.
        Some((_, plain)) if shift || ch == '+' => vec![make(shift, &plain.to_string())],
        _ if shift => vec![make(false, &ch.to_string()), make(true, &ch.to_string())],
        _ => vec![make(false, &ch.to_string())],
    }
}

pub fn pretty(k: &str) -> String {
    k.split('+')
        .map(|p| match p {
            "PageUp" => "PgUp",
            "PageDown" => "PgDn",
            "Up" => "↑",
            "Down" => "↓",
            "Left" => "←",
            "Right" => "→",
            "Escape" => "Esc",
            p => p,
        })
        .collect::<Vec<_>>()
        .join("+")
}

pub struct Keymap {
    map: HashMap<String, &'static str>,
    overrides: BTreeMap<String, String>,
}

impl Keymap {
    pub fn new(overrides: &BTreeMap<String, String>) -> Keymap {
        let mut map = HashMap::new();
        for c in COMMANDS {
            if overrides.contains_key(c.id) {
                continue;
            }
            for k in c.keys {
                let n = normalize(k);
                if !n.is_empty() {
                    map.insert(n, c.id);
                }
            }
        }
        // Overrides win when two commands end up on the same combo.
        for (id, keys) in overrides {
            if let Some(c) = COMMANDS.iter().find(|c| c.id == id) {
                for k in keys.split(',') {
                    let n = normalize(k);
                    if !n.is_empty() {
                        map.insert(n, c.id);
                    }
                }
            }
        }
        Keymap { map, overrides: overrides.clone() }
    }

    pub fn lookup(&self, combo: &str) -> Option<&'static str> {
        self.map.get(combo).copied()
    }

    /// The combos bound to a command, for tooltips, the palette and the cheat sheet.
    pub fn keys_for(&self, cmd: &Command) -> Vec<String> {
        match self.overrides.get(cmd.id) {
            Some(k) => k.split(',').map(normalize).filter(|s| !s.is_empty()).collect(),
            None => cmd.keys.iter().map(|k| normalize(k)).filter(|s| !s.is_empty()).collect(),
        }
    }

    pub fn first_key(&self, cmd: &Command) -> Option<String> {
        self.keys_for(cmd).into_iter().next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes() {
        assert_eq!(normalize("shift+ctrl+s"), "Ctrl+Shift+S");
        assert_eq!(normalize("Ctrl++"), "Ctrl+=");
        assert_eq!(normalize("ctrl+pgdn"), "Ctrl+PageDown");
        assert_eq!(normalize("alt+left"), "Alt+Left");
        assert_eq!(normalize("Ctrl+"), "");
        assert_eq!(normalize("f11"), "F11");
    }

    #[test]
    fn events_map_to_combos() {
        let one = |k: i32, m: u32| combos(k, m).into_iter().next().unwrap_or_default();
        assert_eq!(one('O' as i32, CTRL), "Ctrl+O");
        assert_eq!(one('G' as i32, SHIFT), "Shift+G");
        assert_eq!(one('+' as i32, CTRL | SHIFT), "Ctrl+Shift+=");
        assert_eq!(one('?' as i32, SHIFT), "Shift+/");
        assert_eq!(one('/' as i32, 0), "/");
        assert_eq!(one('/' as i32, SHIFT), "/"); // German Shift+7
        assert_eq!(one(0x0100_0017, 0), "PageDown");
        assert_eq!(one(0x0100_003a, 0), "F11");
        assert_eq!(one(0x20, SHIFT), "Shift+Space");
        assert!(combos(0x0100_0021, CTRL).is_empty()); // a bare Ctrl
        assert!(combos('O' as i32, CTRL | META).is_empty());
    }

    #[test]
    fn every_default_key_is_unique() {
        let mut seen = HashMap::new();
        for c in COMMANDS {
            for k in c.keys {
                let n = normalize(k);
                assert!(!n.is_empty(), "{} has a bad key {k}", c.id);
                if let Some(prev) = seen.insert(n.clone(), c.id) {
                    panic!("{n} is bound to both {prev} and {}", c.id);
                }
            }
        }
    }

    #[test]
    fn overrides_replace_defaults() {
        let mut o = BTreeMap::new();
        o.insert("highlight".to_string(), "Ctrl+H".to_string());
        let km = Keymap::new(&o);
        assert_eq!(km.lookup("Ctrl+H"), Some("highlight"));
        assert_eq!(km.lookup("Shift+H"), None);
    }
}
