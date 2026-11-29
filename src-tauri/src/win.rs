//! The few Windows API calls Headroom needs: free disk space, the Recycle Bin, and
//! starting an uninstaller with the admin prompt.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHEmptyRecycleBinW,
    SHQUERYRBINFO, SHQueryRecycleBinW, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

/// (total, free) bytes of the disk that holds `path`.
pub fn disk(path: &Path) -> Option<(u64, u64)> {
    let p = wide(path.as_os_str());
    let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
    // SAFETY: `p` is a NUL-terminated wide string; the out pointers are valid u64s.
    let ok = unsafe { GetDiskFreeSpaceExW(p.as_ptr(), &mut avail, &mut total, &mut free) };
    (ok != 0).then_some((total, free))
}

/// (bytes, items) in the Recycle Bins of all drives.
pub fn recycle_bin() -> Option<(u64, u64)> {
    let mut info: SHQUERYRBINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHQUERYRBINFO>() as u32;
    // SAFETY: a null root means all drives; `info` is a valid, sized struct.
    let hr = unsafe { SHQueryRecycleBinW(std::ptr::null(), &mut info) };
    (hr >= 0).then(|| (info.i64Size.max(0) as u64, info.i64NumItems.max(0) as u64))
}

/// Empty the Recycle Bins of all drives, without Windows' own dialog.
pub fn empty_recycle_bin() -> Result<(), String> {
    // SAFETY: no window, null root (all drives), plain flags.
    let hr = unsafe {
        SHEmptyRecycleBinW(std::ptr::null_mut(), std::ptr::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND)
    };
    // E_UNEXPECTED: the bin was already empty.
    if hr >= 0 || hr as u32 == 0x8000_FFFF { Ok(()) } else { Err(format!("Could not empty the Recycle Bin (0x{:08X})", hr as u32)) }
}

/// Start `program` with `params` (one command-line string, passed as is) and
/// wait until it exits. `admin` shows the Windows admin prompt first.
pub fn run_and_wait(program: &str, params: &str, admin: bool) -> Result<(), String> {
    let file = wide(OsStr::new(program));
    let args = wide(OsStr::new(params));
    let verb = wide(OsStr::new(if admin { "runas" } else { "open" }));
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = args.as_ptr();
    info.nShow = SW_SHOWNORMAL;
    // SAFETY: every string outlives the call; `info` is zeroed and sized.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        let e = std::io::Error::last_os_error();
        return Err(if e.raw_os_error() == Some(1223) { "The admin prompt was cancelled".into() } else { format!("{program}: {e}") });
    }
    if info.hProcess.is_null() {
        return Ok(());
    }
    let mut code = 0u32;
    // SAFETY: hProcess is a live process handle we own and close once.
    unsafe {
        WaitForSingleObject(info.hProcess, INFINITE);
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
    }
    if code == 0 { Ok(()) } else { Err(format!("{} stopped with code {code}", std::path::Path::new(program).file_stem().map_or(program.into(), |s| s.to_string_lossy()))) }
}
