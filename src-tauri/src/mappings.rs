//! Card folder layout scans and saved folder mappings.
use super::*;

#[tauri::command]
pub(crate) async fn scan_folder_layout(
    app: AppHandle,
    root: PathBuf,
    identity: String,
    fallback: Option<PathBuf>,
    sd_folder: PathBuf,
) -> Outcome<Vec<core::FolderClassification>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let folder = checked_sd_folder(&root, &identity, fallback.as_deref())?
            .ok_or("Choose the ROM folder on the SD card.")?;
        if folder != sd_folder {
            return Err("The SD card ROM folder changed. Refresh the drive list.".into());
        }
        let result = compare::card_layout(&folder, &state.mappings_snapshot()?)?;
        check_card(&root, &identity)?;
        Ok(result)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub(crate) fn save_folder_mapping(
    state: tauri::State<'_, State>,
    folder: String,
    system: Option<String>,
) -> Outcome<core::FolderMappings> {
    core::relative(&folder)?;
    state.update_mappings(|mappings| {
        mappings
            .aliases
            .insert(core::normalize_folder(&folder), system);
        Ok(())
    })
}
