//! Local addition, not of LarpMoreBetter's releases: once a minute, in every build, where the
//! minute's frames spent their time (`LARP_MINUTE_REPORT`, on unless `0`).
//!
//! The frame line says how long the submit thread prepares submissions and how long it waits for
//! the card. This says what for, what the title's other threads do meanwhile, how busy the card is
//! by the driver's own count (the system's runs on for some milliseconds behind each piece of work
//! with hardware scheduling: 80% where a quarter of the time was work, on an RTX 2060), which
//! threads fill a processor, and what the texture objects on the card are. It is for a log read
//! after a game, without a profiled run: sums made where a second or a wait ends, and a thread of
//! its own that asks the rest once in five seconds.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, Once, OnceLock};
use std::time::{Duration, Instant};

/// How often the card's use is asked, how many times a minute, and how many minutes apart the
/// longer lists are.
const LOOK: Duration = Duration::from_secs(5);
const LOOKS: u32 = 12;
const LISTS_EVERY: u32 = 5;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::perf_flags::minute_report() && tracing::enabled!(tracing::Level::INFO))
}

#[derive(Default)]
struct Sum {
    seconds: f64,
    frames: f64,
    preparing_ms: f64,
    waiting_ms: f64,
    draws: f64,
    /// `crate::host`'s `LATE_STATS` and `LATE_WAITED`, by their places.
    settles: [u64; 19],
    waited_us: [u64; 11],
}

static SUM: Mutex<Option<Sum>> = Mutex::new(None);

fn sum(add: impl FnOnce(&mut Sum)) {
    add(SUM.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Sum::default));
}

/// The thread that presents, for the list of threads.
static PRESENTS: AtomicU32 = AtomicU32::new(0);
/// The thread that waited for the card last.
static WAITS: AtomicU32 = AtomicU32::new(0);

/// A second's frames, from the frame line: how many, how long, and per frame the milliseconds
/// preparing submissions, those waiting for the card, and the draws.
pub(crate) fn second(frames: f64, seconds: f64, preparing_ms: f64, waiting_ms: f64, draws: f64) {
    if !on() {
        return;
    }
    PRESENTS.store(this_thread(), Relaxed);
    sum(|s| {
        s.seconds += seconds;
        s.frames += frames;
        s.preparing_ms += preparing_ms * frames;
        s.waiting_ms += waiting_ms * frames;
        s.draws += draws * frames;
    });
    static START: Once = Once::new();
    START.call_once(|| {
        larp_core::phase::keep_minutes();
        if let Err(e) = std::thread::Builder::new().name("larp-minute".into()).spawn(run) {
            tracing::warn!("minute report: none this run, its thread did not start: {e}");
        }
    });
}

/// A second's settles by reason, and what each reason's took (microseconds).
pub(crate) fn settled(settles: &[u64; 19], waited_us: &[u64; 11]) {
    if !on() {
        return;
    }
    sum(|s| {
        s.settles.iter_mut().zip(settles).for_each(|(a, b)| *a += b);
        s.waited_us.iter_mut().zip(waited_us).for_each(|(a, b)| *a += b);
    });
}

/// What a wait for flights was over: what reads or writes, why the card does not do it behind
/// them, and the title memory (address, bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Over {
    pub(crate) what: &'static str,
    pub(crate) why: &'static str,
    pub(crate) at: usize,
    pub(crate) len: usize,
}

#[derive(Default)]
struct Waited {
    times: u64,
    us: u64,
    /// The last place, and how often it was the one before's.
    at: usize,
    again: u64,
}

/// The waits by what and why, and by their bytes rounded up to a power of two.
type Met = HashMap<(&'static str, &'static str, usize), Waited>;
static MET: Mutex<Option<Met>> = Mutex::new(None);

