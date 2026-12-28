use std::any::Any;
use std::collections::BTreeSet;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError, Weak};

const CLASS_DWORDS: u32 = larp_shader_abi::pc::PC_CBV_ALIGNMENT_BYTES / 4;
const LIST_DWORDS: u32 = 4096;

#[cfg(test)]
thread_local! {
    pub(crate) static LIVE_READS: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[derive(Default)]
struct Space {
    free: Vec<Vec<u32>>,
    end: u32,
    live: u32,
}

/// The backing buffer for immutable b6 records. A record keeps
/// its DWORDs until its last owner drops it, so whatever command list reads one must own it until it has run.
pub struct PcMaterialRecords {
    card: *mut u32,
    gpu: u64,
    dwords: u32,
    space: Mutex<Space>,
    refused: AtomicU64,
    pages: Option<CardPages>,
    _memory: Box<dyn Any + Send + Sync>,
}

/// The least and the largest page of [`CardPages`], in DWORDs.
pub(crate) const CARD_PAGE_DWORDS: [u32; 2] = [1 << 12, 1 << 18];
const CARD_PAGE_SIZES: usize = (CARD_PAGE_DWORDS[1] / CARD_PAGE_DWORDS[0]).trailing_zeros() as usize + 1;

/// Pages of a power of two DWORDs, halved for smaller ones and joined again with their other half.
struct Blocks {
    free: [BTreeSet<u32>; CARD_PAGE_SIZES],
    live: u32,
    peak: u32,
    taken: u64,
}

impl Blocks {
    fn over(dwords: u32) -> Self {
        let mut free = [const { BTreeSet::new() }; CARD_PAGE_SIZES];
        free[CARD_PAGE_SIZES - 1] = (0..dwords / CARD_PAGE_DWORDS[1]).map(|at| at * CARD_PAGE_DWORDS[1]).collect();
        Self { free, live: 0, peak: 0, taken: 0 }
    }

    /// The least size that holds `dwords`; past the largest there is none.
    fn size_of(dwords: u32) -> usize {
        dwords.div_ceil(CARD_PAGE_DWORDS[0]).max(1).next_power_of_two().trailing_zeros() as usize
    }

    fn take(&mut self, size: usize) -> Option<u32> {
        let from = (size..CARD_PAGE_SIZES).find(|&from| !self.free[from].is_empty())?;
        let at = self.free[from].pop_first()?;
        for half in size..from {
            self.free[half].insert(at + (CARD_PAGE_DWORDS[0] << half));
        }
        self.live += CARD_PAGE_DWORDS[0] << size;
        self.peak = self.peak.max(self.live);
        self.taken += 1;
        Some(at)
    }

    fn give(&mut self, mut at: u32, mut size: usize) {
        self.live -= CARD_PAGE_DWORDS[0] << size;
        while size + 1 < CARD_PAGE_SIZES && self.free[size].remove(&(at ^ CARD_PAGE_DWORDS[0] << size)) {
            at &= !(CARD_PAGE_DWORDS[0] << size);
            size += 1;
        }
        self.free[size].insert(at);
    }

    /// [`Self::give`] for `dwords` from `at` on, any number of least pages.
    fn give_all(&mut self, mut at: u32, dwords: u32) {
        let least = CARD_PAGE_DWORDS[0];
        debug_assert!(at.is_multiple_of(least) && dwords.is_multiple_of(least));
        let mut left = dwords / least;
        while left != 0 {
            let size = (at / least).trailing_zeros().min(left.ilog2()).min(CARD_PAGE_SIZES as u32 - 1);
            self.give(at, size as usize);
            at += least << size;
            left -= 1 << size;
        }
    }
}

/// Room for lists' own pages in the card's memory, on a host whose records are in the PC's
/// (`crate::host::Host::window_mapped_buffer`): shaders read those pages at every draw and dispatch. Its DWORDs count
/// on from the records' last, so one number names any record.
struct CardPages {
    card: *mut u32,
    gpu: u64,
    dwords: u32,
    blocks: Mutex<Blocks>,
    refused: AtomicU64,
    /// DWORDs that lists gave back once recorded ([`RecordRoom::keep`]).
    unused: AtomicU64,
    open: AtomicBool,
    _memory: Box<dyn Any + Send + Sync>,
}

impl CardPages {
    fn blocks(&self) -> MutexGuard<'_, Blocks> {
        self.blocks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// (A quarter of what is free at most: a list asks for what one before it wrote, holds all of it until it is
    /// recorded, and gets another page when it runs out.)
    fn take(&self, wanted: u32, least: u32) -> Option<(u32, u32)> {
        let least = Blocks::size_of(least);
        let mut blocks = self.blocks();
        let share = ((self.dwords - blocks.live) / 4 / CARD_PAGE_DWORDS[0]).max(1).ilog2() as usize;
        let wanted = Blocks::size_of(wanted).min(share).clamp(least, CARD_PAGE_SIZES.max(least + 1) - 1);
        let taken = (least..=wanted).rev().find_map(|size| Some((blocks.take(size)?, CARD_PAGE_DWORDS[0] << size)));
        drop(blocks);
        if taken.is_none() {
            self.refused.fetch_add(1, Ordering::Relaxed);
        }
        taken
    }
}

unsafe impl Send for PcMaterialRecords {}
unsafe impl Sync for PcMaterialRecords {}

impl PcMaterialRecords {
    /// Records in the `dwords` DWORDs at `card`, which `memory` keeps mapped.
    ///
    /// # Safety
    /// `card` is valid for writes of `dwords` DWORDs while `memory` lives, and nothing else writes them.
    pub unsafe fn over(card: *mut u32, dwords: u32, memory: Box<dyn Any + Send + Sync>) -> Arc<Self> {
        unsafe { Self::over_card(card, 0, dwords, memory) }
    }

    pub(crate) unsafe fn over_card(
        card: *mut u32, gpu: u64, dwords: u32, memory: Box<dyn Any + Send + Sync>,
    ) -> Arc<Self> {
        let space = Mutex::new(Space { end: CLASS_DWORDS, ..Space::default() });
        Arc::new(Self { card, gpu, dwords, space, refused: AtomicU64::new(0), pages: None, _memory: memory })
    }

    /// Has [`Self::reserve_card_page`] give pages of the `dwords` DWORDs at `card`, which `memory` keeps mapped, once
    /// they are open ([`Self::open_card_pages`]).
    ///
    /// # Safety
    /// As [`Self::over`].
    pub(crate) unsafe fn add_card_pages(&mut self, card: *mut u32, gpu: u64, dwords: u32, memory: Box<dyn Any + Send + Sync>) {
        assert!(dwords.is_multiple_of(CARD_PAGE_DWORDS[1]) && self.dwords.checked_add(dwords).is_some());
        let blocks = Mutex::new(Blocks::over(dwords));
        let (refused, unused, open) = (AtomicU64::new(0), AtomicU64::new(0), AtomicBool::new(false));
        self.pages = Some(CardPages { card, gpu, dwords, blocks, refused, unused, open, _memory: memory });
    }

    pub(crate) fn open_card_pages(&self) {
        if let Some(pages) = &self.pages {
            pages.open.store(true, Ordering::Release);
        }
    }

    fn card_pages(&self) -> Option<&CardPages> {
        self.pages.as_ref().filter(|pages| pages.open.load(Ordering::Acquire))
    }

    pub(crate) fn has_card_pages(&self) -> bool {
        self.card_pages().is_some()
    }

    /// The DWORD that shaders read at `gpu`.
    pub(crate) fn dword_of(&self, gpu: u64) -> Option<u32> {
        let within = |base: u64, dwords: u32| {
            let past = gpu.checked_sub(base).filter(|past| base != 0 && past.is_multiple_of(4))? / 4;
            u32::try_from(past).ok().filter(|dword| *dword < dwords)
        };
        within(self.gpu, self.dwords).or_else(|| {
            let pages = self.card_pages()?;
            Some(self.dwords + within(pages.gpu, pages.dwords)?)
        })
    }

    /// Where shaders read `dword`.
    pub(crate) fn address_of(&self, dword: u32) -> u64 {
        match (dword.checked_sub(self.dwords), &self.pages) {
            (Some(past), Some(pages)) => pages.gpu + u64::from(past) * 4,
            _ => self.gpu + u64::from(dword) * 4,
        }
    }

    /// Where the CPU writes `len` DWORDs from `dword` on.
    fn place(&self, dword: u32, len: usize) -> *mut u32 {
        let (card, first, dwords) = match &self.pages {
            Some(pages) if dword >= self.dwords => (pages.card, self.dwords, pages.dwords),
            _ => (self.card, 0, self.dwords),
        };
        assert!(u64::from(dword - first) + len as u64 <= u64::from(dwords));
        unsafe { card.add((dword - first) as usize) }
    }

    fn space(&self) -> MutexGuard<'_, Space> {
        self.space.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn class_of(len: usize) -> (usize, u32) {
        let class = len.div_ceil(CLASS_DWORDS as usize).max(1);
        (class, class as u32 * CLASS_DWORDS)
    }

    fn room(self: &Arc<Self>, len: usize) -> Option<Arc<RecordRoom>> {
        self.room_within(len, self.dwords, false)
    }

    fn room_within(self: &Arc<Self>, len: usize, most: u32, larger: bool) -> Option<Arc<RecordRoom>> {
        let room = self.free_room(len, most, larger);
        if room.is_none() {
            self.refuse(len, most);
        }
        room
    }

    #[cold]
    fn refuse(&self, len: usize, most: u32) {
        static TOLD: Once = Once::new();
        self.refused.fetch_add(1, Ordering::Relaxed);
        TOLD.call_once(|| {
            let (high_water, live) = self.usage_bytes();
            tracing::warn!(
                asked_bytes = len * 4,
                share_mib = to_mib(u64::from(most) * 4),
                pc_records_live_mib = to_mib(live),
                pc_records_peak_mib = to_mib(high_water),
                pc_records_cap_mib = to_mib(self.capacity_bytes()),
                "pc material records: no room left, larger with LARP_PC_RECORD_MIB (later refusals are only counted)"
            );
        });
    }

    fn free_room(self: &Arc<Self>, len: usize, most: u32, larger: bool) -> Option<Arc<RecordRoom>> {
        let (class, mut dwords) = Self::class_of(len);
        let mut space = self.space();
        let reused = space.free.get_mut(class).and_then(Vec::pop);
        let dword = match reused {
            Some(dword) => dword,
            None => {
                let dword = space.end;
                match dword.checked_add(dwords).filter(|end| *end <= most) {
                    Some(end) => {
                        space.end = end;
                        dword
                    }
                    None if larger => {
                        let (above, free) = space.free.iter_mut().enumerate().skip(class).find(|(_, free)| !free.is_empty())?;
                        dwords = above as u32 * CLASS_DWORDS;
                        free.pop()?
                    }
                    None => return None,
                }
            }
        };
        space.live += dwords;
        drop(space);
        Some(Arc::new(RecordRoom { records: Arc::clone(self), dword, dwords: AtomicU32::new(dwords) }))
    }

    pub(crate) fn reserve_list(self: &Arc<Self>, dwords: u32) -> Option<(Arc<RecordRoom>, super::emit::EmitPage)> {
        let room = self.room_within(dwords as usize, self.dwords / 4 * 3, true)?;
        let card = std::ptr::NonNull::new(self.card)?;
        let page = unsafe { super::emit::EmitPage::over(card, self.gpu, room.dword, room.dwords()) };
        Some((room, page))
    }

    /// A page of `wanted` DWORDs for one list in the card's memory, or the largest there is that holds `least`.
    pub(crate) fn reserve_card_page(
        self: &Arc<Self>, wanted: u32, least: u32,
    ) -> Option<(Arc<RecordRoom>, super::emit::EmitPage)> {
        let pages = self.card_pages()?;
        let card = std::ptr::NonNull::new(pages.card)?;
        let (at, dwords) = pages.take(wanted, least)?;
        let dword = self.dwords + at;
        let page = unsafe { super::emit::EmitPage::from_base(card, pages.gpu, self.dwords, dword, dwords) };
        Some((Arc::new(RecordRoom { records: Arc::clone(self), dword, dwords: AtomicU32::new(dwords) }), page))
    }

    /// Writes `words` as a new record; `None` when the buffer has no room for it.
    pub fn publish(self: &Arc<Self>, words: Box<[u32]>) -> Option<Arc<PcMaterialRecord>> {
        let room = self.room(words.len())?;
        Some(room.write(room.dword, words))
    }

    pub(crate) fn live_words_at(&self, dword: u32, len: usize) -> Box<[u32]> {
        let from = self.place(dword, len);
        #[cfg(test)]
        LIVE_READS.with_borrow_mut(|read| read.push(dword));
        (0..len).map(|at| unsafe { from.add(at).read_volatile() }).collect()
    }

    /// DWORDs set aside for live records: their padding and the rest of the rooms they lie in included.
    pub fn live_dwords(&self) -> u32 {
        self.space().live + self.pages.as_ref().map_or(0, |pages| pages.blocks().live)
    }

    pub(crate) fn capacity_bytes(&self) -> u64 {
        u64::from(self.dwords) * 4
    }

    pub fn usage_bytes(&self) -> (u64, u64) {
        let space = self.space();
        (u64::from(space.end) * 4, u64::from(space.live) * 4)
    }

    #[cfg(all(test, feature = "runtime-shader-compiler"))]
    pub(crate) fn test_flip(&self, dword: u32) {
        let at = self.place(dword, 1);
        unsafe { at.write_volatile(!at.read_volatile()) };
    }

    #[cfg(test)]
    pub(crate) fn hold_space(&self) -> impl Sized + '_ {
        self.space()
    }
}

