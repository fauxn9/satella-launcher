//! The language the launcher shows: the one its player picked, or the one Windows shows.

use crate::{atomic, state_dir};
use anyhow::Result;
use larp_ui::locale::{self, Language};
use std::{env, fs, path::Path};

/// Shows a language without keeping it, for a test or a picture of the window.
const FORCED: &str = "LARP_LAUNCHER_LANGUAGE";
/// The player's choice, shared by every copy of the launcher on the PC.
const CHOICE: &str = "language.txt";

/// The launcher's words in `language`. English is the text of its views.
pub fn catalogue(language: Language) -> &'static str {
    match language {
        Language::English => "",
        Language::French => include_str!("../../../locales/fr.tsv"),
        Language::BrazilianPortuguese => include_str!("../../../locales/pt-BR.tsv"),
        Language::Arabic => include_str!("../../../locales/ar.tsv"),
        Language::Chinese => include_str!("../../../locales/zh-CN.tsv"),
    }
}

pub fn show(language: Language) {
    locale::show(language, catalogue(language));
}

/// Shows `language` on the calling thread only.
pub fn show_here(language: Language) {
    locale::show_here(language, catalogue(language));
}

/// Finds the language before the first word is shown.
pub fn start() {
    let forced = env::var(FORCED).ok();
    let forced = forced.as_deref().and_then(Language::from_tag);
    let kept = || state_dir().ok().and_then(|dir| kept(&dir));
    show(forced.or_else(kept).unwrap_or_else(|| closest(system())));
}

/// Keeps the player's choice for the next starts.
pub fn keep(dir: &Path, language: Language) -> Result<()> {
    fs::create_dir_all(dir)?;
    atomic(&dir.join(CHOICE), language.tag().as_bytes())
}

fn kept(dir: &Path) -> Option<Language> {
    Language::from_tag(&fs::read_to_string(dir.join(CHOICE)).ok()?)
}

/// The first language of the list the launcher speaks.
fn closest(tags: impl IntoIterator<Item = String>) -> Language {
    tags.into_iter()
        .find_map(|tag| Language::from_tag(&tag))
        .unwrap_or_default()
}

/// The languages Windows shows, the preferred one first.
#[cfg(windows)]
fn system() -> Vec<String> {
    use windows::{
        Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME},
        core::PWSTR,
    };
    let (mut count, mut size) = (0, 0);
    // SAFETY: the first call asks for the size of the list, the second fills a buffer of it.
    let names = unsafe {
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut size).is_err() {
            return Vec::new();
        }
        let mut names = vec![0u16; size as usize];
        let list = Some(PWSTR(names.as_mut_ptr()));
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, list, &mut size).is_err() {
            return Vec::new();
        }
        names
    };
    names
        .split(|unit| *unit == 0)
        .filter(|name| !name.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

#[cfg(not(windows))]
fn system() -> Vec<String> {
    env::var("LANG").into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    fn lines(language: Language) -> impl Iterator<Item = (&'static str, &'static str)> {
        catalogue(language)
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| line.split_once('\t').unwrap_or_else(|| panic!("no tab in {line:?}")))
    }

    fn translated() -> impl Iterator<Item = Language> {
        Language::ALL
            .into_iter()
            .filter(|language| *language != Language::English)
    }

    #[test]
    fn a_choice_is_kept_and_windows_decides_without_one() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("new");
        assert_eq!(kept(&state), None);
        for language in Language::ALL {
            keep(&state, language).unwrap();
            assert_eq!(kept(&state), Some(language));
        }
        fs::write(state.join(CHOICE), "xx").unwrap();
        assert_eq!(kept(&state), None);

        let pick = |tags: &[&str]| closest(tags.iter().map(|tag| (*tag).to_owned()));
        assert_eq!(pick(&["de-DE", "pt-PT", "fr-FR"]), Language::BrazilianPortuguese);
        assert_eq!(pick(&["de-DE"]), Language::English);
        assert_eq!(pick(&[]), Language::English);
    }

    #[test]
    fn every_language_says_everything_once() {
        let expected = lines(Language::French).map(|(from, _)| from).collect::<BTreeSet<_>>();
        assert!(expected.len() > 1900, "{}", expected.len());
        for language in translated() {
            let mut seen = BTreeSet::new();
            for (from, to) in lines(language) {
                assert!(seen.insert(from), "{language:?} says {from:?} twice");
                assert!(!to.trim().is_empty(), "{language:?} has nothing for {from:?}");
            }
            let missing = expected.difference(&seen).collect::<Vec<_>>();
            let unknown = seen.difference(&expected).collect::<Vec<_>>();
            assert!(missing.is_empty() && unknown.is_empty(), "{language:?}: {missing:?} {unknown:?}");
        }
    }

    #[test]
    fn every_part_of_a_sentence_keeps_its_place() {
        /// The places `{1}`, `{2}`… of a translation, each with how often it is there.
        fn places(text: &str) -> BTreeMap<usize, usize> {
            let mut found = BTreeMap::new();
            for part in text.split('{').skip(1) {
                let Some(number) = part.split_once('}').and_then(|(n, _)| n.parse().ok()) else {
                    panic!("odd brace in {text:?}");
                };
                *found.entry(number).or_default() += 1;
            }
            found
        }
        for language in translated() {
            for (from, to) in lines(language) {
                let gaps = from.matches("{}").count();
                let places = places(to);
                assert!(
                    places.keys().copied().eq(1..=gaps),
                    "{language:?}: {from:?} has {gaps} parts, {to:?} shows {places:?}"
                );
                assert_eq!(
                    from.matches("\\n").count(),
                    to.matches("\\n").count(),
                    "{language:?}: {from:?}"
                );
                assert_eq!(
                    (from.starts_with(' '), from.ends_with(' ')),
                    (to.starts_with(' '), to.ends_with(' ')),
                    "{language:?}: {from:?}"
                );
            }
        }
    }

    /// A page can hand over words that are translated already.
    #[test]
    fn a_translation_is_not_translated_again() {
        let plain = |s: &str| s.replace('\u{a0}', " ");
        for language in translated() {
            let table = locale::Table::parse(language, catalogue(language));
            let changed = lines(language)
                .filter_map(|(from, _)| {
                    let said = from.replace("\\n", "\n").replace("\\\\", "\\").replace("{}", "7");
                    let shown = table.translate(&said)?;
                    let again = table.translate(&shown)?;
                    (plain(&again) != plain(&shown)).then_some((from, shown, again))
                })
                .collect::<Vec<_>>();
            assert!(changed.is_empty(), "{language:?}: {changed:#?}");
        }
    }

    #[test]
    fn each_language_is_written_with_its_own_letters() {
        let arabic = |c: char| ('\u{600}'..='\u{6ff}').contains(&c);
        let chinese = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
        for language in translated() {
            let (mut own, mut odd) = (0, Vec::new());
            for (from, to) in lines(language) {
                let strays = match language {
                    Language::Arabic => to.chars().any(chinese),
                    Language::Chinese => to.chars().any(arabic),
                    _ => to.chars().any(|c| arabic(c) || chinese(c)),
                };
                if strays || to.contains('\u{fffd}') {
                    odd.push(from);
                }
                own += usize::from(match language {
                    Language::Arabic => to.chars().any(arabic),
                    Language::Chinese => to.chars().any(chinese),
                    _ => from != to,
                });
            }
            assert!(odd.is_empty(), "{language:?}: {odd:?}");
            assert!(own > 1700, "{language:?}: only {own} lines are translated");
        }
    }
}
