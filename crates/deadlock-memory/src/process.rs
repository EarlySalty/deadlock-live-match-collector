//! Windows [`MemoryReader`] backend. Read-only by construction.
//!
//! The only Win32 calls made are `OpenProcess`, `ReadProcessMemory`, `VirtualQueryEx`,
//! the Toolhelp32 snapshot family, and `CloseHandle`, plus the calling thread's own
//! priority for [`crate::priority`]. There is deliberately no write path.

use std::ffi::c_void;
use std::path::PathBuf;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_PARTIAL_COPY, FALSE, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, PROCESSENTRY32W,
    Process32FirstW, Process32NextW, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQueryEx};
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetThreadPriority, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    SetThreadPriority,
};

use crate::error::{Error, Result};
use crate::mem::{MemoryReader, Module, Region};
use crate::region;

/// Access mask for the reading handle: query + read, nothing else.
///
/// Matches the original binary's `OpenProcess(0x410, ...)`.
pub const ACCESS_READ: u32 = PROCESS_QUERY_INFORMATION | PROCESS_VM_READ;

/// Access mask for a query-only handle, as the original uses for region enumeration.
pub const ACCESS_QUERY: u32 = PROCESS_QUERY_INFORMATION;

/// The calling thread's priority level.
///
/// `GetCurrentThread` returns a pseudo-handle that is always valid for the calling
/// thread and needs no closing.
pub(crate) fn thread_priority() -> i32 {
    unsafe { GetThreadPriority(GetCurrentThread()) }
}

/// Set the calling thread's priority level; false if Windows refused.
///
/// Uses the same always-valid pseudo-handle as [`thread_priority`]; only the calling
/// thread is changed.
pub(crate) fn set_thread_priority(priority: i32) -> bool {
    unsafe { SetThreadPriority(GetCurrentThread(), priority) != 0 }
}

/// An open, read-only handle to a process.
#[derive(Debug)]
pub struct Process {
    handle: HANDLE,
    pid: u32,
}

/// A process handle is a kernel object reference. `ReadProcessMemory` and
/// `VirtualQueryEx` are thread-safe against the same handle, and this type exposes no
/// interior mutability, so moving it across threads is sound. Required so `Reader` can
/// live behind an `Arc` in a polling thread.
unsafe impl Send for Process {}

/// No `&self` method mutates anything, so concurrent shared access cannot race.
unsafe impl Sync for Process {}

/// Whether `handle` is a real handle rather than one of the two failure sentinels
/// (`NULL` and `INVALID_HANDLE_VALUE`) that Win32 open calls return.
fn is_live_handle(handle: HANDLE) -> bool {
    !handle.is_null() && handle != INVALID_HANDLE_VALUE
}

/// Close a handle that its single owner obtained from `OpenProcess` or
/// `CreateToolhelp32Snapshot`.
///
/// Callers are `Drop` impls of non-`Copy`, non-`Clone` owners, so each handle reaches
/// this exactly once. Sentinel values are skipped.
fn close_owned_handle(handle: HANDLE) {
    if is_live_handle(handle) {
        unsafe { CloseHandle(handle) };
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        close_owned_handle(self.handle);
    }
}

/// `GetLastError` for the calling thread.
///
/// It takes no arguments, touches only the caller's own thread-local error slot and
/// cannot fail, so it is sound to call at any time.
fn last_error() -> u32 {
    unsafe { GetLastError() }
}

fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// A `PROCESSENTRY32W` ready for `Process32FirstW`.
///
/// The struct holds only integers and fixed-size arrays, so all-zeroes is a valid value.
/// Win32 requires it zeroed with `dwSize` set before the walk.
fn empty_process_entry() -> PROCESSENTRY32W {
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    entry
}

/// A `MODULEENTRY32W` ready for `Module32FirstW`, under the same rules as
/// [`empty_process_entry`].
fn empty_module_entry() -> MODULEENTRY32W {
    let mut entry: MODULEENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
    entry
}

/// One `VirtualQueryEx` call for `addr` in the target process.
///
/// `mbi` starts as all-zeroes, which is valid for a struct of integers and pointers, and
/// is a live local of exactly the size passed. `addr` is only queried, never
/// dereferenced. `None` when the query fails.
fn query_region(handle: HANDLE, addr: u64) -> Option<MEMORY_BASIC_INFORMATION> {
    let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let n = unsafe {
        VirtualQueryEx(
            handle,
            addr as *const c_void,
            &mut mbi,
            std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
        )
    };
    (n != 0).then_some(mbi)
}

