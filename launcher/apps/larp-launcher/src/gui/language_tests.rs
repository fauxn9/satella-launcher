use super::{
    feedback_tests::{SIZES, all_pages, crowded, open_page},
    *,
};
use crate::gui::language_view::{BLURPLE, DISCORD, DISCORD_INVITE, LANGUAGE, LANGUAGE_ITEM};
use larp_launcher::language;
use larp_ui::{
    locale::{self, Language},
    primitives::{Kind as QuadKind, QuadInstance},
};
use std::collections::HashMap;

const MENU: std::ops::Range<u32> = LANGUAGE_CLOSE..LANGUAGE_ITEM + Language::ALL.len() as u32;

/// Shows a language on this thread for the length of a test.
struct Shown;

impl Shown {
    fn new(language: Language) -> Self {
        language::show_here(language);
        Self
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        locale::install_here(None);
    }
}

fn hit(a: &AppState, id: u32) -> Option<Rect> {
    a.hits.iter().find(|hit| hit.node == id).map(|hit| hit.rect)
}

fn seen(a: &AppState, quad: &QuadInstance) -> Rect {
    let [x0, y0, x1, y1] = quad.rect;
    let [left, top, right, bottom] = a.packet.clips()[quad.clip as usize];
    let (x, y) = (x0.max(left), y0.max(top));
    Rect::new(x, y, x1.min(right) - x, y1.min(bottom) - y)
}

/// Letters across the side of a frame, past the side of the window, or on another line's letters.
fn misplaced_letters(a: &AppState) -> Vec<(&'static str, Rect)> {
    let width = a.packet.width() as f32;
    let (mut frames, mut letters, mut found) = (Vec::new(), Vec::new(), Vec::new());
    for quad in a.packet.quads() {
        let r = seen(a, quad);
        if r.w <= 0. || r.h <= 0. {
            continue;
        }
        match quad.kind() {
            QuadKind::Border => frames.push(r),
            QuadKind::Glyph => {
                let across = |side: f32| r.x + 1. < side && r.right() - 1. > side;
                if frames.iter().any(|frame| {
                    r.y < frame.bottom()
                        && r.bottom() > frame.y
                        && (across(frame.x) || across(frame.right()))
                }) {
                    found.push(("across a frame", r));
                }
                if r.x < 0. || r.right() > width {
                    found.push(("outside the window", r));
                }
                letters.push(r);
            }
            _ => {}
        }
    }
    let mut rows: HashMap<i32, Vec<(usize, Rect)>> = HashMap::new();
    for (at, r) in letters.into_iter().enumerate() {
        // A mark above or below an Arabic letter shares its place, and comes right after it.
        let row = rows.entry((r.y + r.h * 0.5) as i32 / 8).or_default();
        let hidden = row.iter().any(|(before, other)| {
            let w = r.right().min(other.right()) - r.x.max(other.x);
            let h = r.bottom().min(other.bottom()) - r.y.max(other.y);
            at > before + 6 && w > 0. && h > 0. && w * h > 0.5 * (r.w * r.h).min(other.w * other.h)
        });
        if hidden {
            found.push(("on other letters", r));
        }
        row.push((at, r));
    }
    found
}

fn fits(language: Language) -> Result<()> {
    let _shown = Shown::new(language);
    let d = tempfile::tempdir()?;
    let mut a = crowded(d.path())?;
    a.show_advanced = true;
    for page in all_pages() {
        open_page(&mut a, page);
        a.until = 0.;
        for (w, h) in SIZES {
            a.paint(OutputSpec::new(w, h, 1))?;
            a.soft_publish();
            assert!(a.packet.quads().iter().any(|quad| quad.kind() == QuadKind::Glyph));
            assert_eq!(misplaced_letters(&a), [], "{language:?}, {page:?} at {w}x{h}");
            assert!(!a.text.as_ref().unwrap().overflowed(), "{language:?}, {page:?}");
            assert_eq!(a.packet.mirrored(), language.right_to_left());
        }
    }
    Ok(())
}

#[test]
fn english_stays_inside_its_frames() -> Result<()> {
    fits(Language::English)
}

