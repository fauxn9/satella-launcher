//! The big copies back, off the queue the lists run on (`LARP_BACKS_ASIDE`,
//! on unless `=0`). Taken from Bedrock 0.9.1 (`BEDROCK_BACKS_ASIDE`,
//! GPL-3.0-or-later), fitted to this host's line of flights.
//!
//! A texture's copy into its readback buffer crosses the bus on the queue its
//! submission ran on, and that queue does nothing else meanwhile: about 83 us
//! a MiB over PCIe 3.0, for up to 3.4 MB a frame near the sea. With the switch on, that queue copies the textures into
//! memory of the card's own ([`Beside::stage`]; 2 us a texture in a bench),
//! and a copy queue of the layer's takes the bytes down from there, behind
//! the submission's signal and beside what the card does next.
//!
//! **What the title sees stays as it was.**
//! - The bytes: only textures whose rows fill their pitch go this way. A copy
//!   of texels leaves the padding of rows alone, a copy of bytes would not.
//! - The order: a submission lands (its bottom-of-pipe values, its fence
//!   signals) only once its bytes are down ([`landable`]), as it did when they
//!   were part of it.
//! - One buffer's copies: those of the copy queue run in the order they were
//!   sent; one recorded straight into a buffer whose last bytes may still be
//!   on their way down has its queue wait for them ([`after`], [`gate`]).
//!
//! The submitting thread only promises the bytes a value of the copy queue's
//! fence ([`Set::send`]); a thread of this file's sends the copy queue's lists
//! ([`descents`]), for the calls take 46 to 73 us a set in a bench, 301 in one
//! run of six. It waits for nothing but the next promise, so whoever waits for
//! a value waits for work that is on the copy queue or about to be.
//!
//! The driver runs this queue and the uploads' copy queue one at a time (a
//! bench on an RTX 5070 Ti, 621.47). While this one waits for its submission
//! the other goes on; an upload sent while bytes come down waits for them, 0.11
//! ms for 3 MiB, and so does what waits for the upload.
//!
//! The bytes set aside keep their place until the submission has landed
//! ([`Down`]). A submission that finds no room, or has little to copy,
//! copies straight as before; the line ([`line`]) counts both.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, mpsc};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::Kept;
use crate::host::{Host, fail};
use crate::resource::HostTexture;

use crate::perf_flags::BACKS_ASIDE as NAME;

/// Whether sets go this way now.
fn on() -> bool {
    #[cfg(test)]
    match TURNED.load(Relaxed) {
        1 => return false,
        2 => return true,
        _ => {}
    }
    static ON: OnceLock<bool> = OnceLock::new();
    crate::perf_flags::env_bool_default_on(&ON, NAME, "the big copies back taken down by a copy queue of their own")
}

/// A test's own way, in every thread: 1 off, 2 on, 0 as the switch says.
#[cfg(test)]
static TURNED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// A block of the memory set aside; one bit of [`FREE`] each.
const BLOCK: u64 = 256 << 10;
const BYTES: u64 = 64 * BLOCK;
/// What a texture's bytes are placed on in it.
const PLACEMENT: u64 = D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT as u64;
/// A smaller texture's bytes cross the bus about as fast as they are set
/// aside.
const TEXTURE_LEAST: u64 = 64 << 10;
/// A submission with less to copy saves less than the second list costs.
const SET_LEAST: u64 = 512 << 10;

static FREE: AtomicU64 = AtomicU64::new(u64::MAX);

/// Blocks of the memory set aside, free again once dropped.
struct Piece {
    free: &'static AtomicU64,
    blocks: u64,
}

impl Piece {
    /// The number of its first block.
    fn first(&self) -> u32 {
        self.blocks.trailing_zeros()
    }
}

impl Drop for Piece {
    fn drop(&mut self) {
        self.free.fetch_or(self.blocks, std::sync::atomic::Ordering::Release);
    }
}

