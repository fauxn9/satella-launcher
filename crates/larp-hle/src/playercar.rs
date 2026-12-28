//! The player's own vehicle keeps sharp textures.
//!
//! Local addition, not of LarpMoreBetter's releases (GPL-3.0-or-later as the rest).
//!
//! Two things leave a vehicle's textures coarse with an upscaler on a small
//! card, and it shows most on the one thing the player looks at all the
//! time, their car, its stickers first:
//!
//! - The menu's texture detail takes one or two levels off every streamed
//!   texture ([`crate::cardmem::band_drop`]), the nearest included. That is
//!   what gives a small card its room back.
//! - The title picks a texture's level for the size of the picture it draws,
//!   960x544 for a final 1920x1080 at "performance". Its formula for what is
//!   laid over the body has a factor for the upscaler, s squared, but its
//!   texture streaming quality can hold that at 1; the one for the model's
//!   own textures has none. The samplers then ask for levels that were never
//!   loaded.
//!
//! One vehicle is some tens of megabytes, so the player's is asked for in
//! full: nothing taken off, and each level from as far as the final picture
//! can show it ([`reaches`]). It is no more than that: the level still goes
//! by distance.
//!
//! The title asks for a vehicle's textures in one function, for one vehicle
//! at a time (`larp_game::hooks` `Hooks::vehicle_textures`): two lists of
//! what is laid over the body, then the textures of its model. Each
//! texture's band comes from the function the layer replaces (`apps/larp`
//! `hooks.rs` `stream_band`), which is not told whose texture it is asked
//! about. So the vehicle's function is detoured ([`asking_for`]) and marks
//! its thread while it runs for the player's; [`band`] reads the mark.
//!
//! The player's vehicle is the one the player sits in, or sat in last, so it
//! stays sharp for a player who gets out and looks at it. It is looked up
//! once a frame ([`frame`]) and only ever compared by its address: when the
//! title has put another vehicle in the place of the last one, that other one
//! is asked for in full, no more than that.
//!
//! The streaming pressure does not thin it either: with the menu's detail
//! two levels down there is nothing else left for it to thin, and the car
//! would go from sharp to coarse and back each time the card is full. The
//! title's own pool budget holds for it as for everything else.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};

/// An entity's address, without what the title keeps in its low bits (its
/// entities lie on 16 bytes).
const ADDRESS: u64 = !0xF;

/// Frames between two lines of [`frame`]: about a minute.
const FRAMES_A_LINE: u64 = 4096;

/// What a vehicle's function asks for: what is laid over the body (two lists,
/// stickers among it), and the model's own textures.
const STICKERS: usize = 0;
const MODEL: usize = 1;

/// Whether the vehicle's function is detoured.
static PLACED: AtomicBool = AtomicBool::new(false);
/// The address of the title's s squared (`larp_game::hooks`
/// `VehicleTextures::bias_scale_at`), 0 if unknown.
static BIAS_SCALE_AT: AtomicUsize = AtomicUsize::new(0);
/// The player's vehicle, 0 until the player sat in one.
static VEHICLE: AtomicU64 = AtomicU64::new(0);
/// [`reaches`] of this frame (bits of an f32).
static REACH: [AtomicU32; 2] = [const { AtomicU32::new(1.0f32.to_bits()) }; 2];
/// Since the last line: how often the player's vehicle was asked for, and
/// its textures by list and band.
static ASKED: AtomicU64 = AtomicU64::new(0);
static CHOSEN: [[AtomicU64; 4]; 2] = [const { [const { AtomicU64::new(0) }; 4] }; 2];

thread_local! {
    /// The title is asking for the player's vehicle on this thread: the
    /// view's scale of squared distances.
    static PLAYERS: Cell<Option<f32>> = const { Cell::new(None) };
}

/// Whether the player's vehicle is to keep sharp textures: yes, unless
/// `LARP_PLAYER_CAR_TEXTURES` is `0` or `off`.
pub fn wanted() -> bool {
    enabled(std::env::var("LARP_PLAYER_CAR_TEXTURES").ok().as_deref())
}

fn enabled(value: Option<&str>) -> bool {
    value.map(str::trim).is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("off"))
}

/// The vehicle's function is detoured to [`asking_for`]; `bias_scale_at` is
/// the address of the title's s squared.
pub fn placed(bias_scale_at: usize) {
    BIAS_SCALE_AT.store(bias_scale_at, Relaxed);
    PLACED.store(true, Relaxed);
    tracing::info!(
        "player's vehicle: its textures and stickers are asked for as sharp as the final picture shows them, whatever \
         the texture detail takes off the others (LARP_PLAYER_CAR_TEXTURES)"
    );
}

