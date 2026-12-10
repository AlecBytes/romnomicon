#[cfg(windows)]
use std::{
    ffi::c_void,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, PathBuf, Prefix},
};
use std::{
    fs::{File, OpenOptions},
    path::Path,
};

pub type Outcome<T> = Result<T, String>;

#[cfg(windows)]
mod eject;
#[cfg(windows)]
pub use eject::eject_sd_card;

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EjectOutcome {
    Ejected,
    ConfirmReader,
}

#[cfg(not(windows))]
pub fn eject_sd_card(_: &Path, _: &str, _: bool) -> Outcome<EjectOutcome> {
    Err("SD card eject is available on Windows.".into())
}

pub fn describe(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[derive(Clone, serde::Serialize)]
pub struct MountedDrive {
    pub root: std::path::PathBuf,
    pub label: String,
    pub identity: String,
    #[serde(skip)]
    pub filesystem: String,
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn DeviceIoControl(
        handle: *mut c_void,
        code: u32,
        input: *const c_void,
        input_len: u32,
        output: *mut c_void,
        output_len: u32,
        returned: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn GetDiskFreeSpaceExW(
        root: *const u16,
        available: *mut u64,
        total: *mut u64,
        free: *mut u64,
    ) -> i32;
    fn SetFileInformationByHandle(
        handle: *mut c_void,
        class: i32,
        data: *const c_void,
        len: u32,
    ) -> i32;
    fn GetVolumeNameForVolumeMountPointW(root: *const u16, name: *mut u16, size: u32) -> i32;
    fn GetVolumeInformationW(
        root: *const u16,
        label: *mut u16,
        label_size: u32,
        serial: *mut u32,
        max_component: *mut u32,
        flags: *mut u32,
        filesystem: *mut u16,
        filesystem_size: u32,
    ) -> i32;
}

#[cfg(windows)]
pub fn mounted_drives() -> Vec<MountedDrive> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26)
        .filter(|index| mask & (1 << index) != 0)
        .filter_map(|index| {
            mounted_drive(Path::new(&format!("{}:\\", (b'A' + index) as char))).ok()
        })
        .filter(|drive| is_sd_card(&drive.root))
        .collect()
}

#[cfg(windows)]
fn is_sd_card(root: &Path) -> bool {
    // Query the volume's storage device descriptor without read/write access.
    let volume = format!(r"\\.\{}", root.display().to_string().trim_end_matches('\\'));
    let Ok(handle) = OpenOptions::new().access_mode(0).share_mode(7).open(volume) else {
        return false;
    };
    let query = [0u32; 3]; // StorageDeviceProperty, PropertyStandardQuery
    let mut descriptor = [0u8; 4096];
    let mut size = 0;
    let ok = unsafe {
        DeviceIoControl(
            handle.as_raw_handle(),
            0x002d1400,
            query.as_ptr().cast(),
            12,
            descriptor.as_mut_ptr().cast(),
            descriptor.len() as u32,
            &mut size,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return false;
    }
    sd_descriptor(&descriptor[..(size as usize).min(descriptor.len())])
}

#[cfg(windows)]
fn descriptor_field(data: &[u8], offset: usize) -> Option<u32> {
    data.get(offset..offset + 4)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u32::from_le_bytes)
}

#[cfg(windows)]
fn drive_bus(data: &[u8]) -> Option<u32> {
    descriptor_field(data, 28)
}

#[cfg(windows)]
pub(crate) fn sd_descriptor(data: &[u8]) -> bool {
    match drive_bus(data) {
        Some(12) => true,                     // BusTypeSd
        Some(13) => data.get(10) == Some(&1), // Removable MMC, excluding internal eMMC
        // USB: a reader with removable media (including generic "MassStorageClass"
        // readers, even with a blank card), or one whose vendor or product names SD.
        // External hard drives and SSDs report fixed media and stay excluded.
        Some(7) => data.get(10) == Some(&1) || [12, 16].into_iter().any(|offset| {
            // USB vendor and product strings
            let Some(name) = descriptor_field(data, offset)
                .filter(|&start| start >= 36)
                .and_then(|start| data.get(start as usize..))
            else {
                return false;
            };
            let name =
                String::from_utf8_lossy(name.split(|&byte| byte == 0).next().unwrap_or_default());
            name.split(|c: char| !c.is_ascii_alphanumeric())
                .any(|word| {
                    matches!(
                        word.to_ascii_lowercase().as_str(),
                        "sd" | "sdhc" | "sdxc" | "microsd" | "sdcard" | "mmc"
                    )
                })
        }),
        _ => false,
    }
}