/// Does `wait`, a wait for flights over `over`, and counts it.
pub(crate) fn waited(over: Option<Over>, wait: impl FnOnce()) {
    let Some(Over { what, why, at, len }) = over else { return wait() };
    let since = Instant::now();
    wait();
    let us = since.elapsed().as_micros() as u64;
    WAITS.store(this_thread(), Relaxed);
    let mut met = MET.lock().unwrap_or_else(|e| e.into_inner());
    let met = met.get_or_insert_with(HashMap::new);
    let entry = met.entry((what, why, len.next_power_of_two())).or_default();
    entry.again += u64::from(entry.times > 0 && entry.at == at);
    entry.times += 1;
    entry.us += us;
    entry.at = at;
}

/// A texture object's shape: width, height, depth or slices, levels, format, flags.
pub(crate) type Shape = [u32; 6];
/// The texture objects alive by shape: how many, their bytes, how many were made.
static SHAPES: Mutex<Option<HashMap<Shape, [u64; 3]>>> = Mutex::new(None);

pub(crate) fn texture_made(shape: Shape, bytes: u64) {
    let mut shapes = SHAPES.lock().unwrap_or_else(|e| e.into_inner());
    let entry = shapes.get_or_insert_with(HashMap::new).entry(shape).or_default();
    entry[0] += 1;
    entry[1] += bytes;
    entry[2] += 1;
}

pub(crate) fn texture_gone(shape: Shape, bytes: u64) {
    let mut shapes = SHAPES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(entry) = shapes.as_mut().and_then(|s| s.get_mut(&shape)) {
        entry[0] = entry[0].saturating_sub(1);
        entry[1] = entry[1].saturating_sub(bytes);
    }
}

fn this_thread() -> u32 {
    // SAFETY: a plain query.
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}

fn run() {
    // SAFETY: this thread's own handle.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    let card = Card::open();
    let mut before = Before::now();
    let mut minutes = 0u32;
    loop {
        let (mut busy, mut looks) = ([0u32; 2], 0u32);
        for _ in 0..LOOKS {
            std::thread::sleep(LOOK);
            if let Some([core, memory]) = card.as_ref().and_then(Card::busy) {
                busy = [busy[0] + core, busy[1] + memory];
                looks += 1;
            }
        }
        minutes += 1;
        let sum = SUM.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
        let now = Before::now();
        if sum.frames >= 60.0 {
            let busy = (looks > 0).then(|| busy.map(|b| f64::from(b) / f64::from(looks)));
            for line in lines(&sum, busy, &before, &now) {
                tracing::info!("{line}");
            }
            let title_reads = crate::m6_host::retail::line(sum.frames);
            let aside = crate::copyback::buffers::aside::line(sum.frames);
            for line in [crate::texcarry::line(sum.frames), crate::copyback::line(sum.frames), aside, title_reads].into_iter().flatten() {
                tracing::info!("{line}");
            }
            if minutes % LISTS_EVERY == 1 {
                for line in [met_line(), shapes_line()].into_iter().flatten() {
                    tracing::info!("{line}");
                }
            }
        }
        before = now;
    }
}

/// The counts that only grow, as they stood.
struct Before {
    at: Instant,
    threads: HashMap<u32, u64>,
    stages: ([u64; crate::host::slow_submit::STAGES], u64),
    maps: [u64; 3],
    /// `crate::allocators::take_held`.
    lists: [u64; 3],
    /// `crate::rt::top_levels_so_far`.
    tops: [u64; 4],
    /// `crate::rt::views_so_far`.
    views: [u64; 7],
    phases: larp_core::phase::Minute,
}

impl Before {
    fn now() -> Self {
        Self {
            at: Instant::now(),
            threads: threads(),
            stages: crate::host::slow_submit::sums(),
            maps: crate::sparse::mapped_so_far(),
            lists: crate::allocators::take_held(),
            tops: crate::rt::top_levels_so_far(),
            views: crate::rt::views_so_far(),
            phases: larp_core::phase::take_minute(),
        }
    }
}

const WHYS: [(usize, &str); 8] = [
    (2, "a synchronous submission or present"),
    (3, "a replaced alias pool"),
    (4, "a memory value"),
    (5, "memory changed under shader writes"),
    (6, "memory read"),
    (7, "a step of ours"),
    (8, "lists in the air"),
    (10, "a blocking fence wait"),
];