impl fmt::Debug for PcMaterialRecords {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PcMaterialRecords").field("dwords", &self.dwords).field("live", &self.live_dwords()).finish()
    }
}

static ON_CARD: Mutex<Vec<Weak<PcMaterialRecords>>> = Mutex::new(Vec::new());

pub(crate) fn watch_usage(records: &Arc<PcMaterialRecords>) {
    let mut on_card = ON_CARD.lock().unwrap_or_else(PoisonError::into_inner);
    on_card.retain(|known| known.strong_count() != 0);
    on_card.push(Arc::downgrade(records));
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct VramSnapshot {
    pub live: u64,
    pub peak: u64,
    pub cap: u64,
    pub refused: u64,
}

impl VramSnapshot {
    fn of<'a>(buffers: impl IntoIterator<Item = &'a Arc<PcMaterialRecords>>) -> Self {
        buffers.into_iter().fold(Self::default(), |sum, records| {
            let (high_water, live) = records.usage_bytes();
            Self {
                live: sum.live + live,
                peak: sum.peak + high_water,
                cap: sum.cap + records.capacity_bytes(),
                refused: sum.refused + records.refused.load(Ordering::Relaxed),
            }
        })
    }
}

impl fmt::Display for VramSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f, "pc_records_live_mib={:.3} pc_records_peak_mib={:.3} pc_records_cap_mib={:.3} pc_records_refused={}",
            to_mib(self.live), to_mib(self.peak), to_mib(self.cap), self.refused,
        )
    }
}

