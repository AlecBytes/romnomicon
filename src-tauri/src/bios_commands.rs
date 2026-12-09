//! Local BIOS folder scans and BIOS copy previews.
use super::*;

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct BiosScan {
    pub(crate) scanned_at_ms: u64,
    pub(crate) inventory: BiosInventory,
}

#[tauri::command]
pub(crate) async fn scan_bios(app: AppHandle, folder: Option<PathBuf>) -> Outcome<BiosScan> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        scan_bios_folder(&state, folder)
    })
    .await
    .map_err(describe)?
}

pub(crate) fn scan_bios_folder(state: &State, folder: Option<PathBuf>) -> Outcome<BiosScan> {
    let _access = state.card_access()?;
    let snapshot = state.snapshot()?;
    let root = folder
        .as_ref()
        .or(snapshot.bios_folder.as_ref())
        .ok_or("Choose the local BIOS folder.")?;
    if let Some(roms) = snapshot.left.as_deref().filter(|path| path.exists()) {
        bios::check_local_folder(root, roms.parent().ok_or("Missing library root")?)?;
    }
    let inventory = bios::scan(root)?;
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(describe)?;
    let scan = BiosScan {
        scanned_at_ms: elapsed.as_millis().try_into().map_err(describe)?,
        inventory,
    };
    state.update(|settings| {
        if settings.bios_folder != snapshot.bios_folder {
            return Err("The BIOS folder changed during the scan. Try again.".into());
        }
        if settings.left != snapshot.left {
            if let Some(roms) = settings.left.as_deref().filter(|path| path.exists()) {
                bios::check_local_folder(root, roms.parent().ok_or("Missing library root")?)?;
            }
        }
        settings.bios_folder = Some(root.to_owned());
        settings.bios_scan = Some(scan.clone());
        Ok(())
    })?;
    Ok(scan)
}

#[tauri::command]
pub(crate) async fn preview_bios(app: AppHandle, request: CopyRequest) -> Outcome<BiosPreview> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let session = state.compare.session(&request.session)?;
        let (_, right) = compare::session_roots(&settings, &session)?;
        compare::check_managed_source(&settings, &session, &request.selections)?;
        let inputs = bios_inputs(&request, &settings, &session, &right)?;
        let plan = bios::preview(&inputs, &|| Ok(()))?;
        check_card(inputs.card, inputs.identity)?;
        Ok(plan)
    })
    .await
    .map_err(describe)?
}

pub(crate) fn bios_inputs<'a>(
    request: &'a CopyRequest,
    settings: &'a Settings,
    session: &'a compare::Session,
    right: &'a Path,
) -> Outcome<BiosInputs<'a>> {
    let (card, identity) = session
        .managed_card()
        .ok_or("BIOS uploads need a ROM list or library source and an SD card destination.")?;
    Ok(BiosInputs {
        local_bios: settings
            .bios_folder
            .as_deref()
            .ok_or("Choose the local BIOS folder on the BIOS page.")?,
        library: settings
            .left
            .as_deref()
            .ok_or("Choose the Local ROM Library.")?,
        card,
        identity,
        sd_roms: right,
        items: &session.items,
        selections: &request.selections,
        options: request
            .bios
            .as_ref()
            .ok_or("Choose the SD card firmware.")?,
    })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn bios_scan_persists_and_a_failed_scan_keeps_the_previous_results() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("target")
            .join(format!("bios-cache-test-{}", Uuid::new_v4()));
        let folder = directory.join("BIOS");
        fs::create_dir_all(&folder).unwrap();
        let instance = directory.join("instance.lock");
        let state = State::for_test(directory.join("compare-settings.json"), Settings::default());
        let first_file = folder.join("unknown.bin");
        fs::write(&first_file, b"synthetic BIOS fixture").unwrap();
        let first = scan_bios_folder(&state, Some(folder.clone())).unwrap();
        assert!(first.scanned_at_ms > 0);
        assert_eq!(first.inventory.files.len(), 1);
        assert!(scan_bios_folder(&state, Some(directory.join("missing"))).is_err());
        let saved = read_settings(&state.path).unwrap().unwrap();
        assert_eq!(saved.bios_folder.as_deref(), Some(folder.as_path()));
        assert_eq!(saved.bios_scan.unwrap().scanned_at_ms, first.scanned_at_ms);

        fs::remove_file(first_file).unwrap();
        let refreshed = scan_bios_folder(&state, None).unwrap();
        assert!(refreshed.inventory.files.is_empty());
        let saved = read_settings(&state.path)
            .unwrap()
            .unwrap()
            .bios_scan
            .unwrap();
        assert_eq!(saved.scanned_at_ms, refreshed.scanned_at_ms);
        assert!(saved.inventory.files.is_empty());

        fs::remove_file(&state.path).unwrap();
        drop(state);
        fs::remove_file(instance).unwrap();
        fs::remove_dir(folder).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}
