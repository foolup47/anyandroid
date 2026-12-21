//! The platform's side of a load: a reservation, a copy, a protection change, and what the hardware actually
//! holds. This is the only module in the crate that knows which operating system it is on.
//!
//! Unix gets `mmap` and `mprotect`, Windows gets `VirtualAlloc`, `VirtualProtect` and `VirtualQuery`. Both are
//! declared here rather than pulled in as a dependency, because a loader whose whole platform surface is three
//! system calls should be readable in one file, and because the crate's tests and the mapping do not need the
//! platform at all: [`crate::map::Memory`] is what they use, and this is one implementation of it.
//!
//! [`Pages::hardware`] exists for the acceptance row rather than for the loader: a row that reports the
//! protection a page has must report what the hardware holds, not what the loader believes it asked for, and
//! those are two different questions (docs/PLAN-M6.md's A1 names the second one as a failure).

use crate::map::{Error, Memory};
use crate::protect::{Protect, GRANULARITY};

/// A reservation from the operating system, protected at allocation granularity.
#[derive(Debug)]
pub struct Pages {
    base: u64,
    size: u64,
}

/// The last error the platform reported, as a number, because the two systems disagree about everything else.
fn last_error() -> i64 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as i64
}

#[cfg(unix)]
mod sys {
    extern "C" {
        pub fn mmap(
            address: *mut u8,
            length: usize,
            protect: i32,
            flags: i32,
            fd: i32,
            offset: i64,
        ) -> *mut u8;
        pub fn mprotect(address: *mut u8, length: usize, protect: i32) -> i32;
    }

    pub const READ: i32 = 1;
    pub const WRITE: i32 = 2;
    pub const EXEC: i32 = 4;
    pub const PRIVATE: i32 = 2;
    pub const ANONYMOUS: i32 = 0x20;
    pub const FAILED: isize = -1;

    pub fn flags(protect: crate::protect::Protect) -> i32 {
        match protect {
            crate::protect::Protect::NoAccess => 0,
            crate::protect::Protect::ReadOnly => READ,
            crate::protect::Protect::ExecuteRead => READ | EXEC,
            crate::protect::Protect::ReadWrite => READ | WRITE,
            crate::protect::Protect::ExecuteReadWrite => READ | WRITE | EXEC,
        }
    }
}

#[cfg(windows)]
mod sys {
    extern "system" {
        pub fn VirtualAlloc(address: *mut u8, size: usize, kind: u32, protect: u32) -> *mut u8;
        pub fn VirtualProtect(
            address: *mut u8,
            size: usize,
            protect: u32,
            previous: *mut u32,
        ) -> i32;
        pub fn VirtualQuery(address: *const u8, buffer: *mut u8, length: usize) -> usize;
    }

    pub const RESERVE_AND_COMMIT: u32 = 0x3000;
    pub const NO_ACCESS: u32 = 0x01;
    pub const READ_ONLY: u32 = 0x02;
    pub const READ_WRITE: u32 = 0x04;
    pub const EXECUTE_READ: u32 = 0x20;
    pub const EXECUTE_READ_WRITE: u32 = 0x40;

    pub fn flags(protect: crate::protect::Protect) -> u32 {
        match protect {
            crate::protect::Protect::NoAccess => NO_ACCESS,
            crate::protect::Protect::ReadOnly => READ_ONLY,
            crate::protect::Protect::ExecuteRead => EXECUTE_READ,
            crate::protect::Protect::ReadWrite => READ_WRITE,
            crate::protect::Protect::ExecuteReadWrite => EXECUTE_READ_WRITE,
        }
    }

    pub fn name(protect: u32) -> String {
        let name = match protect & 0xff {
            NO_ACCESS => "no-access",
            READ_ONLY => "read-only",
            READ_WRITE => "read-write",
            EXECUTE_READ => "read-execute",
            EXECUTE_READ_WRITE => "read-write-execute",
            _ => "an unnamed protection",
        };
        format!("{} (0x{:02x})", name, protect & 0xff)
    }
}

#[cfg(not(any(unix, windows)))]
compile_error!("the loader has a platform backend for unix and for windows, and this is neither");

impl Default for Pages {
    fn default() -> Pages {
        Pages::new()
    }
}

impl Pages {
    /// Nothing reserved yet.
    pub fn new() -> Pages {
        Pages { base: 0, size: 0 }
    }

    /// The bytes the operating system has to be asked for: a protection change names allocation granularity,
    /// so a reservation smaller than one unit is rounded up to it.
    fn rounded(size: u64) -> u64 {
        size.div_ceil(GRANULARITY) * GRANULARITY
    }

    /// Where the reservation starts, once there is one.
    pub fn base(&self) -> u64 {
        self.base
    }

    /// How many bytes the reservation covers, which is the rounded size the platform was asked for - a row compares
    /// it against the allocation granule rather than assuming it (docs/DECISIONS.md entry 304).
    pub fn size(&self) -> u64 {
        self.size
    }