/// The lowest `n` (1 to 64) free blocks in a row.
fn run(free: u64, n: u32) -> Option<u64> {
    // Bit i stays while blocks i to i + have - 1 are free.
    let (mut starts, mut have) = (free, 1);
    while have < n {
        let step = have.min(n - have);
        starts &= starts >> step;
        have += step;
    }
    (starts != 0).then(|| (u64::MAX >> (64 - n)) << starts.trailing_zeros())
}

/// `n` blocks (1 to 64) in a row of those `free` has a bit for.
fn take_blocks(free: &'static AtomicU64, n: u32) -> Option<Piece> {
    let mut now = free.load(Relaxed);
    loop {
        let blocks = run(now, n)?;
        match free.compare_exchange_weak(now, now & !blocks, std::sync::atomic::Ordering::Acquire, Relaxed) {
            Ok(_) => return Some(Piece { free, blocks }),
            Err(seen) => now = seen,
        }
    }
}

/// Something was sent to the copy queue once: before, no flight waits for it.
static ANY: AtomicBool = AtomicBool::new(false);

/// The copy queue the bytes come down on.
struct Beside {
    queue: ID3D12CommandQueue,
    /// Signalled behind each list, with the value its set was promised.
    fence: ID3D12Fence,
    /// Memory of the card's own, [`BYTES`] of it.
    stage: ID3D12Resource,
    /// The last value promised, and the thread that sends the lists.
    promised: Mutex<(u64, mpsc::Sender<Descent>)>,
}

/// What comes down, from where in the memory set aside.
type Bytes = Vec<(u64, Arc<Kept>)>;

/// A set for the copy queue.
struct Descent {
    down: Arc<Bytes>,
    /// It comes behind this value of a host queue's fence, whose signal is on
    /// that queue.
    behind: (ID3D12Fence, u64),
    /// What the copy queue's fence is signalled with behind it.
    value: u64,
}

static BESIDE: OnceLock<Option<Beside>> = OnceLock::new();

fn beside(host: &Host) -> Option<&'static Beside> {
    BESIDE
        .get_or_init(|| {
            let desc = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_COPY, ..Default::default() };
            // SAFETY: plain creations on the host's device.
            let made = unsafe {
                host.device
                    .CreateCommandQueue::<ID3D12CommandQueue>(&desc)
                    .and_then(|queue| Ok((queue, host.device.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE)?)))
            };
            let stage = host.uav_buffer(crate::hostmem::Pool::ReadBack, BYTES);
            let (sender, descents_to_send) = mpsc::channel();
            let thread =
                std::thread::Builder::new().name("larp-copies-back".into()).spawn(move || descents(descents_to_send));
            tracing::info!(
                on = made.is_ok() && stage.is_some() && thread.is_ok(),
                error = ?made.as_ref().err(),
                "perf: the big copies back come down on a copy queue of their own ({NAME})"
            );
            let ((queue, fence), stage) = made.ok().zip(stage)?;
            thread.ok()?;
            crate::host::name(&stage, || "copies back set aside".into());
            Some(Beside { queue, fence, stage, promised: Mutex::new((0, sender)) })
        })
        .as_ref()
}

/// The copy queue and its memory, ahead of the first submission, where the
/// switch is or may go on.
pub(crate) fn prewarm(host: &Host) {
    if on() {
        beside(host);
    }
}

/// The value the copy queue has reached, 0 while there is none.
fn done() -> u64 {
    // SAFETY: a plain query.
    BESIDE.get().and_then(Option::as_ref).map_or(0, |b| unsafe { b.fence.GetCompletedValue() })
}

// ----- Counts, since the last line -----

/// Submissions, textures and bytes that went this way.
const SETS: usize = 0;
const TEXTURES: usize = 1;
const SET_BYTES: usize = 2;
/// Submissions copied straight: too little to copy, no room, waited for.
const FEW: usize = 3;
const FULL: usize = 4;
const WAITED_FOR: usize = 5;
/// Textures copied straight beside others that were not: small ones, ones
/// whose rows do not fill their pitch.
const SMALL: usize = 6;
const PADDED: usize = 7;
/// Submissions whose straight copies waited for the copy queue.
const GATED: usize = 8;
/// Times the thread that lands waited for this queue alone, and the
/// microseconds.
const LANDINGS: usize = 9;
const LANDING_US: usize = 10;
/// Submissions copied straight because the copy queue or its memory could not
/// be made.
const NO_QUEUE: usize = 11;
/// Microseconds the submitting thread took to promise sets, and the thread
/// that sends them to send them.
const PROMISE_US: usize = 12;
const SEND_US: usize = 13;
const N: usize = 14;