fn to_mib(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1 << 20)
}

pub(crate) fn vram_snapshot() -> VramSnapshot {
    let alive: Vec<_> =
        ON_CARD.lock().unwrap_or_else(PoisonError::into_inner).iter().filter_map(Weak::upgrade).collect();
    VramSnapshot::of(&alive)
}

pub(crate) fn report_exit() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        tracing::info!("pc material records at exit: {}", vram_snapshot());
        for records in ON_CARD.lock().unwrap_or_else(PoisonError::into_inner).iter().filter_map(Weak::upgrade) {
            let Some(pages) = records.card_pages() else { continue };
            let blocks = pages.blocks();
            tracing::info!(
                live_mib = to_mib(u64::from(blocks.live) * 4),
                peak_mib = to_mib(u64::from(blocks.peak) * 4),
                cap_mib = to_mib(u64::from(pages.dwords) * 4),
                taken = blocks.taken,
                refused = pages.refused.load(Ordering::Relaxed),
                unused_mib = to_mib(pages.unused.load(Ordering::Relaxed) * 4),
                "pc record pages in the card's memory at exit (LARP_CARD_TABLES)"
            );
        }
    });
}

/// DWORDs of the buffer set aside for one record or for one list's, given back when their last owner drops them.
pub struct RecordRoom {
    records: Arc<PcMaterialRecords>,
    dword: u32,
    /// Fewer once [`Self::keep`] gave some back.
    dwords: AtomicU32,
}

