//! The animated backdrop: a loop of frames, scaled to the window and darkened
//! where text sits on top of it.

use larp_ui::raster::Image;
use std::time::{Duration, Instant};

/// Built by `examples/backdrop_pack.rs`.
static PACK: &[u8] = include_bytes!("../../assets/backdrop.bin");
/// The colour the picture fades into: `design::BASE`.
const GROUND: [u32; 4] = [10, 14, 34, 255];
/// The picture is cooled a little, to sit with the launcher's blues.
const GRADE: [u32; 4] = [222, 243, 256, 256];
/// Where the text column ends, and where the picture reaches full strength.
const TEXT_EDGE: [f32; 2] = [340., 900.];
const TEXT_STRENGTH: f32 = 0.16;
const FULL_STRENGTH: f32 = 0.86;
/// The picture fades out behind the preset cards.
const FADE: [f32; 2] = [330., 556.];

/// Where the 1280 by 800 view sits in the window.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Placement {
    pub(super) size: [u32; 2],
    pub(super) scale: f32,
    pub(super) offset: [f32; 2],
    /// The text is on the right, so the picture is turned round.
    pub(super) mirrored: bool,
}

pub(super) struct LiveBackdrop {
    frames: Vec<&'static [u8]>,
    delay: Duration,
    source: [usize; 2],
    current: usize,
    due: Option<Instant>,
    drawn: Option<(usize, Placement)>,
    /// The decoded frame, four bytes per pixel.
    pixels: Vec<u8>,
    decoded: Option<usize>,
}

