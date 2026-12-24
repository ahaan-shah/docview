//! Searchable lists: the command palette and every picker (recent files, sections, zoom...).
//! The rows live here; the interface only shows the ones that match.

use crate::layout::Fit;
use crate::pdf::{Rect, Target};
use serde_json::{Value, json};
use std::path::PathBuf;

/// What choosing a row does.
#[derive(Clone, Debug)]
pub enum Act {
    Run(&'static str),
    Open(PathBuf),
    Follow(Target),
    /// A heading of the web page.
    Heading(usize),
    Fit(Fit),
    Zoom(f64),
    Mark(usize, Rect),
    Color(String),
    None,
}

pub struct Item {
    pub label: String,
    pub hint: String,
    pub icon: &'static str,
    /// "#rrggbb" for a color dot instead of an icon.
    pub color: String,
    /// Indent steps.
    pub depth: usize,
    pub act: Act,
}

impl Item {
    pub fn new(label: impl Into<String>, act: Act) -> Item {
        Item { label: label.into(), hint: String::new(), icon: "", color: String::new(), depth: 0, act }
    }
    pub fn hint(mut self, h: impl Into<String>) -> Item {
        self.hint = h.into();
        self
    }
    pub fn icon(mut self, i: &'static str) -> Item {
        self.icon = i;
        self
    }
    pub fn color(mut self, c: String) -> Item {
        self.color = c;
        self
    }
    pub fn depth(mut self, d: usize) -> Item {
        self.depth = d;
        self
    }
}

pub struct Picker {
    items: Vec<Item>,
    /// Indexes into `items` that are shown now.
    shown: Vec<usize>,
    limit: usize,
    /// Typed text that matches no row may still mean something ("150" as a zoom).
    pub free_zoom: bool,
}

impl Picker {
    pub fn new(items: Vec<Item>, limit: usize) -> Picker {
        let mut p = Picker { items, shown: Vec::new(), limit, free_zoom: false };
        p.filter("");
        p
    }

    pub fn filter(&mut self, query: &str) {
        let q = query.trim();
        if q.is_empty() {
            self.shown = (0..self.items.len().min(self.limit)).collect();
            return;
        }
        let mut scored: Vec<(f64, usize)> = self.items.iter().enumerate().filter_map(|(i, it)| fuzzy_score(q, &it.label).map(|s| (s, i))).collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        self.shown = scored.into_iter().take(self.limit).map(|x| x.1).collect();
    }

    pub fn act(&self, row: usize) -> Option<Act> {
        Some(self.items[*self.shown.get(row)?].act.clone())
    }

    pub fn json(&self) -> Value {
        self.shown
            .iter()
            .map(|&i| {
                let it = &self.items[i];
                json!({"label": it.label, "hint": it.hint, "icon": it.icon, "dot": it.color, "depth": it.depth})
            })
            .collect()
    }
}

pub fn fuzzy_score(query: &str, text: &str) -> Option<f64> {
    if query.is_empty() {
        return Some(0.0);
    }
    let q = query.to_lowercase();
    let t = text.to_lowercase();
    let is_word = |c: Option<char>| c.map(|c| !c.is_alphanumeric()).unwrap_or(true);
    if let Some(idx) = t.find(&q) {
        let before = t[..idx].chars().last();
        let bonus = if idx == 0 || is_word(before) { 50.0 } else { 0.0 };
        return Some(1000.0 - idx as f64 - (t.len() - q.len()) as f64 * 0.01 + bonus);
    }
    let tc: Vec<char> = t.chars().collect();
    let (mut score, mut ti, mut streak) = (0.0, 0usize, 0.0);
    for ch in q.chars() {
        if ch == ' ' {
            continue;
        }
        let found = (ti..tc.len()).find(|&i| tc[i] == ch)?;
        streak = if found == ti { streak + 1.0 } else { 0.0 };
        let boundary = found == 0 || !tc[found - 1].is_alphanumeric();
        score += 1.0 + streak * 2.0 + if boundary { 4.0 } else { 0.0 } - (found - ti) as f64 * 0.05;
        ti = found + 1;
    }
    Some(score)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_best_first() {
        let mut p = Picker::new(["Zoom out", "Fit width", "Follow a link", "Find"].iter().map(|l| Item::new(*l, Act::None)).collect(), 10);
        p.filter("fi");
        assert_eq!(p.shown[..2], [3, 1]); // the shorter label is the closer match
        p.filter("fw");
        assert_eq!(p.shown[0], 1);
        p.filter("zzz");
        assert!(p.shown.is_empty() && p.act(0).is_none());
        p.filter("");
        assert_eq!(p.shown.len(), 4);
    }
}
