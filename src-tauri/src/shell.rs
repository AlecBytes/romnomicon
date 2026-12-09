//! Hands folders and web pages to the Windows shell.

/// Opens `target`, a folder or URL, with its default handler. False when the
/// shell refuses it.
#[cfg(windows)]
pub(crate) fn open(target: &std::ffi::OsStr) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = target.encode_wide().chain([0]).collect();
    // All strings are null-terminated and valid for the duration of the call.
    let result = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), target.as_ptr(), null(), null(), SW_SHOWNORMAL) };
    // ShellExecuteW reports success with a value above 32.
    result as isize > 32
}
