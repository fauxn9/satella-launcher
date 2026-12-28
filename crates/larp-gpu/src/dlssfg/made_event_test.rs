//! [`super::MadeEvent`] on a real device's fence: the pacer sleeps until the picture is
//! made. (Local addition.)

use super::*;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryThreadCycleTime(thread: windows_sys::Win32::Foundation::HANDLE, cycles: *mut u64) -> i32;
}

/// Processor time this thread has used, in cycles.
fn cycles() -> u64 {
    let mut n = 0;
    // SAFETY: the current thread's own handle.
    unsafe { QueryThreadCycleTime(windows_sys::Win32::System::Threading::GetCurrentThread(), &mut n) };
    n
}

/// Waits `PICTURES` times for a fence set 9 ms later, by `wait`: the share of the time
/// this thread was busy, and how late it knew, in microseconds (median, longest).
fn waits(fence: &ID3D12Fence, first: u64, mut wait: impl FnMut(u64)) -> (f64, u128, u128) {
    const PICTURES: u64 = 60;
    let hz = {
        let (from, at) = (cycles(), Instant::now());
        while at.elapsed() < Duration::from_millis(40) {
            std::hint::spin_loop();
        }
        (cycles() - from) as f64 / at.elapsed().as_secs_f64()
    };
    let (mut late, mut busy, mut took) = (Vec::new(), 0, Duration::ZERO);
    for n in first..first + PICTURES {
        let (from, began) = (cycles(), Instant::now());
        std::thread::scope(|scope| {
            let set = scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(9));
                let at = Instant::now();
                // SAFETY: a live fence.
                unsafe { fence.Signal(n) }.expect("signalled");
                at
            });
            // SAFETY: as above.
            while unsafe { fence.GetCompletedValue() } < n {
                wait(n);
            }
            let known = Instant::now();
            busy += cycles() - from;
            took += began.elapsed();
            late.push(known.saturating_duration_since(set.join().expect("set")).as_micros());
        });
    }
    late.sort_unstable();
    (busy as f64 / hz / took.as_secs_f64(), late[late.len() / 2], late[late.len() - 1])
}

#[test]
#[ignore = "requires a D3D12 device"]
fn the_pacer_sleeps_until_the_picture_is_made() {
    let host = crate::host::host().expect("a D3D12 device");
    // SAFETY: plain creation; the event is kept for the process.
    let (fence, wake) = unsafe {
        let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
        let wake = windows_sys::Win32::System::Threading::CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) as usize;
        (fence, wake)
    };
    let timer = PacerTimer::new().expect("a timer");
    let before = waits(&fence, 1, |_| timer.wait(Instant::now() + MADE_POLL, wake));
    let mut made = MadeEvent::new().expect("an event");
    let after = waits(&fence, 1001, |n| assert!(made.wait(&fence, n, wake), "the fence sets the event"));
    eprintln!("asked over and over: busy {:.1} % of the wait, known {} us late (at most {})", before.0 * 100.0, before.1, before.2);
    eprintln!("told by the card:    busy {:.1} % of the wait, known {} us late (at most {})", after.0 * 100.0, after.1, after.2);
    assert!(after.0 < 0.1, "{after:?}");
    assert!(after.1 <= 500, "{after:?}");
    // Told by its owner that something changed, it does not sleep on.
    // SAFETY: a live event.
    unsafe { windows_sys::Win32::System::Threading::SetEvent(wake as _) };
    let at = Instant::now();
    assert!(made.wait(&fence, 5000, wake));
    assert!(at.elapsed() < Duration::from_millis(3), "{:?}", at.elapsed());
}