/// One `ReadProcessMemory` call into `buf`; returns whether Win32 reported success and
/// the byte count it wrote.
///
/// `buf` is a live, exclusively borrowed slice and `buf.len()` is its true length, so
/// the only memory written in this process is inside it. `addr` lives in the target
/// process and is never dereferenced here: an invalid one fails the call instead of
/// faulting.
fn read_remote(handle: HANDLE, addr: u64, buf: &mut [u8]) -> (bool, usize) {
    let mut got: usize = 0;
    let ok = unsafe {
        ReadProcessMemory(
            handle,
            addr as *const c_void,
            buf.as_mut_ptr() as *mut c_void,
            buf.len(),
            &mut got,
        )
    };
    (ok != FALSE, got)
}

/// How many leading bytes of a partial read are usable.
///
/// A range running into an inaccessible page fails with `ERROR_PARTIAL_COPY` after
/// transferring the bytes up to it, so `got` is kept then. Any other failure leaves `got`
/// unspecified and counts as nothing read. Field crash reports showed a count far larger
/// than the buffer, so the result is clamped to `len`.
fn usable_partial_bytes(ok: bool, error: impl FnOnce() -> u32, got: usize, len: usize) -> usize {
    if !ok && error() != ERROR_PARTIAL_COPY {
        return 0;
    }
    got.min(len)
}

/// RAII wrapper so early returns inside the snapshot loops still close the handle.
struct Snapshot(HANDLE);

impl Drop for Snapshot {
    fn drop(&mut self) {
        close_owned_handle(self.0);
    }
}

impl Snapshot {
    /// Both arguments are plain integers; the call returns a fresh handle or a sentinel.
    fn new(flags: u32, pid: u32) -> Option<Self> {
        let h = unsafe { CreateToolhelp32Snapshot(flags, pid) };
        is_live_handle(h).then_some(Snapshot(h))
    }

    /// First process entry. The snapshot outlives the walk and `entry` is a correctly
    /// sized, initialised struct that Win32 only writes through the pointer given.
    fn first_process(&self, entry: &mut PROCESSENTRY32W) -> bool {
        unsafe { Process32FirstW(self.0, entry) != FALSE }
    }

    /// Next process entry, under the same conditions as [`Snapshot::first_process`].
    fn next_process(&self, entry: &mut PROCESSENTRY32W) -> bool {
        unsafe { Process32NextW(self.0, entry) != FALSE }
    }

    /// First module entry, under the same conditions as [`Snapshot::first_process`].
    fn first_module(&self, entry: &mut MODULEENTRY32W) -> bool {
        unsafe { Module32FirstW(self.0, entry) != FALSE }
    }

    /// Next module entry, under the same conditions as [`Snapshot::first_process`].
    fn next_module(&self, entry: &mut MODULEENTRY32W) -> bool {
        unsafe { Module32NextW(self.0, entry) != FALSE }
    }
}

impl Process {
    /// Find the pid of the first process whose image name matches `exe_name`
    /// (case-insensitive).
    pub fn find_pid(exe_name: &str) -> Option<u32> {
        let snap = Snapshot::new(TH32CS_SNAPPROCESS, 0)?;
        let mut entry = empty_process_entry();
        let mut ok = snap.first_process(&mut entry);
        while ok {
            if wide_to_string(&entry.szExeFile).eq_ignore_ascii_case(exe_name) {
                return Some(entry.th32ProcessID);
            }
            ok = snap.next_process(&mut entry);
        }
        None
    }

    /// Three integer arguments; returns a fresh handle this type then owns, or null.
    fn open(pid: u32, access: u32) -> Result<Self> {
        let handle = unsafe { OpenProcess(access, FALSE, pid) };
        if handle.is_null() {
            return Err(Error::OpenProcess {
                pid,
                os: last_error(),
            });
        }
        Ok(Process { handle, pid })
    }

    /// Find `exe_name` and open it for reading.
    pub fn attach(exe_name: &str) -> Result<Self> {
        let pid =
            Self::find_pid(exe_name).ok_or_else(|| Error::ProcessNotFound(exe_name.to_string()))?;
        Self::open(pid, ACCESS_READ)
    }

    /// Raw handle, for callers that need their own read-only Win32 calls.
    ///
    /// # Safety
    /// Valid only for the lifetime of this `Process`. It was opened without write
    /// access, so writes through it will fail.
    pub unsafe fn raw_handle(&self) -> HANDLE {
        self.handle
    }