static COUNTS: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];

fn add(i: usize, n: u64) {
    COUNTS[i].fetch_add(n, Relaxed);
}

/// What went this way since the last line, for `crate::minute`.
pub(crate) fn line(frames: f64) -> Option<String> {
    let n = COUNTS.each_ref().map(|c| c.swap(0, Relaxed));
    if n.iter().all(|&n| n == 0) {
        return None;
    }
    let a_frame = |i: usize| n[i] as f64 / frames;
    Some(format!(
        "  minute, copies back set aside on the card and taken down by a copy queue, a frame: {:.2} submissions, {:.2} \
         textures, {:.2} MB; promised in {:.1} us, sent down in {:.1} us on a thread of its own; copied straight: too \
         little {:.2}, no room {:.2}, waited for {:.2}, no such queue {:.2}, small textures {:.2}, padded rows {:.2}; \
         straight copies put behind that queue {}; landings that waited for it {}, {:.1} ms in all",
        a_frame(SETS),
        a_frame(TEXTURES),
        n[SET_BYTES] as f64 / 1e6 / frames,
        a_frame(PROMISE_US),
        a_frame(SEND_US),
        a_frame(FEW),
        a_frame(FULL),
        a_frame(WAITED_FOR),
        a_frame(NO_QUEUE),
        a_frame(SMALL),
        a_frame(PADDED),
        n[GATED],
        n[LANDINGS],
        n[LANDING_US] as f64 / 1000.0,
    ))
}

// ----- A submission's textures -----

type Places = Vec<Option<u64>>;

/// Where the textures of one submission are set aside, from the start of the
/// set, each by its bytes and whether its rows fill their pitch: `None`, it is
/// copied straight. Then the bytes of the set, and how many textures stay out
/// for their size and for their padding.
fn plan(textures: impl Iterator<Item = (u64, bool)>) -> (Places, u64, [u64; 2]) {
    let (mut end, mut out) = (0u64, [0; 2]);
    let places = textures
        .map(|(bytes, whole)| {
            if bytes < TEXTURE_LEAST {
                out[0] += 1;
                return None;
            }
            if !whole {
                out[1] += 1;
                return None;
            }
            let at = end.next_multiple_of(PLACEMENT);
            end = at + bytes;
            Some(at)
        })
        .collect();
    (places, end, out)
}

/// The textures of a submission that are set aside, recorded behind its
/// lists ([`Set::place`]) and to be sent down once it is on its queue
/// ([`Set::send`]).
pub(crate) struct Set {
    beside: &'static Beside,
    blocks: Piece,
    /// By the work's order, from the start of [`Beside::stage`].
    places: Places,
    down: Bytes,
}

/// The set of the submission whose textures to copy are `work`; none where
/// they are all copied straight. `late`: the submission is not waited for.
pub(in crate::copyback) fn set(host: &Host, work: &[(Arc<Kept>, Arc<HostTexture>)], late: bool) -> Option<Box<Set>> {
    if work.is_empty() || crate::perf_flags::m6_de_uma() || !on() {
        return None;
    }
    if !late {
        add(WAITED_FOR, 1);
        return None;
    }
    make(host, work)
}

