//! HighFleet **several gimballed parts on one hull block**, for Steam 1.163 and 1.151.
//!
//! Vanilla gives every hull block one slot that accepts a *joint body* (an engine, gun or leg: a
//! part with its own Box2D body and a revolute joint). `parts.seria` can hold more such slots, but
//! the engine refuses them:
//!
//! * `Body_IsMountedOrPaired` is asked "is this slot free?".
//!   It reports "taken" as soon as **any** slot of the same kind on the same block is occupied.
//!   The first gimballed part therefore consumes every further joint slot of that block.
//!   The entry detour answers for the slot it was given and keeps only the cross-class rules: a
//!   joint body still blocks the block's rigid interior slots, and a rigid interior part still
//!   blocks its joint slots.
//! * `CalculateStats` marks a part as power-grid-connected only when a slot walk reaches it.
//!   A part the walk misses is left out of the demand list and never receives `+0x818` power.
//!   The edit marks every attached part as connected, so a second joint body and a generator that
//!   sits outside a ferma both work.
//!
//! Both edits are independent and configurable; see `release/Modloader/config/multi_joint.json`.
//! `docs/DESIGN.md` records the addresses, bytes and the call the game makes.

highfleet_mod_api::export_logger!();

mod config;
mod mem;
mod mount;
mod patches;

use std::ffi::{c_char, CStr};

use patchy::{PatchSession, ProcessModule};

const IMAGE_BASE: usize = 0x1_4000_0000;
const _: () = assert!(IMAGE_BASE == 0x140000000);

/// One in-place edit.
struct Edit {
    site: usize,
    vanilla: &'static [u8],
    patched: &'static [u8],
    what: &'static str,
}

/// Installs the `Body_IsMountedOrPaired` entry detour.
fn install_mount(
    session: &mut PatchSession,
    module: ProcessModule,
    target: &patches::Target,
) -> Result<(), String> {
    let address = module
        .resolve_rva(target.entry)
        .map_err(|error| format!("{:#x}: {error}", target.entry))?;

    if !mem::readable(address, patches::ENTRY_STOLEN.len()) {
        return Err(format!("{address:#x}: not readable; mount fix skipped"));
    }

    // SAFETY: the range was just proved readable for exactly the stolen instruction.
    let current = unsafe { mem::bytes(address, patches::ENTRY_STOLEN.len()) };
    if current != patches::ENTRY_STOLEN {
        return Err(format!(
            "{address:#x}: bytes {current:02x?} differ from the recorded vanilla build; \
             mount fix skipped"
        ));
    }

    // SAFETY: the function entry holds the whole stolen `CMP`; the trampoline replaces it and
    // returns the bool itself, so the stolen instruction is not replayed.
    unsafe { session.detour_trampoline(address, patches::ENTRY_STOLEN.len(), mount::trampoline()) }
        .map_err(|error| format!("{address:#x}: {error}"))?;

    Ok(())
}

/// Writes the power edit after proving the site still holds the vanilla instruction.
fn apply_power(
    session: &mut PatchSession,
    module: ProcessModule,
    edit: &Edit,
) -> Result<(), String> {
    let address = module
        .resolve_rva(edit.site)
        .map_err(|error| format!("{:#x}: {error}", edit.site))?;

    if !mem::readable(address, edit.vanilla.len()) {
        return Err(format!("{address:#x}: not readable; site skipped"));
    }

    // SAFETY: the range was just proved readable for exactly the instruction length.
    let current = unsafe { mem::bytes(address, edit.vanilla.len()) };
    if current == edit.patched {
        return Ok(());
    }
    if current != edit.vanilla {
        return Err(format!(
            "{address:#x}: bytes {current:02x?} differ from the recorded vanilla build; site skipped"
        ));
    }

    // SAFETY: the instruction bytes were verified above and `edit.patched` has the same length.
    unsafe { session.overwrite(address, edit.patched) }
        .map_err(|error| format!("{address:#x}: {error}"))?;
    Ok(())
}

