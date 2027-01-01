//! Guards in the title's own code (build 1.0.2.1) for where it ends itself, reads what is gone, or stands still: places the console seldom gets to, and a
//! PC with another number of threads, a slower disk or a fuller card does.
//!
//! Each names the code it changes by length and sum ([`code::Code`]) or by its bytes, compares it first, and leaves the title alone where it is other code:
//! another build, or a place something else in this program changed before. Each has a switch in the environment (`LARP_...=0`) and none is a setting. None
//! does anything as long as the title is well, but for the order of two steps ([`world_clear`]), the moment of a mark ([`late_mark`]), the room of some pools
//! and lists ([`texture_room`], [`more_room`]) and a place that stays named ([`steady_places`]).
//!
//! [`far_corners`], [`long_rays`], [`own_place`], [`tree_fade`], [`water_step`], [`lamp_maps`], [`first_move`], [`exposure`], [`photo_flash`] and three of
//! [`few_bytes`] are no guards: they mend what the title draws or counts, and are placed the same way.
//!
//! From Shiraz 4.1 (2archiver, `crates/shiraz-fixes`, GPL-3.0-or-later), which has most of them from Mandy classic, and some from Bedrock 0.9.1
//! (sanzaru-js), Coroq 1.6.0, Darner, Suspect, Polka and QFV, all GPL-3.0-or-later; each file says whose its find is. Changed 2027-01-01 for Satella:
//! a crate of their own, the switches' names, only the guards against an end or a standstill, and [`list_search`] also where the function's entry is hooked.
//!
//! [`gone`], [`menu_pages`], [`more_room`], [`own_place`], [`script_fields`], [`steady_places`], [`step_lock`], [`vehicle_contacts`], [`visible`],
//! [`water_step`] and four places of [`known_faults`] are from Tequila 1.1.0 (recompdev, GPL-3.0-or-later); each file says whose its find is. Added 2027-01-01.
//!
//! [`exposure`], [`few_bytes`], [`first_move`], [`lamp_maps`] and [`photo_flash`] are from EngineHook (SavageCore, GPL-3.0-or-later); each file says whose its
//! find is. Added 2027-01-01.
#![cfg(windows)]

mod broken_halves;
mod code;
mod detail_points;
mod exposure;
mod far_corners;
mod few_bytes;
mod first_move;
mod gone;
mod guard;
mod in_place;
mod known_faults;
mod lamp_maps;
mod late_mark;
mod late_unsubscribe;
mod list_search;
mod long_rays;
mod many_doors;
mod menu_pages;
mod missing_part;
mod more_room;
mod nearest_vehicle;
mod no_model;
mod no_type;
mod own_place;
mod photo_flash;
mod place;
mod reset_pass;
pub mod saving;
mod script_end;
mod script_fields;
mod slot_pools;
mod steady_places;
mod step_lock;
mod switch;
mod tables;
mod texture_room;
mod tree_fade;
mod vehicle_contacts;
mod visible;
mod water_step;
mod world_clear;

/// The BLAKE3 of the one program the places are known in (1.0.2.1).
pub const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

/// A guard: its name, and what puts it in the program of the BLAKE3 given, mapped at the address given.
type Guard = (&'static str, fn(&str, usize));

const GUARDS: [Guard; 29] = [
    ("known_faults", known_faults::install),
    ("script_fields", script_fields::install),
    ("in_place", in_place::install),
    ("late_unsubscribe", late_unsubscribe::install),
    ("slot_pools", slot_pools::install),
    ("list_search", list_search::install),
    ("detail_points", detail_points::install),
    ("late_mark", late_mark::install),
    ("world_clear", world_clear::install),
    ("texture_room", texture_room::install),
    ("reset_pass", reset_pass::install),
    ("broken_halves", broken_halves::install),
    ("missing_part", missing_part::install),
    ("script_end", script_end::install),
    ("many_doors", many_doors::install),
    ("nearest_vehicle", nearest_vehicle::install),
    ("no_model", no_model::install),
    ("no_type", no_type::install),
    ("saving", saving::install),
    ("gone", gone::install),
    ("vehicle_contacts", vehicle_contacts::install),
    ("more_room", more_room::install),
    ("visible", visible::install),
    ("menu_pages", menu_pages::install),
    ("steady_places", steady_places::install),
    ("step_lock", step_lock::install),
    ("part_list", few_bytes::install::<{ few_bytes::PART_LIST }>),
    ("settings", few_bytes::install::<{ few_bytes::SETTINGS }>),
    ("notices", tell_now_and_then),
];

/// What mends the picture and is no guard.
const MENDS: [Guard; 12] = [
    ("far_corners", far_corners::install),
    ("long_rays", long_rays::install),
    ("own_place", own_place::install),
    ("tree_fade", tree_fade::install),
    ("water_step", water_step::install),
    ("lamp_maps", lamp_maps::install),
    ("first_move", first_move::install),
    ("exposure", exposure::install),
    ("photo_flash", photo_flash::install),
    ("glass", few_bytes::install::<{ few_bytes::GLASS }>),
    ("milliseconds", few_bytes::install::<{ few_bytes::MILLISECONDS }>),
    ("probes", few_bytes::install::<{ few_bytes::PROBES }>),
];

/// Puts the [`MENDS`] and the guards in the program mapped at `base`, whose original has the BLAKE3 `blake3_hex`; none in another build, and no guard with
/// `LARP_GUARDS=0`. After all else that changes the program, before any of its code runs.
pub fn install(blake3_hex: &str, base: usize) {
    if blake3_hex != BUILD {
        tracing::warn!("guards: their places are those of build 1.0.2.1; none is placed in this one");
        return;
    }
    for (_, install) in MENDS {
        install(blake3_hex, base);
    }
    if !switch::on_by_default("LARP_GUARDS") {
        tracing::info!("guards: off (LARP_GUARDS=0)");
        return;
    }
    for (_, install) in GUARDS {
        install(blake3_hex, base);
    }
    tracing::info!("guards: {} looked for their places in the title's code (LARP_GUARDS=0 leaves them all out)", GUARDS.len() - 1);
}

fn tell_now_and_then(_: &str, _: usize) {
    if let Err(e) = std::thread::Builder::new().name("larp-guards".into()).spawn(tell) {
        tracing::warn!("guards: what they did is not told: {e}");
    }
}

/// Writes in the log, now and then, what those did that cannot write it where they stand.
fn tell() {
    loop {
        std::thread::sleep(std::time::Duration::from_secs(5));
        for line in [list_search::notice(), detail_points::notice(), known_faults::notice(), script_fields::notice()].into_iter().flatten() {
            tracing::warn!("{line}");
        }
    }
}

#[cfg(test)]
mod tests;