impl RecordRoom {
    fn dwords(&self) -> u32 {
        self.dwords.load(Ordering::Relaxed)
    }

    pub(crate) fn contains(&self, dword: u32, len: u32) -> bool {
        dword >= self.dword && u64::from(dword) + u64::from(len) <= u64::from(self.dword) + u64::from(self.dwords())
    }

    /// Gives back what a list's page in the card's memory has past its first `used` DWORDs, by whole least pages, and
    /// answers how many DWORDs the room still has. Nothing may name any of the others, then or later. Only the thread
    /// that records the list calls it, so no two calls meet.
    pub(crate) fn keep(&self, used: u32) -> u32 {
        let held = self.dwords();
        let (Some(at), Some(pages)) = (self.dword.checked_sub(self.records.dwords), &self.records.pages) else { return held };
        let kept = used.next_multiple_of(CARD_PAGE_DWORDS[0]).min(held);
        if kept < held {
            self.dwords.store(kept, Ordering::Relaxed);
            pages.unused.fetch_add(u64::from(held - kept), Ordering::Relaxed);
            pages.blocks().give_all(at + kept, held - kept);
        }
        kept
    }

    fn fill(&self, dword: u32, words: &[u32]) {
        assert!(u32::try_from(words.len()).is_ok_and(|len| self.contains(dword, len)));
        let (_, span) = PcMaterialRecords::class_of(words.len());
        assert!(self.contains(dword, span));
        let to = self.records.place(dword, span as usize);
        for (at, &word) in words.iter().enumerate() {
            unsafe { to.add(at).write_volatile(word) };
        }
        for at in words.len()..span as usize {
            unsafe { to.add(at).write_volatile(0) };
        }
    }

