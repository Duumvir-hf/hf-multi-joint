//! The class-aware replacement for `Body_IsMountedOrPaired`.
//!
//! Vanilla's rule is "a slot of this class is taken when any slot of that class on the same host
//! is occupied", with two classes:
//!
//! * joint slots (`0x180` set): `2003` / `2019`;
//! * rigid interior slots (`0x40` set, `0x180` clear): `1097` / `1609` / `1105`.
//!
//! The vanilla joint-slot scan also counts *joint* siblings, which is the one-joint-per-block
//! limit. It must not: several joint slots are the point of the mod.
//! The two cross-class rules are real, though:
//!
//! * a joint body inside a block blocks that block's rigid interior slots (no fuel inside an
//!   engine), and
//! * a rigid interior part blocks the block's joint slots.
//!
//! So the replacement ignores same-class occupancy and keeps cross-class occupancy.
//! Slots without `0x40` (`5`, `274`, `282`, ...) are never blocked by a sibling, as in vanilla.

use std::sync::atomic::{AtomicUsize, Ordering};

use patchy::Trampoline;

/// Slot fields, identical in 1.163 and 1.151.
const OCCUPANT: usize = 0x58;
const MASTER: usize = 0x70;
const MASK: usize = 0xb8;

/// `Body::m_slots` begin, set from the detected build (`+0x350` or `+0x340`).
static SLOTS_BEGIN: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn configure(slots_begin: usize) {
    SLOTS_BEGIN.store(slots_begin, Ordering::Relaxed);
}

/// True when an occupied `sibling_mask` slot on the same host must block a free `self_mask` slot.
///
/// Only the cross-class case blocks; same-class occupancy is allowed.
pub(crate) fn blocks(self_mask: u64, sibling_mask: u64) -> bool {
    if self_mask & 0x40 == 0 {
        return false;
    }

    if self_mask & 0x180 != 0 {
        // Joint slot: a rigid interior part blocks it, another joint does not.
        sibling_mask & 0x40 != 0 && sibling_mask & 0x180 == 0
    } else {
        // Rigid interior slot: a joint part blocks it.
        sibling_mask & 0x180 != 0
    }
}

/// The hooked `Body_IsMountedOrPaired(slot)`.
///
/// `slot + 0x58` is the slot's own occupant, `slot + 0x70` is the body that owns the slot and
/// `slot + 0xb8` is its type mask.
extern "C" fn is_mounted_or_paired(slot: *const u8) -> u8 {
    std::panic::catch_unwind(|| {
        // SAFETY: the game passes a live Slot; every read is bounds-free but the pointers are the
        // game's own and the callback only reads them.
        unsafe { answer(slot) }
    })
    .unwrap_or(0)
}

unsafe fn answer(slot: *const u8) -> u8 {
    if slot.is_null() {
        return 0;
    }

    // SAFETY: a live slot; the field offsets are the Slot layout of both supported builds.
    if unsafe { read_usize(slot.add(OCCUPANT)) } != 0 {
        return 1;
    }

    // SAFETY: same slot.
    let mask = unsafe { read_u64(slot.add(MASK)) };
    if mask & 0x40 == 0 {
        return 0;
    }

    // SAFETY: same slot.
    let host = unsafe { read_usize(slot.add(MASTER)) };
    let slots_begin = SLOTS_BEGIN.load(Ordering::Relaxed);
    if host == 0 || slots_begin == 0 {
        return 0;
    }

    // SAFETY: the host is a live Body; the vector header is two pointers.
    let begin = unsafe { read_usize((host as *const u8).add(slots_begin)) };
    let end = unsafe { read_usize((host as *const u8).add(slots_begin + 8)) };
    if begin == 0 || end < begin {
        return 0;
    }

    let count = (end - begin) / 8;
    if count > 4096 {
        // A plausible ship has at most a few dozen slots; refuse a corrupt vector.
        return 0;
    }

    for index in 0..count {
        // SAFETY: the vector was created by the game and the index is inside it.
        let sibling = unsafe { read_usize((begin as *const u8).add(index * 8)) };
        if sibling == 0 {
            continue;
        }
        // SAFETY: sibling is a live Slot pointer from the host's own vector.
        if unsafe { read_usize((sibling as *const u8).add(OCCUPANT)) } == 0 {
            continue;
        }
        // SAFETY: same sibling.
        let sibling_mask = unsafe { read_u64((sibling as *const u8).add(MASK)) };
        if blocks(mask, sibling_mask) {
            return 1;
        }
    }

    0
}

