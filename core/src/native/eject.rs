use super::{sd_identity, DeviceIoControl, EjectOutcome, Outcome};
use std::{
    ffi::OsString,
    fs::OpenOptions,
    mem::size_of,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Devices::{
        DeviceAndDriverInstallation::*,
        Properties::{DEVPKEY_Device_InstanceId, DEVPROP_TYPE_STRING},
    },
    Storage::FileSystem::FILE_DEVICE_DISK,
    System::Ioctl::{
        GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER,
    },
};

const FALLBACK: &str =
    "Windows could not eject this SD card. Use Safely Remove Hardware in the Windows taskbar.";
const CHANGED: &str = "The selected SD card changed or is unavailable. Refresh the drive list.";

pub fn eject_sd_card(root: &Path, identity: &str, allow_reader: bool) -> Outcome<EjectOutcome> {
    let current = sd_identity(root).map_err(|_| CHANGED)?;
    if current != identity {
        return Err(CHANGED.into());
    }
    // Open the volume by GUID so drive-letter reassignment cannot redirect the disk lookup.
    let (volume, _) = current.rsplit_once(':').ok_or(FALLBACK)?;
    let volume = Path::new(volume.trim_end_matches('\\'));
    let number = disk_number(volume).ok_or(FALLBACK)?;
    let interfaces = disk_interfaces().ok_or(FALLBACK)?;
    let paths: Vec<_> = interfaces
        .split(|unit| *unit == 0)
        .take_while(|path| !path.is_empty())
        .collect();
    let mut matches = paths
        .iter()
        .copied()
        .filter(|path| disk_number(Path::new(&OsString::from_wide(path))) == Some(number));
    let interface = matches.next().ok_or(FALLBACK)?;
    if matches.next().is_some() {
        return Err(FALLBACK.into());
    }
    let node = device_node(interface).ok_or(FALLBACK)?;
    let (target, shared_reader) = eject_target(node, &paths).ok_or(FALLBACK)?;
    if disk_number(volume) != Some(number)
        || disk_number(Path::new(&OsString::from_wide(interface))) != Some(number)
        || device_node(interface) != Some(node)
        || sd_identity(root).map_err(|_| CHANGED)? != identity
    {
        return Err(CHANGED.into());
    }
    if shared_reader && !allow_reader {
        return Ok(EjectOutcome::ConfirmReader);
    }

    // All query handles have been closed. Windows can veto removal if anything is still in use.
    let mut veto = PNP_VetoTypeUnknown;
    let mut name = [0u16; 260];
    let status = unsafe {
        CM_Request_Device_EjectW(target, &mut veto, name.as_mut_ptr(), name.len() as u32, 0)
    };
    eject_result(status, veto)?;
    Ok(EjectOutcome::Ejected)
}

fn eject_target(disk: u32, interface_paths: &[&[u16]]) -> Option<(u32, bool)> {
    if supports_removal(disk)? {
        return Some((disk, false));
    }
    // Use only the immediate USB reader, never its hub, and only if all its functions are disks.
    if !device_id(disk)?.starts_with("USBSTOR\\") {
        return None;
    }
    let mut reader = 0;
    if unsafe { CM_Get_Parent(&mut reader, disk, 0) } != CR_SUCCESS
        || !device_id(reader)?.starts_with("USB\\VID_")
        || !supports_removal(reader)?
    {
        return None;
    }
    let mut child = 0;
    if unsafe { CM_Get_Child(&mut child, reader, 0) } != CR_SUCCESS {
        return None;
    }
    let mut shared = false;
    let mut found_disk = false;
    loop {
        if child == disk {
            found_disk = true;
        } else {
            if !interface_paths
                .iter()
                .any(|path| device_node(path) == Some(child))
            {
                return None;
            }
            shared = true;
        }
        let mut sibling = 0;
        match unsafe { CM_Get_Sibling(&mut sibling, child, 0) } {
            CR_SUCCESS => child = sibling,
            CR_NO_SUCH_DEVNODE => return found_disk.then_some((reader, shared)),
            _ => return None,
        }
    }
}

fn supports_removal(node: u32) -> Option<bool> {
    let mut caps = 0u32;
    let mut length = size_of::<u32>() as u32;
    let status = unsafe {
        CM_Get_DevNode_Registry_PropertyW(
            node,
            CM_DRP_CAPABILITIES,
            null_mut(),
            (&mut caps as *mut u32).cast(),
            &mut length,
            0,
        )
    };
    (status == CR_SUCCESS && length == size_of::<u32>() as u32)
        .then_some(caps & (CM_DEVCAP_REMOVABLE | CM_DEVCAP_EJECTSUPPORTED) != 0)
}

