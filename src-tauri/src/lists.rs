//! ROM list, catalogue and ROM artwork commands.
use super::*;

#[tauri::command]
pub(crate) async fn save_profile(
    app: AppHandle,
    id: Option<String>,
    name: String,
    items: Vec<ListItem>,
    artwork_type: Option<core::ListArtwork>,
) -> Outcome<String> {
    let id = id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let profile = Profile {
        schema_version: 2,
        id: id.clone(),
        name: name.trim().to_owned(),
        artwork_type,
        items,
        entries: Vec::new(),
    };
    core::validate_profile(&profile)?;
    blocking(app, move |state| {
        let _access = state.card_access()?;
        let mut lib = managed::active(&state.snapshot()?)?;
        lib.save_list(&profile)?;
        let profiles = lib.lists()?;
        state.update(|s| {
            s.profiles = profiles;
            Ok(())
        })
    })
    .await?;
    Ok(id)
}

#[tauri::command]
pub(crate) async fn delete_profile(app: AppHandle, id: String) -> Outcome<()> {
    blocking(app, move |state| {
        let _access = state.card_access()?;
        let lib = managed::active(&state.snapshot()?)?;
        lib.archive_list(&id)?;
        let profiles = lib.lists()?;
        state.update(|s| {
            s.profiles = profiles;
            Ok(())
        })
    })
    .await
}

#[tauri::command]
pub(crate) fn system_options() -> Vec<(String, String, Vec<String>)> {
    core::system_options()
        .iter()
        .map(|system| {
            (
                system.id.clone(),
                system.label.clone(),
                system.aliases.clone(),
            )
        })
        .collect()
}

#[tauri::command]
pub(crate) async fn catalogue(app: AppHandle, folder: PathBuf) -> Outcome<Vec<ListRow>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let lib=managed::active(&state.snapshot()?)?;
        if lib.roms()!=folder{return Err("Select the active managed library.".into())}
        artwork::library_rows(&state,&folder,core::ArtworkKind::BoxArt,false)
    })
    .await
    .map_err(describe)?
}

pub(crate) fn catalogue_entries(folder: &Path) -> Outcome<Vec<(ListItem, Option<ArtworkSource>)>> {
    #[cfg(test)]
    if !folder.parent().is_some_and(|p|p.join(".romnomicon").exists()) {
    let single = core::catalogue_single_system(folder).is_some();
    return core::catalogue(folder)?
        .iter()
        .map(|path| {
            let item = ListItem::from_library(path)?;
            let source = if single {
                ArtworkSource::in_system_folder(folder, &item.path)
            } else {
                ArtworkSource::from_scanned(folder, path)
            };
            Ok((item, source))
        })
        .collect();
    }
    let lib=core::managed::Library::open(folder.parent().ok_or("Missing library root")?,None)?;
    if lib.roms()!=folder{return Err("Choose managed Roms.".into())}
    lib.records()?.into_iter().filter(|r|r.available).map(|r|Ok((ListItem::from_library(&r.path)?,None))).collect()
}

#[tauri::command]
pub(crate) async fn read_rom_artwork(
    app: AppHandle,
    reference: String,
    cursor: u32,
) -> Outcome<tauri::ipc::Response> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let library_id = state
            .data
            .lock()
            .map_err(|_| "Settings unavailable.")?
            .managed
            .as_ref()
            .map(|binding| binding.id.clone());
        let sources = state
            .artworks()?
            .sources(&reference, library_id.as_deref())
            .unwrap_or_default();
        let mut response = Vec::new();
        if let Some((next, bytes)) = core::read_artwork_from(&sources, cursor as usize) {
            if let Ok(next) = u32::try_from(next) {
                response.reserve(4 + bytes.len());
                response.extend_from_slice(&next.to_le_bytes());
                response.extend(bytes);
            }
        }
        Ok(tauri::ipc::Response::new(response))
    })
    .await
    .map_err(describe)?
}

pub(crate) fn profile_items(profiles: &[Profile], id: &str) -> Outcome<Vec<ListItem>> {
    list_items(find_profile(profiles, id)?)
}

pub(crate) fn find_profile<'a>(profiles: &'a [Profile], id: &str) -> Outcome<&'a Profile> {
    Ok(profiles
        .iter()
        .find(|list| list.id == id)
        .ok_or("Choose a ROM list.")?)
}

pub(crate) fn list_items(profile: &Profile) -> Outcome<Vec<ListItem>> {
    core::validate_profile(profile)?;
    if profile.schema_version == 1 {
        profile
            .entries
            .iter()
            .map(|path| ListItem::from_library(path))
            .collect()
    } else {
        Ok(profile.items.clone())
    }
}