/// How much farther each level of the player's vehicle is asked for than the
/// title would, [`STICKERS`] and [`MODEL`], as factors on the squared
/// distance (4: one level more), where the picture is drawn at `render` of its
/// final size and the title's s squared is `counted`.
///
/// The model's own textures: as if the picture were drawn at its final size.
/// What is laid over the body: the title's own s squared, `exp2(-2 bias)` with
/// the samplers' bias `log2(render) - 1`, less what it counts already. Without
/// an upscaler: the title's choice.
fn reaches(render: f32, counted: f32) -> [f32; 2] {
    if !render.is_finite() || render <= 0.0 || render >= 0.99 {
        return [1.0; 2];
    }
    let picture = render.max(1.0 / 3.0).powi(-2);
    let counted = if counted.is_finite() { counted.max(1.0) } else { 1.0 };
    [(4.0 * picture / counted).max(1.0), picture]
}

/// Once a frame, on the title's thread that asks for its settings: the
/// player's vehicle and the render size are looked up, and about once a
/// minute the log says what was asked for it.
pub fn frame() {
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    if !PLACED.load(Relaxed) {
        return;
    }
    if let Some(vehicle) = crate::vehicle::player_vehicle() {
        remember(vehicle);
    }
    let counted = match BIAS_SCALE_AT.load(Relaxed) {
        0 => 1.0,
        // SAFETY: a mapped f32 of the title's (`placed`), written by the title once a frame.
        at => unsafe { (at as *const f32).read_volatile() },
    };
    let reach = reaches(larp_gpu::dlss::current_render_scale(), counted);
    for (list, reach) in reach.into_iter().enumerate() {
        REACH[list].store(reach.to_bits(), Relaxed);
    }
    if FRAMES.fetch_add(1, Relaxed) % FRAMES_A_LINE == FRAMES_A_LINE - 1 {
        let asked = ASKED.swap(0, Relaxed);
        let chosen = |list: usize| [3, 2, 1, 0].map(|band: usize| CHOSEN[list][band].swap(0, Relaxed));
        let (stickers, model) = (chosen(STICKERS), chosen(MODEL));
        if asked != 0 {
            tracing::info!(
                asked,
                ?stickers,
                ?model,
                ?reach,
                counted,
                "player's vehicle: its textures in the last {FRAMES_A_LINE} frames, by levels (all of them, one less, \
                 two less, three less)"
            );
        }
    }
}

/// The player's vehicle from now on.
pub fn remember(vehicle: u64) {
    VEHICLE.store(vehicle & ADDRESS, Relaxed);
}

/// Runs `ask`, the title's function that asks for the textures of `vehicle`
/// in a view, with this thread marked when that is the player's.
/// `view_scale` gives the view's scale of squared distances.
pub fn asking_for<R>(vehicle: u64, view_scale: impl FnOnce() -> f32, ask: impl FnOnce() -> R) -> R {
    let players = VEHICLE.load(Relaxed);
    let players = players != 0 && vehicle & ADDRESS == players;
    // Set at every vehicle and not only at the player's: a mark the title
    // may have left behind on this thread goes with the next vehicle.
    PLAYERS.set(players.then(view_scale));
    if players {
        ASKED.fetch_add(1, Relaxed);
    }
    let answer = ask();
    PLAYERS.set(None);
    answer
}

