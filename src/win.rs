//! The few Windows API calls Headroom needs: free disk space, the Recycle Bin, and
//! starting an uninstaller with the admin prompt.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    PropertyStandardQuery, StorageDeviceProperty, IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
};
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

/// Internal drives other than the one that holds `home` (see `scan::is_data_drive`).
pub fn data_drives(home: &Path) -> Vec<PathBuf> {
    let home_letter = home.to_string_lossy().chars().next().map(|c| c.to_ascii_uppercase());
    // SAFETY: no arguments; returns a bit mask of drive letters.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| char::from(b'A' + i))
        .filter(|l| Some(*l) != home_letter)
        .filter_map(|l| {
            let root = format!("{l}:\\");
            // SAFETY: NUL-terminated wide string.
            let kind = unsafe { GetDriveTypeW(wide(OsStr::new(&root)).as_ptr()) };
            let (bus, removable) = bus_type(l)?;
            crate::scan::is_data_drive(kind, bus, removable).then(|| PathBuf::from(root))
        })
        .collect()
}

/// The bus a drive's disk hangs on (USB, SATA, NVMe...) and whether it says it is removable.
fn bus_type(letter: char) -> Option<(i32, bool)> {
    let dev = wide(OsStr::new(&format!("\\\\.\\{letter}:")));
    // SAFETY: NUL-terminated name; no access rights asked, only a property query follows.
    let h = unsafe { CreateFileW(dev.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut()) };
    if h == INVALID_HANDLE_VALUE {
        return None;
    }
    let q = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, QueryType: PropertyStandardQuery, AdditionalParameters: [0] };
    // Room for the descriptor and the text after it; u64s keep it aligned.
    let mut buf = [0u64; 128];
    let mut got = 0u32;
    // SAFETY: valid handle, input and output buffers with their true sizes.
    let ok = unsafe {
        let ok = DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&q as *const STORAGE_PROPERTY_QUERY).cast(),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            buf.as_mut_ptr().cast(),
            std::mem::size_of_val(&buf) as u32,
            &mut got,
            std::ptr::null_mut(),
        );
        CloseHandle(h);
        ok
    };
    if ok == 0 || (got as usize) < std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
        return None;
    }
    // SAFETY: the buffer is aligned and holds a whole descriptor (checked above).
    let d = unsafe { &*(buf.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR) };
    Some((d.BusType, d.RemovableMedia))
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