#[no_mangle]
unsafe extern "C" fn version(version: *const c_char) -> bool {
    // Advisory only: a repacked executable reports `Unknown`, and the running build is identified
    // from the code in `patches::detect`.
    if !version.is_null() {
        // SAFETY: the loader passes a NUL-terminated string (or null).
        if let Ok(name) = unsafe { CStr::from_ptr(version) }.to_str() {
            log::info!("hf_multi_joint: the Modloader reported game version {name}");
        }
    }
    true
}

#[no_mangle]
unsafe extern "C" fn init() -> bool {
    if patches::installed() {
        return true;
    }

    let config = config::load();
    for (key, _) in &config.unknown {
        log::warn!(
            "hf_multi_joint: ignoring unknown config key '{key}' (removed switch or typo) — valid \
             keys: multiple_joint_slots, power_ignores_slot_path, verbose_logging"
        );
    }

    if !config.multiple_joint_slots && !config.power_ignores_slot_path {
        log::info!("hf_multi_joint: both switches are off; the game is left exactly as it shipped");
        return true;
    }
    if config.verbose_logging {
        if !config.multiple_joint_slots {
            log::info!("hf_multi_joint: multiple_joint_slots is off; the vanilla mount rules stay");
        }
        if !config.power_ignores_slot_path {
            log::info!("hf_multi_joint: power_ignores_slot_path is off; the slot walk decides");
        }
    }

    let module = match ProcessModule::main() {
        Ok(module) => module,
        Err(error) => {
            log::error!("hf_multi_joint: cannot find the game module: {error}");
            return false;
        }
    };

    let Some(target) = patches::detect(module) else {
        log::error!(
            "hf_multi_joint: could not identify the running build (neither 1.163 nor 1.151 \
             `Body_IsMountedOrPaired` found); nothing was patched"
        );
        return false;
    };
    log::info!(
        "hf_multi_joint v{}: running {}",
        env!("CARGO_PKG_VERSION"),
        target.name
    );

    // The detour callback reads the host's slot vector at the build's own Body offset.
    mount::configure(u32::from_le_bytes(target.slot_offset) as usize);

    let mut session = PatchSession::new();
    let mut done = 0usize;
    let mut wanted = 0usize;

    if config.multiple_joint_slots {
        wanted += 1;
        match install_mount(&mut session, module, target) {
            Ok(()) => {
                done += 1;
                log::info!(
                    "hf_multi_joint: {:#x} — each joint slot is judged on its own; rigid interior \
                     slots still exclude joint bodies and vice versa",
                    target.entry
                );
            }
            Err(error) => log::error!("hf_multi_joint: {error}"),
        }
    }

    if config.power_ignores_slot_path {
        wanted += 1;
        let edit = Edit {
            site: target.power,
            vanilla: target.power_vanilla,
            patched: target.power_patched,
            what: "every attached part counts as connected to the power grid",
        };
        match apply_power(&mut session, module, &edit) {
            Ok(()) => {
                done += 1;
                log::info!("hf_multi_joint: {:#x} — {}", edit.site, edit.what);
            }
            Err(error) => log::error!("hf_multi_joint: {error}"),
        }
    }

    if done == 0 {
        log::error!("hf_multi_joint: no site could be patched; the mod does nothing");
        return true;
    }

    if let Err(error) = session.install_permanently() {
        log::error!("hf_multi_joint: the patches could not be installed: {error}");
        return false;
    }
    patches::mark_installed();
    log::info!(
        "hf_multi_joint: {done}/{wanted} edit(s) installed on {}",
        target.name
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_image_base_is_the_one_the_addresses_use() {
        assert_eq!(IMAGE_BASE, 0x140000000);
    }

    #[test]
    fn a_bad_config_is_named_not_silently_dropped() {
        let config: config::Config =
            serde_json::from_str(r#"{ "verbose_logging": false, "typo": 1 }"#).expect("parses");
        assert_eq!(config.unknown.len(), 1);
        assert!(config.unknown.contains_key("typo"));
        assert!(
            config.multiple_joint_slots,
            "missing fields keep their defaults"
        );
    }
}
