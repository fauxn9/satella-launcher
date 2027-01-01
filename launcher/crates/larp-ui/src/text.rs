use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use fontdue::{Font, FontSettings};

use crate::locale::{self, Language};

pub const ATLAS_SIZE: u32 = 2048;
const PAD: u32 = 1;

pub static INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
pub static INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Semibold,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtlasGlyph {
    pub uv: [u16; 4],
    pub xmin: i32,
    pub ymin: i32,
    pub advance: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacedGlyph {
    pub x: i32,
    pub y: i32,
    pub uv: [u16; 4],
}

/// A glyph of the system's fonts at one size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SystemGlyph {
    pub face: u16,
    pub index: u16,
    /// In quarters of a pixel, as [`quantize`] gives it.
    pub size: u32,
    /// How far right of its column it starts, in quarters of a pixel.
    pub phase: u8,
}

/// Where a glyph of a [`SystemLine`] starts, from the left end of the baseline. Down is positive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemPlace {
    pub face: u16,
    pub index: u16,
    pub x: f32,
    pub y: f32,
}

/// One line of text laid out with the system's fonts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SystemLine {
    pub glyphs: Vec<SystemPlace>,
    pub width: f32,
}

/// The picture of a glyph, placed from its origin. Down is positive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coverage {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// The fonts of the system, for the letters Inter does not have: Arabic and Chinese among them.
pub trait SystemFonts: Send {
    fn line(&mut self, text: &str, weight: Weight, px: f32, right_to_left: bool) -> SystemLine;
    fn coverage(&mut self, glyph: SystemGlyph) -> Coverage;
}

/// A small picture of one colour: closed outlines in a square of side 1, filled where an odd
/// number of them overlap.
#[derive(Debug)]
pub struct Icon {
    pub outlines: &'static [&'static [[f32; 2]]],
}

impl Icon {
    fn coverage(&self, side: u32) -> Vec<u8> {
        const ROWS: u32 = 8;
        let scale = side as f32;
        let mut sums = vec![0f32; (side * side) as usize];
        for row in 0..side * ROWS {
            let y = (row as f32 + 0.5) / (ROWS as f32 * scale);
            let mut edges: Vec<f32> = self
                .outlines
                .iter()
                .flat_map(|outline| outline.iter().zip(outline.iter().cycle().skip(1)))
                .filter(|(a, b)| (a[1] <= y) != (b[1] <= y))
                .map(|(a, b)| (a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1])) * scale)
                .collect();
            edges.sort_by(f32::total_cmp);
            let line = &mut sums[(row / ROWS * side) as usize..][..side as usize];
            for pair in edges.as_chunks::<2>().0 {
                for (x, sum) in line.iter_mut().enumerate() {
                    let x = x as f32;
                    *sum += (pair[1].min(x + 1.0) - pair[0].max(x)).max(0.0);
                }
            }
        }
        sums.iter()
            .map(|sum| (sum * 255.0 / ROWS as f32).round().min(255.0) as u8)
            .collect()
    }
}

/// Marks that set the direction of text and have no picture.
fn is_direction_mark(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Hebrew, Arabic and the scripts that share their direction.
fn is_right_to_left(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefe}')
}

/// Chinese, Japanese and Korean signs, which a line can break between.
fn is_wide(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}'
        | '\u{ff00}'..='\u{ffef}' | '\u{20000}'..='\u{3ffff}')
}

/// The parts of `s` a line can break between, without the spaces around them.
pub fn line_parts(s: &str) -> Vec<(usize, usize)> {
    const NEVER_FIRST: &str = "、。，．：；？！）》」』】〉”’…·,.:;?!)%";
    const NEVER_LAST: &str = "（《「『【〈“‘(";
    let mut parts = Vec::new();
    let mut start = None;
    let mut last = ' ';
    for (at, c) in s.char_indices() {
        // A no-break space holds its line together.
        if c.is_whitespace() && c != '\u{a0}' {
            parts.extend(start.take().map(|from| (from, at)));
        } else if let Some(from) = start {
            let splits = (is_wide(last) || is_wide(c))
                && !NEVER_FIRST.contains(c)
                && !NEVER_LAST.contains(last)
                && ![last, c].contains(&'\u{a0}');
            if splits {
                parts.push((from, at));
                start = Some(at);
            }
        } else {
            start = Some(at);
        }
        last = c;
    }
    parts.extend(start.map(|from| (from, s.len())));
    parts
}

