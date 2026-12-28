use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_SOURCE, ID3D12Resource};

use super::super::{LOOSE, WINDOW};
use super::{Due, IDLE_FRAMES, Kept, Near, figures};
use crate::askwhy::{Ask, Who};
use crate::descriptor::host::rig::{in_child, in_child_with};
use crate::host::{Host, HostList, QueueFence, transition};
use crate::hostmem::Pool;
use crate::shadow::Shadow;
use std::sync::Arc;

/// Off every boundary there is, and longer than two pieces.
const SKEW: usize = 0x2_0014;
const BYTES: usize = 0x5_4321;

/// Title memory outside any buffer, a range of it, and the range's copy near the card.
struct Rig {
    host: &'static Host,
    from: usize,
    near: Near,
}

/// Title memory whose writes the system tells (`watched`) or does not.
fn title_memory(watched: bool) -> usize {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
    const MEM_WRITE_WATCH: u32 = 0x0020_0000;
    let kind = MEM_RESERVE | MEM_COMMIT | if watched { MEM_WRITE_WATCH } else { 0 };
    let start = unsafe { VirtualAlloc(std::ptr::null(), 3 * WINDOW as usize, kind, PAGE_READWRITE) } as usize;
    assert_ne!(start, 0);
    start.next_multiple_of(WINDOW as usize)
}

impl Rig {
    fn new(watched: bool) -> Self {
        let start = title_memory(watched);
        for at in (0..2 * WINDOW as usize).step_by(4) {
            let word = (at as u32).wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
            unsafe { ((start + at) as *mut u32).write(word) };
        }
        let from = start + SKEW;
        Self { host: crate::host::host().unwrap(), from, near: Near::new(from as u64, BYTES as u64) }
    }

    fn title(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.from as *const u8, BYTES) }
    }

    /// Changes the byte at `at` from the range's start, which may lie outside it.
    fn change(&self, at: isize) {
        let byte = self.from.wrapping_add_signed(at) as *mut u8;
        unsafe { byte.write_volatile(!byte.read_volatile()) };
    }

    fn copy(&self) -> Arc<Shadow> {
        crate::shadow::find(self.from as u64, BYTES as u64).unwrap()
    }

    /// A closed list that reads the range as a pass does, into the buffer it comes with.
    fn reader(&self) -> (HostList, ID3D12Resource, bool) {
        let read = self.host.read_back_buffer(Pool::ReadBack, BYTES as u64).unwrap();
        let list = self.host.new_list().unwrap();
        let copy = self.copy();
        copy.refresh(&list, self.from as u64, BYTES as u64, Ask::sized(Who::RootSrvSized, BYTES as u64));
        let kept = self.near.read_by(&list, &copy);
        let (buffer, at) = match &kept {
            Some(kept) => (&kept.buffer, 0),
            None => (&copy.buffer, copy.buffer_offset(self.from as u64)),
        };
        unsafe {
            if let Some(kept) = &kept {
                let read = transition(&kept.buffer, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_SOURCE);
                list.list().ResourceBarrier(&[read]);
            }
            list.list().CopyBufferRegion(&read, 0, buffer, at, BYTES as u64);
            if let Some(kept) = &kept {
                let done = transition(&kept.buffer, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON);
                list.list().ResourceBarrier(&[done]);
            }
        }
        list.keep(&read);
        list.mark_work();
        list.close();
        (list, read, kept.is_some())
    }

    /// Until everything sent so far has run.
    fn settle(&self) {
        let done = Arc::new(std::sync::OnceLock::new());
        let signalled = done.clone();
        let list = self.host.new_list().unwrap();
        list.after_signal(move |fence| _ = signalled.set(fence));
        list.mark_work();
        list.close();
        self.host.execute(&[&list]);
        let start = std::time::Instant::now();
        while !done.get().is_some_and(|fence: &QueueFence| fence.is_complete()) {
            assert!(start.elapsed().as_secs() < 60);
            std::thread::yield_now();
        }
    }

    /// Submits a reader now: whether it read near the card, and the bytes and the preludes that took.
    fn read(&self, what: &str) -> (bool, u64, u64) {
        let (list, read, near) = self.reader();
        let [_, bytes, preludes] = figures();
        self.host.execute(&[&list]);
        self.assert_read(&read, what);
        let now = figures();
        (near, now[1] - bytes, now[2] - preludes)
    }

    fn assert_read(&self, read: &ID3D12Resource, what: &str) {
        self.settle();
        let mut from = std::ptr::null_mut();
        unsafe {
            read.Map(0, None, Some(&mut from)).unwrap();
            let got = std::slice::from_raw_parts(from.cast::<u8>(), BYTES);
            let wrong = got.iter().zip(self.title()).position(|(got, want)| got != want);
            read.Unmap(0, None);
            assert_eq!(wrong, None, "{what}");
        }
    }

    fn kept(&self) -> Option<Arc<Kept>> {
        self.near.kept.lock().unwrap().clone()
    }
}