fn smoothstep([from, to]: [f32; 2], at: f32) -> f32 {
    let t = ((at - from) / (to - from)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn unpack(pack: &'static [u8]) -> Option<LiveBackdrop> {
    let half = |at: usize| Some(u16::from_le_bytes(pack.get(at..at + 2)?.try_into().ok()?) as usize);
    if pack.get(..4)? != b"SFND" {
        return None;
    }
    let (count, delay, source) = (half(4)?, half(6)?, [half(8)?, half(10)?]);
    let mut at = 12 + count * 4;
    let mut frames = Vec::with_capacity(count);
    for i in 0..count {
        let size = pack.get(12 + i * 4..16 + i * 4)?.try_into().ok()?;
        let end = at.checked_add(u32::from_le_bytes(size) as usize)?;
        frames.push(pack.get(at..end)?);
        at = end;
    }
    (!frames.is_empty() && source.iter().all(|side| *side > 1)).then(|| LiveBackdrop {
        frames,
        delay: Duration::from_millis(delay.max(20) as u64),
        source,
        current: 0,
        due: None,
        drawn: None,
        pixels: Vec::new(),
        decoded: None,
    })
}

impl LiveBackdrop {
    pub(super) fn new() -> Self {
        unpack(PACK).expect("the backdrop is built into the launcher")
    }

    /// Moves to the next frame once it is due. `false` keeps the picture.
    pub(super) fn step(&mut self, now: Instant, moving: bool) -> bool {
        if !moving {
            self.due = None;
            return false;
        }
        let Some(due) = self.due else {
            self.due = Some(now + self.delay);
            return false;
        };
        if now < due {
            return false;
        }
        self.current = (self.current + 1) % self.frames.len();
        // A late frame moves the schedule instead of rushing the next ones.
        self.due = Some((due + self.delay).max(now + self.delay / 2));
        true
    }

    pub(super) fn wait(&self, now: Instant) -> Option<Duration> {
        self.due.map(|due| due.saturating_duration_since(now))
    }

    pub(super) fn stale(&self, place: Placement) -> bool {
        self.drawn != Some((self.current, place))
    }

    fn decode(&mut self) {
        if self.decoded == Some(self.current) {
            return;
        }
        let [w, h] = self.source;
        if let Ok(frame) = image::load_from_memory(self.frames[self.current])
            && (frame.width() as usize, frame.height() as usize) == (w, h)
        {
            self.pixels = frame.into_rgba8().into_raw();
        } else if self.pixels.len() != w * h * 4 {
            self.pixels = GROUND.map(|v| v as u8).repeat(w * h);
        }
        self.decoded = Some(self.current);
    }

    /// Draws the current frame at the window's size.
    pub(super) fn draw(&mut self, place: Placement, out: &mut Image) {
        self.decode();
        let [w, h] = place.size.map(|side| side.max(1) as usize);
        let Placement { scale, offset, .. } = place;
        out.width = w as u32;
        out.height = h as u32;
        out.rgba.resize(w * h * 4, 0);

        let [from_w, from_h] = self.source;
        // The header is glass, so the picture starts at the top of the window.
        let reach = (offset[1] + FADE[1]) * scale;
        let zoom = (w as f32 / from_w as f32).max(reach / from_h as f32);
        let left = (w as f32 - from_w as f32 * zoom) * 0.5;
        let turned = |u: usize| if place.mirrored { w - 1 - u } else { u };

        let columns = (0..w)
            .map(turned)
            .map(|u| {
                let at = ((u as f32 + 0.5 - left) / zoom - 0.5).clamp(0., (from_w - 1) as f32);
                let cell = (at as usize).min(from_w - 2);
                (cell * 4, ((at - cell as f32) * 256.) as u32)
            })
            .collect::<Vec<_>>();
        let strength = (0..w)
            .map(turned)
            .flat_map(|u| {
                let at = smoothstep(TEXT_EDGE, u as f32 / scale - offset[0]);
                let v = TEXT_STRENGTH + (FULL_STRENGTH - TEXT_STRENGTH) * at;
                [(v * 256.) as u32; 4]
            })
            .collect::<Vec<_>>();

        // Two source rows stay stretched to the window: most output rows fall
        // between the same pair.
        let mut stretched = [vec![0u32; w * 4], vec![0u32; w * 4]];
        let mut held = [usize::MAX; 2];
        let pixels = &self.pixels;
        let stretch = |row: usize, out: &mut [u32]| {
            let line = &pixels[row * from_w * 4..(row + 1) * from_w * 4];
            for (out, (cell, part)) in out.chunks_exact_mut(4).zip(&columns) {
                let near = &line[*cell..*cell + 8];
                for (channel, out) in out.iter_mut().enumerate() {
                    *out = near[channel] as u32 * (256 - part) + near[channel + 4] as u32 * part;
                }
            }
        };
        let ground = GROUND.map(|v| v as u8);
        for (v, line) in out.rgba.chunks_exact_mut(w * 4).enumerate() {
            let fade = 1. - smoothstep(FADE, v as f32 / scale - offset[1]);
            let at = (v as f32 + 0.5) / zoom - 0.5;
            if fade <= 0. || at > from_h as f32 - 0.5 {
                line.as_chunks_mut::<4>().0.fill(ground);
                continue;
            }
            let at = at.clamp(0., (from_h - 1) as f32);
            let row = (at as usize).min(from_h - 2);
            let part = ((at - row as f32) * 256.) as u32;
            for wanted in [row, row + 1] {
                if held[wanted % 2] != wanted {
                    stretch(wanted, &mut stretched[wanted % 2]);
                    held[wanted % 2] = wanted;
                }
            }
            let (upper, lower) = (&stretched[row % 2], &stretched[(row + 1) % 2]);
            let fade = (fade * 256.) as u32;
            for (((out, upper), lower), strength) in line
                .chunks_exact_mut(4)
                .zip(upper.chunks_exact(4))
                .zip(lower.chunks_exact(4))
                .zip(strength.chunks_exact(4))
            {
                for channel in 0..4 {
                    let colour = (upper[channel] * (256 - part) + lower[channel] * part) >> 8;
                    let colour = (colour * GRADE[channel]) >> 8;
                    let shown = (strength[channel] * fade) >> 8;
                    let mixed = GROUND[channel] * 256 * (256 - shown) + colour * shown;
                    out[channel] = (mixed >> 16) as u8;
                }
            }
        }
        self.drawn = Some((self.current, place));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(w: u32, h: u32) -> Placement {
        let scale = (w as f32 / 1280.).min(h as f32 / 800.);
        Placement {
            size: [w, h],
            scale,
            offset: [
                (w as f32 / scale - 1280.) / 2.,
                (h as f32 / scale - 800.) / 2.,
            ],
            mirrored: false,
        }
    }

    #[test]
    fn every_packed_frame_decodes_to_the_packed_size() {
        let mut live = LiveBackdrop::new();
        assert_eq!(live.frames.len(), 38);
        for at in 0..live.frames.len() {
            live.current = at;
            live.decode();
            assert_eq!(live.pixels.len(), live.source[0] * live.source[1] * 4);
            let first = &live.pixels[..4];
            assert!(live.pixels.as_chunks::<4>().0.iter().any(|p| p != first));
        }
    }

    #[test]
    fn the_loop_waits_for_each_frame_and_starts_over() {
        let mut live = LiveBackdrop::new();
        let start = Instant::now();
        assert!(!live.step(start, true));
        assert_eq!(live.wait(start), Some(live.delay));
        assert!(!live.step(start + live.delay / 2, true));
        let mut now = start;
        for at in 1..=live.frames.len() {
            now += live.delay;
            assert!(live.step(now, true));
            assert_eq!(live.current, at % live.frames.len());
        }
    }

    #[test]
    fn a_stopped_picture_keeps_its_frame_and_asks_for_no_wakeup() {
        let mut live = LiveBackdrop::new();
        let start = Instant::now();
        live.step(start, true);
        assert!(live.step(start + live.delay, true));
        assert!(!live.step(start + live.delay * 9, false));
        assert_eq!((live.current, live.wait(start)), (1, None));
        assert!(!live.step(start + live.delay * 10, true));
        assert!(live.step(start + live.delay * 11, true));
        assert_eq!(live.current, 2);
    }

    #[test]
    fn text_keeps_a_dark_ground_at_every_window_size() {
        for (w, h) in [(1280, 800), (1024, 680), (1920, 1017), (1100, 1400), (2560, 900)] {
            let mut live = LiveBackdrop::new();
            let mut out = Image::new(0, 0);
            let at = place(w, h);
            live.draw(at, &mut out);
            assert!(!live.stale(at));
            assert_eq!(out.rgba.len(), (w * h * 4) as usize);
            let pixel = |x: f32, y: f32| {
                let u = (((x + at.offset[0]) * at.scale) as u32).min(w - 1);
                let v = (((y + at.offset[1]) * at.scale) as u32).min(h - 1);
                let i = ((v * w + u) * 4) as usize;
                [out.rgba[i], out.rgba[i + 1], out.rgba[i + 2], out.rgba[i + 3]]
            };
            for (x, y) in [(60., 200.), (200., 260.), (330., 210.)] {
                assert!(pixel(x, y)[..3].iter().all(|c| *c < 80), "{w}x{h} at {x},{y}");
            }
            for x in [10., 640., 1270.] {
                assert_eq!(pixel(x, 600.), GROUND.map(|v| v as u8), "{w}x{h} at {x}");
            }
            assert!(out.rgba.as_chunks::<4>().0.iter().any(|p| p[2] > 170), "{w}x{h}");
        }
    }
}
