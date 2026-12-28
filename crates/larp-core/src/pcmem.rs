//! The PC's memory as Windows counts it: what is free, what is promised, and
//! what comes back from the disk because it was not in memory. Local addition,
//! not of LarpMoreBetter's releases.

/// One look at Windows' counts, for the whole PC. The two counts of pages run
/// since it started and wrap: [`Memory::since`] takes the difference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    /// Bytes a program could have at once, without anything being written out.
    pub free: u64,
    /// Bytes promised to every program (the card's among them: Windows keeps a
    /// place for all that is on the card), and the most it can promise, the
    /// memory and the page file together.
    pub committed: u64,
    pub limit: u64,
    /// Pages read from the disk for a program that touched them, from the page
    /// file or from a file it maps, and pages written to the page file.
    pages_read: u32,
    pages_written: u32,
}

const PAGE: u64 = 4096;

impl Memory {
    /// The bytes read back from the disk and the bytes written to the page file
    /// since `before`.
    pub fn since(&self, before: &Memory) -> (u64, u64) {
        let bytes = |now: u32, then: u32| u64::from(now.wrapping_sub(then)) * PAGE;
        (bytes(self.pages_read, before.pages_read), bytes(self.pages_written, before.pages_written))
    }

    /// `SYSTEM_PERFORMANCE_INFORMATION`, four-byte counts from offset 40 on (the
    /// same places since Windows NT; checked against the system's own counters).
    fn read(info: &[u8]) -> Option<Self> {
        let at = |offset: usize| Some(u32::from_le_bytes(info.get(offset..offset + 4)?.try_into().ok()?));
        Some(Self {
            free: u64::from(at(44)?) * PAGE,
            committed: u64::from(at(48)?) * PAGE,
            limit: u64::from(at(52)?) * PAGE,
            pages_read: at(80)?,
            pages_written: at(96)?,
        })
    }
}

/// The counts now; none where the system does not give them.
#[cfg(windows)]
pub fn now() -> Option<Memory> {
    use windows_sys::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemPerformanceInformation};
    #[repr(C, align(8))]
    struct Info([u8; 1024]);
    let mut info = Info([0; 1024]);
    let mut filled = 0;
    // SAFETY: a query that fills at most the bytes given.
    let status = unsafe {
        NtQuerySystemInformation(SystemPerformanceInformation, (&raw mut info).cast(), info.0.len() as u32, &mut filled)
    };
    if status != 0 {
        return None;
    }
    Memory::read(info.0.get(..filled as usize)?)
}

#[cfg(not(windows))]
pub fn now() -> Option<Memory> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counts_are_read_from_their_places_and_wrap() {
        let mut info = [0u8; 200];
        for (offset, value) in [(44, 256u32), (48, 512), (52, 1024), (80, 3), (96, u32::MAX)] {
            info[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        let memory = Memory::read(&info).unwrap();
        assert_eq!((memory.free, memory.committed, memory.limit), (1 << 20, 2 << 20, 4 << 20));
        let before = Memory { pages_read: u32::MAX, pages_written: u32::MAX - 1, ..memory };
        assert_eq!(memory.since(&before), (4 * PAGE, PAGE));
        assert_eq!(Memory::read(&info[..90]), None);
    }

    /// Against the figures of the documented call.
    #[cfg(windows)]
    #[test]
    fn the_counts_are_the_systems() {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut said = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: a sized structure of ours.
        assert_ne!(unsafe { GlobalMemoryStatusEx(&mut said) }, 0);
        let memory = now().unwrap();
        let near = |a: u64, b: u64| assert!(a.abs_diff(b) < 1 << 30, "{a} and {b}");
        near(memory.free, said.ullAvailPhys);
        near(memory.limit, said.ullTotalPageFile);
        near(memory.limit - memory.committed, said.ullAvailPageFile);
        assert!(memory.free < said.ullTotalPhys);
    }
}