fn lines(sum: &Sum, busy: Option<[f64; 2]>, before: &Before, now: &Before) -> Vec<String> {
    let per = |v: f64| v / sum.frames;
    let frame = per(sum.seconds * 1000.0);
    let (preparing, waiting) = (per(sum.preparing_ms), per(sum.waiting_ms));
    let mut lines = vec![format!(
        "minute: {:.1} frames a second, {frame:.1} ms each: {preparing:.1} preparing, {waiting:.1} waiting for the card, \
         {:.1} the rest; {:.0} draws; {}",
        sum.frames / sum.seconds.max(0.001),
        frame - preparing - waiting,
        per(sum.draws),
        busy.map_or_else(
            || "the card's use unknown".to_owned(),
            |[core, memory]| format!("the card busy {core:.0}% ({:.1} ms a frame), its memory {memory:.0}%", frame * core / 100.0),
        ),
    )];
    let whys: Vec<String> = WHYS
        .iter()
        .filter(|(why, _)| sum.settles[*why] > 0)
        .map(|&(why, name)| {
            format!("{name} {:.2} ms in {:.2}", per(sum.waited_us[why] as f64 / 1000.0), per(sum.settles[why] as f64))
        })
        .collect();
    lines.push(format!(
        "  minute, waiting for the card a frame, by what for: {}; read by a buffer copy {:.2}, a fill {:.2}, another copy {:.2}; \
         {:.1} submissions sent ahead",
        if whys.is_empty() { "nothing".to_owned() } else { whys.join(", ") },
        per(sum.settles[15] as f64),
        per(sum.settles[16] as f64),
        per(sum.settles[17] as f64),
        per(sum.settles[0] as f64),
    ));
    let submits = now.stages.1.saturating_sub(before.stages.1);
    if submits > 0 {
        let mut spent: Vec<(&str, f64)> = crate::host::slow_submit::NAMES
            .iter()
            .zip(now.stages.0.iter().zip(before.stages.0))
            .map(|(&name, (&now, before))| (name, per(now.saturating_sub(before) as f64 / 1000.0)))
            .filter(|s| s.1 >= 0.005)
            .collect();
        spent.sort_by(|a, b| b.1.total_cmp(&a.1));
        let spent: Vec<String> = spent.iter().map(|(name, ms)| format!("{name} {ms:.2}")).collect();
        lines.push(format!(
            "  minute, {:.1} submissions a frame by stage, ms: {}",
            per(submits as f64),
            spent.join(", ")
        ));
    }
    let p = &now.phases;
    if p.frames > 0 {
        let ms = |us: u64| us as f64 / 1000.0 / p.frames as f64;
        let at = |place: larp_core::phase::Place| place[0] as f64 / 1000.0 / place[1].max(1) as f64;
        lines.push(format!(
            "  minute, the title's threads, ms from the present before: update hands over at {:.1} (tick {:.1} long, sleep {:.1}); \
             render records {:.1} long from {:.1} to {:.1}, posts at {:.1}; submit begins at {:.1}, sends {:.1} submissions from \
             {:.1} to {:.1} ({:.1} in them), presents at {:.1} for {:.1}, frame {:.1}",
            at(p.handed_at),
            ms(p.tick_us),
            ms(p.sleep_us),
            ms(p.record_us),
            at(p.record_from),
            at(p.record_until),
            at(p.posted_at),
            at(p.submit_from),
            p.submissions as f64 / p.frames as f64,
            at(p.first_submission),
            at(p.last_submission),
            ms(p.submissions_us),
            at(p.present_at),
            ms(p.present_us),
            ms(p.frame_us),
        ));
    }
    lines.push(threads_line(before, now));
    let [maps, unmaps, beside] = [0, 1, 2].map(|i| per(now.maps[i].saturating_sub(before.maps[i]) as f64));
    lines.push(format!(
        "  minute, reserved buffers a frame: {maps:.2} chunks mapped, {unmaps:.2} taken out, {beside:.2} of them on the copy queue; command lists: {:.0} opened a frame, \
         {} at once at most with memory of the driver's (about 0.2 MB of RAM each), {} allocators; upload buffers idle: {} MB",
        per(now.lists[0].saturating_sub(before.lists[0]) as f64),
        now.lists[1],
        now.lists[2],
        crate::host::upload_pool_idle() >> 20,
    ));
    let tops: [u64; 4] = std::array::from_fn(|i| now.tops[i].saturating_sub(before.tops[i]));
    if tops[0] + tops[1] > 0 {
        let [refitted, built, count, list] = tops.map(|n| per(n as f64));
        lines.push(format!(
            "  minute, ray tracing's top levels a frame: {refitted:.2} refitted, {built:.2} built in full, of which {count:.2} \
             for another count of objects and {list:.2} for another list of as many"
        ));
    }
    let views: [u64; 7] = std::array::from_fn(|i| now.views[i].saturating_sub(before.views[i]));
    if views.iter().any(|&n| n > 0) {
        let [built, null, named, nowhere, dropped, written, left_out] = views;
        lines.push(format!(
            "  minute, ray tracing's structure views: {built} of a built top level, {named} by the name of one whose first \
             build was not recorded yet ({written} of those had none when sent), {null} null in the title, {nowhere} naming \
             no structure memory; dispatches dropped {dropped}; structures and geometries left out {left_out}"
        ));
    }
    lines
}

