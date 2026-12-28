//! Top levels that a view names before their first build is recorded.
//!
//! The title records its lists on several threads, so one that traces a top level can be recorded before the one that
//! builds it, and run after it. A top level is built in place at its name, a card address of the title's structure
//! memory, and its instance array has one place from the first ask on ([`super::array_at`]): the reader binds both by
//! that name, never a stand-in, and traces what stands there when the card runs it.
//!
//! Before the first build has run, nothing D3D12 may trace stands there. A submission that holds such a reader, made
//! while no build at the name was submitted, begins with a list of ours that writes a top level with no instances at
//! the name ([`before`], [`write`]): its rays miss, as they do over the console's zeroed memory. The title's builds,
//! submitted with it or after it, come behind that list in the queue's order and write over it.

use super::*;

pub(crate) struct Top {
    name: u64,
    pub(super) block: ID3D12Resource,
    pub(super) span: Option<Arc<Span>>,
    pub(super) array: Option<Arc<Range>>,
    /// Whether the top level with no instances was submitted here.
    stands: AtomicBool,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Top {}
// SAFETY: as above.
unsafe impl Sync for Top {}

/// By name, until a build is recorded there ([`built`]) or the title gives the memory back ([`ended`]).
static TOPS: Mutex<BTreeMap<u64, Arc<Top>>> = Mutex::new(BTreeMap::new());
static WRITTEN: AtomicU64 = AtomicU64::new(0);

fn tops() -> std::sync::MutexGuard<'static, BTreeMap<u64, Arc<Top>>> {
    TOPS.lock().unwrap_or_else(|e| e.into_inner())
}

/// The top level a view names at `name`, where no build is recorded; `None` where the title was given no structure
/// memory, or the host has none for it: no build can stand there either. Called with no lock of this module held (the
/// title's arena entries take one of the title's).
pub(super) fn top(name: u64, ready: &Ready) -> Option<Arc<Top>> {
    if let Some(top) = tops().get(&name) {
        return Some(top.clone());
    }
    let (block, _, sparse) = range_at(name).filter(|place| place.1 >= ready.empty_bytes)?;
    let span = match sparse {
        Some((sparse, at)) => Some(Arc::new(sparse.span(at, ready.empty_bytes)?)),
        None => None,
    };
    let array = array_at(name, 0);
    let top = Arc::new(Top { name, block, span, array, stands: AtomicBool::new(false) });
    Some(tops().entry(name).or_insert(top).clone())
}

/// A build at `name` is recorded: were its structure to go with the memory still the title's, what it left there is no
/// longer the top level of ours.
pub(super) fn built(name: u64) {
    let old = tops().remove(&name);
    crate::host::retire(old);
}

/// The title gives `len` bytes of structure memory at `at` back.
pub(super) fn ended(at: u64, len: u64) {
    let old: Vec<Arc<Top>> = {
        let mut tops = tops();
        let names: Vec<u64> = tops.range(at..at + len.max(1)).map(|(&name, _)| name).collect();
        names.into_iter().filter_map(|name| tops.remove(&name)).collect()
    };
    if !old.is_empty() {
        crate::host::retire(old);
    }
}

/// Of the top levels `named` by the lists of a submission, asked under its lock before any step of it, those where
/// nothing stands: no build there was submitted, and no list of ours wrote one. Each name once.
pub(crate) fn before(mut named: Vec<Arc<Top>>) -> Vec<Arc<Top>> {
    named.sort_unstable_by_key(|top| top.name);
    named.dedup_by_key(|top| top.name);
    let map = map_read();
    named.retain(|top| {
        let built = map
            .as_ref()
            .and_then(|m| m.get(&top.name))
            .is_some_and(|s| s.top && (s.built_before || s.submitted.load(Ordering::Acquire)));
        !built && !top.stands.swap(true, Ordering::AcqRel)
    });
    named
}

/// Writes a top level with no instances at each of `tops`, on an open list of ours that runs before every list that
/// names or builds them.
pub(crate) fn write(tops: &[Arc<Top>], list: &ID3D12GraphicsCommandList) -> windows::core::Result<()> {
    let Some(ready) = made() else { return Ok(()) };
    let l4 = list.cast::<ID3D12GraphicsCommandList4>()?;
    // SAFETY: an open list; the empty top level lives as long as the process, and each name's memory while the
    // submission's lists hold it.
    unsafe {
        l4.ResourceBarrier(&[uav_barrier()]);
        for top in tops {
            l4.CopyRaytracingAccelerationStructure(
                top.name,
                ready.empty_gpu,
                D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE_CLONE,
            );
        }
        l4.ResourceBarrier(&[uav_barrier()]);
    }
    WRITTEN.fetch_add(tops.len() as u64, Ordering::Relaxed);
    Ok(())
}

