//! Local addition, not of LarpMoreBetter's releases: texture bytes brought into the card's memory
//! by the copy queue, beside the graphics work already sent (`LARP_TEXTURES_ON_COPY_QUEUE`, on
//! unless `0`).
//!
//! A copy from upload memory into a texture is made on the graphics queue, between two pieces of
//! its work, as the lists before it may read the texture and those behind it do. The card draws
//! nothing while the bytes cross the bus: 0.26 ms for one picture of a 1080p movie on an RTX 2060,
//! about 1 ms a frame in a game where the title played several. Here the copy queue brings the
//! bytes into a ring in the card's memory while the card is still busy with what it was sent
//! before, and the graphics queue, behind the copy queue's fence, copies from there: 0.08 ms for
//! the same picture. The textures' states, the order of their copies and the bytes are the same.
//!
//! A list with too few bytes to be worth the queues' waiting for each other, and what finds no
//! room in the ring, go as before. The ring is made at its first use and goes when none came for
//! a while.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{D3D12_PLACED_SUBRESOURCE_FOOTPRINT, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use crate::host::{CopyClass, CopyUp, Host};

/// The ring's bytes: the pictures of three 1080p movies in each of the two frames the card may
/// still have before it.
const RING: u64 = 24 << 20;
/// How long the ring stays with nothing put in it, and how long none is tried again where the
/// card had no memory for it.
const IDLE: Duration = Duration::from_secs(20);
/// Where a footprint may start in a buffer (`D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT`).
const PLACE: u64 = 512;

/// Whose uploads a list holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Kind {
    /// Texture objects the title fills: movies' planes, the interface (`Host::object_send`).
    Objects = 0,
    /// Streamed levels (`Host::mips_send`).
    Mips = 1,
}

impl Kind {
    /// The fewest bytes of a list that go by the copy queue. A streamed level or two is not worth
    /// keeping the ring for; a burst of them is.
    fn least(self) -> u64 {
        match self {
            Kind::Objects => 256 << 10,
            Kind::Mips => 1 << 20,
        }
    }
}

/// One texture's upload: the buffer its bytes are in and, per subresource, their footprint there.
pub(crate) struct Upload<'a> {
    pub(crate) buffer: &'a ID3D12Resource,
    pub(crate) copies: &'a [(u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)],
}

/// Where the ring holds an upload's bytes.
pub(crate) struct Carried {
    ring: ID3D12Resource,
    /// The upload's first byte in its own buffer, and the same byte in the ring.
    from: u64,
    at: u64,
}

/// The buffer a list copies `footprint` of `buffer` from, and the footprint there.
pub(crate) fn source<'a>(
    carried: Option<&'a Carried>,
    buffer: &'a ID3D12Resource,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
) -> (&'a ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT) {
    match carried {
        Some(c) => (&c.ring, D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: footprint.Offset - c.from + c.at, ..footprint }),
        None => (buffer, footprint),
    }
}

/// A ring's pieces, each held until its submission has finished.
#[derive(Default)]
struct Space {
    len: u64,
    head: u64,
    /// Submission, first byte and end, oldest first.
    held: VecDeque<(u64, u64, u64)>,
}

impl Space {
    fn new(len: u64) -> Self {
        Self { len, ..Self::default() }
    }

    /// The first byte of `len` bytes for submission `number`, with those up to `finished` over.
    fn take(&mut self, number: u64, finished: u64, len: u64) -> Option<u64> {
        while self.held.front().is_some_and(|piece| piece.0 <= finished) {
            self.held.pop_front();
        }
        let len = len.checked_next_multiple_of(PLACE).filter(|&len| len > 0 && len <= self.len)?;
        let at = match self.held.front() {
            None => 0,
            // Free: from the head to the end, then from the start to the oldest piece.
            Some(&(_, oldest, _)) if self.head > oldest => {
                if self.len - self.head >= len {
                    self.head
                } else if oldest >= len {
                    0
                } else {
                    return None;
                }
            }
            // Free: from the head to the oldest piece (nothing where they meet).
            Some(&(_, oldest, _)) if oldest - self.head >= len => self.head,
            Some(_) => return None,
        };
        self.head = at + len;
        self.held.push_back((number, at, self.head));
        Some(at)
    }
}

struct Ring {
    buffer: ID3D12Resource,
    space: Space,
    used: Instant,
}
// SAFETY: D3D12 resources are free-threaded.
unsafe impl Send for Ring {}

#[derive(Default)]
struct Held {
    ring: Option<Ring>,
    /// When the card last had no memory for the ring.
    refused: Option<Instant>,
}

static HELD: Mutex<Held> = Mutex::new(Held { ring: None, refused: None });

