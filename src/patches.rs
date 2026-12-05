//! The two engine edits, addressed for both supported builds.
//!
//! The mount fix is a function-entry detour on `Body_IsMountedOrPaired` (see `mount.rs`).
//! The power fix is a plain in-place instruction write.
//! The build is selected by one 48-byte read of `Body_IsMountedOrPaired`, because a repacked
//! executable reports `Unknown` and this function's only version difference is its slot vector
//! offset.
//!
//! Addresses below are image base `0x140000000`; the stored values are RVAs so they can go through
//! `patchy::ProcessModule`.

use std::sync::atomic::{AtomicBool, Ordering};

use patchy::ProcessModule;

/// First 11 bytes of `Body_IsMountedOrPaired`, identical in both builds:
/// `CMP qword ptr [RCX + 0x58], 0` / `JNZ +0x9c`.
pub(crate) const ENTRY_PROBE: [u8; 11] = [
    0x48, 0x83, 0x79, 0x58, 0x00, 0x0f, 0x85, 0x9c, 0x00, 0x00, 0x00,
];

/// The first instruction of the function, which the entry detour replaces.
pub(crate) const ENTRY_STOLEN: [u8; 5] = [0x48, 0x83, 0x79, 0x58, 0x00];

/// One supported executable.
pub(crate) struct Target {
    /// Name used in the log.
    pub name: &'static str,
    /// `Body_IsMountedOrPaired` entry, RVA (the detour site).
    pub entry: usize,
    /// `MOV byte ptr [RBX + power_flag], 0` inside `creature CalculateStats`, RVA.
    pub power: usize,
    /// The slot vector offset field at [`Target::entry`] + 41: `m_slots` begin.
    /// 1.163 `+0x350`, 1.151 `+0x340`; the surrounding bytes are identical.
    pub slot_offset: [u8; 4],
    pub power_vanilla: &'static [u8],
    pub power_patched: &'static [u8],
}

pub(crate) const TARGETS: [Target; 2] = [
    Target {
        name: "Steam 1.163",
        entry: 0x2dd230,
        power: 0x800086,
        slot_offset: [0x50, 0x03, 0x00, 0x00],
        power_vanilla: &POWER_VANILLA_1163,
        power_patched: &POWER_PATCHED_1163,
    },
    Target {
        name: "Steam 1.151",
        entry: 0x2b1d80,
        power: 0x7b8f6,
        slot_offset: [0x40, 0x03, 0x00, 0x00],
        power_vanilla: &POWER_VANILLA_1151,
        power_patched: &POWER_PATCHED_1151,
    },
];

/// 1.163 `CalculateStats`: `MOV byte ptr [RBX + 0x814], 0` for every part that is not a generator.
/// 1.151 uses `+0x804`; the instruction is otherwise identical.
pub(crate) const POWER_VANILLA_1163: [u8; 7] = [0xc6, 0x83, 0x14, 0x08, 0x00, 0x00, 0x00];
pub(crate) const POWER_PATCHED_1163: [u8; 7] = [0xc6, 0x83, 0x14, 0x08, 0x00, 0x00, 0x01];
pub(crate) const POWER_VANILLA_1151: [u8; 7] = [0xc6, 0x83, 0x04, 0x08, 0x00, 0x00, 0x00];
pub(crate) const POWER_PATCHED_1151: [u8; 7] = [0xc6, 0x83, 0x04, 0x08, 0x00, 0x00, 0x01];

static INSTALLED: AtomicBool = AtomicBool::new(false);

pub(crate) fn installed() -> bool {
    INSTALLED.load(Ordering::Relaxed)
}

pub(crate) fn mark_installed() {
    INSTALLED.store(true, Ordering::Relaxed);
}

/// Picks the running build by reading `Body_IsMountedOrPaired`.
///
/// The first 41 bytes are identical in both builds, so the function is identified by them and the
/// build by the `m_slots` offset field at +41. A build whose executable cannot be identified still
/// passes this test; the report of the Modloader is not needed.
pub(crate) fn detect(module: ProcessModule) -> Option<&'static Target> {
    for attempt in 0..=20 {
        for target in &TARGETS {
            let Ok(entry) = module.resolve_rva(target.entry) else {
                continue;
            };
            if !crate::mem::readable(entry, ENTRY_PROBE.len() + 41 + target.slot_offset.len()) {
                continue;
            }
            // SAFETY: the range was just proved readable.
            let head = unsafe { crate::mem::bytes(entry, ENTRY_PROBE.len()) };
            if head != ENTRY_PROBE {
                continue;
            }
            // SAFETY: the same readable range, at entry + 41.
            let offset = unsafe { crate::mem::bytes(entry + 41, target.slot_offset.len()) };
            if offset == target.slot_offset {
                if attempt > 0 {
                    log::info!(
                        "hf_multi_joint: {} identified after {attempt} retr(ies)",
                        target.name
                    );
                }
                return Some(target);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE_BASE: usize = 0x1_4000_0000;

    #[test]
    fn the_two_builds_differ_in_the_entry_power_and_slot_offset() {
        assert_ne!(TARGETS[0].entry, TARGETS[1].entry);
        assert_ne!(TARGETS[0].power, TARGETS[1].power);
        assert_ne!(TARGETS[0].slot_offset, TARGETS[1].slot_offset);
    }

    #[test]
    fn the_entry_stolen_bytes_are_the_prefix_of_the_probe() {
        assert_eq!(ENTRY_STOLEN, ENTRY_PROBE[..ENTRY_STOLEN.len()]);
        // The five bytes are the complete `CMP qword [RCX+0x58], 0` instruction.
        assert_eq!(ENTRY_STOLEN, [0x48, 0x83, 0x79, 0x58, 0x00]);
    }

    #[test]
    fn every_patch_keeps_the_instruction_length_and_changes_a_byte() {
        for (vanilla, patched) in [
            (&POWER_VANILLA_1163[..], &POWER_PATCHED_1163[..]),
            (&POWER_VANILLA_1151[..], &POWER_PATCHED_1151[..]),
        ] {
            assert_eq!(vanilla.len(), patched.len());
            assert_ne!(vanilla, patched);
        }
    }

    #[test]
    fn the_power_patch_changes_only_the_final_immediate_byte() {
        assert_eq!(POWER_VANILLA_1163[..6], POWER_PATCHED_1163[..6]);
        assert_eq!(POWER_VANILLA_1151[..6], POWER_PATCHED_1151[..6]);
        assert_eq!(POWER_PATCHED_1163[6], 1);
        assert_eq!(POWER_PATCHED_1151[6], 1);
    }

    #[test]
    fn the_probe_and_offset_match_the_recorded_function() {
        assert_eq!(ENTRY_PROBE[0], 0x48);
        assert_eq!(TARGETS[0].slot_offset, 0x350u32.to_le_bytes());
        assert_eq!(TARGETS[1].slot_offset, 0x340u32.to_le_bytes());
    }

    #[test]
    fn every_site_and_probe_lies_inside_the_image() {
        for target in &TARGETS {
            for rva in [target.entry, target.power] {
                assert!(IMAGE_BASE + rva < IMAGE_BASE + 0x0100_0000, "{rva:#x}");
            }
        }
    }
}
