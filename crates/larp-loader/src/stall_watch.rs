//! What the game was doing each time it stood still (`LARP_STALL_WATCH=0`
//! leaves it out). Local addition, not of LarpMoreBetter's releases.
//!
//! The log says how long the longest frame of five seconds was, and nothing of
//! why. Here a thread of ours looks twenty times a second at how long ago the
//! last frame was shown, and does nothing more while frames come. Once none has
//! come for [`BASE_MS`] it notes the counts it measures from; at each of
//! [`STAGES`] it writes one message: the PC's memory, what came back from the
//! disk since, and where every thread of ours stands, with Windows' own word
//! for what it waits for. A thread that waits and is in no call to Windows waits
//! for a page that is not in memory ([`Thread::on_a_page`]). As the frame comes at
//! last a line says how long it was.
//!
//! The stacks are taken as `crate::rea_prof` takes them: one thread held at a
//! time, only for as long as its stack is copied, and nothing else done
//! meanwhile that could wait for it.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use larp_core::pcmem::{self, Memory};
use windows_sys::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation};
use windows_sys::Win32::Foundation::{CloseHandle, STATUS_INFO_LENGTH_MISMATCH};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId, OpenThread, SetThreadPriority, THREAD_GET_CONTEXT,
    THREAD_PRIORITY_HIGHEST, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};

use crate::rea_prof::{Resolver, sample_stack, thread_name};

const LOOK_EVERY: Duration = Duration::from_millis(50);
/// No frame for this long: the counts are noted, nothing is written yet.
const BASE_MS: u64 = 120;
/// No frame for this long: a message, one for each of them.
const STAGES: [u64; 6] = [400, 900, 1800, 3500, 7000, 14000];
/// The most messages of one run.
const MOST_MESSAGES: u32 = 200;
/// The most frames of a stack, and the most different stacks of a message.
const FRAMES: usize = 22;
const MOST_STACKS: usize = 48;
const STACK_COPY: usize = 128 * 1024;

static ON: AtomicBool = AtomicBool::new(false);
static START: OnceLock<Instant> = OnceLock::new();
/// When the last frame was shown, in ms since [`START`], and how many were.
static SHOWN_MS: AtomicU64 = AtomicU64::new(0);
static SHOWN: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// The title showed a frame.
pub(crate) fn frame_shown() {
    if ON.load(Relaxed) {
        SHOWN_MS.store(now_ms(), Relaxed);
        SHOWN.fetch_add(1, Relaxed);
    }
}

