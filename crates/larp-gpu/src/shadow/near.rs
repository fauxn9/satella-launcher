//! Bytes the card reads again at every frame, kept in its own memory too.
//!
//! The host copy of title memory outside any buffer is a window the CPU
//! maps. On a card whose memory the CPU does not map whole it stays in the
//! PC's memory, and the card reads it over the bus: right for bytes read
//! once, slow for those a pass reads whole at every frame. The weights of
//! the title's character network are such bytes, 4.3 MB a character: on an
//! RTX 2060 one character took 0.95 ms of the card from there and two to six
//! took 3 to 10 ms, against 0.23 and 0.27 to 0.46 ms from its own memory.
//!
//! [`Near`] is a second copy of such a range, in the card's memory. A pass
//! that reads it says so in its list ([`Near::read_by`]). When the list is
//! submitted, behind the refresh of the host copy that any reader asks for,
//! the bytes that changed there since the card last took them go to the card
//! in the list's prelude: the whole range the first time, and nothing for as
//! long as the title leaves it alone. The pass reads what it would have read
//! in the host copy, at every submission.
//!
//! The host copy itself tells what changed, where title memory is put into it
//! ([`Watched::copying`]), and by its bytes: pages the range shares with
//! something else are copied again whenever that changes. A range shaders
//! write is only right in the host copy: the pass reads that one from then
//! on, and the lists recorded before take the range whole.
//!
//! For the title's graphics lists only: the card's copy is written in the
//! order of their queue, behind the lists that read it.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_BARRIER, D3D12_RESOURCE_BARRIER_TYPE_UAV, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST,
    ID3D12GraphicsCommandList, ID3D12Resource,
};

use super::{PIECE, Shadow, first_difference, joined, last_difference, lock};
use crate::host::{HostList, host, transition};
use crate::hostmem::Pool;

/// Frames with no reader after which the card's memory is given back.
const IDLE_FRAMES: u64 = 300;

/// The card's memory these copies take now, the bytes that went to them and
/// the preludes that took them there.
static KEPT: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// For the memory line: [`KEPT`].
pub(crate) fn figures() -> [u64; 3] {
    KEPT.each_ref().map(|figure| figure.load(Ordering::Relaxed))
}

/// A range of title memory in a host copy, and what changed there since it
/// was last asked.
struct Watch {
    from: usize,
    to: usize,
    changed: Mutex<Vec<(usize, usize)>>,
    /// Shaders were given it to write.
    written: AtomicBool,
}

/// The ranges of a host copy that something watches.
#[derive(Default)]
pub(super) struct Watched {
    any: AtomicBool,
    ranges: Mutex<Vec<Weak<Watch>>>,
}

impl Watched {
    fn watch(&self, (from, to): (usize, usize)) -> Arc<Watch> {
        let watch = Arc::new(Watch { from, to, changed: Mutex::default(), written: AtomicBool::new(false) });
        let mut ranges = lock(&self.ranges);
        ranges.retain(|held| held.strong_count() > 0);
        ranges.push(Arc::downgrade(&watch));
        self.any.store(true, Ordering::Release);
        watch
    }

    fn meeting(&self, from: usize, to: usize) -> Vec<Arc<Watch>> {
        if !self.any.load(Ordering::Acquire) {
            return Vec::new();
        }
        lock(&self.ranges).iter().filter_map(Weak::upgrade).filter(|watch| watch.from < to && from < watch.to).collect()
    }

    /// Runs `copy`, which puts title memory `[from, to)` into the host copy,
    /// where those bytes are at `held`; it is given an offset from there and
    /// a length. The bytes it changes are noted for whoever watches them.
    pub(super) fn copying(&self, from: usize, to: usize, held: *const u8, copy: impl Fn(usize, usize)) {
        let watches = self.meeting(from, to);
        if watches.is_empty() {
            copy(0, to - from);
            return;
        }
        let mut before = vec![0; PIECE.min(to - from)];
        for at in (0..to - from).step_by(PIECE) {
            let bytes = PIECE.min(to - from - at);
            // SAFETY: inside the host copy's mapping, as what `copy` writes.
            let now = || unsafe { std::slice::from_raw_parts(held.add(at), bytes) };
            before[..bytes].copy_from_slice(now());
            copy(at, bytes);
            let Some(first) = first_difference(now(), &before[..bytes]) else { continue };
            let last = last_difference(now(), &before[..bytes]).unwrap_or(first);
            for watch in &watches {
                let changed = ((from + at + first).max(watch.from), (from + at + last + 1).min(watch.to));
                if changed.0 < changed.1 {
                    lock(&watch.changed).push(changed);
                }
            }
        }
    }

    /// Shaders are given title memory `[from, to)` of the host copy to write.
    pub(super) fn written(&self, from: usize, to: usize) {
        for watch in self.meeting(from, to) {
            watch.written.store(true, Ordering::Release);
        }
    }
}

/// A range's copy in the card's memory. In the common state between lists.
pub(crate) struct Kept {
    pub(crate) buffer: ID3D12Resource,
    /// Where it is on the card.
    pub(crate) gpu: u64,
    range: (usize, usize),
    /// The host copy it was last taken from, by its number, and what that one
    /// tells of the range.
    source: Mutex<Option<(u64, Arc<Watch>)>>,
    written: AtomicBool,
}

// SAFETY: a D3D12 buffer may be used from any thread.
unsafe impl Send for Kept {}
// SAFETY: as above.
unsafe impl Sync for Kept {}