    fn write(self: &Arc<Self>, dword: u32, words: Box<[u32]>) -> Arc<PcMaterialRecord> {
        self.fill(dword, &words);
        Arc::new(PcMaterialRecord { _room: Arc::clone(self), dword, words })
    }
}

impl Drop for RecordRoom {
    fn drop(&mut self) {
        if let Some(at) = self.dword.checked_sub(self.records.dwords)
            && let Some(pages) = &self.records.pages
        {
            pages.blocks().give_all(at, self.dwords());
            return;
        }
        let class = (self.dwords() / CLASS_DWORDS) as usize;
        let mut space = self.records.space();
        if space.free.len() <= class {
            space.free.resize_with(class + 1, Vec::new);
        }
        space.free[class].push(self.dword);
        space.live -= self.dwords();
    }
}

/// The records one command list makes for its own draws, laid end to end in rooms only that list fills, so recording
/// threads meet at the buffer's lock once a room and not once a record.
#[derive(Default)]
pub struct PcListRecords {
    room: Option<Arc<RecordRoom>>,
    next: u32,
}

impl PcListRecords {
    /// The first DWORD of `words` written into the list's room. `own` gets each room the list starts and must keep it
    /// until the list has run.
    pub fn publish_slice(
        &mut self,
        records: &Arc<PcMaterialRecords>,
        words: &[u32],
        own: impl FnOnce(Arc<RecordRoom>),
    ) -> Option<u32> {
        let mut apart = None;
        let (room, dword) = self.place(records, words.len(), own, &mut apart)?;
        room.fill(dword, words);
        Some(dword)
    }

    fn place<'a>(
        &'a mut self,
        records: &Arc<PcMaterialRecords>,
        len: usize,
        own: impl FnOnce(Arc<RecordRoom>),
        apart: &'a mut Option<Arc<RecordRoom>>,
    ) -> Option<(&'a Arc<RecordRoom>, u32)> {
        let (_, dwords) = PcMaterialRecords::class_of(len);
        if !self.room.as_ref().is_some_and(|room| self.next + dwords <= room.dword + room.dwords()) {
            let shared = (dwords <= LIST_DWORDS).then(|| records.room(LIST_DWORDS as usize)).flatten();
            let Some(room) = shared else {
                let room = apart.insert(records.room(len)?);
                own(Arc::clone(room));
                return Some((room, room.dword));
            };
            own(Arc::clone(&room));
            self.next = room.dword;
            self.room = Some(room);
        }
        let dword = self.next;
        self.next += dwords;
        Some((self.room.as_ref()?, dword))
    }
}