/// Per [`Kind`] since the last line: lists, uploads, bytes, bytes by the copy queue, lists of
/// which some bytes went by it; and the most bytes of one list.
static COUNTS: [[AtomicU64; 6]; 2] = [const { [const { AtomicU64::new(0) }; 6] }; 2];

/// The rows of texels a row of a footprint's bytes holds.
fn rows_in_one(format: DXGI_FORMAT) -> u32 {
    match format.0 {
        // BC1 to BC5, BC6H and BC7.
        70..=84 | 94..=99 => 4,
        _ => 1,
    }
}

/// The bytes of `buffer_len` that `copies` read: from where a footprint may start, to the end of
/// the last row's pitch or of the buffer.
fn span(copies: &[(u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)], buffer_len: u64) -> Option<(u64, u64)> {
    let from = copies.iter().map(|(_, f)| f.Offset).min()?;
    let end = copies
        .iter()
        .map(|(_, f)| {
            let rows = u64::from(f.Footprint.Height.div_ceil(rows_in_one(f.Footprint.Format)));
            f.Offset + u64::from(f.Footprint.RowPitch) * rows * u64::from(f.Footprint.Depth)
        })
        .max()?
        .min(buffer_len);
    let from = from / PLACE * PLACE;
    (end > from).then_some((from, end))
}

/// Submission `number` is about to record a list with `uploads`: the bytes the ring has room for
/// go to the copy queue now, and each such upload is copied from where the answer says
/// ([`source`]), on the graphics queue behind the copy queue ([`Host::behind_carried`]).
/// Called under the submission lock.
pub(crate) fn carry(host: &Host, kind: Kind, number: u64, uploads: &[Upload<'_>]) -> Vec<Option<Carried>> {
    let spans: Vec<Option<(u64, u64)>> = uploads
        .iter()
        // SAFETY: a plain query of a live buffer.
        .map(|u| span(u.copies, unsafe { u.buffer.GetDesc() }.Width))
        .collect();
    let bytes: u64 = spans.iter().flatten().map(|(from, end)| end - from).sum();
    let counts = &COUNTS[kind as usize];
    counts[0].fetch_add(1, Relaxed);
    counts[1].fetch_add(uploads.len() as u64, Relaxed);
    counts[2].fetch_add(bytes, Relaxed);
    counts[5].fetch_max(bytes, Relaxed);
    let mut carried: Vec<Option<Carried>> = uploads.iter().map(|_| None).collect();
    if bytes < kind.least() || !crate::perf_flags::textures_on_copy_queue() {
        return carried;
    }
    let mut copies = Vec::with_capacity(uploads.len());
    {
        let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
        let Some(ring) = made(host, &mut held) else { return carried };
        ring.used = Instant::now();
        let finished = crate::host::finished();
        for ((upload, span), carried) in uploads.iter().zip(spans).zip(&mut carried) {
            let Some((from, end)) = span else { continue };
            let Some(at) = ring.space.take(number, finished, end - from) else { continue };
            copies.push(CopyUp {
                class: CopyClass::Textures,
                to: ring.buffer.clone(),
                from: upload.buffer.clone(),
                offset: from,
                at,
                len: end - from,
                upload_guard: None,
            });
            *carried = Some(Carried { ring: ring.buffer.clone(), from, at });
        }
    }
    if !copies.is_empty() {
        counts[3].fetch_add(copies.iter().map(|c| c.len).sum(), Relaxed);
        counts[4].fetch_add(1, Relaxed);
        host.carry_send(number, &copies);
    }
    carried
}

fn made<'a>(host: &Host, held: &'a mut Held) -> Option<&'a mut Ring> {
    if held.ring.is_none() {
        if held.refused.is_some_and(|at| at.elapsed() < IDLE) {
            return None;
        }
        // (Not where the card is past its budget: the ring would push something else out of it.)
        let buffer = if crate::cardmem::tight_over_budget() {
            None
        } else {
            host.uav_buffer(crate::hostmem::Pool::Copies, RING)
        };
        match buffer {
            Some(buffer) => held.ring = Some(Ring { buffer, space: Space::new(RING), used: Instant::now() }),
            None => {
                held.refused = Some(Instant::now());
                return None;
            }
        }
    }
    held.ring.as_mut()
}

/// Gives the ring's memory back where nothing was put in it for a while, once the submissions
/// started so far have finished (`crate::host::retire`).
pub(crate) fn sweep() {
    let gone = {
        let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
        if held.ring.as_ref().is_some_and(|ring| ring.used.elapsed() >= IDLE) { held.ring.take() } else { None }
    };
    if let Some(ring) = gone {
        crate::host::retire(ring.buffer);
    }
}