/// The band (0 the coarsest, 3 the finest) to ask for a texture in, where
/// `choose` is the title's rule for a squared distance, `d2` the texture's and
/// `scale` what the title multiplies it with: the rule's, less the levels the
/// texture detail and the streaming pressure take off
/// ([`crate::cardmem::band_drop`]). For the player's vehicle nothing is taken
/// off, and the rule gets the distance [`reaches`] makes of it.
pub fn band(d2: f32, scale: f32, choose: impl Fn(f32) -> u32) -> u32 {
    let Some(view_scale) = PLAYERS.get() else {
        let band = choose(d2 * scale);
        return band.saturating_sub(crate::cardmem::band_drop(band));
    };
    // The title multiplies the distance with the view's scale for what is laid
    // over the body, and with four times that for the model's own textures.
    let list = if scale > 2.0 * view_scale { MODEL } else { STICKERS };
    let band = choose(d2 * scale / f32::from_bits(REACH[list].load(Relaxed)));
    CHOSEN[list][band.min(3) as usize].fetch_add(1, Relaxed);
    band
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`VEHICLE`] and [`REACH`] are one for the process.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn marked(vehicle: u64) -> bool {
        asking_for(vehicle, || 1.0, || PLAYERS.get().is_some())
    }

    #[test]
    fn only_the_players_vehicle_is_marked_and_only_while_it_is_asked_for() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        remember(0x7000_1230);
        assert!(marked(0x7000_1230));
        assert!(PLAYERS.get().is_none(), "the mark goes with the call");
        assert!(!asking_for(0x7000_1240, || unreachable!(), || PLAYERS.get().is_some()), "the vehicle beside it");
        assert!(marked(0x7000_1230), "a second pass");
        // Another thread is not marked by this one's call.
        let elsewhere = || std::thread::spawn(|| PLAYERS.get().is_some()).join().unwrap();
        assert!(!asking_for(0x7000_1230, || 1.0, elsewhere));
        assert_eq!(asking_for(0x7000_1230, || 1.0, || 7), 7, "the function's answer comes back");
        remember(0);
    }

    #[test]
    fn low_bits_of_an_address_do_not_count_and_no_vehicle_is_none() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        remember(0x7000_1234);
        assert!(marked(0x7000_1230));
        assert!(marked(0x7000_1238));
        remember(0);
        assert!(!marked(0), "before the player sat in any");
        assert!(!marked(0x7000_1230));
    }

    #[test]
    fn a_mark_left_behind_goes_with_the_next_vehicle() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        remember(0x7000_1230);
        PLAYERS.set(Some(1.0));
        assert!(!marked(0x7000_5550));
        assert!(PLAYERS.get().is_none());
        remember(0);
    }

    #[test]
    fn it_is_on_unless_switched_off() {
        for on in [None, Some(""), Some("1"), Some("on"), Some("yes")] {
            assert!(enabled(on), "{on:?}");
        }
        for off in [Some("0"), Some(" 0 "), Some("off"), Some("OFF")] {
            assert!(!enabled(off), "{off:?}");
        }
    }

    #[test]
    fn a_level_is_asked_for_as_far_as_the_final_picture_shows_it() {
        // Performance: two more levels for the stickers, one for the model.
        assert_eq!(reaches(0.5, 1.0), [16.0, 4.0]);
        // The title counts the samplers' bias itself: nothing more for the stickers.
        assert_eq!(reaches(0.5, 16.0), [1.0, 4.0]);
        assert_eq!(reaches(0.5, 64.0), [1.0, 4.0], "never less than the title's");
        // Without an upscaler, or with no size known: the title's choice.
        for render in [1.0, 0.99, 1.5, 0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(reaches(render, 1.0), [1.0; 2], "{render}");
        }
        // A factor that makes no sense counts as none; a tiny picture as a third.
        assert_eq!(reaches(0.5, f32::NAN), [16.0, 4.0]);
        assert_eq!(reaches(0.5, 0.0), [16.0, 4.0]);
        let [stickers, model] = reaches(0.1, 1.0);
        assert!((stickers - 36.0).abs() < 1e-3 && (model - 9.0).abs() < 1e-3);
    }

    #[test]
    fn stickers_and_the_models_textures_have_their_own_reach() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        // The title's rule with thresholds 1, 4 and 16.
        let choose = |x: f32| 3 - [1.0, 4.0, 16.0].iter().filter(|&&t| t <= x).count() as u32;
        remember(0x7000_1230);
        for (list, reach) in [16.0f32, 4.0].into_iter().enumerate() {
            REACH[list].store(reach.to_bits(), Relaxed);
        }
        for view_scale in [1.0, 0.25] {
            let d2 = 15.0 / view_scale;
            let [stickers, model] =
                asking_for(0x7000_1230, || view_scale, || [1.0, 4.0].map(|k| band(d2, k * view_scale, choose)));
            assert_eq!((stickers, model), (3, 1), "15 / 16 is under 1; 60 / 4 is under 16");
        }
        assert_eq!(asking_for(0x7000_1240, || 1.0, || band(15.0, 1.0, choose)), 1, "another's: the title's");
        assert_eq!(band(15.0, 1.0, choose), 1, "what is no vehicle");
        for list in &REACH {
            list.store(1.0f32.to_bits(), Relaxed);
        }
        remember(0);
    }
}