/// `run` without the signs that belong to the sentence around it. The dot of `.zip` and the last
/// slash of a folder are part of it.
fn without_loose_signs(run: &str) -> &str {
    let mut run = run.trim();
    while let Some(rest) = run.strip_prefix(['/', '-', '.', ',', ':', ';', '!', '?', '…'])
        && !rest.starts_with(|c: char| !c.is_whitespace())
    {
        run = rest.trim_start();
    }
    loop {
        let mut rest = run.trim_end_matches(['.', ',', ':', ';', '!', '?', '…']).trim_end();
        if let Some(before) = rest.strip_suffix(['/', '-'])
            && before.ends_with(char::is_whitespace)
        {
            rest = before.trim_end();
        }
        if rest.len() == run.len() {
            return run;
        }
        run = rest;
    }
}

/// The parts that read from left to right inside a line that runs the other way, and that
/// Unicode's rules would cut up: `1.5 GB / 16 GB`, `.zip`, `R580+`, `C:\Games\`.
fn latin_runs(text: &str) -> Vec<&str> {
    // A run ends at a letter of the other direction, at a sign between two parts of a sentence,
    // and at a bracket whose other half is not in the run.
    let mut ends: Vec<Range<usize>> = Vec::new();
    let mut opened = Vec::new();
    for (at, c) in text.char_indices() {
        let sign = at..at + c.len_utf8();
        match c {
            '(' | '[' => opened.push(sign),
            ')' | ']' if opened.pop().is_none() => ends.push(sign),
            '·' | '—' | '|' | '«' | '»' | '\n' | RIGHT_TO_LEFT_MARK => {
                ends.append(&mut opened);
                ends.push(sign);
            }
            _ if is_right_to_left(c) => {
                ends.append(&mut opened);
                ends.push(sign);
            }
            _ => {}
        }
    }
    ends.append(&mut opened);
    ends.sort_by_key(|end| end.start);
    ends.push(text.len()..text.len());
    let mut from = 0;
    ends.into_iter()
        .map(|end| without_loose_signs(&text[std::mem::replace(&mut from, end.end)..end.start]))
        .filter(|run| {
            run.contains(|c: char| c.is_ascii_alphanumeric())
                && run.contains(|c: char| !c.is_ascii_alphabetic() && c != ' ')
                && run.contains(|c: char| !c.is_ascii_digit())
        })
        .collect()
}

/// Seen by nobody: it only says which way the signs around it read.
const RIGHT_TO_LEFT_MARK: char = '\u{200f}';

/// Keeps the [`latin_runs`] of a line in one piece.
fn keep_latin_order(text: &str) -> Cow<'_, str> {
    let runs = latin_runs(text);
    if runs.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + runs.len() * 12);
    let mut done = 0;
    for run in runs {
        let start = run.as_ptr() as usize - text.as_ptr() as usize;
        out.push_str(&text[done..start]);
        out.extend([RIGHT_TO_LEFT_MARK, '\u{202a}']);
        out.push_str(run);
        out.extend(['\u{202c}', RIGHT_TO_LEFT_MARK]);
        done = start + run.len();
    }
    out.push_str(&text[done..]);
    Cow::Owned(out)
}

#[derive(Debug)]
pub struct GlyphAtlas {
    pixels: Vec<u8>,
    cursor_x: u32,
    cursor_y: u32,
    row_h: u32,
    revision: u64,
    generation: u64,
    replacement: [u16; 4],
}