#[cfg(windows)]
pub fn mounted_drive(root: &Path) -> Outcome<MountedDrive> {
    use std::ptr::null_mut;
    let parts: Vec<_> = root.components().collect();
    if !matches!(parts.as_slice(), [Component::Prefix(p), Component::RootDir] if matches!(p.kind(), Prefix::Disk(_)))
    {
        return Err("Select a mounted drive.".into());
    }
    let path: Vec<_> = root.as_os_str().encode_wide().chain([0]).collect();
    let kind = unsafe { GetDriveTypeW(path.as_ptr()) };
    if !matches!(kind, 2 | 3) {
        return Err("The selected drive is not mounted local storage.".into());
    }
    let mut name = [0u16; 128];
    let mut label = [0u16; 261];
    let mut filesystem = [0u16; 32];
    let mut serial = 0;
    if unsafe {
        GetVolumeNameForVolumeMountPointW(path.as_ptr(), name.as_mut_ptr(), name.len() as u32)
    } == 0
        || unsafe {
            GetVolumeInformationW(
                path.as_ptr(),
                label.as_mut_ptr(),
                label.len() as u32,
                &mut serial,
                null_mut(),
                null_mut(),
                filesystem.as_mut_ptr(),
                filesystem.len() as u32,
            )
        } == 0
    {
        return Err("The selected drive is unavailable. Refresh the drive list.".into());
    }
    let decode = |value: &[u16]| {
        String::from_utf16_lossy(value.split(|unit| *unit == 0).next().unwrap_or_default())
    };
    Ok(MountedDrive {
        root: root.to_owned(),
        label: decode(&label),
        identity: format!("{}:{serial:08x}", decode(&name)),
        filesystem: decode(&filesystem),
    })
}

/// The drive name the operating system's file manager shows (for example the
/// Explorer name from an `autorun.inf` label, a registry label, the volume
/// label, or a generic name such as "USB Drive"), without the drive letter.
/// Display only: never use it for identity or safety checks.
#[cfg(windows)]
pub fn display_name(root: &Path) -> Option<String> {
    #[repr(C)]
    struct ShFileInfo {
        icon: *mut c_void,
        icon_index: i32,
        attributes: u32,
        display_name: [u16; 260],
        type_name: [u16; 80],
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHGetFileInfoW(
            path: *const u16,
            attributes: u32,
            info: *mut ShFileInfo,
            size: u32,
            flags: u32,
        ) -> usize;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, mode: u32) -> i32;
        fn CoUninitialize();
    }
    const SHGFI_DISPLAYNAME: u32 = 0x200;
    const COINIT_APARTMENTTHREADED: u32 = 0x2;

    let path: Vec<_> = root.as_os_str().encode_wide().chain([0]).collect();
    let mut info = ShFileInfo {
        icon: std::ptr::null_mut(),
        icon_index: 0,
        attributes: 0,
        display_name: [0; 260],
        type_name: [0; 80],
    };
    // The Shell requires COM on the calling thread. S_OK and S_FALSE must be balanced.
    let com = unsafe { CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED) };
    let ok = unsafe {
        SHGetFileInfoW(
            path.as_ptr(),
            0,
            &mut info,
            std::mem::size_of::<ShFileInfo>() as u32,
            SHGFI_DISPLAYNAME,
        )
    };
    if com >= 0 {
        unsafe { CoUninitialize() };
    }
    if ok == 0 {
        return None;
    }
    let shown = String::from_utf16_lossy(
        info.display_name
            .split(|unit| *unit == 0)
            .next()
            .unwrap_or_default(),
    );
    name_without_letter(&shown, root)
}

#[cfg(not(windows))]
pub fn display_name(_: &Path) -> Option<String> {
    None
}

/// Removes the " (E:)" suffix (or "(E:) " prefix when drive letters are shown
/// first) that Explorer adds to drive display names.
fn name_without_letter(shown: &str, root: &Path) -> Option<String> {
    let letter = root.to_str()?.chars().next()?.to_ascii_uppercase();
    let tag = format!("({letter}:)");
    let shown = shown.trim();
    let name = shown
        .strip_suffix(&tag)
        .or_else(|| shown.strip_prefix(&tag))
        .unwrap_or(shown)
        .trim();
    (!name.is_empty() && !name.eq_ignore_ascii_case(&tag)).then(|| name.to_owned())
}