#[test]
fn french_stays_inside_its_frames() -> Result<()> {
    fits(Language::French)
}

#[test]
fn portuguese_stays_inside_its_frames() -> Result<()> {
    fits(Language::BrazilianPortuguese)
}

#[test]
fn arabic_stays_inside_its_frames() -> Result<()> {
    fits(Language::Arabic)
}

#[test]
fn chinese_stays_inside_its_frames() -> Result<()> {
    fits(Language::Chinese)
}

#[test]
fn the_language_menu_opens_picks_and_closes() -> Result<()> {
    let _shown = Shown::new(Language::English);
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    for page in [Page::Home, Page::Setup(1), Page::NativeSetup] {
        a.goto(page);
        a.until = 0.;
        frame(&mut a)?;
        assert_eq!(hit(&a, LANGUAGE_ITEM), None, "{page:?}");
        for close in [Input::Key(27), Input::Pad(8192)] {
            click(&mut a, LANGUAGE)?;
            frame(&mut a)?;
            let others = a.hits.iter().filter(|hit| !MENU.contains(&hit.node)).count();
            assert_eq!(others, 0, "{page:?} answers behind the menu");
            assert_eq!(a.focus, LANGUAGE_ITEM);
            a.input(close)?;
            frame(&mut a)?;
            assert_eq!((hit(&a, LANGUAGE_ITEM), a.focus), (None, LANGUAGE), "{page:?}");
        }
        click(&mut a, LANGUAGE)?;
        frame(&mut a)?;
        a.input(Input::Down(2., 2.))?;
        a.input(Input::Up(2., 2.))?;
        frame(&mut a)?;
        assert_eq!(hit(&a, LANGUAGE_ITEM), None, "{page:?}: a click beside the menu");

        for (i, language) in Language::ALL.into_iter().enumerate().rev() {
            click(&mut a, LANGUAGE)?;
            frame(&mut a)?;
            click(&mut a, LANGUAGE_ITEM + i as u32)?;
            frame(&mut a)?;
            assert_eq!(locale::language(), language);
            assert_eq!(a.packet.mirrored(), language.right_to_left());
            assert_eq!(hit(&a, LANGUAGE_ITEM), None);
        }
        assert_eq!(a.page, page);
    }
    Ok(())
}

#[test]
fn a_language_is_picked_with_the_keyboard() -> Result<()> {
    let _shown = Shown::new(Language::English);
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    click(&mut a, LANGUAGE)?;
    frame(&mut a)?;
    for _ in 0..2 {
        a.input(Input::Key(40))?;
        frame(&mut a)?;
    }
    a.input(Input::Key(13))?;
    assert_eq!(locale::language(), Language::BrazilianPortuguese);
    Ok(())
}

#[test]
fn a_window_turned_round_answers_where_it_is_drawn() -> Result<()> {
    let d = tempfile::tempdir()?;
    let mut a = app(d.path())?;
    for language in [Language::French, Language::Arabic] {
        let _shown = Shown::new(language);
        a.focus = PLAY;
        frame(&mut a)?;
        let drawn = a
            .packet
            .quads()
            .iter()
            .find(|quad| quad.kind() == QuadKind::Solid && quad.colors()[0] == BLURPLE)
            .map(|quad| quad.rect)
            .context("no Discord button")?;
        let (x, y) = ((drawn[0] + drawn[2]) * 0.5, (drawn[1] + drawn[3]) * 0.5);
        assert_eq!(x < 640., language.right_to_left(), "{language:?} draws it at {x}");
        a.input(Input::Move(x, y))?;
        assert_eq!(a.hover, Some(DISCORD));
        a.input(Input::Down(x, y))?;
        assert_eq!(a.input(Input::Up(x, y))?, Action::Draft(DISCORD_INVITE.into()));

        // The arrow that points at the Discord button goes there.
        let arrow = if language.right_to_left() { 37 } else { 39 };
        a.mode = InputMode::Keyboard;
        a.focus = LANGUAGE;
        a.input(Input::Key(arrow))?;
        assert_eq!(a.focus, DISCORD, "{language:?}");
    }
    Ok(())
}