impl Kept {
    fn bytes(&self) -> u64 {
        (self.range.1 - self.range.0) as u64
    }

    /// At the submission of a list that reads the range, `copy` being up to
    /// date there: the title addresses whose bytes are to go to the card
    /// before it.
    fn due(&self, copy: &Shadow) -> Vec<(usize, usize)> {
        let mut source = lock(&self.source);
        if let Some((number, watch)) = &*source
            && *number == copy.id
        {
            let changed = joined(std::mem::take(&mut *lock(&watch.changed)));
            if !watch.written.load(Ordering::Acquire) {
                return changed;
            }
            self.written.store(true, Ordering::Release);
        } else {
            *source = Some((copy.id, copy.near.watch(self.range)));
        }
        vec![self.range]
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        KEPT[0].fetch_sub(self.bytes(), Ordering::Relaxed);
    }
}

/// What a list's prelude takes to the card for [`Kept`] ranges it reads.
pub(crate) struct Due {
    kept: Arc<Kept>,
    copy: Arc<Shadow>,
    ranges: Vec<(usize, usize)>,
}

impl Due {
    /// `None` where the card has the bytes already.
    pub(crate) fn of(kept: &Arc<Kept>, copy: &Arc<Shadow>) -> Option<Self> {
        let ranges = kept.due(copy);
        (!ranges.is_empty()).then(|| Self { kept: kept.clone(), copy: copy.clone(), ranges })
    }

    pub(crate) fn copy(&self) -> &Arc<Shadow> {
        &self.copy
    }

    /// Into a list of the layer's own that runs right before the reader's.
    pub(crate) fn record(due: &[Self], list: &ID3D12GraphicsCommandList) {
        KEPT[2].fetch_add(1, Ordering::Relaxed);
        // SAFETY: an open list and live buffers, which the reader's list
        // holds; the ranges lie in both.
        unsafe {
            // Behind the lists that read the card's copies and what shaders
            // wrote to the host copies.
            list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() }]);
            for Self { kept, copy, ranges } in due {
                for &(from, to) in ranges {
                    let (at, bytes) = ((from - kept.range.0) as u64, (to - from) as u64);
                    list.CopyBufferRegion(&kept.buffer, at, &copy.buffer, copy.buffer_offset(from as u64), bytes);
                    KEPT[1].fetch_add(bytes, Ordering::Relaxed);
                }
                list.ResourceBarrier(&[transition(&kept.buffer, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON)]);
            }
        }
    }
}

/// A range of title memory to keep in the card's memory while it is read.
pub(crate) struct Near {
    range: (usize, usize),
    kept: Mutex<Option<Arc<Kept>>>,
    /// The frame of the last reader.
    read: AtomicU64,
    /// Shaders write the range: read in the host copy from now on.
    left: AtomicBool,
}

impl Near {
    pub(crate) fn new(address: u64, bytes: u64) -> Self {
        let from = address as usize;
        Self {
            range: (from, from + bytes as usize),
            kept: Mutex::default(),
            read: AtomicU64::new(0),
            left: AtomicBool::new(false),
        }
    }

    /// `list`, a graphics list of the title's, is about to read the range,
    /// which lies in the host copy `copy` and whose refresh it asked for:
    /// where it finds the bytes in the card's memory. In the common state,
    /// which it is to be left in. `None`: the list is to read `copy`.
    pub(crate) fn read_by(&self, list: &HostList, copy: &Arc<Shadow>) -> Option<Arc<Kept>> {
        if !crate::perf_flags::chargraph_near() || !copy.across_the_bus() || list.is_compute() {
            return None;
        }
        self.read.store(crate::frame::current(), Ordering::Relaxed);
        let kept = self.kept()?;
        list.keep(&kept.buffer);
        list.defer_near(&kept, copy);
        Some(kept)
    }

    fn kept(&self) -> Option<Arc<Kept>> {
        if self.left.load(Ordering::Acquire) {
            return None;
        }
        let mut held = lock(&self.kept);
        if let Some(kept) = &*held {
            if !kept.written.load(Ordering::Acquire) {
                return Some(kept.clone());
            }
            tracing::info!("near: shaders write a range kept in the card's memory, read in the PC's from now on");
            self.left.store(true, Ordering::Release);
            *held = None;
            return None;
        }
        let bytes = (self.range.1 - self.range.0) as u64;
        let room = crate::cardmem::figures_readonly(false).is_none_or(|card| card.used.saturating_add(bytes) <= card.budget);
        let buffer = room.then(|| host()?.uav_buffer(Pool::Copies, bytes)).flatten()?;
        crate::host::name(&buffer, || format!("title memory {:#x}+{bytes:#x}, near the card", self.range.0));
        KEPT[0].fetch_add(bytes, Ordering::Relaxed);
        // SAFETY: a live buffer.
        let gpu = unsafe { buffer.GetGPUVirtualAddress() };
        let kept = Arc::new(Kept { buffer, gpu, range: self.range, source: Mutex::default(), written: AtomicBool::new(false) });
        *held = Some(kept.clone());
        Some(kept)
    }

    /// Once a frame: the card's memory is given back when nothing has read
    /// the range for a while. The next reader takes it again.
    pub(crate) fn rest(&self, frame: u64) {
        if frame.saturating_sub(self.read.load(Ordering::Relaxed)) <= IDLE_FRAMES {
            return;
        }
        let idle = lock(&self.kept).take();
        if let Some(kept) = idle {
            crate::host::retire_release(kept.bytes() as usize, kept);
        }
    }
}

#[cfg(test)]
mod tests;
