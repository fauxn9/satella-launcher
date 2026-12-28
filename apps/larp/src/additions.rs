//! Hooks in the title's own code that are not of LarpMoreBetter's releases (local additions,
//! GPL-3.0-or-later as the rest): the player's vehicle keeps sharp textures, the streaming pool's
//! budget in loadings and while the game runs, the numbers of people and vehicles.
//!
//! One file for both startups: the converted executable (`lib.rs`) and the hosted one
//! (`main.rs`). None of these functions is among those the converted executable has its own
//! copy of (`baked_v2.rs`), so they are detoured in memory as in the hosted one. What the two
//! startups each have of their own is `hooks.rs` `stream_band`, which asks `larp_hle::playercar`.

use std::sync::atomic::{AtomicUsize, Ordering};

/// The title's function that asks for a vehicle's textures, as it was
/// (`larp_game::hooks` `VehicleTextures`), and where a view has its scale.
static VEHICLE_TEXTURES: AtomicUsize = AtomicUsize::new(0);
static VIEW_SCALE_AT: AtomicUsize = AtomicUsize::new(0);

/// In place of `tex_stream_request_vehicle_q(vehicle, &camera, view, owner)`:
/// the function itself, with this thread marked while it asks for the
/// player's vehicle (`larp_hle::playercar`), which `hooks.rs` `stream_band` reads.
/// Four register arguments, none on the stack; `eax` returned.
extern "system" fn vehicle_textures(vehicle: usize, camera: usize, view: usize, owner: usize) -> u64 {
    // SAFETY: the function as it was, with its own arguments.
    let original: extern "system" fn(usize, usize, usize, usize) -> u64 =
        unsafe { std::mem::transmute(VEHICLE_TEXTURES.load(Ordering::Acquire)) };
    // SAFETY: the title's view, whose scale the function itself reads for every texture.
    let view_scale = || unsafe { ((view + VIEW_SCALE_AT.load(Ordering::Relaxed)) as *const f32).read() };
    larp_hle::playercar::asking_for(vehicle as u64, view_scale, || original(vehicle, camera, view, owner))
}

/// Detours the title's request of a vehicle's textures in the image at
/// `base`, if it is a build we have it for: the player's own vehicle, its
/// stickers among it, keeps sharp textures (`larp_hle::playercar`). After
/// the band choice (`hooks.rs` `stream_band`), without which it changes nothing. Call before the
/// title runs.
pub fn player_vehicle_textures(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "the player's vehicle loses as much texture detail as the others";
    if !larp_hle::playercar::wanted() {
        tracing::info!("player's vehicle: LARP_PLAYER_CAR_TEXTURES is off: {WITHOUT}");
        return;
    }
    let Some(v) = larp_game::hooks::hooks(blake3_hex).and_then(|h| h.vehicle_textures) else {
        tracing::warn!("hook: none for this build (tex_stream_request_vehicle_q): {WITHOUT}");
        return;
    };
    let f = v.ask;
    VIEW_SCALE_AT.store(v.view_scale_at, Ordering::Relaxed);
    // SAFETY: the table is for this exact image (its hash), mapped at `base`, its entry compared by
    // the call; the hook has the function's signature and no title code runs yet.
    match unsafe {
        larp_loader::detour(base + f.rva, f.entry, f.rip_relative, vehicle_textures as *const () as usize, &VEHICLE_TEXTURES)
    } {
        Ok(()) => {
            larp_hle::playercar::placed(base + v.bias_scale);
            tracing::debug!("hook: tex_stream_request_vehicle_q at title+{:#x} (the player's vehicle)", f.rva);
        }
        Err(e) => tracing::warn!("hook: tex_stream_request_vehicle_q at title+{:#x} not placed: {e}; {WITHOUT}", f.rva),
    }
}

#[cfg(test)]
mod player_vehicle_tests {
    use super::*;