    /// The error for a failed toolhelp snapshot or module walk.
    ///
    /// A live process always has its own image mapped, so an empty walk means the
    /// process exited between opening and walking it. This is not `Registry` and not
    /// `ModuleNotFound`, which would read as a game update breaking the reader.
    fn gone(&self) -> Error {
        Error::ProcessGone {
            pid: self.pid,
            os: last_error(),
        }
    }
}

impl MemoryReader for Process {
    fn pid(&self) -> u32 {
        self.pid
    }

    fn read_into(&self, addr: u64, buf: &mut [u8]) -> Result<()> {
        if buf.is_empty() {
            return Ok(());
        }
        let (ok, got) = read_remote(self.handle, addr, buf);
        if !ok {
            return Err(Error::ReadMemory {
                addr,
                len: buf.len(),
                os: last_error(),
            });
        }
        if got != buf.len() {
            return Err(Error::ShortRead {
                addr,
                want: buf.len(),
                got,
            });
        }
        Ok(())
    }

    fn read_partial(&self, addr: u64, buf: &mut [u8]) -> usize {
        if buf.is_empty() {
            return 0;
        }
        let (ok, got) = read_remote(self.handle, addr, buf);
        usable_partial_bytes(ok, last_error, got, buf.len())
    }

    fn modules(&self) -> Result<Vec<Module>> {
        let snap = Snapshot::new(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, self.pid)
            .ok_or_else(|| self.gone())?;

        let mut out = Vec::new();
        let mut entry = empty_module_entry();
        let mut ok = snap.first_module(&mut entry);
        if !ok {
            return Err(self.gone());
        }
        while ok {
            out.push(Module {
                name: wide_to_string(&entry.szModule),
                base: entry.modBaseAddr as u64,
                size: entry.modBaseSize as usize,
                path: PathBuf::from(wide_to_string(&entry.szExePath)),
            });
            ok = snap.next_module(&mut entry);
        }
        Ok(out)
    }

    /// One `VirtualQueryEx` instead of a walk from the bottom of the address space.
    fn region_at(&self, addr: u64) -> Option<Region> {
        let mbi = query_region(self.handle, addr)?;
        let size = mbi.RegionSize;
        region::accepts(mbi.State, mbi.Protect, mbi.Type, size).then_some(Region {
            base: mbi.BaseAddress as u64,
            size,
        })
    }

    fn regions(&self) -> Result<Vec<Region>> {
        let mut out = Vec::new();
        let mut addr = region::SCAN_START;

        while (addr >> 16) < region::SCAN_END_SHIFTED {
            let Some(mbi) = query_region(self.handle, addr) else {
                if out.is_empty() && addr == region::SCAN_START {
                    return Err(Error::Registry(last_error()));
                }
                break;
            };

            let base = mbi.BaseAddress as u64;
            let size = mbi.RegionSize;

            if region::accepts(mbi.State, mbi.Protect, mbi.Type, size) {
                out.push(Region { base, size });
            }

            match next_scan_address(addr, base, size) {
                Some(next) => addr = next,
                None => break,
            }
        }
        Ok(out)
    }
}

/// The address after a region, or `None` when it would not move the walk forward, so a
/// bogus region size ends the scan instead of spinning.
fn next_scan_address(addr: u64, base: u64, size: usize) -> Option<u64> {
    let next = base.saturating_add(size as u64);
    (next > addr).then_some(next)
}

#[cfg(test)]
mod access_tests {
    use super::{ACCESS_READ, ERROR_PARTIAL_COPY, next_scan_address, usable_partial_bytes};

    #[test]
    fn the_game_is_opened_with_query_and_read_rights_only() {
        assert_eq!(ACCESS_READ, 0x0410);
    }

    #[test]
    fn partial_copy_keeps_the_bytes_before_the_bad_page_and_clamps_the_count() {
        assert_eq!(usable_partial_bytes(false, || ERROR_PARTIAL_COPY, 3, 8), 3);
        assert_eq!(usable_partial_bytes(false, || ERROR_PARTIAL_COPY, 99, 8), 8);
        assert_eq!(usable_partial_bytes(false, || 5, 3, 8), 0);
        assert_eq!(usable_partial_bytes(true, || 0, 99, 8), 8);
    }

    #[test]
    fn a_region_that_does_not_advance_ends_the_scan() {
        assert_eq!(next_scan_address(0x2000, 0x1000, 0x1000), None);
        assert_eq!(next_scan_address(0x2000, 0x2000, 0x1000), Some(0x3000));
        assert_eq!(next_scan_address(0x2000, u64::MAX, 4), None);
    }
}