#[test]
fn the_card_reads_the_titles_bytes_and_only_changed_ones_cross_the_bus() {
    if in_child("shadow::near::tests::the_card_reads_the_titles_bytes_and_only_changed_ones_cross_the_bus").is_some() {
        return;
    }
    for watched in [true, false] {
        only_changed_bytes_cross_the_bus(&Rig::new(watched));
    }
}

fn only_changed_bytes_cross_the_bus(rig: &Rig) {
    assert!(rig.copy().across_the_bus(), "a window of title memory the card maps: nothing to test here");
    assert_eq!(rig.read("the first time"), (true, BYTES as u64, 1));
    assert_eq!(rig.read("untouched"), (true, 0, 0));
    rig.change(BYTES as isize / 2);
    assert_eq!(rig.read("one byte"), (true, 1, 1));
    rig.change(-1);
    rig.change(BYTES as isize);
    assert_eq!(rig.read("bytes beside it, in its pages"), (true, 0, 0));
    rig.change(0);
    rig.change(BYTES as isize - 1);
    assert_eq!(rig.read("its two ends"), (true, 2, 1));
    // Recorded before the title writes, submitted after.
    let (list, read, near) = rig.reader();
    rig.change(77);
    rig.host.execute(&[&list]);
    rig.assert_read(&read, "written between the recording and the submission");
    assert!(near);
    // Two readers in a submission, then in two, whichever was recorded first.
    rig.change(99);
    let [first, second, third] = std::array::from_fn(|_| rig.reader());
    let before = figures();
    rig.host.execute(&[&second.0, &first.0]);
    rig.host.execute(&[&third.0]);
    [first, second, third].iter().for_each(|(_, read, _)| rig.assert_read(read, "several readers"));
    let after = figures();
    assert_eq!([after[1] - before[1], after[2] - before[2]], [1, 1]);
}

#[test]
fn a_window_made_again_is_taken_whole_and_an_idle_copy_gives_its_memory_back() {
    if in_child("shadow::near::tests::a_window_made_again_is_taken_whole_and_an_idle_copy_gives_its_memory_back").is_some() {
        return;
    }
    let rig = Rig::new(true);
    assert_eq!(rig.read("the first time"), (true, BYTES as u64, 1));
    let number = rig.copy().id();
    LOOSE.lock().unwrap().clear();
    rig.change(5);
    assert_ne!(rig.copy().id(), number);
    assert_eq!(rig.read("in another window"), (true, BYTES as u64, 1));
    assert_eq!(figures()[0], BYTES as u64);
    let frame = crate::frame::current();
    rig.near.rest(frame + IDLE_FRAMES);
    assert!(rig.kept().is_some());
    rig.near.rest(frame + IDLE_FRAMES + 1);
    assert!(rig.kept().is_none());
    rig.change(6);
    assert_eq!(rig.read("taken again"), (true, BYTES as u64, 1));
}

#[test]
fn a_range_shaders_write_is_read_in_the_host_copy_from_then_on() {
    if in_child("shadow::near::tests::a_range_shaders_write_is_read_in_the_host_copy_from_then_on").is_some() {
        return;
    }
    let rig = Rig::new(true);
    assert_eq!(rig.read("the first time"), (true, BYTES as u64, 1));
    let copy = rig.copy();
    // Beside it: nothing changes.
    copy.near.written(rig.from - 64, rig.from);
    copy.near.written(rig.from + BYTES, rig.from + BYTES + 64);
    assert_eq!(rig.read("shaders write beside it"), (true, 0, 0));
    let (list, read, near) = rig.reader();
    assert!(near);
    copy.near.written(rig.from + BYTES - 1, rig.from + BYTES + 64);
    let kept = rig.kept().unwrap();
    assert_eq!(Due::of(&kept, &copy).map(|due| due.ranges), Some(vec![(rig.from, rig.from + BYTES)]));
    rig.host.execute(&[&list]);
    rig.assert_read(&read, "recorded before shaders wrote it");
    assert_eq!(rig.read("read in the host copy"), (false, 0, 0));
    assert!(rig.kept().is_none());
}

#[test]
fn switched_off_nothing_is_kept_near_the_card() {
    let name = "shadow::near::tests::switched_off_nothing_is_kept_near_the_card";
    if in_child_with(name, &[("LARP_CHARGRAPH_NEAR", "0")]).is_some() {
        return;
    }
    let rig = Rig::new(true);
    assert_eq!(rig.read("in the host copy"), (false, 0, 0));
    assert!(rig.kept().is_none());
    assert_eq!(figures(), [0; 3]);
}