#[cfg(test)]
#[test]
fn drive_display_names_drop_the_drive_letter() {
    let root = Path::new("E:\\");
    let name = |shown| name_without_letter(shown, root);
    assert_eq!(name("MinUI-MMF-Lyla (E:)").as_deref(), Some("MinUI-MMF-Lyla"));
    assert_eq!(name("(E:) MinUI-MMF-Lyla").as_deref(), Some("MinUI-MMF-Lyla"));
    assert_eq!(name("USB Drive (E:)").as_deref(), Some("USB Drive"));
    assert_eq!(name("Card (F:)").as_deref(), Some("Card (F:)"));
    assert_eq!(name("(E:)"), None);
    assert_eq!(name("  "), None);
}

#[cfg(not(windows))]
pub fn mounted_drives() -> Vec<MountedDrive> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn mounted_drive(_: &Path) -> Outcome<MountedDrive> {
    Err("Drive selection is available on Windows.".into())
}

pub fn sd_identity(root: &Path) -> Outcome<String> {
    let drive = mounted_drive(root)?;
    #[cfg(windows)]
    if !is_sd_card(root) {
        return Err("Windows does not identify the selected drive as an SD card.".into());
    }
    Ok(drive.identity)
}

#[cfg(windows)]
pub(crate) fn check_space(path: &Path, total: u64, largest: u64) -> Outcome<()> {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err("Expected a drive letter.".into());
    };
    let root = PathBuf::from(format!("{}\\", prefix.as_os_str().to_string_lossy()));
    let drive = mounted_drive(&root)?;
    let limit = match drive.filesystem.as_str() {
        "FAT32" | "FAT" => u32::MAX as u64,
        "exFAT" | "NTFS" => u64::MAX,
        _ => return Err(format!("Copying to {} is unavailable.", drive.filesystem)),
    };
    if largest > limit {
        return Err(format!(
            "A ROM file exceeds the {} file size limit.",
            drive.filesystem
        ));
    }
    let available = available_space(path)?;
    if available < total {
        return Err(format!("Insufficient space on {}.", drive.root.display()));
    }
    Ok(())
}

/// Total size of the mounted volume in bytes (display only).
#[cfg(windows)]
pub fn capacity(root: &Path) -> Option<u64> {
    let wide: Vec<_> = root.as_os_str().encode_wide().chain([0]).collect();
    let mut total = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            &mut total,
            std::ptr::null_mut(),
        )
    };
    (ok != 0 && total > 0).then_some(total)
}

#[cfg(not(windows))]
pub fn capacity(_: &Path) -> Option<u64> {
    None
}

/// Total and caller-available bytes of the volume containing `root` (display
/// only). Returns `None` when Windows does not report both values.
#[cfg(windows)]
pub fn volume_space(root: &Path) -> Option<(u64, u64)> {
    let wide: Vec<_> = root.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0;
    let mut total = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut available,
            &mut total,
            std::ptr::null_mut(),
        )
    };
    (ok != 0 && total > 0).then_some((total, available.min(total)))
}

#[cfg(not(windows))]
pub fn volume_space(_: &Path) -> Option<(u64, u64)> {
    None
}

#[cfg(windows)]
pub(crate) fn available_space(path:&Path)->Outcome<u64>{
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(describe(std::io::Error::last_os_error()));
    }
    Ok(available)
}

#[cfg(windows)]
pub(crate) fn stage(path: &Path) -> Outcome<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .access_mode(0xC0000000 | 0x10000)
        .share_mode(0)
        .custom_flags(0x00200000)
        .open(path)
        .map_err(describe)
}

/// `FILE_INFO_BY_HANDLE_CLASS::FileRenameInfo`.
#[cfg(windows)]
const FILE_RENAME_INFO: i32 = 3;
/// `FILE_INFO_BY_HANDLE_CLASS::FileRenameInfoEx`.
#[cfg(windows)]
const FILE_RENAME_INFO_EX: i32 = 22;
/// `FILE_RENAME_FLAG_REPLACE_IF_EXISTS | FILE_RENAME_FLAG_POSIX_SEMANTICS`.
#[cfg(windows)]
const POSIX_REPLACE: u32 = 0x1 | 0x2;
/// `ReplaceIfExists = TRUE` in the legacy `FILE_RENAME_INFO` union.
#[cfg(windows)]
const LEGACY_REPLACE: u32 = 1;

#[cfg(windows)]
pub(crate) fn publish(staged: &File, destination: &Path) -> Outcome<()> {
    rename(staged, destination, FILE_RENAME_INFO, 0).map_err(describe)
}

