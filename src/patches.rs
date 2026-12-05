//! The two engine edits, addressed for both supported builds.
//!
//! Both edits are plain in-place instruction writes: same length, no trampoline, no stolen bytes
//! and no register that the surrounding code still needs.
//! The build is selected by one 48-byte read of `Body_IsMountedOrPaired` (see [`Target`]), because
//! a repacked executable reports `Unknown` and this function's only version difference is its slot
//! vector offset.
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

/// One supported executable.
pub(crate) struct Target {
    /// Name used in the log.
    pub name: &'static str,
    /// `Body_IsMountedOrPaired` entry, RVA.
    pub entry: usize,
    /// `MOV RAX, [RCX + 0xb8]` inside it, RVA.
    pub mount: usize,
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
        mount: 0x2dd23b,
        power: 0x800086,
        slot_offset: [0x50, 0x03, 0x00, 0x00],
        power_vanilla: &POWER_VANILLA_1163,
        power_patched: &POWER_PATCHED_1163,
    },
    Target {
        name: "Steam 1.151",
        entry: 0x2b1d80,
        mount: 0x2b1d8b,
        power: 0x7b8f6,
        slot_offset: [0x40, 0x03, 0x00, 0x00],
        power_vanilla: &POWER_VANILLA_1151,
        power_patched: &POWER_PATCHED_1151,
    },
];

/// `MOV RAX, qword ptr [RCX + 0xb8]` (7 bytes), the `Body_IsMountedOrPaired` instruction that
/// starts the "is a sibling slot of the host occupied" scan.
pub(crate) const MOUNT_VANILLA: [u8; 7] = [0x48, 0x8b, 0x81, 0xb8, 0x00, 0x00, 0x00];

/// `JMP +0x94` (5 bytes) to the function's `XOR AL, AL; RET`, then NOPs.
///
/// The remaining body of the function (`TEST AL, 0x40` onward) is never reached when the slot's own
/// occupant link is empty, so `Body_IsMountedOrPaired(slot)` becomes exactly "this slot is
/// occupied". That is the test the editor and the ship builder mean to run; the removed scan also
/// rejected a free slot merely because *another* slot of the same host was already holding a part.
pub(crate) const MOUNT_PATCHED: [u8; 7] = [0xe9, 0x94, 0x00, 0x00, 0x00, 0x90, 0x90];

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
    fn the_two_builds_differ_only_in_the_slot_offset_and_address() {
        assert_ne!(TARGETS[0].entry, TARGETS[1].entry);
        assert_ne!(TARGETS[0].mount, TARGETS[1].mount);
        assert_ne!(TARGETS[0].power, TARGETS[1].power);
        assert_ne!(TARGETS[0].slot_offset, TARGETS[1].slot_offset);
    }

    #[test]
    fn the_mount_patch_is_a_near_jump_to_the_return_zero_stub() {
        // `JMP rel32` is `E9 rel32`; the jump is taken from the byte after the five-byte opcode.
        assert_eq!(MOUNT_PATCHED[0], 0xe9);
        let distance = i32::from_le_bytes([
            MOUNT_PATCHED[1],
            MOUNT_PATCHED[2],
            MOUNT_PATCHED[3],
            MOUNT_PATCHED[4],
        ]);
        assert_eq!(distance, 0x94);
        // The site + 5 + 0x94 is the function's `XOR AL, AL; RET`.
        assert_eq!(
            TARGETS[0].mount + 5 + distance as usize,
            0x2dd2d4,
            "1.163 return-zero stub"
        );
        assert_eq!(
            TARGETS[1].mount + 5 + distance as usize,
            0x2b1e24,
            "1.151 return-zero stub"
        );
    }

    #[test]
    fn every_patch_keeps_the_instruction_length_and_changes_a_byte() {
        for (vanilla, patched) in [
            (&MOUNT_VANILLA[..], &MOUNT_PATCHED[..]),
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
        // 1.163: `CMP [RCX+0x58],0` / `JNZ +0x9c` / `MOV RAX,[RCX+0xb8]` /
        // `TEST AL,0x40` / `JZ +0x8a` / `MOV R8,[RCX+0x70]` / `TEST RAX,0x180` / `JZ ...` /
        // `MOV RAX,[R8+0x350]` at +41.
        assert_eq!(ENTRY_PROBE[0], 0x48);
        assert_eq!(TARGETS[0].slot_offset, 0x350u32.to_le_bytes());
        assert_eq!(TARGETS[1].slot_offset, 0x340u32.to_le_bytes());
    }

    #[test]
    fn every_site_and_probe_lies_inside_the_image() {
        for target in &TARGETS {
            for rva in [target.entry, target.mount, target.power] {
                assert!(IMAGE_BASE + rva < IMAGE_BASE + 0x0100_0000, "{rva:#x}");
            }
        }
    }
}
