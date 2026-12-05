//! Read-only guard for the unpacking executable.
//!
//! The Steam build decrypts itself while the Modloader starts, so the first reads can land on
//! unreadable pages. `readable` answers whether a byte range may be read right now; the caller
//! retries.

use std::mem::{size_of, MaybeUninit};

use windows_sys::Win32::System::Memory::{
    VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_COMMIT, PAGE_GUARD, PAGE_NOACCESS,
};

/// True when `size` bytes at `address` are committed, readable and guard-free.
pub(crate) fn readable(address: usize, size: usize) -> bool {
    if address < 0x1_0000 {
        return false;
    }

    let mut information = MaybeUninit::<MEMORY_BASIC_INFORMATION>::uninit();
    // SAFETY: VirtualQuery only inspects an address; the buffer is sized and aligned for the struct.
    let queried = unsafe {
        VirtualQuery(
            address as *const _,
            information.as_mut_ptr(),
            size_of::<MEMORY_BASIC_INFORMATION>(),
        )
    };
    if queried != size_of::<MEMORY_BASIC_INFORMATION>() {
        return false;
    }

    // SAFETY: VirtualQuery returned a complete structure.
    let information = unsafe { information.assume_init() };
    if information.State != MEM_COMMIT
        || information.Protect == PAGE_NOACCESS
        || information.Protect & PAGE_GUARD != 0
    {
        return false;
    }

    let region_offset = address.saturating_sub(information.BaseAddress as usize);
    size <= information.RegionSize.saturating_sub(region_offset)
}

/// Borrows `size` bytes at `address` as a byte slice.
///
/// # Safety
///
/// The caller has proved the range readable and must not write through the slice.
pub(crate) unsafe fn bytes<'a>(address: usize, size: usize) -> &'a [u8] {
    // SAFETY: the caller guarantees the range is readable for exactly this length.
    unsafe { std::slice::from_raw_parts(address as *const u8, size) }
}