#[cfg(windows)]
pub(crate) fn publish_replacement(staged: &File, destination: &Path) -> Outcome<()> {
    publish_replacement_holding(staged, destination, None)
}

/// Replaces `destination` with `staged`.
///
/// NTFS uses a POSIX-semantics rename, so the replacement works while
/// `existing` (the caller's `open_replaceable` handle to the old file) stays
/// open and the old file cannot change underneath it. FAT32 and exFAT do not
/// implement `FileRenameInfoEx` and reject it with `ERROR_INVALID_PARAMETER`
/// (87) or `ERROR_NOT_SUPPORTED` (50). There, `existing` is closed (a legacy
/// replacement fails while the target is open) and a handle-based legacy
/// `FileRenameInfo` replacement is used instead.
#[cfg(windows)]
pub(crate) fn publish_replacement_holding(
    staged: &File,
    destination: &Path,
    existing: Option<File>,
) -> Outcome<()> {
    match rename(staged, destination, FILE_RENAME_INFO_EX, POSIX_REPLACE) {
        Ok(()) => Ok(()),
        Err(error) if matches!(error.raw_os_error(), Some(87 | 50)) => {
            drop(existing);
            rename(staged, destination, FILE_RENAME_INFO, LEGACY_REPLACE).map_err(describe)
        }
        Err(error) => Err(describe(error)),
    }
}

#[cfg(windows)]
fn rename(staged: &File, destination: &Path, class: i32, flags: u32) -> std::io::Result<()> {
    use std::mem::{offset_of, size_of};
    #[repr(C)]
    struct RenameInformation {
        flags: u32,
        root: *mut c_void,
        name_bytes: u32,
        name: [u16; 1],
    }
    let name: Vec<_> = destination.as_os_str().encode_wide().chain([0]).collect();
    let header = offset_of!(RenameInformation, name);
    let len = header + name.len() * size_of::<u16>();
    let mut buffer = vec![
        0usize;
        len.max(size_of::<RenameInformation>())
            .div_ceil(size_of::<usize>())
    ];
    let ptr = buffer.as_mut_ptr().cast::<RenameInformation>();
    unsafe {
        (*ptr).name_bytes = ((name.len() - 1) * size_of::<u16>()) as u32;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            ptr.cast::<u8>().add(header).cast(),
            name.len(),
        );
        (*ptr).flags = flags;
        if SetFileInformationByHandle(staged.as_raw_handle(), class, ptr.cast(), len as u32) == 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod rename_tests {
    use super::*;
    use std::io::{Read, Write};

    fn staged_with(dir: &Path, bytes: &[u8]) -> File {
        let mut file = stage(&dir.join("next.part")).unwrap();
        file.write_all(bytes).unwrap();
        file.sync_all().unwrap();
        file
    }

    fn contents(path: &Path) -> Vec<u8> {
        let mut bytes = Vec::new();
        File::open(path).unwrap().read_to_end(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn replacement_keeps_working_while_the_old_file_is_held() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("card.json");
        std::fs::write(&target, b"old").unwrap();
        let staged = staged_with(dir.path(), b"new");
        let held = open_replaceable(&target).unwrap();
        publish_replacement_holding(&staged, &target, Some(held)).unwrap();
        drop(staged);
        assert_eq!(contents(&target), b"new");
        assert!(!dir.path().join("next.part").exists());
    }

    /// The FAT32/exFAT fallback: a legacy handle-based replacement.
    #[test]
    fn legacy_replacement_replaces_the_target() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("card.json");
        std::fs::write(&target, b"old").unwrap();
        let staged = staged_with(dir.path(), b"new");
        rename(&staged, &target, FILE_RENAME_INFO, LEGACY_REPLACE).unwrap();
        drop(staged);
        assert_eq!(contents(&target), b"new");
        assert!(!dir.path().join("next.part").exists());
    }

    #[test]
    fn plain_publication_never_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("card.json");
        std::fs::write(&target, b"old").unwrap();
        let staged = staged_with(dir.path(), b"new");
        assert!(publish(&staged, &target).is_err());
        drop(staged);
        assert_eq!(contents(&target), b"old");
    }
}

#[cfg(windows)]
pub(crate) fn open_replaceable(path: &Path) -> Outcome<File> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(1 | 4)
        .custom_flags(0x00200000)
        .open(path)
        .map_err(describe)?;
    let metadata = file.metadata().map_err(describe)?;
    if !metadata.is_file() || is_link(&metadata) {
        return Err("File is not a regular file.".into());
    }
    Ok(file)
}

