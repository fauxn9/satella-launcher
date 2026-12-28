//! Display-time translation.
//!
//! Views keep their English text. Once a table is installed, [`tr`] swaps in
//! the shown language as text is measured and drawn, so every layout uses the
//! words on screen. Without a table all text passes through unchanged.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Strings remembered per thread before the cache starts over.
const CACHE_LIMIT: usize = 4096;
/// Nested parts translated inside one string.
const MAX_DEPTH: u8 = 4;
const NBSP: char = '\u{a0}';

enum Piece {
    Text(String),
    Gap(usize),
}

struct Template {
    /// Literal text around each gap: one more entry than there are gaps.
    source: Vec<String>,
    shown: Vec<Piece>,
}

/// English text and its translation, one pair per line, split by a tab.
/// `{}` marks a variable part; `{1}`, `{2}` place it in the translation.
pub struct Table {
    exact: HashMap<String, String>,
    upper: HashMap<String, String>,
    templates: Vec<Template>,
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

fn pieces(shown: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut rest = shown;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}').map(|at| open + at) else {
            break;
        };
        let Ok(number) = rest[open + 1..close].parse::<usize>() else {
            break;
        };
        out.push(Piece::Text(rest[..open].to_owned()));
        out.push(Piece::Gap(number.saturating_sub(1)));
        rest = &rest[close + 1..];
    }
    out.push(Piece::Text(rest.to_owned()));
    out
}

impl Template {
    fn weight(&self) -> usize {
        self.source.iter().map(String::len).sum()
    }

    fn capture<'a>(&self, s: &'a str) -> Option<Vec<&'a str>> {
        let (first, rest) = self.source.split_first()?;
        let (last, middle) = rest.split_last()?;
        let mut s = s.strip_prefix(first.as_str())?.strip_suffix(last.as_str())?;
        let mut found = Vec::with_capacity(middle.len() + 1);
        for literal in middle {
            let at = s.find(literal.as_str())?;
            found.push(&s[..at]);
            s = &s[at + literal.len()..];
        }
        found.push(s);
        Some(found)
    }
}

impl Table {
    pub fn parse(source: &str) -> Self {
        let mut table = Self {
            exact: HashMap::new(),
            upper: HashMap::new(),
            templates: Vec::new(),
        };
        for line in source.lines() {
            if line.starts_with('#') {
                continue;
            }
            let Some((from, to)) = line.split_once('\t') else {
                continue;
            };
            let (from, to) = (unescape(from), unescape(to));
            if from.contains("{}") {
                table.templates.push(Template {
                    source: from.split("{}").map(str::to_owned).collect(),
                    shown: pieces(&to),
                });
                continue;
            }
            table
                .upper
                .entry(from.to_uppercase())
                .or_insert_with(|| to.to_uppercase());
            table.exact.insert(from, to);
        }
        // The most literal template wins when several fit.
        table
            .templates
            .sort_by_key(|template| std::cmp::Reverse(template.weight()));
        table
    }