/// One immutable record of [`PcMaterialRecords`].
pub struct PcMaterialRecord {
    _room: Arc<RecordRoom>,
    dword: u32,
    words: Box<[u32]>,
}

impl PcMaterialRecord {
    /// The record offset in DWORDs from the start of the backing buffer.
    pub fn material_id(&self) -> u32 {
        self.dword
    }

    pub fn words(&self) -> &[u32] {
        &self.words
    }
}

impl PartialEq for PcMaterialRecord {
    fn eq(&self, other: &Self) -> bool {
        self.dword == other.dword && self.words == other.words
    }
}

impl Eq for PcMaterialRecord {}

impl fmt::Debug for PcMaterialRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PcMaterialRecord").field("dword", &self.dword).field("words", &self.words).finish()
    }
}

#[cfg(test)]
mod usage_tests {
    use super::*;

    fn buffer(dwords: u32) -> Arc<PcMaterialRecords> {
        let mut memory = vec![0u32; dwords as usize];
        unsafe { PcMaterialRecords::over(memory.as_mut_ptr(), dwords, Box::new(memory)) }
    }

    #[test]
    fn usage_is_the_high_water_mark_and_what_is_live() {
        let records = buffer(8 * CLASS_DWORDS);
        let class = u64::from(CLASS_DWORDS) * 4;
        assert_eq!((records.usage_bytes(), records.capacity_bytes()), ((class, 0), 8 * class));
        let one = records.publish(Box::new([1])).unwrap();
        let two = records.publish(vec![2; CLASS_DWORDS as usize + 1].into()).unwrap();
        assert_eq!(records.usage_bytes(), (4 * class, 3 * class));
        drop(two);
        assert_eq!(records.usage_bytes(), (4 * class, class), "the high water mark stays");
        drop(one);
        assert_eq!(records.usage_bytes(), (4 * class, 0));
        let again = records.publish(Box::new([3])).unwrap();
        assert_eq!(records.usage_bytes(), (4 * class, class), "a room given back is used first");
        drop(again);
    }

    const LEAST: u32 = CARD_PAGE_DWORDS[0];
    const MOST: u32 = CARD_PAGE_DWORDS[1];
    const OWN: u64 = 0x10_0000;
    const CARD: u64 = 0x20_0000_0000;

    fn with_card_pages(blocks: u32) -> Arc<PcMaterialRecords> {
        let (mut own, mut card) = (vec![0u32; 1024], vec![!0u32; (blocks * MOST) as usize]);
        let (own_at, card_at) = (own.as_mut_ptr(), card.as_mut_ptr());
        let mut records = unsafe { PcMaterialRecords::over_card(own_at, OWN, 1024, Box::new(own)) };
        unsafe { Arc::get_mut(&mut records).unwrap().add_card_pages(card_at, CARD, blocks * MOST, Box::new(card)) };
        records
    }

    #[test]
    fn card_pages_count_on_from_the_records_and_are_joined_again() {
        let records = with_card_pages(2);
        assert!(records.reserve_card_page(LEAST, 1).is_none() && !records.has_card_pages(), "closed until shaders see them");
        assert_eq!(records.dword_of(CARD), None);
        records.open_card_pages();
        let (room, mut page) = records.reserve_card_page(LEAST, 1).unwrap();
        assert_eq!((page.left(), records.live_dwords()), (LEAST, LEAST));
        let first = page.take_cbv(64).unwrap();
        let (dword, gpu) = page.take_cbv(3).unwrap();
        assert_eq!((first, (dword, gpu)), ((1024, CARD), (1024 + 64, CARD + 256)));
        unsafe { page.fill_cbv(dword, [7u32, 8, 9].as_ptr().cast(), 12, 3) };
        assert_eq!(records.live_words_at(dword, 4)[..], [7, 8, 9, 0]);
        assert_eq!((records.dword_of(gpu), records.address_of(dword)), (Some(dword), gpu));
        assert_eq!((records.dword_of(OWN + 8), records.address_of(2)), (Some(2), OWN + 8));
        assert_eq!(records.dword_of(CARD + u64::from(2 * MOST) * 4), None);
        assert!(room.contains(dword, 64) && !room.contains(dword - 1024, 1), "no page holds the records' own");

        let share = records.reserve_card_page(MOST, 1).unwrap();
        assert_eq!(share.1.left(), MOST / 4, "a quarter of what is free at most: 2 pages less a small one");
        drop(share);
        let whole = records.reserve_card_page(MOST, MOST).unwrap();
        assert_eq!(whole.1.left(), MOST);
        let half = records.reserve_card_page(MOST, MOST / 4 + 1).unwrap();
        assert_eq!(half.1.left(), MOST / 2, "the least that holds it, whatever the share");
        assert!(records.reserve_card_page(MOST, MOST).is_none() && records.reserve_card_page(1, MOST + 1).is_none());
        assert_eq!(records.pages.as_ref().unwrap().refused.load(Ordering::Relaxed), 2);
        drop((room, whole, half));
        assert_eq!(records.live_dwords(), 0);
        let joined = [(); 2].map(|()| records.reserve_card_page(MOST, MOST).expect("halves join again").0);
        assert!(records.reserve_card_page(1, 1).is_none());
        drop(joined);
        assert_eq!(records.usage_bytes().1, 0, "none of it was the records' own room");
    }