fn make(host: &Host, work: &[(Arc<Kept>, Arc<HostTexture>)]) -> Option<Box<Set>> {
    let (mut places, bytes, [small, padded]) = plan(work.iter().map(|(k, _)| (k.size, k.whole)));
    if bytes < SET_LEAST {
        add(FEW, 1);
        return None;
    }
    let Some(beside) = beside(host) else {
        add(NO_QUEUE, 1);
        return None;
    };
    let blocks = if bytes <= BYTES { take_blocks(&FREE, bytes.div_ceil(BLOCK) as u32) } else { None };
    let Some(blocks) = blocks else {
        add(FULL, 1);
        return None;
    };
    let start = u64::from(blocks.first()) * BLOCK;
    let mut down = Vec::with_capacity(work.len());
    for (place, (k, _)) in places.iter_mut().zip(work) {
        if let Some(at) = place {
            *at += start;
            down.push((*at, k.clone()));
        }
    }
    add(SETS, 1);
    add(TEXTURES, down.len() as u64);
    add(SET_BYTES, down.iter().map(|(_, k)| k.size).sum());
    add(SMALL, small);
    add(PADDED, padded);
    Some(Box::new(Set { beside, blocks, places, down }))
}

impl Set {
    /// Where the work's texture number `i` is copied, if not straight.
    pub(super) fn place(&self, i: usize) -> Option<(&ID3D12Resource, u64)> {
        Some((&self.beside.stage, self.places[i]?))
    }

    /// Has the bytes sent down, behind `value` of `fence`: the signal behind
    /// the submission that set them aside, on its queue already. Under the
    /// submission lock: the values promised rise with the submissions.
    pub(crate) fn send(self: Box<Self>, fence: &ID3D12Fence, value: u64) -> Box<Down> {
        let Set { beside, blocks, down, .. } = *self;
        let promising = std::time::Instant::now();
        let down = Arc::new(down);
        let mut promised = beside.promised.lock().unwrap_or_else(|e| e.into_inner());
        let (last, sender) = &mut *promised;
        *last += 1;
        let descent = Descent { down: down.clone(), behind: (fence.clone(), value), value: *last };
        let value = *last;
        if sender.send(descent).is_err() {
            fail(format_args!("the thread that sends copies back down has ended"));
        }
        drop(promised);
        ANY.store(true, Relaxed);
        for (_, k) in down.iter() {
            k.aside.store(value, Relaxed);
        }
        add(PROMISE_US, promising.elapsed().as_micros() as u64);
        Box::new(Down { value, _blocks: blocks, _into: down })
    }
}

/// The thread that sends the sets down, in the order they were promised.
fn descents(sets: mpsc::Receiver<Descent>) {
    crate::host::frame_thread();
    // Landings, and at times a queue, wait for what it sends.
    // SAFETY: this thread's own pseudo-handle.
    unsafe {
        use windows::Win32::System::Threading::*;
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
    let mut lists = Lists::default();
    for set in sets {
        let Some(beside) = BESIDE.get().and_then(Option::as_ref) else { return };
        let sending = std::time::Instant::now();
        if let Err(e) = lists.send(beside, set) {
            fail(format_args!("copies back set aside could not be sent down ({e})"));
        }
        add(SEND_US, sending.elapsed().as_micros() as u64);
    }
}

/// The copy queue's lists with their allocators, free from the value on.
#[derive(Default)]
struct Lists(Vec<(u64, ID3D12CommandAllocator, ID3D12GraphicsCommandList)>);

impl Lists {
    fn send(&mut self, beside: &Beside, set: Descent) -> windows::core::Result<()> {
        let Descent { down, behind: (fence, after), value } = set;
        // SAFETY: an allocator is reset only once the card has run its last
        // list. The stage and the buffers are held until the submission has
        // landed ([`Down`]), which is behind this list; the bytes copied lie
        // inside both. Buffers need no barrier: each starts in the common
        // state on this queue.
        unsafe {
            let reached = beside.fence.GetCompletedValue();
            let (allocator, list) = match self.0.iter().position(|(from, ..)| *from <= reached) {
                Some(i) => {
                    let (_, allocator, list) = self.0.swap_remove(i);
                    allocator.Reset()?;
                    list.Reset(&allocator, None)?;
                    (allocator, list)
                }
                None => {
                    let mut device: Option<ID3D12Device> = None;
                    beside.queue.GetDevice(&mut device)?;
                    let device = device.ok_or_else(windows::core::Error::empty)?;
                    let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COPY)?;
                    let list = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COPY, &allocator, None)?;
                    (allocator, list)
                }
            };
            for (at, k) in down.iter() {
                list.CopyBufferRegion(&k.buffer, 0, &beside.stage, *at, k.size);
            }
            // Ahead of the signal: the flight's hold on them is the last.
            drop(down);
            list.Close()?;
            beside.queue.Wait(&fence, after)?;
            beside.queue.ExecuteCommandLists(&[Some(list.cast()?)]);
            beside.queue.Signal(&beside.fence, value)?;
            self.0.push((value, allocator, list));
        }
        Ok(())
    }
}

