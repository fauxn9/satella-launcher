//! Display-time translation.
//!
//! Views keep their English text. Once a language is shown, [`tr`] swaps in
//! its words as text is measured and drawn, so every layout uses the words on
//! screen and the language can change between two frames. In English all text
//! passes through unchanged.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Strings remembered per thread before the cache starts over.
const CACHE_LIMIT: usize = 4096;
/// Nested parts translated inside one string.
const MAX_DEPTH: u8 = 4;
const NBSP: char = '\u{a0}';

/// A language the launcher can show. English is the text of the views.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Language {
    #[default]
    English,
    French,
    BrazilianPortuguese,
    Arabic,
    Chinese,
}

impl Language {
    pub const ALL: [Self; 5] = [
        Self::English,
        Self::French,
        Self::BrazilianPortuguese,
        Self::Arabic,
        Self::Chinese,
    ];

    pub fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::French => "fr",
            Self::BrazilianPortuguese => "pt-BR",
            Self::Arabic => "ar",
            Self::Chinese => "zh-CN",
        }
    }

    /// The name its own readers look for.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::French => "Français",
            Self::BrazilianPortuguese => "Português (Brasil)",
            Self::Arabic => "العربية",
            Self::Chinese => "简体中文",
        }
    }

    /// The closest language to a tag such as `fr-CA`, `pt_BR.UTF-8` or `zh-Hant-TW`.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let main = tag.trim().split(['-', '_', '.', '@']).next()?;
        Self::ALL
            .into_iter()
            .find(|language| language.tag()[..2].eq_ignore_ascii_case(main))
    }

    /// Whether its lines, and the window with them, run from right to left.
    pub fn right_to_left(self) -> bool {
        self == Self::Arabic
    }

    fn colon(self) -> &'static str {
        match self {
            Self::French => " : ",
            Self::Chinese => "：",
            _ => ": ",
        }
    }
}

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
    language: Language,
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
    pub fn parse(language: Language, source: &str) -> Self {
        let mut table = Self {
            language,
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
            let mut shown = String::new();
            for piece in &template.shown {
                match piece {
                    Piece::Text(text) => {
                        // `7 %` shown a second time has its space already.
                        if text.starts_with([' ', NBSP]) {
                            shown.truncate(shown.trim_end_matches([' ', NBSP]).len());
                        }
                        shown.push_str(text);
                    }
                    Piece::Gap(at) => {
                        shown.push_str(&found.get(*at).map_or_else(String::new, |text| part(text)));
                    }
                }
            }
            // `{1} Go`: the number between the words is still the program's.
            return Some(units(self.language, &shown).unwrap_or(shown));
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
            return Some(format!("{name}{}{}", self.language.colon(), part(value)));
        }
        units(self.language, s)
    }
}

