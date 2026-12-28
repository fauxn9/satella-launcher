//! The `LARP_*` environment the title starts with, one `NAME=VALUE` a line:
//! what its start takes from an `lmb.toml` (`apps/larp/src/startup_settings.rs`,
//! `menu_choices`), over the environment this program was given. For
//! `larp precompile`, which reads no `lmb.toml` and must see the switches the
//! title will, or it fills another cache than the title's.
//!
//! `env_du_jeu <lmb.toml> <the title's folder>`

use std::collections::BTreeSet;
use std::path::PathBuf;

use larp_hle::settings::boot;
use larp_hle::settings::lmb_config::{LmbDocument, StartupEnv, build_startup_plan};

fn main() {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let (Some(config), Some(exe_dir)) = (args.next(), args.next()) else {
        eprintln!("env_du_jeu <lmb.toml> <the title's folder>");
        std::process::exit(2);
    };
    let doc = LmbDocument::load_file(&config).expect("reading lmb.toml");
    let given: BTreeSet<String> = std::env::vars().map(|(name, _)| name).filter(|name| name.starts_with("LARP_")).collect();
    let plan = build_startup_plan(&doc, false);
    for change in plan.resolve(|var| std::env::var_os(var).is_some()) {
        // SAFETY: the only thread there is.
        unsafe {
            match change {
                StartupEnv::Unset(var) => std::env::remove_var(var),
                StartupEnv::Override(var, value) => std::env::set_var(var, value),
                StartupEnv::Menu(var, value) => std::env::set_var(var, value),
            }
        }
    }
    let mut overridden = given.clone();
    overridden.extend(plan.overrides.iter().map(|(name, _)| name.clone()));
    let canonical = doc.canonical_doc();
    let (_, effective) = boot::resolve(&canonical, boot::probe_caps(&exe_dir), overridden.clone());
    for (var, value) in boot::pipeline_env(&effective, &exe_dir, boot::nr_override_dir().as_deref()) {
        if !overridden.contains(var) {
            // SAFETY: the probes above keep no thread of ours.
            unsafe { std::env::set_var(var, value) };
        }
    }
    let mut all: Vec<(String, String)> = std::env::vars().filter(|(name, _)| name.starts_with("LARP_")).collect();
    all.sort();
    for (name, value) in all {
        println!("{name}={value}");
    }
}