#[derive(Debug, PartialEq, Eq)]
pub struct AtlasFull;

pub const REPLACEMENT_W: u32 = 8;
pub const REPLACEMENT_H: u32 = 12;

fn replacement_box() -> [u8; (REPLACEMENT_W * REPLACEMENT_H) as usize] {
    let mut c = [0u8; (REPLACEMENT_W * REPLACEMENT_H) as usize];
    for y in 0..REPLACEMENT_H {
        for x in 0..REPLACEMENT_W {
            if x == 0 || y == 0 || x == REPLACEMENT_W - 1 || y == REPLACEMENT_H - 1 {
                c[(y * REPLACEMENT_W + x) as usize] = 255;
            }
        }
    }
    c
}

impl GlyphAtlas {
    fn new() -> Self {
        let mut a = Self {
            pixels: vec![0; (ATLAS_SIZE * ATLAS_SIZE) as usize],
            cursor_x: PAD,
            cursor_y: PAD,
            row_h: 0,
            revision: 0,
            generation: 1,
            replacement: [0; 4],
        };
        a.reserve_replacement();
        a
    }

    fn reserve_replacement(&mut self) {
        let boxed = replacement_box();
        self.replacement = self
            .insert(REPLACEMENT_W, REPLACEMENT_H, &boxed)
            .unwrap_or([0; 4]);
    }

    fn clear(&mut self) {
        self.pixels.fill(0);
        self.cursor_x = PAD;
        self.cursor_y = PAD;
        self.row_h = 0;
        self.revision += 1;
        self.generation += 1;
        self.reserve_replacement();
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn replacement_uv(&self) -> [u16; 4] {
        self.replacement
    }

    fn insert(&mut self, w: u32, h: u32, coverage: &[u8]) -> Result<[u16; 4], AtlasFull> {
        if self.cursor_x + w + PAD > ATLAS_SIZE {
            self.cursor_x = PAD;
            self.cursor_y += self.row_h + PAD;
            self.row_h = 0;
        }
        if self.cursor_y + h + PAD > ATLAS_SIZE || w + 2 * PAD > ATLAS_SIZE {
            return Err(AtlasFull);
        }
        let (x0, y0) = (self.cursor_x, self.cursor_y);
        for row in 0..h {
            let dst = ((y0 + row) * ATLAS_SIZE + x0) as usize;
            let src = (row * w) as usize;
            self.pixels[dst..dst + w as usize].copy_from_slice(&coverage[src..src + w as usize]);
        }
        self.cursor_x += w + PAD;
        self.row_h = self.row_h.max(h);
        self.revision += 1;
        Ok([x0 as u16, y0 as u16, (x0 + w) as u16, (y0 + h) as u16])
    }

    pub fn used_rows(&self) -> u32 {
        self.cursor_y + self.row_h + PAD
    }
}

/// Lines of the system's fonts kept between frames.
const LINE_LIMIT: usize = 2048;

pub struct TextSystem {
    fonts: [Font; 2],
    cache: HashMap<(Weight, u32, char), AtlasGlyph>,
    system: Option<Box<dyn SystemFonts>>,
    system_cache: HashMap<SystemGlyph, AtlasGlyph>,
    /// Laid out for this language: it picks the font.
    lines_for: Language,
    lines: HashMap<(Weight, u32, String), Arc<SystemLine>>,
    /// By the address of each icon and its size.
    icons: HashMap<(usize, u32), AtlasGlyph>,
    atlas: GlyphAtlas,
    overflowed: bool,
    scale_key: u32,
}

fn quantize(px: f32) -> u32 {
    (px * 4.0).round() as u32
}

impl Default for TextSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl TextSystem {
    pub fn new() -> Self {
        let load = |bytes: &[u8]| {
            Font::from_bytes(
                bytes,
                FontSettings {
                    scale: 64.0,
                    ..FontSettings::default()
                },
            )
            .expect("embedded Inter parses")
        };
        Self {
            fonts: [load(INTER_REGULAR), load(INTER_SEMIBOLD)],
            cache: HashMap::with_capacity(1024),
            system: None,
            system_cache: HashMap::new(),
            lines_for: Language::default(),
            lines: HashMap::new(),
            icons: HashMap::new(),
            atlas: GlyphAtlas::new(),
            overflowed: false,
            scale_key: 0,
        }
    }