fn threads_line(before: &Before, now: &Before) -> String {
    // Hundreds of nanoseconds.
    let wall = now.at.duration_since(before.at).as_nanos().max(1) as f64 / 100.0;
    let mut used: Vec<(u32, f64)> = now
        .threads
        .iter()
        .map(|(&id, &t)| (id, t.saturating_sub(before.threads.get(&id).copied().unwrap_or(0)) as f64 * 100.0 / wall))
        .collect();
    used.sort_by(|a, b| b.1.total_cmp(&a.1));
    let all: f64 = used.iter().map(|u| u.1).sum();
    let (presents, waits) = (PRESENTS.load(Relaxed), WAITS.load(Relaxed));
    let named: Vec<String> = used
        .iter()
        .take(16)
        .filter(|u| u.1 >= 3.0)
        .map(|&(id, share)| {
            let mark = match (id == presents, id == waits) {
                (true, _) => " (presents)",
                (_, true) => " (waits for the card)",
                _ => "",
            };
            format!("{}{mark} {share:.0}", name_of(id))
        })
        .collect();
    format!("  minute, threads, % of a processor: all {all:.0}; {}", named.join(", "))
}

fn met_line() -> Option<String> {
    let met = MET.lock().unwrap_or_else(|e| e.into_inner()).take()?;
    let mut met: Vec<_> = met.into_iter().collect();
    met.sort_by_key(|(_, w)| std::cmp::Reverse(w.us));
    let shown: Vec<String> = met
        .iter()
        .take(24)
        .map(|((what, why, most), w)| {
            let because = if why.is_empty() { String::new() } else { format!(" ({why})") };
            format!(
                "{what}{because}, up to {most:#x} bytes: {} x {:.2} ms, {:.0}% where the one before was, the last at {:#x}",
                w.times,
                w.us as f64 / 1000.0 / w.times.max(1) as f64,
                w.again as f64 * 100.0 / w.times.max(1) as f64,
                w.at,
            )
        })
        .collect();
    Some(format!("  minutes, what waited for work on the card, the longest in all: {}", shown.join("; ")))
}

fn shapes_line() -> Option<String> {
    let mut shapes: Vec<(Shape, [u64; 3])> =
        SHAPES.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.iter().map(|(s, c)| (*s, *c)).filter(|(_, c)| c[0] > 0).collect();
    shapes.sort_by_key(|(_, [_, bytes, _])| std::cmp::Reverse(*bytes));
    let (count, bytes) = shapes.iter().fold((0, 0), |(n, b), (_, c)| (n + c[0], b + c[1]));
    let shown: Vec<String> = shapes
        .iter()
        .take(28)
        .map(|([w, h, d, levels, format, flags], [n, bytes, made])| {
            format!("{w}x{h}x{d} l{levels} f{format} {flags:#x}: {n} = {:.1} MB (made {made})", *bytes as f64 / 1048576.0)
        })
        .collect();
    Some(format!(
        "  minutes, texture objects alive {count} = {:.0} MB in {} shapes, the largest: {}",
        bytes as f64 / 1048576.0,
        shapes.len(),
        shown.join("; ")
    ))
}

