//! The letters Inter does not have, drawn by Windows with its own fonts: nothing to ship for
//! Arabic or Chinese, and a mod named in Japanese still shows its name.

use larp_ui::{
    locale::{self, Language},
    text::{Coverage, SystemFonts, SystemGlyph, SystemLine, SystemPlace, TextSystem, Weight},
};
use std::{cell::RefCell, ffi::c_void, mem::ManuallyDrop, rc::Rc, slice};
use windows::{
    Win32::Graphics::DirectWrite::*,
    core::{BOOL, IUnknown, PCWSTR, Ref, Result, implement, w},
};

/// Wide enough for any line: the launcher cuts its lines itself.
const ROOM: f32 = 16384.;

pub(super) fn text_system() -> TextSystem {
    let mut text = TextSystem::new();
    text.set_system_fonts(Box::<WindowsFonts>::default());
    text
}

#[derive(Default)]
struct WindowsFonts {
    factory: Option<IDWriteFactory2>,
    /// The fonts met so far. A glyph names its font by its place here.
    faces: Vec<IDWriteFontFace>,
}

// SAFETY: DirectWrite's objects belong to no thread, and only one uses them at a time here.
unsafe impl Send for WindowsFonts {}

impl WindowsFonts {
    fn factory(&mut self) -> Result<IDWriteFactory2> {
        if let Some(factory) = &self.factory {
            return Ok(factory.clone());
        }
        // SAFETY: asks Windows for its shared text factory.
        let factory: IDWriteFactory2 = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        self.factory = Some(factory.clone());
        Ok(factory)
    }

    fn lay_out(
        &mut self,
        text: &str,
        weight: Weight,
        px: f32,
        right_to_left: bool,
    ) -> Result<SystemLine> {
        let (family, tag): (PCWSTR, PCWSTR) = match locale::language() {
            Language::Chinese => (w!("Microsoft YaHei UI"), w!("zh-CN")),
            Language::Arabic => (w!("Segoe UI"), w!("ar")),
            _ => (w!("Segoe UI"), w!("")),
        };
        let weight = match weight {
            Weight::Regular => DWRITE_FONT_WEIGHT_NORMAL,
            Weight::Semibold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
        };
        let factory = self.factory()?;
        let drawn = Rc::new(RefCell::new(Drawn {
            faces: std::mem::take(&mut self.faces),
            glyphs: Vec::new(),
        }));
        let units: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: every pointer lives until the call that takes it returns.
        let metrics = unsafe {
            (|| {
                let format = factory.CreateTextFormat(
                    family,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    px,
                    tag,
                )?;
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                if right_to_left {
                    format.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT)?;
                }
                let layout = factory.CreateTextLayout(&units, &format, ROOM, ROOM)?;
                let mut metrics = DWRITE_TEXT_METRICS::default();
                layout.GetMetrics(&mut metrics)?;
                let renderer: IDWriteTextRenderer = Collector(drawn.clone()).into();
                layout.Draw(None, &renderer, 0., 0.)?;
                Result::Ok(metrics)
            })()
        };
        let mut drawn = drawn.take();
        self.faces = drawn.faces;
        let metrics = metrics?;
        let width = metrics.widthIncludingTrailingWhitespace;
        let start = if right_to_left {
            // The spaces that end such a line are on its left.
            metrics.left - (width - metrics.width)
        } else {
            metrics.left
        };
        for glyph in &mut drawn.glyphs {
            glyph.x -= start;
        }
        Ok(SystemLine {
            glyphs: drawn.glyphs,
            width,
        })
    }

    fn picture(&mut self, glyph: SystemGlyph) -> Result<Coverage> {
        let factory = self.factory()?;
        let (index, advance) = (glyph.index, 0f32);
        let offset = DWRITE_GLYPH_OFFSET::default();
        let mut run = DWRITE_GLYPH_RUN {
            fontFace: ManuallyDrop::new(self.faces.get(glyph.face as usize).cloned()),
            fontEmSize: glyph.size as f32 / 4.,
            glyphCount: 1,
            glyphIndices: &index,
            glyphAdvances: &advance,
            glyphOffsets: &offset,
            ..Default::default()
        };
        // SAFETY: the run and what it points at outlive the analysis made from them.
        let analysis = unsafe {
            factory.CreateGlyphRunAnalysis(
                &run,
                None,
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                DWRITE_MEASURING_MODE_NATURAL,
                DWRITE_GRID_FIT_MODE_DISABLED,
                DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                glyph.phase as f32 / 4.,
                0.,
            )
        };
        // SAFETY: the run is not used again.
        unsafe { ManuallyDrop::drop(&mut run.fontFace) };
        let analysis = analysis?;
        // SAFETY: the buffer has one byte for each pixel of the bounds.
        unsafe {
            let bounds = analysis.GetAlphaTextureBounds(DWRITE_TEXTURE_ALIASED_1x1)?;
            let width = (bounds.right - bounds.left).max(0) as u32;
            let height = (bounds.bottom - bounds.top).max(0) as u32;
            let mut pixels = vec![0; (width * height) as usize];
            if !pixels.is_empty() {
                analysis.CreateAlphaTexture(DWRITE_TEXTURE_ALIASED_1x1, &bounds, &mut pixels)?;
            }
            Ok(Coverage {
                left: bounds.left,
                top: bounds.top,
                width,
                height,
                pixels,
            })
        }
    }
}