/// The number of hard links to an open file. Anything above one means the same
/// bytes are reachable through another name.
#[cfg(windows)]
pub(crate) fn link_count(file: &File) -> Outcome<u32> {
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(describe(std::io::Error::last_os_error()));
    }
    Ok(info.nNumberOfLinks)
}

#[cfg(windows)]
pub(crate) fn delete_open_file(file: &File) -> Outcome<()> {
    let delete = 1u8;
    if unsafe {
        SetFileInformationByHandle(file.as_raw_handle(), 4, (&delete as *const u8).cast(), 1)
    } == 0
    {
        return Err(describe(std::io::Error::last_os_error()));
    }
    Ok(())
}

/// Writes `bytes` to a staged file, reads them back and calls `publish` only
/// when they match `bytes`. A failed attempt deletes the staged file.
#[cfg(windows)]
pub(crate) fn publish_verified(
    mut staged: File,
    bytes: &[u8],
    mismatch: &str,
    publish: impl FnOnce(&File) -> Outcome<()>,
) -> Outcome<()> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let result = (|| {
        staged.write_all(bytes).map_err(describe)?;
        staged.sync_all().map_err(describe)?;
        staged.seek(SeekFrom::Start(0)).map_err(describe)?;
        let mut check = Vec::new();
        (&mut staged).take(bytes.len() as u64 + 1).read_to_end(&mut check).map_err(describe)?;
        if check != bytes {
            return Err(mismatch.to_owned());
        }
        publish(&staged)
    })();
    if result.is_err() {
        let _ = delete_open_file(&staged);
    }
    result
}

/// Deletes a staged file after `error`, which stays first in the message so a
/// cleanup failure never hides why the write stopped.
#[cfg(windows)]
pub(crate) fn discard_staged<T>(file: &File, error: String) -> Outcome<T> {
    match delete_open_file(file) {
        Ok(()) => Err(error),
        Err(cleanup) => Err(format!("{error} The staged file could not be removed: {cleanup}")),
    }
}

pub fn sd_rom_folder(root: &Path, fallback: Option<&Path>) -> Outcome<Option<std::path::PathBuf>> {
    let _root_guard = lock_path(root)?;
    let standard = root.join("Roms");
    match std::fs::symlink_metadata(&standard) {
        Ok(meta) if is_link(&meta) => {
            return Err("The root Roms folder is a link or reparse point.".into())
        }
        Ok(meta) if meta.is_dir() => {
            let _guard = lock_path(&standard)?;
            return Ok(Some(standard));
        }
        Ok(_) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(describe(e)),
    }
    let Some(folder) = fallback else {
        return Ok(None);
    };
    let mut parts = folder.components();
    for expected in root.components() {
        if !parts
            .next()
            .is_some_and(|found| found.as_os_str().eq_ignore_ascii_case(expected.as_os_str()))
        {
            return Err("Choose a ROM folder on the selected SD card.".into());
        }
    }
    let _guard = lock_path(folder)?;
    Ok(Some(folder.to_owned()))
}

#[cfg(all(test, windows))]
mod card_publish_tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn published_card_file_can_be_reopened_after_staging_handle_closes() {
        let directory =
            std::env::temp_dir().join(format!("rom-curator-card-publish-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&directory).unwrap();
        let partial = directory.join("card.partial");
        let destination = directory.join("published.txt");
        let mut staged = stage(&partial).unwrap();
        staged.write_all(b"verified card details").unwrap();
        staged.sync_all().unwrap();
        publish(&staged, &destination).unwrap();

        assert!(open_regular(&destination).is_err());
        drop(staged);

        let mut published = open_regular(&destination).unwrap();
        let mut bytes = Vec::new();
        published.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"verified card details");
        drop(published);
        std::fs::remove_file(destination).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}

#[cfg(windows)]
pub fn is_link(meta: &std::fs::Metadata) -> bool {
    meta.file_attributes() & 0x400 != 0
}
#[cfg(not(windows))]
pub fn is_link(meta: &std::fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}

/// What a read-only probe found at a path below a root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    File(u64),
    Dir,
    /// Something else, such as a device or socket.
    Other,
}

/// The end of the message for a path refused because it is a link.
pub(crate) const LINK_SKIPPED: &str = "a link or reparse point was skipped.";