/// The processor time of each thread of the process so far, in hundreds of nanoseconds.
fn threads() -> HashMap<u32, u64> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcessId, GetThreadTimes, OpenThread, THREAD_QUERY_LIMITED_INFORMATION,
    };
    let mut times = HashMap::new();
    let whole = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    // SAFETY: plain queries over handles opened and closed here, into values of ours.
    unsafe {
        let process = GetCurrentProcessId();
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if list == INVALID_HANDLE_VALUE {
            return times;
        }
        let mut entry = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..std::mem::zeroed() };
        let mut more = Thread32First(list, &mut entry);
        while more != 0 {
            if entry.th32OwnerProcessID == process {
                let thread = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, entry.th32ThreadID);
                if !thread.is_null() {
                    let [mut made, mut ended, mut kernel, mut user]: [FILETIME; 4] = std::mem::zeroed();
                    if GetThreadTimes(thread, &mut made, &mut ended, &mut kernel, &mut user) != 0 {
                        times.insert(entry.th32ThreadID, whole(kernel) + whole(user));
                    }
                    CloseHandle(thread);
                }
            }
            more = Thread32Next(list, &mut entry);
        }
        CloseHandle(list);
    }
    times
}

fn name_of(thread: u32) -> String {
    let name = crate::stall::name_of(thread);
    if name.is_empty() { format!("#{thread}") } else { name }
}

/// The card's use as its driver counts it.
struct Card {
    gpu: *mut std::ffi::c_void,
    read: unsafe extern "C" fn(*mut std::ffi::c_void, *mut Use) -> i32,
}

/// `NV_GPU_DYNAMIC_PSTATES_INFO_EX`: whether each part's use is known, and its percentage.
#[repr(C)]
struct Use {
    version: u32,
    flags: u32,
    parts: [[u32; 2]; 8],
}

const _: () = assert!(size_of::<Use>() == 72);

impl Card {
    fn open() -> Option<Self> {
        const ENUM_PHYSICAL_GPUS: u32 = 0xe5ac_921f;
        const GET_DYNAMIC_PSTATES_INFO_EX: u32 = 0x60de_d2ed;
        type Enumerate = unsafe extern "C" fn(*mut *mut std::ffi::c_void, *mut u32) -> i32;
        let enumerate = crate::nvapi::query_interface(ENUM_PHYSICAL_GPUS)?;
        let read = crate::nvapi::query_interface(GET_DYNAMIC_PSTATES_INFO_EX)?;
        let (mut gpus, mut count) = ([std::ptr::null_mut(); 64], 0u32);
        // SAFETY: NVIDIA's published signatures; room for the 64 handles the first may write.
        unsafe {
            let enumerate = std::mem::transmute::<*const std::ffi::c_void, Enumerate>(enumerate);
            if enumerate(gpus.as_mut_ptr(), &mut count) != 0 || count == 0 {
                return None;
            }
            Some(Self { gpu: gpus[0], read: std::mem::transmute(read) })
        }
    }