    /// With two levels off every streamed texture, the player's vehicle keeps
    /// the title's bands and the vehicle beside it does not; the title's
    /// function gets its arguments and gives back its answer.
    #[test]
    fn only_the_players_vehicle_keeps_the_titles_bands() {
        /// Asks for three textures, as the title does, near enough for the
        /// bands 3, 2 and 1, and gives back what it got.
        extern "system" fn title(vehicle: usize, camera: usize, view: usize, owner: usize) -> u64 {
            let thresholds = [1.0_f32, 4.0, 16.0];
            // SAFETY: the test's view.
            let scale = unsafe { ((view + 8) as *const f32).read() };
            let band = |d2: f32| u64::from(crate::hooks::stream_band(d2, thresholds.as_ptr(), 3, scale));
            assert_eq!((camera, owner), (2, 4));
            (vehicle as u64) << 16 | band(0.5) << 8 | band(2.0) << 4 | band(8.0)
        }
        VEHICLE_TEXTURES.store(title as *const () as usize, Ordering::Release);
        VIEW_SCALE_AT.store(8, Ordering::Relaxed);
        larp_hle::cardmem::ask_texture_drop(2);
        let view = [0.0_f32, 0.0, 1.0];
        let ask = |vehicle: usize| vehicle_textures(vehicle, 2, view.as_ptr() as usize, 4);

        assert_eq!(ask(0x1000), 0x1000_0100, "the player sat in none yet: 3, 2, 1 less two levels");
        larp_hle::playercar::remember(0x1000);
        assert_eq!(ask(0x1000), 0x1000_0321, "the player's");
        assert_eq!(ask(0x2000), 0x2000_0100, "another's");
        let thresholds = [1.0_f32, 4.0, 16.0];
        assert_eq!(crate::hooks::stream_band(0.5, thresholds.as_ptr(), 3, 1.0), 1, "what is no vehicle");
        assert_eq!(crate::hooks::stream_band(99.0, thresholds.as_ptr(), 3, 1.0), 0, "the coarsest stays");

        larp_hle::cardmem::ask_texture_drop(0);
        for vehicle in [0x1000, 0x2000] {
            assert_eq!(ask(vehicle) & 0xFFF, 0x321, "nothing taken off, nothing to give back");
        }
        larp_hle::playercar::remember(0);
    }
}

// The title's whole streaming budget while it loads. Local addition, not of LarpMoreBetter's releases.

/// The title's look for a deadlocked streaming pool as it was, and the offset
/// in the streamer of the count it goes by (`larp_game::hooks::PoolCheck`).
static POOL_CHECK: AtomicUsize = AtomicUsize::new(0);
static POOL_CHECK_STUCK: AtomicUsize = AtomicUsize::new(0);

/// In place of the title's look for a deadlocked streaming pool: the layer's
/// part before it (`larp_gpu::pager` `before_pool_check`), then the look as it
/// was.
extern "system" fn pool_check(streamer: usize) {
    // SAFETY: the streamer the title hands its own look, whose count at the table's offset is
    // four bytes that the title writes on this thread only (this look and the eviction it runs).
    unsafe { larp_hle::pager::before_pool_check((streamer + POOL_CHECK_STUCK.load(Ordering::Acquire)) as *mut u32) };
    // SAFETY: the address the detour stored, of the function's moved start, which takes the
    // streamer alone and gives nothing back.
    let original: extern "system" fn(usize) = unsafe { std::mem::transmute(POOL_CHECK.load(Ordering::Acquire)) };
    original(streamer);
}

/// The room in MB the card must have under the layer's target for the streaming
/// pool's budget to go up while the game runs, as `LARP_STREAM_FLOAT` gives it: 192
/// (with 128 the card came past the target as soon as the game drew something heavier)
/// unless it says a number of MB (32 to 2048), 0 (it does not float) for `0`, `off`,
/// `false` or `no`; anything else is the default.
fn float_margin_mb(value: Option<&str>) -> u64 {
    const DEFAULT: u64 = 192;
    let Some(v) = value.map(|v| v.trim().to_ascii_lowercase()) else { return DEFAULT };
    match v.as_str() {
        "0" | "off" | "false" | "no" => 0,
        "1" => DEFAULT,
        v => v.parse::<u64>().map_or(DEFAULT, |mb| mb.clamp(32, 2048)),
    }
}