/// On unless `LARP_STALL_WATCH` says `0`, `off`, `false` or `no`.
fn asked(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

/// Starts the watch, with the title's image at `base`, `size` bytes. `more` gives
/// what else a message says; it is asked last, and may take no lock of ours.
pub fn start_stall_watch(base: usize, size: usize, more: fn() -> String) {
    if !asked(std::env::var("LARP_STALL_WATCH").ok().as_deref()) {
        tracing::info!("stall watch: off (LARP_STALL_WATCH=0)");
        return;
    }
    now_ms();
    match std::thread::Builder::new().name("larp-stall-watch".to_owned()).spawn(move || watch(base, size, more)) {
        Ok(_) => {
            ON.store(true, Relaxed);
            tracing::info!(
                from_ms = STAGES[0],
                "stall watch: the log says what the game stands at when no frame comes for this long (LARP_STALL_WATCH, \
                 default on)"
            );
        }
        Err(e) => tracing::warn!("stall watch: no thread for it: {e}"),
    }
}

/// What a message is measured from.
struct Base {
    memory: Memory,
    own: Own,
}

fn watch(base: usize, size: usize, more: fn() -> String) {
    // SAFETY: this thread's own priority: it sleeps but in a stall, whose busiest threads must not keep it out.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    let mut list = vec![0u64; 1 << 17];
    let mut stacks = None;
    let (mut frame, mut stage, mut messages) = (0, 0, 0);
    let mut from: Option<Base> = None;
    loop {
        std::thread::sleep(LOOK_EVERY);
        let shown = SHOWN.load(Relaxed);
        if shown != frame {
            if stage > 0 && let Some(from) = &from {
                say_over(from, SHOWN_MS.load(Relaxed), &mut list);
            }
            (frame, stage, from) = (shown, 0, None);
        }
        if frame == 0 || messages >= MOST_MESSAGES {
            continue;
        }
        let waited = now_ms().saturating_sub(SHOWN_MS.load(Relaxed));
        if waited < BASE_MS {
            continue;
        }
        let Some(before) = &from else {
            from = own(&mut list).map(|own| Base { memory: pcmem::now().unwrap_or_default(), own });
            STALL_FROM.store(SHOWN_MS.load(Relaxed), Relaxed);
            continue;
        };
        if stage < STAGES.len() && waited >= STAGES[stage] {
            stage += 1;
            messages += 1;
            let Some(now) = own(&mut list) else { continue };
            let stacks = stacks.get_or_insert_with(|| Stacks::new(base, size));
            let text = stacks.message(before, &now, waited);
            // On its own, last: the card's driver may be what everything waits for.
            tracing::info!("{text}");
            tracing::info!("stall watch: {}", more());
            if messages == MOST_MESSAGES {
                tracing::info!("stall watch: {MOST_MESSAGES} messages, no more in this run");
            }
        }
    }
}

/// When the frame before the stall under way was shown ([`SHOWN_MS`] then).
static STALL_FROM: AtomicU64 = AtomicU64::new(0);

fn say_over(from: &Base, shown_ms: u64, list: &mut Vec<u64>) {
    let (memory, own) = (pcmem::now().unwrap_or_default(), own(list));
    let (read, written) = memory.since(&from.memory);
    tracing::info!(
        "stall watch: a frame came after {} ms: {} pages of ours came back from the disk ({} MB read back for the whole \
         PC, {} MB written to the page file), {} MB read by the game; {} MB of memory free",
        shown_ms.saturating_sub(STALL_FROM.load(Relaxed)),
        own.as_ref().map_or(0, |o| o.hard_faults.wrapping_sub(from.own.hard_faults)),
        read >> 20,
        written >> 20,
        own.as_ref().map_or(0, |o| o.read.saturating_sub(from.own.read)) >> 20,
        memory.free >> 20,
    );
}

/// This process as Windows lists it.
#[derive(Debug, Default, PartialEq, Eq)]
struct Own {
    /// Pages it touched that had to be read from the disk, since its start.
    hard_faults: u32,
    /// Its private bytes in memory, and those promised to it.
    resident: u64,
    committed: u64,
    /// Bytes it read by calls (files, not pages).
    read: u64,
    threads: Vec<Thread>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Thread {
    id: u32,
    /// Processor time since its start, in 100 ns.
    cpu: u64,
    switches: u32,
    /// `KTHREAD_STATE` and `KWAIT_REASON`.
    state: u32,
    reason: u32,
}

const WAITING: u32 = 5;
const ON_A_PAGE: &str = "WAITS FOR THE DISK (a page not in memory)";

impl Thread {
    /// Waits for a page to be read from the disk: `PageIn` and `WrPageIn`, or the kernel's own
    /// waits (`Executive` and the memory manager's) out of any call to Windows (`in_a_call`).
    /// Windows 11 says `Executive` for most pages of a file it reads back.
    fn on_a_page(&self, in_a_call: bool) -> bool {
        self.state == WAITING
            && match self.reason {
                2 | 9 | 39 => true,
                0 | 1 | 7 | 8 | 18 | 19 => !in_a_call,
                _ => false,
            }
    }

    /// Waits for work from a queue (`WrQueue`): a pool's idle worker.
    fn idle(&self) -> bool {
        self.state == WAITING && self.reason == 15
    }

    /// Of a thread that waits for no page. The names are `KWAIT_REASON`'s; one that is not here
    /// is said by its number.
    fn word(&self) -> std::borrow::Cow<'static, str> {
        match (self.state, self.reason) {
            (2, _) => "runs",
            (1 | 3 | 7, _) => "ready, no processor free",
            (WAITING, 1 | 8) => "WAITS FOR FREE MEMORY",
            (WAITING, 18 | 19) => "WAITS FOR WINDOWS' MEMORY MANAGER",
            (WAITING, 0 | 7) => "waits in the kernel",
            (WAITING, 4 | 11) => "sleeps",
            (WAITING, 5 | 12) => "suspended",
            (WAITING, 6 | 13) => "waits",
            (WAITING, 15) => "waits for work",
            (WAITING, 27 | 28 | 29 | 34 | 35 | 36) => "waits for a kernel lock",
            (WAITING, 37) => "waits for an address",
            (state, reason) => return format!("state {state}, reason {reason}").into(),
        }
        .into()
    }
}

/// Reads this process and its threads from `SYSTEM_PROCESS_INFORMATION`s (`info`), or `None`
/// where it is not in there. The places are the 64-bit system's, checked against a live list
/// in the tests.
fn read_own(info: &[u8], process: u64) -> Option<Own> {
    let u32_at = |at: usize| Some(u32::from_le_bytes(info.get(at..at + 4)?.try_into().ok()?));
    let u64_at = |at: usize| Some(u64::from_le_bytes(info.get(at..at + 8)?.try_into().ok()?));
    let mut at = 0;
    loop {
        if u64_at(at + 80)? == process {
            let count = u32_at(at + 4)? as usize;
            let threads = (0..count).map_while(|i| {
                let t = at + 256 + 80 * i;
                Some(Thread {
                    id: u64_at(t + 48)? as u32,
                    cpu: u64_at(t)?.wrapping_add(u64_at(t + 8)?),
                    switches: u32_at(t + 64)?,
                    state: u32_at(t + 68)?,
                    reason: u32_at(t + 72)?,
                })
            });
            return Some(Own {
                hard_faults: u32_at(at + 16)?,
                resident: u64_at(at + 8)?,
                committed: u64_at(at + 184)?,
                read: u64_at(at + 232)?,
                threads: threads.collect(),
            });
        }
        match u32_at(at)? as usize {
            0 => return None,
            next => at += next,
        }
    }
}

/// This process and its threads now, read into `list`.
fn own(list: &mut Vec<u64>) -> Option<Own> {
    for _ in 0..4 {
        let mut filled = 0;
        let bytes = list.len() * 8;
        // SAFETY: a query that fills at most the bytes given.
        let status = unsafe {
            NtQuerySystemInformation(SystemProcessInformation, list.as_mut_ptr().cast(), bytes as u32, &mut filled)
        };
        if status == STATUS_INFO_LENGTH_MISMATCH {
            list.resize((filled as usize).max(bytes) / 8 + (1 << 14), 0);
            continue;
        }
        if status != 0 {
            return None;
        }
        // SAFETY: the vector's own bytes, as many as were filled at most.
        let info = unsafe { std::slice::from_raw_parts(list.as_ptr().cast::<u8>(), bytes.min(filled as usize)) };
        // SAFETY: no arguments.
        return read_own(info, u64::from(unsafe { GetCurrentProcessId() }));
    }
    None
}

/// Takes the stacks and names their places.
struct Stacks {
    names: Resolver,
    copy: Vec<u8>,
    frames: Vec<u64>,
}

/// Threads that stand at the same place, for the same reason.
struct Group {
    word: std::borrow::Cow<'static, str>,
    stack: String,
    names: Vec<String>,
    /// Processor time since the count began, of all of them, in 100 ns.
    cpu: u64,
    on_a_page: bool,
}

impl Stacks {
    fn new(base: usize, size: usize) -> Self {
        Self {
            names: Resolver::new(base, size),
            copy: vec![0; STACK_COPY + 4096],
            frames: Vec::with_capacity(crate::crash::MAX_FRAMES),
        }
    }

    fn message(&mut self, from: &Base, now: &Own, waited: u64) -> String {
        self.names.maybe_refresh();
        let memory = pcmem::now().unwrap_or_default();
        let (read, written) = memory.since(&from.memory);
        let before: HashMap<u32, Thread> = from.own.threads.iter().map(|t| (t.id, *t)).collect();
        // SAFETY: no arguments.
        let me = unsafe { GetCurrentThreadId() };
        let mut groups: Vec<Group> = Vec::new();
        let (mut idle, mut on_a_page) = (0, 0);
        for thread in now.threads.iter().filter(|t| t.id != me) {
            let was = before.get(&thread.id);
            let cpu = thread.cpu.saturating_sub(was.map_or(0, |w| w.cpu));
            if thread.idle() && cpu == 0 {
                idle += 1;
                continue;
            }
            let (name, stack, in_a_call) = self.stack(thread.id);
            let page = thread.on_a_page(in_a_call);
            on_a_page += u32::from(page);
            let word = if page { ON_A_PAGE.into() } else { thread.word() };
            match groups.iter_mut().find(|g| g.word == word && g.stack == stack) {
                Some(g) => {
                    g.cpu += cpu;
                    g.names.push(name);
                }
                None => groups.push(Group { word, stack, names: vec![name], cpu, on_a_page: page }),
            }
        }
        groups.sort_by_key(|g| (!g.on_a_page, std::cmp::Reverse(g.cpu)));
        let mut text = String::with_capacity(32 * 1024);
        let _ = write!(
            text,
            "stall watch: no frame for {waited} ms. {} MB of memory free, {} MB promised of {} MB; the game: {} MB in \
             memory, {} MB promised (the overlay's RAM). Since {BASE_MS} ms: {} pages of ours came back from the disk \
             ({} MB read back for the whole PC, {} MB written to the page file), {} MB read by the game. {on_a_page} \
             threads wait for a page now, {idle} for work",
            memory.free >> 20,
            memory.committed >> 20,
            memory.limit >> 20,
            now.resident >> 20,
            now.committed >> 20,
            now.hard_faults.wrapping_sub(from.own.hard_faults),
            read >> 20,
            written >> 20,
            now.read.saturating_sub(from.own.read) >> 20,
        );
        for g in groups.iter().take(MOST_STACKS) {
            let _ = write!(
                text,
                "\n    {}{} | {} | {} ms of processor | {}",
                if g.names.len() > 1 { format!("{}x ", g.names.len()) } else { String::new() },
                some(&g.names),
                g.word,
                g.cpu / 10_000,
                g.stack
            );
        }
        if groups.len() > MOST_STACKS {
            let _ = write!(text, "\n    and {} more", groups.len() - MOST_STACKS);
        }
        text
    }

    /// The thread's name, its stack, the innermost place first, and whether it is in a call to Windows.
    fn stack(&mut self, id: u32) -> (String, String, bool) {
        // SAFETY: a handle to a thread of this process, closed below; none where it ended meanwhile.
        let thread =
            unsafe { OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, 0, id) };
        if thread.is_null() {
            return (format!("T{id}"), "gone".to_owned(), true);
        }
        sample_stack(thread, &mut self.copy, STACK_COPY, FRAMES, &mut self.frames);
        let name = thread_name(thread);
        // SAFETY: the handle opened above.
        unsafe { CloseHandle(thread) };
        let places: Vec<String> = self.frames.iter().map(|&pc| self.names.fmt_pc(pc as usize)).collect();
        let in_a_call = self.frames.first().is_none_or(|&pc| in_a_call(pc as usize));
        (if name.is_empty() { format!("T{id}") } else { name }, places.join(" < "), in_a_call)
    }
}