    pub fn len(&self) -> usize {
        self.exact.len() + self.templates.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The shown text for `s`, or `None` when it stays as it is.
    pub fn translate(&self, s: &str) -> Option<String> {
        self.at_depth(s, 0)
    }

    fn at_depth(&self, s: &str, depth: u8) -> Option<String> {
        if s.is_empty() || depth > MAX_DEPTH {
            return None;
        }
        if let Some(shown) = self.exact.get(s) {
            return Some(shown.clone());
        }
        let core = s.trim();
        if core.is_empty() {
            return None;
        }
        if core.len() != s.len() {
            let start = s.len() - s.trim_start().len();
            let shown = self.at_depth(core, depth + 1)?;
            return Some(format!(
                "{}{shown}{}",
                &s[..start],
                &s[start + core.len()..]
            ));
        }
        if s.chars().any(char::is_uppercase)
            && !s.chars().any(char::is_lowercase)
            && let Some(shown) = self.upper.get(s)
        {
            return Some(shown.clone());
        }
        let part = |text: &str| {
            self.at_depth(text, depth + 1)
                .unwrap_or_else(|| text.to_owned())
        };
        for template in &self.templates {
            let Some(found) = template.capture(s) else {
                continue;
            };
            return Some(
                template
                    .shown
                    .iter()
                    .map(|piece| match piece {
                        Piece::Text(text) => text.clone(),
                        Piece::Gap(at) => found.get(*at).map_or_else(String::new, |text| part(text)),
                    })
                    .collect(),
            );
        }
        for mark in ['\n', '·'] {
            if s.contains(mark) {
                let shown = s.split(mark).map(part).collect::<Vec<_>>();
                let shown = shown.join(mark.encode_utf8(&mut [0; 4]));
                return (shown != s).then_some(shown);
            }
        }
        if let Some((name, value)) = s.split_once(": ")
            && let Some(name) = self.exact.get(name)
        {
            return Some(format!("{name} : {}", part(value)));
        }
        units(s)
    }
}

/// Sizes and percentages the way French writes them: `1.5 GB` is `1,5 Go`.
fn units(s: &str) -> Option<String> {
    const UNITS: [(&str, &str); 10] = [
        ("GiB", "Gio"),
        ("MiB", "Mio"),
        ("KiB", "Kio"),
        ("TB", "To"),
        ("GB", "Go"),
        ("MB", "Mo"),
        ("KB", "Ko"),
        ("bytes", "octets"),
        ("B", "o"),
        ("%", "%"),
    ];
    let mut out = String::with_capacity(s.len() + 4);
    let mut changed = false;
    let mut rest = s;
    let mut before = ' ';
    while let Some(c) = rest.chars().next() {
        let number = if before.is_alphanumeric() || matches!(before, '.' | ',') {
            0
        } else {
            rest.bytes()
                .take_while(|b| b.is_ascii_digit() || *b == b'.')
                .count()
        };
        if number > 0 && c.is_ascii_digit() && !rest[..number].ends_with('.') {
            let (digits, after) = rest.split_at(number);
            let word = after.strip_prefix([' ', NBSP]).unwrap_or(after);
            let unit = UNITS.iter().find(|(name, _)| {
                word.strip_prefix(name).is_some_and(|end| {
                    *name == "%" || !end.starts_with(|c: char| c.is_alphanumeric())
                })
            });
            if let Some((name, shown)) = unit
                && digits.matches('.').count() < 2
            {
                out.push_str(&digits.replace('.', ","));
                out.push(NBSP);
                out.push_str(shown);
                rest = &word[name.len()..];
                before = 'x';
                changed = true;
                continue;
            }
            out.push_str(digits);
            rest = after;
            before = '0';
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
        before = c;
    }
    (changed && out != s).then_some(out)
}

static INSTALLED: OnceLock<Table> = OnceLock::new();

thread_local! {
    static LOCAL: Cell<Option<&'static Table>> = const { Cell::new(None) };
    static SEEN: RefCell<HashMap<String, Option<String>>> = RefCell::new(HashMap::new());
}

/// Shows this language in the whole program. The first call wins.
pub fn install(source: &str) {
    INSTALLED.get_or_init(|| Table::parse(source));
}

/// Shows this language on the calling thread only.
pub fn install_here(table: Option<&'static Table>) {
    LOCAL.set(table);
    SEEN.with_borrow_mut(HashMap::clear);
}

/// The text to show for `s`.
pub fn tr(s: &str) -> Cow<'_, str> {
    let Some(table) = LOCAL.get().or_else(|| INSTALLED.get()) else {
        return Cow::Borrowed(s);
    };
    SEEN.with_borrow_mut(|seen| {
        if let Some(shown) = seen.get(s) {
            return shown
                .as_ref()
                .map_or(Cow::Borrowed(s), |shown| Cow::Owned(shown.clone()));
        }
        if seen.len() >= CACHE_LIMIT {
            seen.clear();
        }
        let shown = table.translate(s);
        seen.insert(s.to_owned(), shown.clone());
        shown.map_or(Cow::Borrowed(s), Cow::Owned)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# comment\nOff\tDésactivé\nQuality\tQualité\nMods\tMods\nGPU\tCarte graphique\n\
        Moved {} to {}\t{2} contient {1}\n{} free\t{1} libres\nHello\\nthere\tSalut\\ntoi\nMod on {}\tMod sur {1}\n";

    fn shown(s: &str) -> String {
        let table = Table::parse(SAMPLE);
        table.translate(s).unwrap_or_else(|| s.to_owned())
    }

    #[test]
    fn exact_text_and_its_capitals_are_translated() {
        assert_eq!(shown("Off"), "Désactivé");
        assert_eq!(shown("QUALITY"), "QUALITÉ");
        assert_eq!(shown("  Off "), "  Désactivé ");
        assert_eq!(shown("Hello\nthere"), "Salut\ntoi");
        assert_eq!(shown("Unknown text"), "Unknown text");
    }

    #[test]
    fn templates_translate_and_reorder_their_parts() {
        assert_eq!(shown("Moved Off to D:\\Games"), "D:\\Games contient Désactivé");
        assert_eq!(shown("12.5 GB free"), "12,5\u{a0}Go libres");
        assert_eq!(shown("Mod on Off"), "Mod sur Désactivé");
    }

    #[test]
    fn joined_labels_are_translated_part_by_part() {
        assert_eq!(shown("DLSS · Quality · 2×"), "DLSS · Qualité · 2×");
        assert_eq!(shown("GPU: Off"), "Carte graphique : Désactivé");
        assert_eq!(shown("Off\nQuality"), "Désactivé\nQualité");
    }

    #[test]
    fn sizes_use_french_units_and_versions_stay() {
        assert_eq!(shown("6 GB"), "6\u{a0}Go");
        assert_eq!(shown("50%"), "50\u{a0}%");
        assert_eq!(shown("1.5 GiB / 16 GiB"), "1,5\u{a0}Gio / 16\u{a0}Gio");
        assert_eq!(shown("v0.9.1"), "v0.9.1");
        assert_eq!(shown("621.47"), "621.47");
        assert_eq!(shown("GB2 5 GBx"), "GB2 5 GBx");
    }

    #[test]
    fn text_passes_through_without_a_table() {
        assert!(matches!(tr("Off"), Cow::Borrowed("Off")));
    }

    #[test]
    fn a_thread_can_show_its_own_table() {
        let table: &'static Table = Box::leak(Box::new(Table::parse(SAMPLE)));
        install_here(Some(table));
        assert_eq!(tr("Off"), "Désactivé");
        assert_eq!(tr("Off"), "Désactivé");
        install_here(None);
        assert_eq!(tr("Off"), "Off");
    }
}