impl SystemFonts for WindowsFonts {
    fn line(&mut self, text: &str, weight: Weight, px: f32, right_to_left: bool) -> SystemLine {
        self.lay_out(text, weight, px, right_to_left)
            .unwrap_or_default()
    }

    fn coverage(&mut self, glyph: SystemGlyph) -> Coverage {
        self.picture(glyph).unwrap_or_default()
    }
}

#[derive(Default)]
struct Drawn {
    faces: Vec<IDWriteFontFace>,
    glyphs: Vec<SystemPlace>,
}

/// Notes where Windows would draw each glyph of a line.
#[implement(IDWriteTextRenderer)]
struct Collector(Rc<RefCell<Drawn>>);

impl IDWritePixelSnapping_Impl for Collector_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const c_void) -> Result<BOOL> {
        Ok(true.into())
    }

    fn GetCurrentTransform(&self, _: *const c_void, transform: *mut DWRITE_MATRIX) -> Result<()> {
        // SAFETY: DirectWrite hands over room for one matrix.
        unsafe {
            transform.write(DWRITE_MATRIX {
                m11: 1.,
                m22: 1.,
                ..Default::default()
            })
        };
        Ok(())
    }

    fn GetPixelsPerDip(&self, _: *const c_void) -> Result<f32> {
        Ok(1.)
    }
}

impl IDWriteTextRenderer_Impl for Collector_Impl {
    fn DrawGlyphRun(
        &self,
        _: *const c_void,
        x: f32,
        _: f32,
        _: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        // SAFETY: DirectWrite keeps the run and its lists until this returns.
        let (run, indices, advances, offsets) = unsafe {
            let run = &*run;
            let count = run.glyphCount as usize;
            (
                run,
                slice::from_raw_parts(run.glyphIndices, count),
                slice::from_raw_parts(run.glyphAdvances, count),
                (!run.glyphOffsets.is_null())
                    .then(|| slice::from_raw_parts(run.glyphOffsets, count)),
            )
        };
        let Some(face) = &*run.fontFace else {
            return Ok(());
        };
        let mut drawn = self.0.borrow_mut();
        let known = drawn.faces.iter().position(|known| known == face);
        let face = known.unwrap_or_else(|| {
            drawn.faces.push(face.clone());
            drawn.faces.len() - 1
        });
        let backwards = run.bidiLevel % 2 == 1;
        let mut pen = x;
        for (at, (&index, &advance)) in indices.iter().zip(advances).enumerate() {
            let offset = offsets.map_or_else(Default::default, |offsets| offsets[at]);
            // From right to left, a glyph ends where the pen is.
            let left = if backwards {
                pen - advance - offset.advanceOffset
            } else {
                pen + offset.advanceOffset
            };
            pen += if backwards { -advance } else { advance };
            drawn.glyphs.push(SystemPlace {
                face: face as u16,
                index,
                x: left,
                y: -offset.ascenderOffset,
            });
        }
        Ok(())
    }

    fn DrawUnderline(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_UNDERLINE,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }

    fn DrawStrikethrough(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_STRIKETHROUGH,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }

    fn DrawInlineObject(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: Ref<IDWriteInlineObject>,
        _: BOOL,
        _: BOOL,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_launcher::language::{catalogue, show_here as show};
    use larp_ui::text::PlacedGlyph;

    fn placed(text: &mut TextSystem, line: &str) -> (f32, Vec<PlacedGlyph>) {
        let mut glyphs = Vec::new();
        let width = text.layout(line, Weight::Semibold, 24., false, 10., 100., |g| glyphs.push(g));
        (width, glyphs)
    }

    #[test]
    fn windows_has_every_letter_of_every_language() {
        let mut fonts = WindowsFonts::default();
        for language in Language::ALL {
            show(language);
            let letters = catalogue(language)
                .chars()
                .chain(language.name().chars())
                .filter(|c| !c.is_ascii() && !c.is_whitespace())
                // A mark that only says which way the signs around it read.
                .filter(|c| *c != '\u{200f}')
                .collect::<std::collections::BTreeSet<_>>();
            let text = TextSystem::new();
            for letter in letters {
                if text.has_glyph(Weight::Regular, letter) && text.has_glyph(Weight::Semibold, letter)
                {
                    continue;
                }
                for weight in [Weight::Regular, Weight::Semibold] {
                    let line = fonts.lay_out(&letter.to_string(), weight, 24., false).unwrap();
                    // Glyph 0 is the box a font draws for a letter it does not have.
                    assert!(
                        !line.glyphs.is_empty() && line.glyphs.iter().all(|g| g.index != 0),
                        "{language:?} {weight:?} {letter:?} {line:?}"
                    );
                }
            }
        }
        locale::install_here(None);
    }

    #[test]
    fn chinese_signs_are_drawn_one_after_the_other() {
        show(Language::Chinese);
        let mut text = text_system();
        let (width, glyphs) = placed(&mut text, "质量");
        assert!((width - 48.).abs() < 1., "{width}");
        assert_eq!(glyphs.len(), 2);
        assert!(glyphs[1].x - glyphs[0].x > 16, "{glyphs:?}");
        for g in &glyphs {
            assert!(g.y > 70 && g.y < 90 && g.uv[2] - g.uv[0] > 12, "{g:?}");
        }
        assert!(text.measure("质量", Weight::Regular, 24., false) > 40.);
        locale::install_here(None);
    }

    #[test]
    fn arabic_letters_join_and_run_from_right_to_left() {
        show(Language::Arabic);
        let mut text = text_system();
        let apart: f32 = "ملفات"
            .chars()
            .map(|c| placed(&mut text, &c.to_string()).0)
            .sum();
        let (joined, glyphs) = placed(&mut text, "ملفات");
        assert!(joined > 20. && joined < apart * 0.95, "{joined} {apart}");
        assert!(glyphs.len() >= 4, "{glyphs:?}");
        let ends = |g: &PlacedGlyph| (g.x, g.x + (g.uv[2] - g.uv[0]) as i32);
        let (left, right) = glyphs
            .iter()
            .map(ends)
            .fold((i32::MAX, i32::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)));
        assert!(left >= 8 && right as f32 <= 10. + joined + 3., "{left} {right} {joined}");

        // The first word is the rightmost, and a measure between two words keeps its order.
        let line = "متاح 12 GB";
        let (_, all) = placed(&mut text, line);
        let first = placed(&mut text, "متاح").1;
        let uvs = |glyphs: &[PlacedGlyph]| glyphs.iter().map(|g| g.uv[3] - g.uv[1]).max();
        assert!(all.len() > first.len() && uvs(&all) >= uvs(&first));
        let mut fonts = WindowsFonts::default();
        let places = |fonts: &mut WindowsFonts, s: &str| {
            fonts.lay_out(s, Weight::Semibold, 24., true).unwrap()
        };
        let g = places(&mut fonts, "G").glyphs[0].index;
        let one = places(&mut fonts, "1").glyphs[0].index;
        let whole = places(&mut fonts, "متاح \u{202a}12 GB\u{202c}");
        let at = |index| whole.glyphs.iter().find(|p| p.index == index).unwrap().x;
        assert!(at(one) < at(g), "{whole:?}");
        let word = whole.glyphs.iter().map(|p| p.x).fold(0f32, f32::max);
        assert!(word > at(g), "{whole:?}");
        locale::install_here(None);
    }

    #[test]
    fn a_name_in_another_script_is_drawn_in_every_language() {
        let mut text = text_system();
        for language in Language::ALL {
            show(language);
            for name in ["Мод", "モッド", "모드", "质量", "جودة"] {
                let (width, glyphs) = placed(&mut text, name);
                assert!(width > 20. && !glyphs.is_empty(), "{language:?} {name}");
            }
        }
        locale::install_here(None);
    }
}