/// Lets the streaming pool's budget float over the one the layer lowered it to
/// while the card has room (`larp_gpu::pager` `float_budget`). Call before the
/// title runs, after the pager.
pub fn floating_pool() {
    let margin = float_margin_mb(std::env::var("LARP_STREAM_FLOAT").ok().as_deref());
    if margin == 0 {
        tracing::info!("streamed memory: LARP_STREAM_FLOAT=0: the pool's budget does not float while the game runs");
        return;
    }
    larp_hle::pager::float_budget(margin << 20);
    tracing::info!(
        margin_mb = margin,
        "streamed memory: a budget lowered by the layer floats while the game runs and the card has room \
         (LARP_STREAM_FLOAT, default on)"
    );
}

/// Whether `LARP_STREAM_LOADING_FULL` helps a loading that is refused past the
/// card's room, up to the title's whole budget: on unless it says `0`, `off`,
/// `false` or `no`.
fn loading_full(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

/// Lets the streaming pool have more than the card's room while the title loads and
/// is refused with nothing left to give back, as much as it needs and at most the
/// title's whole budget (`larp_gpu::pager` `lend_whole_budget`), with the title's look
/// for a deadlocked pool in the image at `base` detoured to hear of it. Without the
/// detour, or with `LARP_STREAM_LOADING_FULL=0`, the pool is lent the card's
/// room as in the releases. Call before the title runs, after
/// the pager.
pub fn pool_check_in_loadings(blake3_hex: &str, base: usize) {
    if !loading_full(std::env::var("LARP_STREAM_LOADING_FULL").ok().as_deref()) {
        tracing::info!("streamed memory: LARP_STREAM_LOADING_FULL=0: a loading is lent the card's room only");
        return;
    }
    let Some(p) = larp_game::hooks::hooks(blake3_hex).and_then(|h| h.pool_check) else {
        tracing::warn!("hook: none for this build (pool check): a loading is lent the card's room only");
        return;
    };
    POOL_CHECK_STUCK.store(p.stuck, Ordering::Release);
    let f = &p.update;
    // SAFETY: the table is for this exact image (its hash), mapped at `base`, its bytes are
    // compared before the write, and no title code runs yet.
    match unsafe { larp_loader::detour(base + f.rva, f.entry, f.rip_relative, pool_check as *const () as usize, &POOL_CHECK) } {
        Ok(()) => {
            larp_hle::pager::lend_whole_budget(base + p.loading);
            tracing::info!(
                "streamed memory: a loading refused with nothing to give back gets more, as needed, up to the title's \
                 whole budget (LARP_STREAM_LOADING_FULL, default on; the title's pool check at title+{:#x})",
                f.rva
            );
        }
        Err(e) => tracing::warn!(
            "hook: the title's pool check at title+{:#x} not placed: {e}; a loading is lent the card's room only",
            f.rva
        ),
    }
}

#[cfg(test)]
mod pool_check_tests {
    use super::*;

    #[test]
    fn the_whole_budget_in_loadings_is_on_unless_told_off() {
        for on in [None, Some(""), Some("1"), Some("on"), Some("yes")] {
            assert!(loading_full(on), "{on:?}");
        }
        for off in ["0", "off", " OFF ", "false", "no"] {
            assert!(!loading_full(Some(off)), "{off}");
        }
    }

    #[test]
    fn the_floating_pool_takes_its_margin_or_is_told_off() {
        for on in [None, Some(""), Some("1"), Some("on"), Some("yes"), Some("-5"), Some("96 MB")] {
            assert_eq!(float_margin_mb(on), 192, "{on:?}");
        }
        for off in ["0", "off", " OFF ", "false", "no"] {
            assert_eq!(float_margin_mb(Some(off)), 0, "{off}");
        }
        assert_eq!([" 200 ", "5", "99999"].map(|v| float_margin_mb(Some(v))), [200, 32, 2048]);
    }

    /// The title's look runs after the layer's part, with the streamer it was
    /// handed; with no whole budget asked for its count is left as it is.
    #[test]
    fn the_titles_look_runs_with_its_streamer() {
        static SEEN: AtomicUsize = AtomicUsize::new(0);
        extern "system" fn title(streamer: usize) {
            SEEN.store(streamer, Ordering::Relaxed);
        }
        let mut streamer = [7u32; 4];
        POOL_CHECK_STUCK.store(8, Ordering::Release);
        POOL_CHECK.store(title as *const () as usize, Ordering::Release);
        let at = streamer.as_mut_ptr() as usize;
        pool_check(at);
        assert_eq!(SEEN.load(Ordering::Relaxed), at);
        assert_eq!(streamer, [7; 4]);
    }
}

// The title's own numbers of people and vehicles, scaled. Ported from Vodka (GPL-3.0,
// github.com/skuza-oss/vodka, `apps/larp/src/hooks.rs`), not of LarpMoreBetter's releases.
static ORIG_PED_DESIRED_SCALE: AtomicUsize = AtomicUsize::new(0);
static ORIG_PED_DENSITY: AtomicUsize = AtomicUsize::new(0);
static ORIG_PED_SCENARIO_DENSITY: AtomicUsize = AtomicUsize::new(0);
static ORIG_VEHICLE_DENSITY: AtomicUsize = AtomicUsize::new(0);
static ORIG_VEHICLE_PARKED_DENSITY: AtomicUsize = AtomicUsize::new(0);

static HOOK_CROWD_CAP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1.0_f32.to_bits());
static HOOK_CROWD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1.0_f32.to_bits());
static HOOK_TRAFFIC: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1.0_f32.to_bits());