/// The line of `crate::minute`: what crossed the bus into textures, per frame.
pub(crate) fn line(frames: f64) -> Option<String> {
    let said: Vec<String> = ["texture objects", "streamed levels"]
        .iter()
        .zip(&COUNTS)
        .filter_map(|(name, counts)| {
            let [lists, uploads, bytes, carried, carrying, most] = std::array::from_fn(|i| counts[i].swap(0, Relaxed) as f64);
            (lists > 0.0).then(|| {
                format!(
                    "{name} {:.1} uploads in {:.1} lists, {:.2} MB ({:.2} MB of {:.1} lists by the copy queue), the most in one \
                     list {:.1} MB",
                    uploads / frames,
                    lists / frames,
                    bytes / 1e6 / frames,
                    carried / 1e6 / frames,
                    carrying / frames,
                    most / 1e6,
                )
            })
        })
        .collect();
    (!said.is_empty()).then(|| format!("  minute, bytes into textures a frame: {}", said.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D12::D3D12_SUBRESOURCE_FOOTPRINT;

    fn footprint(offset: u64, format: i32, [width, height, depth, pitch]: [u32; 4]) -> (u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT) {
        let shape = D3D12_SUBRESOURCE_FOOTPRINT { Format: DXGI_FORMAT(format), Width: width, Height: height, Depth: depth, RowPitch: pitch };
        (0, D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: offset, Footprint: shape })
    }

    #[test]
    fn a_piece_is_given_again_only_once_its_submission_has_finished() {
        let mut space = Space::new(4 * PLACE);
        assert_eq!(space.take(1, 0, 1), Some(0));
        assert_eq!(space.take(1, 0, 2 * PLACE), Some(PLACE));
        assert_eq!(space.take(2, 0, PLACE), Some(3 * PLACE));
        // Full, whatever is asked.
        assert_eq!(space.take(2, 0, 1), None);
        // The first submission's three pieces come back, from the start.
        assert_eq!(space.take(3, 1, 2 * PLACE), Some(0));
        assert_eq!(space.take(3, 1, 2 * PLACE), None);
        assert_eq!(space.take(3, 1, PLACE), Some(2 * PLACE));
        assert_eq!(space.take(3, 1, 1), None);
        // All over: from the start again.
        assert_eq!(space.take(4, 3, 4 * PLACE), Some(0));
        // Nothing, and more than the ring, never fit.
        let mut space = Space::new(4 * PLACE);
        assert_eq!(space.take(1, 0, 0), None);
        assert_eq!(space.take(1, 0, 4 * PLACE + 1), None);
        assert_eq!(space.take(1, 0, u64::MAX), None);
    }

    #[test]
    fn no_two_pieces_held_at_once_share_a_byte() {
        let mut space = Space::new(64 * PLACE);
        let (mut held, mut seed, mut given) = (Vec::<(u64, u64, u64)>::new(), 7u64, 0);
        for number in 1..20_000u64 {
            seed = seed.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
            let finished = number.saturating_sub(1 + (seed >> 60));
            let len = 1 + (seed >> 40) % (20 * PLACE);
            held.retain(|piece| piece.0 > finished);
            let Some(at) = space.take(number, finished, len) else { continue };
            given += 1;
            assert!(at % PLACE == 0 && at + len <= 64 * PLACE);
            assert!(held.iter().all(|&(_, from, end)| at + len <= from || end <= at), "submission {number}");
            held.push((number, at, at + len));
        }
        assert!(given > 5_000, "{given}");
    }

    #[test]
    fn a_span_holds_every_row_its_footprints_read() {
        // R8, 1920x1080: rows of 2048 bytes; the buffer ends with the last row's texels.
        let plane = footprint(1024, 61, [1920, 1080, 1, 2048]);
        assert_eq!(span(&[plane], 1024 + 2048 * 1079 + 1920), Some((1024, 1024 + 2048 * 1079 + 1920)));
        // BC7, 64x64 at 4 rows of texels each, with a level behind it at an odd place.
        let levels = [footprint(4096, 98, [64, 64, 1, 256]), footprint(4096 + 4096 + 16, 98, [32, 32, 1, 256])];
        assert_eq!(span(&levels, 1 << 20), Some((4096, 4096 + 4096 + 16 + 256 * 8)));
        assert_eq!(span(&levels[1..], 1 << 20), Some((4096 + 4096, 4096 + 4096 + 16 + 256 * 8)));
        // Two slices of depth.
        assert_eq!(span(&[footprint(0, 28, [16, 16, 2, 256])], 1 << 20), Some((0, 256 * 32)));
        assert_eq!(span(&[], 1 << 20), None);
    }
}