fn device_id(node: u32) -> Option<String> {
    let mut id = [0u16; MAX_DEVICE_ID_LEN as usize];
    let status = unsafe { CM_Get_Device_IDW(node, id.as_mut_ptr(), id.len() as u32, 0) };
    if status != CR_SUCCESS {
        return None;
    }
    let end = id.iter().position(|&unit| unit == 0)?;
    Some(String::from_utf16_lossy(&id[..end]).to_ascii_uppercase())
}

fn disk_number(path: &Path) -> Option<u32> {
    let handle = OpenOptions::new()
        .access_mode(0)
        .share_mode(7)
        .open(path)
        .ok()?;
    let mut number = STORAGE_DEVICE_NUMBER::default();
    let mut returned = 0;
    let size = size_of::<STORAGE_DEVICE_NUMBER>() as u32;
    let ok = unsafe {
        DeviceIoControl(
            handle.as_raw_handle(),
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            null(),
            0,
            (&mut number as *mut STORAGE_DEVICE_NUMBER).cast(),
            size,
            &mut returned,
            null_mut(),
        )
    };
    (ok != 0 && returned == size && number.DeviceType == FILE_DEVICE_DISK)
        .then_some(number.DeviceNumber)
}

fn disk_interfaces() -> Option<Vec<u16>> {
    let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
    for _ in 0..3 {
        let mut size = 0;
        let status = unsafe {
            CM_Get_Device_Interface_List_SizeW(&mut size, &GUID_DEVINTERFACE_DISK, null(), flags)
        };
        if status != CR_SUCCESS || size == 0 {
            return None;
        }
        let mut paths = vec![0; size as usize];
        let status = unsafe {
            CM_Get_Device_Interface_ListW(
                &GUID_DEVINTERFACE_DISK,
                null(),
                paths.as_mut_ptr(),
                size,
                flags,
            )
        };
        match status {
            CR_SUCCESS => return Some(paths),
            CR_BUFFER_SMALL => continue, // A device arrived during enumeration.
            _ => return None,
        }
    }
    None
}

fn device_node(interface: &[u16]) -> Option<u32> {
    let path: Vec<_> = interface.iter().copied().chain([0]).collect();
    let mut instance = [0u16; MAX_DEVICE_ID_LEN as usize];
    let mut bytes = size_of::<[u16; MAX_DEVICE_ID_LEN as usize]>() as u32;
    let mut property_type = 0;
    let status = unsafe {
        CM_Get_Device_Interface_PropertyW(
            path.as_ptr(),
            &DEVPKEY_Device_InstanceId,
            &mut property_type,
            instance.as_mut_ptr().cast(),
            &mut bytes,
            0,
        )
    };
    if status != CR_SUCCESS || property_type != DEVPROP_TYPE_STRING || !instance.contains(&0) {
        return None;
    }
    let mut node = 0;
    let status =
        unsafe { CM_Locate_DevNodeW(&mut node, instance.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
    (status == CR_SUCCESS).then_some(node)
}

fn eject_result(status: CONFIGRET, veto: PNP_VETO_TYPE) -> Outcome<()> {
    if status == CR_SUCCESS {
        return Ok(());
    }
    if status == CR_REMOVE_VETOED
        && [
            PNP_VetoPendingClose,
            PNP_VetoWindowsApp,
            PNP_VetoWindowsService,
            PNP_VetoOutstandingOpen,
        ]
        .contains(&veto)
    {
        return Err(
            "The SD card is in use. Close files and apps using it, then try Eject again.".into(),
        );
    }
    Err(format!(
        "{FALLBACK} (Windows code 0x{status:02X}, veto {veto}.)"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_windows_success_and_explains_eject_failures() {
        assert!(eject_result(CR_SUCCESS, PNP_VetoTypeUnknown).is_ok());
        assert!(eject_result(CR_REMOVE_VETOED, PNP_VetoOutstandingOpen)
            .unwrap_err()
            .contains("in use"));
        assert!(eject_result(CR_ACCESS_DENIED, PNP_VetoTypeUnknown)
            .unwrap_err()
            .contains("Safely Remove Hardware"));
        assert_eq!(
            eject_sd_card(Path::new("relative"), "stale", false).unwrap_err(),
            CHANGED
        );
    }
}