/// Top levels with no instances written so far ([`write`]).
pub(super) fn written() -> u64 {
    WRITTEN.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OBJECTS: u32 = 40;

    /// The bytes the structure standing at `at` would take serialized, asked where `list` is now: a top level's grow
    /// with its instances.
    fn ask(list: &HostList, at: u64, into: &PostBuild, slot: u64) {
        let l4 = list.list().cast::<ID3D12GraphicsCommandList4>().unwrap();
        list.mark_work();
        // SAFETY: an open list and live buffers.
        unsafe {
            l4.EmitRaytracingAccelerationStructurePostbuildInfo(
                &D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC {
                    DestBuffer: into.resource.GetGPUVirtualAddress() + slot * 16,
                    InfoType: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_SERIALIZATION,
                },
                &[at],
            );
        }
    }

    fn answer(from: &PostBuild, slot: usize) -> u64 {
        // SAFETY: a persistent mapping of the buffer, written by lists that have run.
        unsafe { from.data.cast::<u64>().add(slot * 2).read_volatile() }
    }

    /// Records a build of [`OBJECTS`] instances at `name` as [`super::super::built`] does.
    fn build(rt: &Ready, list: &HostList, instances: &ID3D12Resource, name: u64) {
        let mut job = Job {
            dest: name, top: true, flags: 0, count: OBJECTS, geometries: Vec::new(),
            decodes: Vec::new(), decode_keys: Vec::new(), cached_ibs: None,
            positions: Vec::new(), transforms: Vec::new(),
            // SAFETY: a live buffer.
            instances: Some((unsafe { instances.GetGPUVirtualAddress() }, 0, None)), array: None,
            info: Default::default(), block: None, span: None, scratch: None, scratch_buffer: None,
            posts: Vec::new(), early_refused: false, own_compaction: false, ptlas_fallback: false,
            unplaced: false, places: Vec::new(),
            #[cfg(feature = "diagnostics")]
            described: Vec::new(),
            #[cfg(feature = "diagnostics")]
            sources: Vec::new(),
        };
        size_job(rt, &mut job);
        let need = job.info.ResultDataMaxSizeInBytes;
        let Some(Placement::Block(block, span)) = placed(name, need, true, "a test's build", false) else {
            panic!("no place for the test's top level")
        };
        job.block = Some(block);
        job.span = span.map(|span| (span, need));
        list.keep(instances);
        record_jobs(rt, list, vec![job], false, false, false);
    }

    fn capacity(rt: &Ready) -> (u64, u64) {
        // SAFETY: a live buffer.
        let stand_in = rt.empty_gpu;
        let info = host_prebuild(rt, host_inputs(true, 0, OBJECTS, &[], stand_in), &[]).unwrap();
        (info.ResultDataMaxSizeInBytes, rt.empty_bytes)
    }

    #[test]
    #[ignore = "requires a ray tracing tier 1.1 device"]
    fn a_reader_recorded_before_the_first_build_traces_what_stands_there_when_it_runs() {
        crate::cardmem::isolated_gpu_test(
            concat!(module_path!(), "::a_reader_recorded_before_the_first_build_traces_what_stands_there_when_it_runs"),
            None,
            || {
                crate::bvh::set_hooked_for_test(true);
                let host = host().expect("D3D12 host");
                let rt = ready().expect("D3D12 ray tracing");
                let bytes = u64::from(OBJECTS) * 64;
                let (instances, mapped) = host.upload_buffer(crate::hostmem::Pool::RayTracing, bytes).unwrap();
                crate::host::write_mapped(mapped, vec![0u8; bytes as usize].as_ptr(), bytes as usize);
                let (size, _) = capacity(rt);
                top_asks().insert(size, OBJECTS);
                let answers = post_build(64).unwrap();
                let mut slots = 0u64;
                let mut reader = |name: u64| {
                    let list = host.new_list().unwrap();
                    let (gpu, array) = structure(&list, Some(name), "0", 0).expect("a reader is never dropped here");
                    assert_eq!(gpu, name, "bound by its name, never a stand-in");
                    let slot = slots;
                    slots += 1;
                    ask(&list, gpu, &answers, slot);
                    list.close();
                    (list, array, slot as usize)
                };
                let builder = |name: u64| {
                    let list = host.new_list().unwrap();
                    build(rt, &list, &instances, name);
                    list.close();
                    list
                };
                let place = || block(size, |_| panic!("no block for the test"));
                // What a top level with no instances and one with all of them answer.
                let (none, all) = {
                    let list = host.new_list().unwrap();
                    ask(&list, rt.empty_gpu, &answers, 30);
                    list.close();
                    host.execute(&[&list]);
                    let name = place();
                    let built = builder(name);
                    host.execute(&[&built]);
                    let list = host.new_list().unwrap();
                    ask(&list, name, &answers, 31);
                    list.close();
                    host.execute(&[&list]);
                    (answer(&answers, 30), answer(&answers, 31))
                };
                assert!(none > 0 && all > none, "{none} {all}");
                let wrote = written();

                // Recorded first, sent last: the build it was recorded before is what it traces, with its array.
                let name = place();
                let (early, array, slot) = reader(name);
                let built = builder(name);
                host.execute(&[&built]);
                host.execute(&[&early]);
                assert_eq!(answer(&answers, slot), all);
                assert_eq!(array, structure_now(Some(name)).unwrap().1, "the array is the build's own");
                assert_eq!(written(), wrote, "a build was sent: nothing to write");

                // The same in one submission, whichever comes first in it.
                let name = place();
                let (early, _, slot) = reader(name);
                let built = builder(name);
                host.execute(&[&built, &early]);
                assert_eq!(answer(&answers, slot), all);
                let name = place();
                let (early, _, slot) = reader(name);
                let built = builder(name);
                host.execute(&[&early, &built]);
                assert_eq!(answer(&answers, slot), none);
                let (late, _, slot) = reader(name);
                host.execute(&[&late]);
                assert_eq!(answer(&answers, slot), all, "nothing was written over the build");

                // Never built: no instances, written once however many trace it, and the first build writes over it.
                let wrote = written();
                let name = place();
                let (first, _, a) = reader(name);
                let (second, _, b) = reader(name);
                host.execute(&[&first, &second]);
                let (third, _, c) = reader(name);
                host.execute(&[&third]);
                assert_eq!([a, b, c].map(|slot| answer(&answers, slot)), [none; 3]);
                assert_eq!(written(), wrote + 1);
                let (early, _, slot) = reader(name);
                let built = builder(name);
                host.execute(&[&built]);
                host.execute(&[&early]);
                assert_eq!(answer(&answers, slot), all);
                assert_eq!(written(), wrote + 1);

                // A list sent again without a reset keeps to what stands there.
                host.execute(&[&first]);
                assert_eq!(answer(&answers, a), all);

                // The memory given back and handed out again: nothing of before stands there.
                assert!(!freed(name));
                assert!(tops().get(&name).is_none());
                assert_eq!(host.log_messages(), None);
                // SAFETY: a plain query.
                unsafe { host.device.GetDeviceRemovedReason() }.expect("D3D12 device health");
            },
        );
    }

    #[test]
    #[ignore = "requires a ray tracing tier 1.1 device"]
    fn a_view_that_names_no_structure_memory_or_none_is_no_top_level() {
        crate::cardmem::isolated_gpu_test(
            concat!(module_path!(), "::a_view_that_names_no_structure_memory_or_none_is_no_top_level"),
            None,
            || {
                crate::bvh::set_hooked_for_test(true);
                let host = host().expect("D3D12 host");
                let rt = ready().expect("D3D12 ray tracing");
                let list = host.new_list().unwrap();
                let before = views_so_far();
                for title in [None, Some(0), Some(0x7300_0000_0000)] {
                    assert_eq!(structure(&list, title, "0", 0), Some((rt.empty_gpu, rt.copies.gpu)));
                    assert_eq!(structure_now(title), Some((rt.empty_gpu, rt.copies.gpu)));
                }
                let after = views_so_far();
                let counted: Vec<u64> = after.iter().zip(before).map(|(a, b)| a - b).collect();
                assert_eq!(counted, [0, 2, 0, 1, 0, 0, 0]);
                list.close();
            },
        );
    }

    #[test]
    fn a_long_call_is_taken_whole_and_a_count_that_is_none_is_cut_where_its_memory_ends() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree};
        const DESCRIPTIONS: u64 = 10_000;
        let bytes = (DESCRIPTIONS * 80).next_multiple_of(0x1000);
        // SAFETY: memory of this test's own, with a reserved tail nothing reads.
        let at = unsafe {
            let at = VirtualAlloc(std::ptr::null(), bytes as usize + 0x10_0000, MEM_RESERVE, PAGE_READWRITE);
            assert!(!at.is_null());
            assert!(!VirtualAlloc(at, bytes as usize, MEM_COMMIT, PAGE_READWRITE).is_null());
            at
        };
        let left = LEFT_OUT.load(Ordering::Relaxed);
        assert_eq!(described(at as u64, DESCRIPTIONS as u32, 80), DESCRIPTIONS);
        assert_eq!(described(at as u64, 4096, 80), 4096);
        assert_eq!(LEFT_OUT.load(Ordering::Relaxed), left, "a real call loses nothing");
        assert_eq!(described(at as u64, u32::MAX, 80), bytes / 80);
        assert_eq!(LEFT_OUT.load(Ordering::Relaxed), left + u64::from(u32::MAX) - bytes / 80);
        assert_eq!(described(0, u32::MAX, 80), 0);
        // SAFETY: as reserved above.
        unsafe { VirtualFree(at, 0, MEM_RELEASE) };

        assert_eq!(MOST_GEOMETRIES, 1 << 24);
        assert_eq!([0, 1, 1 << 16, (1 << 16) + 1, 1 << 24].map(geometries_taken), [0, 1, 1 << 16, (1 << 16) + 1, 1 << 24]);
        assert_eq!(geometries_taken(u32::MAX), 1 << 24);
    }
}