unsafe fn read_usize(address: *const u8) -> usize {
    // SAFETY: the caller guarantees the address is readable; the reads are deliberately unaligned.
    unsafe { std::ptr::read_unaligned(address as *const usize) }
}

unsafe fn read_u64(address: *const u8) -> u64 {
    // SAFETY: the caller guarantees the address is readable.
    unsafe { std::ptr::read_unaligned(address as *const u64) }
}

/// The function-entry thunk: `SUB RSP,8` / call the Rust callback / `ADD RSP,8` / `RET`.
///
/// A function entry has `RSP` 8 mod 16, so the padding is required before the call.
/// The callback returns the bool in `AL`, which is exactly the game's return value.
pub(crate) fn trampoline() -> Trampoline {
    let mut trampoline = Trampoline::new();
    trampoline.bytes(&[0x48, 0x83, 0xec, 0x08]); // SUB RSP, 8
    trampoline.absolute_call(is_mounted_or_paired as *const ());
    trampoline.bytes(&[0x48, 0x83, 0xc4, 0x08]); // ADD RSP, 8
    trampoline.bytes(&[0xc3]); // RET
    trampoline
}

#[cfg(test)]
mod tests {
    use super::*;

    const JOINT_2003: u64 = 0x7d3;
    const JOINT_2019: u64 = 0x7e3;
    const RIGID_1097: u64 = 0x449;
    const RIGID_1609: u64 = 0x649;
    const RIGID_1105: u64 = 0x451;
    const RIGID_EDGE: u64 = 0x5;
    const LEG_282: u64 = 0x11a;

    #[test]
    fn one_joint_does_not_block_another() {
        assert!(!blocks(JOINT_2003, JOINT_2003));
        assert!(!blocks(JOINT_2003, JOINT_2019));
        assert!(!blocks(JOINT_2019, JOINT_2003));
    }

    #[test]
    fn a_joint_blocks_the_rigid_interior_slots() {
        assert!(blocks(JOINT_2003, RIGID_1097));
        assert!(blocks(JOINT_2003, RIGID_1609));
        assert!(blocks(JOINT_2003, RIGID_1105));
    }

    #[test]
    fn a_rigid_interior_part_blocks_the_joint_slots() {
        assert!(blocks(RIGID_1097, JOINT_2003));
        assert!(blocks(RIGID_1609, JOINT_2003));
        assert!(blocks(RIGID_1105, JOINT_2019));
    }

    #[test]
    fn rigid_interior_slots_do_not_block_each_other() {
        assert!(!blocks(RIGID_1097, RIGID_1097));
        assert!(!blocks(RIGID_1609, RIGID_1097));
        assert!(!blocks(RIGID_1105, RIGID_1609));
    }

    #[test]
    fn edge_slots_never_block_and_are_never_blocked() {
        for self_mask in [RIGID_EDGE, JOINT_2003, RIGID_1097] {
            assert!(!blocks(self_mask, RIGID_EDGE));
        }
        assert!(!blocks(RIGID_EDGE, JOINT_2003));
        assert!(!blocks(RIGID_EDGE, RIGID_1097));
    }

    #[test]
    fn a_leg_blocks_rigid_interior_slots_but_not_joint_slots() {
        // Leg slots carry bit 0x100 (a vanilla leg is a separate body like a joint), so the
        // vanilla rigid-slot scan sees them. The joint branch requires 0x40, which legs lack.
        assert!(blocks(RIGID_1609, LEG_282));
        assert!(!blocks(JOINT_2003, LEG_282));
    }

    #[test]
    fn the_masks_are_the_recorded_vanilla_ones() {
        assert_eq!(JOINT_2003 & 0x180, 0x180);
        assert_eq!(JOINT_2019 & 0x180, 0x180);
        assert_eq!(RIGID_1097 & 0x40, 0x40);
        assert_eq!(RIGID_1097 & 0x180, 0);
        assert_eq!(RIGID_1609 & 0x40, 0x40);
        assert_eq!(RIGID_1609 & 0x180, 0);
        assert_eq!(RIGID_EDGE & 0x40, 0);
    }
}