/// The entry at `relative` (`/`-separated) below `root`, or `None` when absent.
/// Refuses unsafe paths and links or reparse points in every component, so a
/// probe never leaves `root`. Read-only.
pub(crate) fn entry_under(root: &Path, relative: &str) -> Outcome<Option<Entry>> {
    crate::relative(relative)?;
    let mut path = root.to_path_buf();
    let mut meta = None;
    for part in relative.split('/') {
        path.push(part);
        let found = match std::fs::symlink_metadata(&path) {
            Ok(found) => found,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("{relative}: {}", describe(error))),
        };
        if is_link(&found) {
            return Err(format!("{relative}: {LINK_SKIPPED}"));
        }
        meta = Some(found);
    }
    Ok(meta.map(|meta| {
        if meta.is_file() {
            Entry::File(meta.len())
        } else if meta.is_dir() {
            Entry::Dir
        } else {
            Entry::Other
        }
    }))
}

/// The contents of a regular file below `root`, at most `limit` bytes, or `None`
/// when it is absent. Larger files, folders and links are errors.
pub(crate) fn read_under(root: &Path, relative: &str, limit: u64) -> Outcome<Option<Vec<u8>>> {
    use std::io::Read;
    match entry_under(root, relative)? {
        None => Ok(None),
        Some(Entry::File(size)) if size <= limit => {
            // Open without following a link swapped in after the check above.
            let file = open_regular(&root.join(relative)).map_err(|error| format!("{relative}: {error}"))?;
            let mut bytes = Vec::new();
            file.take(limit + 1)
                .read_to_end(&mut bytes)
                .map_err(|error| format!("{relative}: {}", describe(error)))?;
            if bytes.len() as u64 > limit {
                return Err(format!("{relative}: the file is larger than expected."));
            }
            Ok(Some(bytes))
        }
        Some(Entry::File(_)) => Err(format!("{relative}: the file is larger than expected.")),
        Some(_) => Err(format!("{relative}: expected a file.")),
    }
}

#[cfg(windows)]
pub fn lock_dir(path: &Path) -> Outcome<File> {
    // Keep the directory open without delete sharing and inspect links themselves.
    let guard = OpenOptions::new()
        .read(true)
        .share_mode(3)
        .custom_flags(0x02000000 | 0x00200000)
        .open(path)
        .map_err(describe)?;
    let metadata = guard.metadata().map_err(describe)?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err(format!("Choose a real directory: {}.", path.display()));
    }
    Ok(guard)
}

#[cfg(windows)]
pub fn lock_path(path: &Path) -> Outcome<Vec<File>> {
    let mut parts = path.components();
    let (Some(Component::Prefix(prefix)), Some(Component::RootDir)) = (parts.next(), parts.next())
    else {
        return Err("Choose an absolute folder on a mounted drive.".into());
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return Err("Choose a folder using a drive letter.".into());
    };
    let mut current = PathBuf::from(format!("{}:\\", letter as char));
    let mut guards = vec![lock_dir(&current)?];
    for part in parts {
        let Component::Normal(name) = part else {
            return Err("Invalid directory path.".into());
        };
        crate::relative(name.to_str().ok_or("Unsupported directory name.")?)?;
        current.push(name);
        guards.push(lock_dir(&current)?);
    }
    Ok(guards)
}

#[cfg(windows)]
pub fn open_regular(path: &Path) -> Outcome<File> {
    open_checked_file(path, false)
}

#[cfg(windows)]
pub(crate) fn open_removable_file(path: &Path) -> Outcome<File> {
    open_checked_file(path, true)
}

#[cfg(windows)]
fn open_checked_file(path: &Path, delete: bool) -> Outcome<File> {
    let mut options = OpenOptions::new();
    options.read(true).share_mode(1).custom_flags(0x00200000);
    if delete {
        options.access_mode(0x80000000 | 0x10000);
    }
    let file = options.open(path).map_err(describe)?;
    let metadata = file.metadata().map_err(describe)?;
    if !metadata.is_file() || is_link(&metadata) {
        return Err("File is not a regular file.".into());
    }
    Ok(file)
}

#[cfg(not(windows))]
pub fn lock_path(_: &Path) -> Outcome<Vec<File>> {
    Err("Folder comparison is available on Windows.".into())
}
#[cfg(not(windows))]
pub fn lock_dir(_: &Path) -> Outcome<File> {
    Err("Folder comparison is available on Windows.".into())
}
#[cfg(not(windows))]
pub fn open_regular(_: &Path) -> Outcome<File> {
    Err("Folder comparison is available on Windows.".into())
}