    #[test]
    fn card_pages_never_meet_and_all_come_back() {
        let records = with_card_pages(3);
        records.open_card_pages();
        let mut held: Vec<Arc<RecordRoom>> = Vec::new();
        let mut state = 0x2545_f491u32;
        for _ in 0..6000 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            if state % 5 < 2 && !held.is_empty() {
                held.swap_remove(state as usize / 8 % held.len());
            } else if state % 5 == 2 && !held.is_empty() {
                let room = &held[state as usize / 8 % held.len()];
                let (before, used) = (room.dwords(), (state >> 4) % (MOST + 1));
                let kept = room.keep(used);
                assert_eq!((kept, room.dwords()), (used.next_multiple_of(LEAST).min(before), kept));
            } else if let Some((room, _)) = records.reserve_card_page(LEAST << (state >> 8) % 7, 1 + state % LEAST) {
                let (from, to) = (room.dword, room.dword + room.dwords());
                assert!(from >= 1024 && to <= 1024 + 3 * MOST && (from - 1024).is_multiple_of(room.dwords()));
                let apart = |other: &Arc<RecordRoom>| to <= other.dword || other.dword + other.dwords() <= from;
                assert!(held.iter().filter(|other| other.dwords() != 0).all(apart));
                held.push(room);
            }
            assert_eq!(records.live_dwords(), held.iter().map(|room| room.dwords()).sum::<u32>());
        }
        held.clear();
        let all = [(); 3].map(|()| records.reserve_card_page(MOST, MOST).expect("every page came back whole"));
        assert_eq!((records.live_dwords(), all.len()), (3 * MOST, 3));
    }

    #[test]
    fn every_refusal_of_a_full_buffer_is_counted_and_shown() {
        let (small, large) = (buffer(3 * CLASS_DWORDS), buffer(1 << 18));
        let held: Vec<_> = (0..2).map(|at| small.publish(Box::new([at])).unwrap()).collect();
        assert_eq!(VramSnapshot::of([&small]).refused, 0);
        assert!(small.publish(Box::new([9])).is_none());
        assert!(small.reserve_list(CLASS_DWORDS).is_none());
        let mut list = PcListRecords::default();
        assert_eq!(list.publish_slice(&small, &[1], |_| {}), None);
        let class = u64::from(CLASS_DWORDS) * 4;
        let shown = VramSnapshot::of([&small, &large]);
        assert_eq!(shown, VramSnapshot { live: 2 * class, peak: 4 * class, cap: 3 * class + (1 << 20), refused: 4 });
        drop(held);
        assert!(small.publish(Box::new([9])).is_some());
        assert_eq!(VramSnapshot::of([&small]).refused, 4);
        let line = VramSnapshot { live: 3 << 19, peak: 2 << 20, cap: 64 << 20, refused: 4 }.to_string();
        assert_eq!(line, "pc_records_live_mib=1.500 pc_records_peak_mib=2.000 pc_records_cap_mib=64.000 pc_records_refused=4");
    }
}