    /// The percentages of the last second or so: the graphics engine, the memory.
    fn busy(&self) -> Option<[u32; 2]> {
        let mut out = Use { version: size_of::<Use>() as u32 | 1 << 16, flags: 0, parts: [[0; 2]; 8] };
        // SAFETY: a handle of the driver's and a structure of the version it names.
        let status = unsafe { (self.read)(self.gpu, &mut out) };
        (status == 0 && out.parts[0][0] & 1 != 0).then(|| [out.parts[0][1], out.parts[1][1]])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minute_says_what_a_frame_was_made_of() {
        let mut sum = Sum { seconds: 60.0, frames: 1800.0, preparing_ms: 10_800.0, waiting_ms: 18_000.0, draws: 5_400_000.0, ..Sum::default() };
        sum.settles[6] = 3600;
        sum.waited_us[6] = 18_000_000;
        sum.settles[15] = 3600;
        let at = Instant::now();
        let phases = larp_core::phase::Minute::default();
        let before = Before { at, threads: [(1, 0), (2, 5)].into(), stages: Default::default(), maps: [0; 3], lists: [0; 3], tops: [10, 5, 1, 1], views: [100, 0, 1, 0, 0, 1, 0], phases };
        let threads = [(1, 300_000_000), (2, 5)].into();
        let mut after =
            Before { at: at + Duration::from_secs(60), threads, stages: Default::default(), maps: [3600, 1800, 1200], lists: [720_000, 900, 60], tops: [3610, 1805, 901, 451], views: [20_100, 0, 3, 0, 0, 2, 0], phases };
        after.stages = ([0; _], 0);
        let said = lines(&sum, Some([70.0, 40.0]), &before, &after);
        assert!(said[0].contains("30.0 frames a second, 33.3 ms each: 6.0 preparing, 10.0 waiting for the card, 17.3 the rest; 3000 draws"), "{}", said[0]);
        assert!(said[0].contains("busy 70% (23.3 ms a frame)"), "{}", said[0]);
        assert!(said[1].contains("memory read 10.00 ms in 2.00;"), "{}", said[1]);
        assert!(said.iter().any(|l| l.contains("all 50;")), "{said:?}");
        assert!(said.iter().any(|l| l.contains("2.00 chunks mapped, 1.00 taken out, 0.67 of them on the copy queue; command lists: 400 opened a frame, 900 at once")), "{said:?}");
        assert!(
            said.iter().any(|l| l.contains(
                "top levels a frame: 2.00 refitted, 1.00 built in full, of which 0.50 for another count of objects and 0.25 for another list of as many"
            )),
            "{said:?}"
        );
        assert!(
            said.iter().any(|l| l.contains(
                "structure views: 20000 of a built top level, 2 by the name of one whose first build was not recorded yet \
                 (1 of those had none when sent), 0 null in the title, 0 naming no structure memory; dispatches dropped 0;"
            )),
            "{said:?}"
        );
    }

    #[test]
    fn waits_are_counted_by_what_and_why() {
        let over = Over { what: "a test's read", why: "", at: 0x1000, len: 300 };
        waited(Some(over), || std::thread::sleep(Duration::from_millis(2)));
        waited(Some(Over { len: 400, ..over }), || ());
        waited(Some(Over { at: 0x2000, ..over }), || ());
        {
            let met = MET.lock().unwrap_or_else(|e| e.into_inner());
            let w = &met.as_ref().unwrap()[&("a test's read", "", 512)];
            assert_eq!((w.times, w.again, w.at), (3, 1, 0x2000));
            assert!(w.us >= 2000);
        }
        assert!(met_line().unwrap().contains("a test's read, up to 0x200 bytes: 3 x "));
    }

    #[test]
    fn texture_objects_are_counted_by_shape_until_they_go() {
        let shape = [12_345, 7, 1, 1, 28, 1];
        texture_made(shape, 100);
        texture_made(shape, 100);
        texture_gone(shape, 100);
        assert_eq!(SHAPES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().unwrap()[&shape], [1, 100, 2]);
        texture_gone(shape, 100);
        texture_gone(shape, 100);
        assert_eq!(SHAPES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().unwrap()[&shape], [0, 0, 2]);
    }

    #[test]
    fn this_process_threads_have_names_and_times() {
        std::thread::Builder::new()
            .name("minute-test".into())
            .spawn(|| {
                let until = Instant::now() + Duration::from_millis(60);
                while Instant::now() < until {
                    std::hint::spin_loop();
                }
                let id = this_thread();
                assert_eq!(name_of(id), "minute-test");
                assert!(threads().contains_key(&id));
            })
            .expect("a thread")
            .join()
            .expect("its checks");
    }

    #[test]
    fn the_card_s_use_is_a_percentage_where_the_driver_tells_it() {
        let Some(card) = Card::open() else {
            eprintln!("skip: no NVIDIA driver");
            return;
        };
        let busy = card.busy().expect("the driver's count");
        assert!(busy.iter().all(|&b| b <= 100), "{busy:?}");
    }
}