    /// Draws the letters Inter does not have with these fonts.
    pub fn set_system_fonts(&mut self, fonts: Box<dyn SystemFonts>) {
        self.system = Some(fonts);
        self.lines.clear();
        self.start_generation();
    }

    pub fn atlas(&self) -> &GlyphAtlas {
        &self.atlas
    }

    pub fn overflowed(&self) -> bool {
        self.overflowed
    }

    pub fn start_generation(&mut self) {
        self.cache.clear();
        self.system_cache.clear();
        self.icons.clear();
        self.atlas.clear();
        self.overflowed = false;
    }

    pub fn set_scale(&mut self, scale: f32) {
        let key = quantize(scale * 64.0);
        if key != self.scale_key {
            if self.scale_key != 0 {
                self.start_generation();
            }
            self.scale_key = key;
        }
    }

    fn font(&self, weight: Weight) -> &Font {
        match weight {
            Weight::Regular => &self.fonts[0],
            Weight::Semibold => &self.fonts[1],
        }
    }

    pub fn has_glyph(&self, weight: Weight, c: char) -> bool {
        c == ' ' || self.font(weight).lookup_glyph_index(c) != 0
    }

    pub fn missing_glyphs(&self, text: &str) -> Vec<char> {
        let mut out: Vec<char> = text
            .chars()
            .filter(|&c| {
                !self.has_glyph(Weight::Regular, c) || !self.has_glyph(Weight::Semibold, c)
            })
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    pub fn line_metrics(&self, weight: Weight, px: f32) -> (f32, f32) {
        let m = self
            .font(weight)
            .horizontal_line_metrics(px)
            .expect("Inter has horizontal metrics");
        (m.ascent, m.descent)
    }

    pub fn glyph(&mut self, weight: Weight, px: f32, c: char) -> AtlasGlyph {
        let key = (weight, quantize(px), c);
        if let Some(g) = self.cache.get(&key) {
            return *g;
        }
        let (metrics, coverage) = self.font(weight).rasterize(c, key.1 as f32 / 4.0);
        let kept = self.keep(
            [metrics.xmin, metrics.ymin],
            [metrics.width as u32, metrics.height as u32],
            metrics.advance_width,
            &coverage,
        );
        if let Ok(g) = kept {
            self.cache.insert(key, g);
        }
        kept.unwrap_or_else(|full| full)
    }

    /// Puts a picture in the atlas. Without room for it, `Err` holds the box to draw instead.
    fn keep(
        &mut self,
        [xmin, ymin]: [i32; 2],
        [width, height]: [u32; 2],
        advance: f32,
        coverage: &[u8],
    ) -> Result<AtlasGlyph, AtlasGlyph> {
        let g = AtlasGlyph {
            uv: [0; 4],
            xmin,
            ymin,
            advance,
        };
        if width == 0 || height == 0 {
            return Ok(g);
        }
        match self.atlas.insert(width, height, coverage) {
            Ok(uv) => Ok(AtlasGlyph { uv, ..g }),
            Err(AtlasFull) => {
                self.overflowed = true;
                Err(AtlasGlyph {
                    uv: self.atlas.replacement,
                    xmin: 0,
                    ymin: 0,
                    advance: advance.max(REPLACEMENT_W as f32),
                })
            }
        }
    }

    fn system_glyph(&mut self, glyph: SystemGlyph) -> AtlasGlyph {
        if let Some(g) = self.system_cache.get(&glyph) {
            return *g;
        }
        let Some(system) = &mut self.system else {
            return AtlasGlyph {
                uv: [0; 4],
                xmin: 0,
                ymin: 0,
                advance: 0.0,
            };
        };
        let c = system.coverage(glyph);
        let ymin = -c.top - c.height as i32;
        let kept = self.keep([c.left, ymin], [c.width, c.height], 0.0, &c.pixels);
        if let Ok(g) = kept {
            self.system_cache.insert(glyph, g);
        }
        kept.unwrap_or_else(|full| full)
    }

    /// Where `icon` is in the atlas, `side` pixels wide and high.
    pub fn icon(&mut self, icon: &'static Icon, side: u32) -> [u16; 4] {
        let key = (std::ptr::from_ref(icon).addr(), side);
        if let Some(g) = self.icons.get(&key) {
            return g.uv;
        }
        let kept = self.keep([0, 0], [side, side], 0.0, &icon.coverage(side));
        if let Ok(g) = kept {
            self.icons.insert(key, g);
        }
        kept.unwrap_or_else(|full| full).uv
    }

    /// Whether Inter draws `c`, or nothing has to.
    fn is_ours(&self, weight: Weight, c: char) -> bool {
        c.is_ascii() || self.has_glyph(weight, c) || c.is_control() || is_direction_mark(c)
    }

    fn system_line(
        &mut self,
        text: &str,
        weight: Weight,
        px: f32,
        right_to_left: bool,
    ) -> Arc<SystemLine> {
        let size = quantize(px);
        let language = locale::language();
        if self.lines_for != language || self.lines.len() >= LINE_LIMIT {
            self.lines_for = language;
            self.lines.clear();
        }
        let key = (weight, size, text.to_owned());
        if let Some(line) = self.lines.get(&key) {
            return line.clone();
        }
        let shown = if right_to_left {
            keep_latin_order(text)
        } else {
            Cow::Borrowed(text)
        };
        let line = self.system.as_mut().map_or_else(SystemLine::default, |fonts| {
            fonts.line(&shown, weight, size as f32 / 4.0, right_to_left)
        });
        let line = Arc::new(line);
        self.lines.insert(key, line.clone());
        line
    }

    #[expect(clippy::too_many_arguments)]
    fn system_layout(
        &mut self,
        text: &str,
        weight: Weight,
        px: f32,
        right_to_left: bool,
        x: f32,
        baseline: f32,
        emit: &mut impl FnMut(PlacedGlyph),
    ) -> f32 {
        let line = self.system_line(text, weight, px, right_to_left);
        for place in &line.glyphs {
            // Joined letters meet only when they keep their place within a pixel.
            let quarters = ((x + place.x) * 4.0).round() as i32;
            let g = self.system_glyph(SystemGlyph {
                face: place.face,
                index: place.index,
                size: quantize(px),
                phase: quarters.rem_euclid(4) as u8,
            });
            if g.uv[2] > g.uv[0] {
                let h = (g.uv[3] - g.uv[1]) as i32;
                emit(PlacedGlyph {
                    x: quarters.div_euclid(4) + g.xmin,
                    y: (baseline + place.y).round() as i32 - g.ymin - h,
                    uv: g.uv,
                });
            }
        }
        line.width
    }

    fn tabular_advance(&mut self, weight: Weight, px: f32) -> f32 {
        let mut best: f32 = 0.0;
        for d in '0'..='9' {
            best = best.max(self.glyph(weight, px, d).advance);
        }
        best
    }

    fn kern(&self, weight: Weight, px: f32, a: char, b: char) -> f32 {
        self.font(weight).horizontal_kern(a, b, px).unwrap_or(0.0)
    }

    pub fn measure(&mut self, text: &str, weight: Weight, px: f32, tabular: bool) -> f32 {
        self.layout(text, weight, px, tabular, 0.0, 0.0, |_| {})
    }

    #[expect(clippy::too_many_arguments)]
    pub fn layout(
        &mut self,
        text: &str,
        weight: Weight,
        px: f32,
        tabular: bool,
        x: f32,
        baseline: f32,
        mut emit: impl FnMut(PlacedGlyph),
    ) -> f32 {
        let emit = &mut emit;
        if self.system.is_none() || text.chars().all(|c| self.is_ours(weight, c)) {
            return self.inter_layout(text, weight, px, tabular, x, baseline, emit);
        }
        if text.contains(is_right_to_left) {
            // The order of the words depends on the whole line.
            let right_to_left = locale::language().right_to_left()
                || text
                    .chars()
                    .find(|c| c.is_alphabetic())
                    .is_some_and(is_right_to_left);
            return self.system_layout(text, weight, px, right_to_left, x, baseline, emit);
        }
        let mut pen = x;
        let mut rest = text;
        while let Some(first) = rest.chars().next() {
            let ours = self.is_ours(weight, first);
            let end = rest
                .find(|c| self.is_ours(weight, c) != ours)
                .unwrap_or(rest.len());
            let (part, after) = rest.split_at(end);
            pen += if ours {
                self.inter_layout(part, weight, px, tabular, pen, baseline, emit)
            } else {
                self.system_layout(part, weight, px, false, pen, baseline, emit)
            };
            rest = after;
        }
        pen - x
    }

    #[expect(clippy::too_many_arguments)]
    fn inter_layout(
        &mut self,
        text: &str,
        weight: Weight,
        px: f32,
        tabular: bool,
        x: f32,
        baseline: f32,
        emit: &mut impl FnMut(PlacedGlyph),
    ) -> f32 {
        let tab = if tabular {
            self.tabular_advance(weight, px)
        } else {
            0.0
        };
        let mut pen = x;
        let mut prev: Option<char> = None;
        for c in text.chars().filter(|c| !is_direction_mark(*c)) {
            if let Some(p) = prev
                && !(tabular && p.is_ascii_digit() && c.is_ascii_digit())
            {
                pen += self.kern(weight, px, p, c);
            }
            let g = self.glyph(weight, px, c);
            let (advance, shift) = if tabular && c.is_ascii_digit() {
                (tab, (tab - g.advance) * 0.5)
            } else {
                (g.advance, 0.0)
            };
            if g.uv[2] > g.uv[0] {
                let h = (g.uv[3] - g.uv[1]) as i32;
                emit(PlacedGlyph {
                    x: (pen + shift).round() as i32 + g.xmin,
                    y: baseline.round() as i32 - g.ymin - h,
                    uv: g.uv,
                });
            }
            pen += advance;
            prev = Some(c);
        }
        pen - x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabular_digits_share_one_advance() {
        let mut t = TextSystem::new();
        let a = t.measure("1111", Weight::Semibold, 28.0, true);
        let b = t.measure("8888", Weight::Semibold, 28.0, true);
        assert!((a - b).abs() < 1e-3, "{a} vs {b}");
        let pa = t.measure("1111", Weight::Semibold, 28.0, false);
        let pb = t.measure("8888", Weight::Semibold, 28.0, false);
        assert!(
            (pa - pb).abs() > 1.0,
            "Inter digits are proportional by default: {pa} vs {pb}"
        );
    }

    #[test]
    fn glyphs_are_cached_once_per_size() {
        let mut t = TextSystem::new();
        t.measure("Compatibility Runtime", Weight::Semibold, 64.0, false);
        let rev = t.atlas().revision();
        t.measure("Compatibility Runtime", Weight::Semibold, 64.0, false);
        assert_eq!(rev, t.atlas().revision());
        t.measure("Compatibility Runtime", Weight::Semibold, 128.0, false);
        assert!(t.atlas().revision() > rev);
    }

    #[test]
    fn ascii_and_badge_punctuation_exist_in_both_weights() {
        let t = TextSystem::new();
        let ascii: String = (' '..='~').collect();
        assert!(t.missing_glyphs(&ascii).is_empty());
        assert!(t.missing_glyphs("·×~→%·").is_empty());
    }

    #[test]
    fn atlas_reports_full_instead_of_overwriting() {
        let mut a = GlyphAtlas::new();
        let big = vec![255u8; 1000 * 1000];
        assert!(a.insert(1000, 1000, &big).is_ok());
        assert!(a.insert(1000, 1000, &big).is_ok());
        assert!(a.insert(1000, 1000, &big).is_ok());
        assert!(a.insert(1000, 1000, &big).is_ok());
        assert_eq!(a.insert(1000, 1000, &big), Err(AtlasFull));
    }

    #[test]
    fn a_full_atlas_draws_the_replacement_box_and_a_new_generation_recovers() {
        let mut t = TextSystem::new();
        let mut px = 40.0;
        while !t.overflowed() {
            t.measure(
                "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
                Weight::Semibold,
                px,
                false,
            );
            px += 7.25;
        }
        let rep = t.atlas().replacement_uv();
        assert!(rep[2] > rep[0] && rep[3] > rep[1]);
        let mut seen = Vec::new();
        t.layout("Q", Weight::Regular, px + 500.0, false, 0.0, 100.0, |g| {
            seen.push(g.uv)
        });
        assert_eq!(seen, vec![rep]);
        let generation = t.atlas().generation();
        t.start_generation();
        assert!(!t.overflowed());
        assert_eq!(t.atlas().generation(), generation + 1);
        let mut fresh = Vec::new();
        t.layout("Q", Weight::Regular, 40.0, false, 0.0, 100.0, |g| {
            fresh.push(g.uv)
        });
        assert_eq!(fresh.len(), 1);
        assert_ne!(fresh[0], rep);
    }

    /// Every sign is a full square, and every letter that runs from right to left half of one.
    struct Squares(Vec<(String, bool)>);

    impl SystemFonts for Squares {
        fn line(&mut self, text: &str, _: Weight, px: f32, right_to_left: bool) -> SystemLine {
            self.0.push((text.to_owned(), right_to_left));
            let mut line = SystemLine::default();
            for c in text.chars() {
                line.glyphs.push(SystemPlace {
                    face: 0,
                    index: c as u32 as u16,
                    x: line.width,
                    y: 0.0,
                });
                line.width += if is_right_to_left(c) { px * 0.5 } else { px };
            }
            line
        }

        fn coverage(&mut self, glyph: SystemGlyph) -> Coverage {
            let side = glyph.size / 4;
            Coverage {
                left: 0,
                top: -(side as i32),
                width: side,
                height: side,
                pixels: vec![255; (side * side) as usize],
            }
        }
    }

    fn with_squares() -> TextSystem {
        let mut t = TextSystem::new();
        t.set_system_fonts(Box::new(Squares(Vec::new())));
        t
    }

    fn placed(t: &mut TextSystem, text: &str) -> Vec<PlacedGlyph> {
        let mut out = Vec::new();
        t.layout(text, Weight::Regular, 20.0, false, 0.0, 100.0, |g| out.push(g));
        out
    }

    #[test]
    fn letters_inter_lacks_come_from_the_system_between_its_own() {
        let mut t = with_squares();
        let latin = t.measure("DLSS", Weight::Regular, 20.0, false);
        let mixed = t.measure("DLSS质量", Weight::Regular, 20.0, false);
        assert!((mixed - latin - 40.0).abs() < 1e-3, "{latin} {mixed}");
        let glyphs = placed(&mut t, "质量");
        assert_eq!(
            glyphs.iter().map(|g| (g.x, g.y)).collect::<Vec<_>>(),
            [(0, 80), (20, 80)]
        );
        // Accented letters stay in Inter, and a lone one needs no fonts at all.
        assert!(!"Qualité – 2×".chars().any(|c| !t.is_ours(Weight::Regular, c)));
        assert_eq!(placed(&mut TextSystem::new(), "质").len(), 1);
    }

    #[test]
    fn a_line_that_runs_from_right_to_left_is_laid_out_whole() {
        let mut t = with_squares();
        let line = "DLSS جودة";
        assert_eq!(placed(&mut t, line).len(), line.chars().count());
        let alone = t.measure("جودة", Weight::Regular, 20.0, false);
        assert!((alone - 40.0).abs() < 1e-3, "{alone}");
    }

    #[test]
    fn measures_and_paths_keep_their_order_between_arabic_words() {
        let shown = |s: &str| {
            keep_latin_order(s)
                .replace("\u{200f}\u{202a}", "<")
                .replace("\u{202c}\u{200f}", ">")
        };
        assert_eq!(shown("متاح 12.5 GB من 476 GB."), "متاح <12.5 GB> من <476 GB>.");
        assert_eq!(shown("نحو 24 GB؛ وبأقل"), "نحو <24 GB>؛ وبأقل");
        assert_eq!(shown("DLSS · 2× · جودة"), "DLSS · <2×> · جودة");
        assert_eq!(shown("متوازن RR · FG 2×"), "متوازن RR · <FG 2×>");
        assert_eq!(shown("المجلد: C:\\Jeux\\X"), "المجلد: <C:\\Jeux\\X>");
        assert_eq!(shown("(من bin\\scripts\\)"), "(من <bin\\scripts\\>)");
        assert_eq!(shown("ملفات .zip أو .luau."), "ملفات <.zip> أو <.luau>.");
        assert_eq!(shown("يتطلب NVIDIA R580+ و"), "يتطلب <NVIDIA R580+> و");
        assert_eq!(shown("NVIDIA (2048 MiB أو أكثر)"), "NVIDIA (<2048 MiB> أو أكثر)");
        assert_eq!(shown("إصلاح (DLSS 4) - الآن"), "إصلاح <(DLSS 4)> - الآن");
        assert_eq!(shown("صفحة 1 / 10"), "صفحة <1 / 10>");
        assert_eq!(shown("صفحة 12"), "صفحة 12");
        assert_eq!(shown("جودة DLSS"), "جودة DLSS");
        assert_eq!(shown(""), "");
    }

    #[test]
    fn lines_break_at_spaces_and_between_chinese_signs() {
        let parts = |s: &'static str| {
            line_parts(s)
                .into_iter()
                .map(|(from, to)| &s[from..to])
                .collect::<Vec<_>>()
        };
        assert_eq!(parts("one  two\u{a0}MB "), ["one", "two\u{a0}MB"]);
        assert_eq!(parts("质量，好（一）DLSS 二"), ["质", "量，", "好", "（一）", "DLSS", "二"]);
        assert!(parts(" ").is_empty());
    }

    #[test]
    fn an_icon_is_filled_between_its_outlines() {
        static RING: Icon = Icon {
            outlines: &[
                &[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                &[[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75]],
            ],
        };
        let c = RING.coverage(8);
        let at = |x: usize, y: usize| c[y * 8 + x];
        assert_eq!([at(0, 0), at(7, 7), at(1, 4), at(4, 1)], [255; 4]);
        assert_eq!([at(2, 2), at(4, 4), at(5, 5)], [0; 3]);
        let mut t = TextSystem::new();
        let uv = t.icon(&RING, 8);
        assert_eq!((uv[2] - uv[0], uv[3] - uv[1]), (8, 8));
        let revision = t.atlas().revision();
        assert_eq!(t.icon(&RING, 8), uv);
        assert_eq!(t.atlas().revision(), revision);
    }

    #[test]
    fn a_dpi_change_starts_a_new_generation() {
        let mut t = TextSystem::new();
        t.set_scale(1.0);
        t.measure("Graphics", Weight::Semibold, 28.0, false);
        let g0 = t.atlas().generation();
        t.set_scale(1.0);
        assert_eq!(t.atlas().generation(), g0);
        t.set_scale(2.0);
        assert_eq!(t.atlas().generation(), g0 + 1);
    }
}