macro_rules! pop_density_hook {
    ($name:ident, $orig:ident, $scale:ident) => {
        #[unsafe(naked)]
        extern "C" fn $name() {
            core::arch::naked_asm!(
                "pushfq",
                "sub rsp, 0x20",
                "call qword ptr [rip + {orig}]",
                "vmulss xmm0, xmm0, dword ptr [rip + {scale}]",
                "add rsp, 0x20",
                "popfq",
                "ret",
                orig = sym $orig,
                scale = sym $scale,
            )
        }
    };
}

pop_density_hook!(ped_desired_scale_hook, ORIG_PED_DESIRED_SCALE, HOOK_CROWD_CAP);
pop_density_hook!(ped_density_hook, ORIG_PED_DENSITY, HOOK_CROWD);
pop_density_hook!(ped_scenario_density_hook, ORIG_PED_SCENARIO_DENSITY, HOOK_CROWD);
pop_density_hook!(vehicle_density_hook, ORIG_VEHICLE_DENSITY, HOOK_TRAFFIC);
pop_density_hook!(vehicle_parked_density_hook, ORIG_VEHICLE_PARKED_DENSITY, HOOK_TRAFFIC);

fn install_population_group(
    specs: &[(&str, &larp_game::hooks::Function, usize, &AtomicUsize)],
    mut place: impl FnMut(&str, &larp_game::hooks::Function, usize, &AtomicUsize) -> bool,
) -> usize {
    specs
        .iter()
        .take_while(|&&(name, f, hook, slot)| place(name, f, hook, slot))
        .count()
}