/// Whether a thread that goes on at `pc` is in a call to Windows: the instruction before is the one
/// that enters it. True where that cannot be read.
fn in_a_call(pc: usize) -> bool {
    let mut before = [0u8; 2];
    // SAFETY: a read of our own memory that fails where there is none.
    let read = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            pc.wrapping_sub(2) as *const _,
            before.as_mut_ptr().cast(),
            before.len(),
            std::ptr::null_mut(),
        )
    };
    read == 0 || matches!(before, [0x0F, 0x05] | [0xCD, 0x2E])
}

/// The first of `names`, each once.
fn some(names: &[String]) -> String {
    let mut said: Vec<&str> = Vec::new();
    for name in names {
        if !said.contains(&name.as_str()) {
            said.push(name);
        }
    }
    let more = said.len().saturating_sub(4);
    said.truncate(4);
    let list = said.join(", ");
    if more > 0 { format!("{list} and {more} more") } else { list }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_on_unless_told_off() {
        for on in [None, Some(""), Some("1"), Some("on")] {
            assert!(asked(on), "{on:?}");
        }
        for off in ["0", "off", " OFF ", "false", "no"] {
            assert!(!asked(Some(off)), "{off}");
        }
    }

    /// The list Windows gives has this process, this thread running in it, and the
    /// figures its documented calls give.
    #[test]
    fn this_process_is_read_from_the_live_list() {
        let (stop, wait) = std::sync::mpsc::channel::<()>();
        let waiter = std::thread::spawn(move || {
            // SAFETY: no arguments.
            let id = unsafe { GetCurrentThreadId() };
            let _ = wait.recv();
            id
        });
        std::thread::sleep(Duration::from_millis(50));
        let mut list = vec![0u64; 16];
        let read = own(&mut list).expect("the list");
        drop(stop);
        let waiter = waiter.join().unwrap();
        // SAFETY: no arguments.
        let me = unsafe { GetCurrentThreadId() };
        let state = |id: u32| read.threads.iter().find(|t| t.id == id).copied().expect("a thread of ours");
        assert_eq!(state(me).word(), "runs");
        assert_eq!(state(waiter).state, WAITING);
        assert!(!state(waiter).on_a_page(true));
        assert!(read.resident > 0 && read.committed > 0 && read.resident < 1 << 34, "{read:?}");
        assert!(list.len() > 16, "the list grew to fit");
    }

    #[test]
    fn a_list_cut_short_or_without_the_process_gives_nothing() {
        let mut info = vec![0u8; 700];
        // One process, 7, of one thread, then another, 9, of none.
        info[0..4].copy_from_slice(&336u32.to_le_bytes());
        info[4..8].copy_from_slice(&1u32.to_le_bytes());
        info[16..20].copy_from_slice(&12u32.to_le_bytes());
        info[80..88].copy_from_slice(&7u64.to_le_bytes());
        info[256 + 48..256 + 56].copy_from_slice(&42u64.to_le_bytes());
        info[256 + 68..256 + 72].copy_from_slice(&5u32.to_le_bytes());
        info[256 + 72..256 + 76].copy_from_slice(&9u32.to_le_bytes());
        info[336 + 80..336 + 88].copy_from_slice(&9u64.to_le_bytes());
        let seven = read_own(&info, 7).unwrap();
        assert_eq!(seven.hard_faults, 12);
        assert_eq!(seven.threads, [Thread { id: 42, cpu: 0, switches: 0, state: 5, reason: 9 }]);
        assert!(seven.threads[0].on_a_page(true));
        let kernel = Thread { reason: 0, ..seven.threads[0] };
        assert!(kernel.on_a_page(false) && !kernel.on_a_page(true));
        assert!(!Thread { reason: 6, ..kernel }.on_a_page(false));
        assert!(!Thread { state: 2, ..kernel }.on_a_page(false));
        assert_eq!(read_own(&info, 9).unwrap().threads, []);
        assert_eq!(read_own(&info, 8), None);
        assert_eq!(read_own(&info[..100], 9), None);
    }

    /// A message of a stall of this test's own: every thread but the watch's, those at the
    /// same place together, none left suspended.
    #[test]
    fn a_message_says_where_the_threads_stand() {
        let (stops, waiters): (Vec<_>, Vec<_>) = (0..3)
            .map(|_| {
                let (stop, wait) = std::sync::mpsc::channel::<()>();
                let run = move || { let _ = wait.recv(); };
                (stop, std::thread::Builder::new().name("stands-here".to_owned()).spawn(run).unwrap())
            })
            .unzip();
        std::thread::sleep(Duration::from_millis(50));
        let watcher = std::thread::spawn(|| {
            let mut list = Vec::from([0u64; 16]);
            let from = Base { memory: pcmem::now().unwrap(), own: own(&mut list).unwrap() };
            let now = own(&mut list).unwrap();
            Stacks::new(0, 0).message(&from, &now, 400)
        });
        let text = watcher.join().unwrap();
        let line = text.lines().find(|l| l.contains("stands-here")).unwrap_or_else(|| panic!("{text}"));
        assert!(line.contains("3x stands-here | waits"), "{line}");
        assert!(line.contains(" < "), "{line}");
        assert!(text.starts_with("stall watch: no frame for 400 ms. "), "{text}");
        drop(stops);
        for waiter in waiters {
            waiter.join().unwrap();
        }
    }

    /// A thread that reads a file of `LARP_TEST_BIG_FILE` through memory, one page of it here and
    /// there, waits for the disk most of the time, and the message says so. By hand: it takes a
    /// file of gigabytes that Windows does not hold in memory.
    #[test]
    #[ignore = "reads a big file of LARP_TEST_BIG_FILE"]
    fn a_thread_on_a_page_of_the_disk_is_said() {
        use windows_sys::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_READ, MapViewOfFile, PAGE_READONLY};
        let path = std::env::var_os("LARP_TEST_BIG_FILE").expect("LARP_TEST_BIG_FILE");
        let file = std::fs::File::open(path).unwrap();
        let bytes = file.metadata().unwrap().len();
        // SAFETY: a read-only view of the file, never unmapped.
        let view = unsafe {
            let mapping = CreateFileMappingW(
                std::os::windows::io::AsRawHandle::as_raw_handle(&file),
                std::ptr::null(),
                PAGE_READONLY,
                0,
                0,
                std::ptr::null(),
            );
            MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0).Value as usize
        };
        assert_ne!(view, 0);
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let reads = std::thread::Builder::new()
            .name("reads-pages".to_owned())
            .spawn({
                let stop = stop.clone();
                move || {
                    let (mut at, mut sum) = (now_ms().wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1, 0u64);
                    while !stop.load(Relaxed) {
                        at = at.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                        // SAFETY: inside the view.
                        sum += u64::from(unsafe { ((view as u64 + (at >> 8) % bytes) as *const u8).read_volatile() });
                    }
                    sum
                }
            })
            .unwrap();
        let mut list = Vec::from([0u64; 1 << 17]);
        let from = Base { memory: pcmem::now().unwrap(), own: own(&mut list).unwrap() };
        let mut stacks = Stacks::new(0, 0);
        let (mut said, mut last) = (0, String::new());
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(20));
            let now = own(&mut list).unwrap();
            let text = stacks.message(&from, &now, 400);
            let line = text.lines().find(|l| l.contains("reads-pages")).unwrap().to_owned();
            said += u32::from(line.contains(ON_A_PAGE));
            last = format!("{}\n{line}", text.lines().next().unwrap());
        }
        stop.store(true, Relaxed);
        reads.join().unwrap();
        println!("{said} of 50 messages say it waits for the disk; the last:\n{last}");
        assert!(said > 25, "{said} of 50");
    }

    /// The whole of it: frames come, stop, and come again.
    #[test]
    fn a_stall_is_seen_and_its_end() {
        assert!(STAGES.is_sorted() && STAGES[0] > BASE_MS);
        let before = SHOWN.load(Relaxed);
        frame_shown();
        assert_eq!(SHOWN.load(Relaxed), before, "nothing is counted while it is off");
        ON.store(true, Relaxed);
        frame_shown();
        ON.store(false, Relaxed);
        assert_eq!(SHOWN.load(Relaxed), before + 1);
        assert!(now_ms().saturating_sub(SHOWN_MS.load(Relaxed)) < 1000);
    }
}
