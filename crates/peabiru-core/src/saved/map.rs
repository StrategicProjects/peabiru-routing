//! A file mapped into memory, read-only, by the system's own calls: the
//! standard library has none for it. Where they are not known to be as
//! declared here, [`map`] gives nothing and the file is read instead.

use crate::flat::Owner;
use std::fs::File;
use std::io;

/// The first `len` bytes of `file`, at least one, which it has; `None` where
/// files are not mapped: anywhere but on 64-bit Unix systems whose `mmap`
/// takes the constants and the 64-bit offset below. (On 32-bit ones the
/// type of the offset varies, and the network of a country may not fit the
/// addresses.)
pub(crate) fn map(file: &File, len: u64) -> Option<io::Result<Owner>> {
    sys::map(file, len)
}

#[cfg(all(
    target_pointer_width = "64",
    any(
        target_vendor = "apple",
        target_os = "linux",
        target_os = "android",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd",
        target_os = "dragonfly"
    )
))]
mod sys {
    use crate::flat::Owner;
    use std::ffi::{c_int, c_void};
    use std::fs::File;
    use std::io;
    use std::os::fd::AsRawFd as _;
    use std::ptr::NonNull;

    pub(super) fn map(file: &File, len: u64) -> Option<io::Result<Owner>> {
        Some(Mapping::of(file, len).map(Owner::new))
    }

    // the same numbers on all the systems above
    const PROT_READ: c_int = 1;
    const MAP_PRIVATE: c_int = 2;

    extern "C" {
        fn mmap(
            addr: *mut c_void,
            len: usize,
            prot: c_int,
            flags: c_int,
            fd: c_int,
            offset: i64,
        ) -> *mut c_void;
        fn munmap(addr: *mut c_void, len: usize) -> c_int;
    }

    /// The bytes of a file, mapped until this is dropped.
    struct Mapping {
        at: NonNull<u8>,
        len: usize,
    }

    // SAFETY: the mapping belongs to the process, not to a thread: any may
    // read it, and any may unmap it, which happens once, in `drop`.
    unsafe impl Send for Mapping {}
    // SAFETY: as above; through `&Mapping` it is only read.
    unsafe impl Sync for Mapping {}

    impl Mapping {
        /// Map the first `len` bytes of `file`, which has them: reading past
        /// the end of the file would end the process.
        fn of(file: &File, len: u64) -> io::Result<Mapping> {
            let len = isize::try_from(len).map_err(|_| io::ErrorKind::OutOfMemory)? as usize;
            // SAFETY: a new private, read-only mapping at an address of the
            // system's choice, which touches no memory of this program. The
            // declaration is that of the C library of these systems
            // (`off_t` is 64 bits wide on each), and the arguments are
            // checked by the system: a length of 0 or a file that cannot be
            // mapped is an error.
            let at = unsafe {
                mmap(
                    std::ptr::null_mut(),
                    len,
                    PROT_READ,
                    MAP_PRIVATE,
                    file.as_raw_fd(),
                    0,
                )
            };
            if at as isize == -1 {
                return Err(io::Error::last_os_error());
            }
            let at = NonNull::new(at.cast()).ok_or(io::ErrorKind::OutOfMemory)?;
            Ok(Mapping { at, len })
        }
    }

    impl AsRef<[u8]> for Mapping {
        fn as_ref(&self) -> &[u8] {
            // SAFETY: `at` is the start of a readable mapping of `len`
            // bytes (`isize::MAX` at most), which stays until `self` is
            // dropped; any bytes are `u8`s, and `u8` needs no alignment.
            // This program never writes to the mapping, which is private and
            // read-only. That no other program changes or cuts the file
            // while it is mapped is asked of the caller
            // (`Network::open`): nothing here can see to it.
            unsafe { std::slice::from_raw_parts(self.at.as_ptr(), self.len) }
        }
    }

    impl Drop for Mapping {
        fn drop(&mut self) {
            // SAFETY: the mapping `mmap` gave, whole, unmapped once. What it
            // lends borrows from `self`, or from the reference count that
            // `self` is in (`crate::flat`), so nothing points into it now.
            let _ = unsafe { munmap(self.at.as_ptr().cast(), self.len) };
        }
    }
}

#[cfg(not(all(
    target_pointer_width = "64",
    any(
        target_vendor = "apple",
        target_os = "linux",
        target_os = "android",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd",
        target_os = "dragonfly"
    )
)))]
mod sys {
    use crate::flat::Owner;
    use std::{fs::File, io};

    pub(super) fn map(_: &File, _: u64) -> Option<io::Result<Owner>> {
        None
    }
}