/// Bytes on their way down, or down: held by their flight until it has
/// landed.
pub(crate) struct Down {
    /// The copy queue's fence reaches it behind them.
    pub(crate) value: u64,
    _blocks: Piece,
    _into: Arc<Bytes>,
}

// ----- The order -----

/// The value of the copy queue's fence that the straight copies of `work`
/// (all but those `set` sets aside) must come behind, 0: none. A buffer's last
/// bytes may still be on their way down when the switch has gone off, or when
/// a submission found no room.
pub(in crate::copyback) fn after(work: &[(Arc<Kept>, Arc<HostTexture>)], set: Option<&Set>) -> u64 {
    if !ANY.load(Relaxed) {
        return 0;
    }
    let straight = work.iter().enumerate().filter(|(i, _)| set.is_none_or(|s| s.places[*i].is_none()));
    let last = straight.map(|(_, (k, _))| k.aside.load(Relaxed)).max().unwrap_or(0);
    if last > done() { last } else { 0 }
}

/// `queue` runs nothing sent to it from here on before the copy queue's
/// fence has reached `value` ([`after`]), whose signal is on that queue or
/// about to be ([`descents`]).
pub(crate) fn gate(queue: &ID3D12CommandQueue, value: u64) {
    let Some(beside) = BESIDE.get().and_then(Option::as_ref) else { return };
    add(GATED, 1);
    // SAFETY: a host queue and a fence of ours.
    if let Err(e) = unsafe { queue.Wait(&beside.fence, value) } {
        fail(format_args!("a host queue could not be told to wait for the copies back set aside ({e})"));
    }
}

/// Of the first `n` things of the line, which their own queues have run, how
/// many can land: everything ahead of the first flight whose bytes are not
/// down. `values` names each one's ([`Down::value`]). With none, the value the
/// first waits for.
pub(crate) fn landable<I: Iterator<Item = Option<u64>>>(n: usize, values: impl FnOnce() -> I) -> (usize, Option<u64>) {
    if n == 0 || !ANY.load(Relaxed) {
        return (n, None);
    }
    landable_at(n, values(), done())
}

fn landable_at(n: usize, values: impl Iterator<Item = Option<u64>>, done: u64) -> (usize, Option<u64>) {
    match values.take(n).enumerate().find_map(|(i, value)| Some((i, value.filter(|&v| v > done)?))) {
        Some((0, value)) => (0, Some(value)),
        Some((i, _)) => (i, None),
        None => (n, None),
    }
}

/// `event` is set once the copy queue's fence has reached `value`.
pub(crate) fn event_at(value: u64, event: windows::Win32::Foundation::HANDLE) -> windows::core::Result<()> {
    let beside = BESIDE.get().and_then(Option::as_ref).ok_or_else(windows::core::Error::empty)?;
    // SAFETY: our fence and the caller's event.
    unsafe { beside.fence.SetEventOnCompletion(value, event) }
}

/// Waits until the copy queue's fence has reached `value`.
#[cfg(test)]
pub(crate) fn wait_down_for_test(value: u64) {
    let started = std::time::Instant::now();
    while done() < value {
        assert!(started.elapsed() < std::time::Duration::from_secs(10), "a test's bytes did not come down");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// The thread that lands waited `us` for [`event_at`].
pub(crate) fn landing_waited(us: u64) {
    add(LANDINGS, 1);
    add(LANDING_US, us);
}

#[cfg(test)]
mod tests;