/// Detours the title's population density getters in the image at `base` so
/// the crowd and traffic density sliders adjust ambient spawns live (larpcity #2563).
pub fn population(blake3_hex: &str, base: usize) {
    let Some(p) = larp_game::hooks::hooks(blake3_hex).and_then(|h| h.population.as_ref()) else {
        tracing::warn!("hook: none for this build (population): crowd/traffic sliders do nothing");
        larp_hle::population::mark_hooked(false, false);
        return;
    };
    let mut place = |name: &str, f: &larp_game::hooks::Function, hook: usize, slot: &AtomicUsize| -> bool {
        // SAFETY: exact verified prologues in mapped image `base` before title execution starts.
        match unsafe { larp_loader::detour(base + f.rva, f.entry, f.rip_relative, hook, slot) } {
            Ok(()) => {
                tracing::debug!("hook: {name} at title+{:#x}", f.rva);
                true
            }
            Err(e) => {
                tracing::warn!("hook: {name} at title+{:#x} not placed: {e}", f.rva);
                false
            }
        }
    };
    let crowd_specs = [
        ("ped desired scale", &p.ped_desired_scale, ped_desired_scale_hook as *const () as usize, &ORIG_PED_DESIRED_SCALE),
        ("ped density", &p.ped_density, ped_density_hook as *const () as usize, &ORIG_PED_DENSITY),
        ("ped scenario density", &p.ped_scenario_density, ped_scenario_density_hook as *const () as usize, &ORIG_PED_SCENARIO_DENSITY),
    ];
    let traffic_specs = [
        ("vehicle density", &p.vehicle_density, vehicle_density_hook as *const () as usize, &ORIG_VEHICLE_DENSITY),
        ("vehicle parked density", &p.vehicle_parked_density, vehicle_parked_density_hook as *const () as usize, &ORIG_VEHICLE_PARKED_DENSITY),
    ];
    let crowd_placed = install_population_group(&crowd_specs, &mut place);
    let traffic_placed = install_population_group(&traffic_specs, &mut place);
    let (crowd_ok, traffic_ok) = (crowd_placed == crowd_specs.len(), traffic_placed == traffic_specs.len());
    if !crowd_ok {
        tracing::warn!(
            "hook: crowd population hooks incomplete ({crowd_placed} of {} placed); crowd_density stays at 1.0",
            crowd_specs.len()
        );
    }
    if !traffic_ok {
        tracing::warn!(
            "hook: traffic population hooks incomplete ({traffic_placed} of {} placed); traffic_density stays at 1.0",
            traffic_specs.len()
        );
    }
    larp_hle::population::mark_hooked(crowd_ok, traffic_ok);
    larp_hle::population::set_hook_targets(&HOOK_CROWD_CAP, &HOOK_CROWD, &HOOK_TRAFFIC);
}

#[cfg(test)]
mod population_tests {
    use super::*;

    /// The hook gives back what the title's function gives, times the scale,
    /// and hands the function its arguments as they came.
    #[test]
    fn a_density_hook_scales_what_the_title_gives_back() {
        static SEEN: AtomicUsize = AtomicUsize::new(0);
        extern "C" fn title(a: usize, b: usize, c: usize, d: usize) -> f32 {
            SEEN.store(a * 1000 + b * 100 + c * 10 + d, Ordering::Relaxed);
            2.0
        }
        ORIG_VEHICLE_PARKED_DENSITY.store(title as *const () as usize, Ordering::Release);
        // SAFETY: the hook is a function of the C calling convention that calls `title`, set
        // above, with the arguments it got, and gives back its f32 in xmm0.
        let hook: extern "C" fn(usize, usize, usize, usize) -> f32 =
            unsafe { std::mem::transmute(vehicle_parked_density_hook as *const ()) };
        for (scale, want) in [(1.0_f32, 2.0_f32), (0.4, 0.8), (0.0, 0.0), (1.5, 3.0)] {
            HOOK_TRAFFIC.store(scale.to_bits(), Ordering::Release);
            assert!((hook(1, 2, 3, 4) - want).abs() < 1e-6, "{scale}");
            assert_eq!(SEEN.load(Ordering::Relaxed), 1234);
        }
        HOOK_TRAFFIC.store(1.0_f32.to_bits(), Ordering::Release);
    }
}