    /// What the hardware actually holds at `at`, in the platform's own words, or `None` when `at` is in no
    /// mapping. This is the third thing a protection row reports beside the intent and the union.
    #[cfg(unix)]
    pub fn hardware(&self, at: u64) -> Option<String> {
        let maps = std::fs::read_to_string("/proc/self/maps").ok()?;
        for line in maps.lines() {
            let mut fields = line.split_whitespace();
            let range = fields.next()?;
            let permissions = fields.next()?;
            let (start, end) = range.split_once('-')?;
            let start = u64::from_str_radix(start, 16).ok()?;
            let end = u64::from_str_radix(end, 16).ok()?;
            if at >= start && at < end {
                return Some(permissions.to_string());
            }
        }
        None
    }

    /// What the hardware actually holds at `at`, from `VirtualQuery`. The buffer is `MEMORY_BASIC_INFORMATION`
    /// on x86_64: base, allocation base, allocation protection, partition, region size, state, protection,
    /// type, which puts `Protect` at byte 36 of 48.
    #[cfg(windows)]
    pub fn hardware(&self, at: u64) -> Option<String> {
        let mut buffer = [0u8; 48];
        let written =
            unsafe { sys::VirtualQuery(at as *const u8, buffer.as_mut_ptr(), buffer.len()) };
        let protect = if buffer.len() >= 40 {
            u32::from_le_bytes([buffer[36], buffer[37], buffer[38], buffer[39]])
        } else {
            0
        };
        if written != buffer.len() || protect == 0 {
            // None says only that the platform did not answer, and a caller reading it learns nothing about why - which is
            // where the Windows run of the granule probe stopped: the mapping had succeeded, every segment's pages were
            // there, and the protection comparison had nothing to compare against (docs/DECISIONS.md entry 680). The two
            // numbers are printed instead, so the next run says whether VirtualQuery wrote a short buffer or a zero
            // Protect word, and what it wrote.
            eprintln!(
                "granule: VirtualQuery at {at:#x} wrote {written} of {} byte(s), Protect word {protect:#x}",
                buffer.len()
            );
            return None;
        }
        Some(sys::name(protect))
    }

    fn check(&self, at: u64, size: u64) -> Result<(), Error> {
        let end = at
            .checked_add(size)
            .ok_or(Error::NotReserved { at, size })?;
        let limit = self
            .base
            .checked_add(self.size)
            .ok_or(Error::NotReserved { at, size })?;
        if self.base == 0 || at < self.base || end > limit {
            return Err(Error::NotReserved { at, size });
        }
        Ok(())
    }
}

impl Memory for Pages {
    fn reserve(&mut self, size: u64) -> Result<u64, Error> {
        // The tracker names 64 KB regions, and a region's base can fall below the reservation if the
        // reservation is only page-aligned, so the platform is asked for one unit more than is needed and the
        // base is moved up to the unit a protection change has to name. `mmap` gives 4 KB alignment, and a load
        // that protected a region starting below its own reservation would be refused by its own bookkeeping.
        let size = Pages::rounded(size.max(GRANULARITY));
        #[cfg(unix)]
        let base = unsafe {
            sys::mmap(
                std::ptr::null_mut(),
                (size + GRANULARITY) as usize,
                sys::READ | sys::WRITE,
                sys::PRIVATE | sys::ANONYMOUS,
                -1,
                0,
            )
        };
        #[cfg(unix)]
        if base as isize == sys::FAILED {
            return Err(Error::Platform {
                call: "mmap",
                code: last_error(),
            });
        }
        #[cfg(windows)]
        let base = unsafe {
            sys::VirtualAlloc(
                std::ptr::null_mut(),
                (size + GRANULARITY) as usize,
                sys::RESERVE_AND_COMMIT,
                sys::READ_WRITE,
            )
        };
        #[cfg(windows)]
        if base.is_null() {
            return Err(Error::Platform {
                call: "VirtualAlloc",
                code: last_error(),
            });
        }
        let base = ((base as u64) + GRANULARITY - 1) & !(GRANULARITY - 1);
        self.base = base;
        self.size = size;
        Ok(self.base)
    }

    fn write(&mut self, at: u64, bytes: &[u8]) -> Result<(), Error> {
        self.check(at, bytes.len() as u64)?;
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len());
        }
        Ok(())
    }

    fn read(&self, at: u64, into: &mut [u8]) -> Result<(), Error> {
        self.check(at, into.len() as u64)?;
        unsafe {
            std::ptr::copy_nonoverlapping(at as *const u8, into.as_mut_ptr(), into.len());
        }
        Ok(())
    }

    fn protect(&mut self, at: u64, size: u64, protect: Protect) -> Result<(), Error> {
        self.check(at, size)?;
        #[cfg(unix)]
        if unsafe { sys::mprotect(at as *mut u8, size as usize, sys::flags(protect)) } != 0 {
            return Err(Error::Platform {
                call: "mprotect",
                code: last_error(),
            });
        }
        #[cfg(windows)]
        {
            let mut previous = 0u32;
            if unsafe {
                sys::VirtualProtect(
                    at as *mut u8,
                    size as usize,
                    sys::flags(protect),
                    &mut previous,
                )
            } == 0
            {
                return Err(Error::Platform {
                    call: "VirtualProtect",
                    code: last_error(),
                });
            }
        }
        Ok(())
    }
}