/// Sizes and percentages the way the language writes them: `1.5 GB` is `1,5 Go` in French.
fn units(language: Language, s: &str) -> Option<String> {
    // The last seven: a text already in French still has the number the program wrote.
    const FRENCH: [(&str, &str); 17] = [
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
        ("Gio", "Gio"),
        ("Mio", "Mio"),
        ("Kio", "Kio"),
        ("To", "To"),
        ("Go", "Go"),
        ("Mo", "Mo"),
        ("Ko", "Ko"),
    ];
    const PORTUGUESE: [(&str, &str); 10] = [
        ("GiB", "GiB"),
        ("MiB", "MiB"),
        ("KiB", "KiB"),
        ("TB", "TB"),
        ("GB", "GB"),
        ("MB", "MB"),
        ("KB", "KB"),
        ("bytes", "bytes"),
        ("B", "B"),
        ("%", "%"),
    ];
    const ARABIC: [(&str, &str); 1] = [("bytes", "بايت")];
    const CHINESE: [(&str, &str); 1] = [("bytes", "字节")];
    let (units, comma): (&[(&str, &str)], bool) = match language {
        Language::English => return None,
        Language::French => (&FRENCH, true),
        Language::BrazilianPortuguese => (&PORTUGUESE, true),
        Language::Arabic => (&ARABIC, false),
        Language::Chinese => (&CHINESE, false),
    };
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
            let unit = units.iter().find(|(name, _)| {
                word.strip_prefix(name).is_some_and(|end| {
                    *name == "%" || !end.starts_with(|c: char| c.is_alphanumeric())
                })
            });
            if let Some((name, shown)) = unit
                && digits.matches('.').count() < 2
            {
                if comma {
                    out.push_str(&digits.replace('.', ","));
                } else {
                    out.push_str(digits);
                }
                if *name != "%" || language == Language::French {
                    out.push(NBSP);
                }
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

/// The language on screen, as its place in [`Language::ALL`].
static SHOWN: AtomicUsize = AtomicUsize::new(0);
static TABLES: [OnceLock<Table>; Language::ALL.len()] =
    [const { OnceLock::new() }; Language::ALL.len()];

/// The answers of [`tr`], and the table they came from.
type Seen = (Option<&'static Table>, HashMap<String, Option<String>>);

thread_local! {
    static LOCAL: Cell<Option<&'static Table>> = const { Cell::new(None) };
    static SEEN: RefCell<Seen> = RefCell::new((None, HashMap::new()));
}

/// The table of `language`, read from `source` the first time.
fn read(language: Language, source: &str) -> &'static Table {
    TABLES[language as usize].get_or_init(|| Table::parse(language, source))
}

/// Shows `language` in the whole program, with its table in `source`. English has an empty one.
pub fn show(language: Language, source: &str) {
    read(language, source);
    SHOWN.store(language as usize, Ordering::Release);
}

/// Shows `language` on the calling thread only.
pub fn show_here(language: Language, source: &str) {
    LOCAL.set(Some(read(language, source)));
}

/// Shows this table on the calling thread only.
pub fn install_here(table: Option<&'static Table>) {
    LOCAL.set(table);
}

fn table() -> Option<&'static Table> {
    LOCAL
        .get()
        .or_else(|| TABLES[SHOWN.load(Ordering::Acquire)].get())
}

/// The language on screen.
pub fn language() -> Language {
    match LOCAL.get() {
        Some(table) => table.language,
        None => Language::ALL[SHOWN.load(Ordering::Acquire)],
    }
}

/// The text to show for `s`.
pub fn tr(s: &str) -> Cow<'_, str> {
    let Some(table) = table() else {
        return Cow::Borrowed(s);
    };
    SEEN.with_borrow_mut(|(of, seen)| {
        if !of.is_some_and(|of| std::ptr::eq(of, table)) {
            *of = Some(table);
            seen.clear();
        }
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
        Moved {} to {}\t{2} contient {1}\n{} free\t{1} libres\nHello\\nthere\tSalut\\ntoi\nMod on {}\tMod sur {1}\n\
        Limit {} GB\tLimite : {1} Go\n";

    fn shown(s: &str) -> String {
        shown_in(Language::French, s)
    }

    fn shown_in(language: Language, s: &str) -> String {
        let table = Table::parse(language, SAMPLE);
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
        assert_eq!(shown("Limit 31.9 GB"), "Limite : 31,9\u{a0}Go");
        assert_eq!(shown("Mod on v0.9.1"), "Mod sur v0.9.1");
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
    fn sizes_and_colons_follow_the_language() {
        use Language::*;
        for (language, size, part, colon) in [
            (BrazilianPortuguese, "1,5\u{a0}GB", "50%", "Carte graphique: Désactivé"),
            (Arabic, "1.5 GB", "50%", "Carte graphique: Désactivé"),
            (Chinese, "1.5 GB", "50%", "Carte graphique：Désactivé"),
        ] {
            assert_eq!(shown_in(language, "1.5 GB"), size);
            assert_eq!(shown_in(language, "50%"), part);
            assert_eq!(shown_in(language, "GPU: Off"), colon);
            assert_eq!(shown_in(language, "v0.9.1"), "v0.9.1");
        }
        assert_eq!(shown_in(Chinese, "12 bytes"), "12\u{a0}字节");
    }

    #[test]
    fn tags_lead_to_the_closest_language() {
        for (tag, language) in [
            ("en-GB", Some(Language::English)),
            ("fr-CA", Some(Language::French)),
            ("pt", Some(Language::BrazilianPortuguese)),
            ("pt_PT.UTF-8", Some(Language::BrazilianPortuguese)),
            ("AR-eg", Some(Language::Arabic)),
            ("zh-Hant-TW", Some(Language::Chinese)),
            ("de-DE", None),
            ("", None),
        ] {
            assert_eq!(Language::from_tag(tag), language, "{tag}");
        }
        for language in Language::ALL {
            assert_eq!(Language::from_tag(language.tag()), Some(language));
            assert_eq!(Language::ALL[language as usize], language);
        }
    }

    #[test]
    fn text_passes_through_without_a_table() {
        assert!(matches!(tr("Off"), Cow::Borrowed("Off")));
    }

    #[test]
    fn a_thread_can_show_its_own_table() {
        let leak = |language, source| -> &'static Table {
            Box::leak(Box::new(Table::parse(language, source)))
        };
        install_here(Some(leak(Language::French, SAMPLE)));
        assert_eq!(tr("Off"), "Désactivé");
        assert_eq!(tr("Off"), "Désactivé");
        assert_eq!(language(), Language::French);
        install_here(Some(leak(Language::Chinese, "Off\t关")));
        assert_eq!(tr("Off"), "关");
        assert_eq!(language(), Language::Chinese);
        install_here(None);
        assert_eq!(tr("Off"), "Off");
    }
}
