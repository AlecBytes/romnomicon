//! Compare endpoints and the reviewed comparison session.
//!
//! The frontend names a source and a destination. This module resolves them to
//! validated ROM folders and keeps the result as a session. Later transfers refer
//! to that session by ID and row index, so they cannot supply their own write
//! paths, and every endpoint is revalidated before anything is written.
use super::*;
use rom_curator_core::managed::{self as library_core, Library};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub(crate) enum Endpoint {
    /// The active managed library's indexed, available entries.
    Library,
    /// A saved ROM list in the active library. Source only.
    List { profile_id: String },
    Directory { path: PathBuf },
    Card {
        root: PathBuf,
        identity: String,
        #[serde(default)]
        fallback: Option<PathBuf>,
        /// The ROM folder the owner saw; revalidated on every use.
        folder: PathBuf,
    },
}

impl Endpoint {
    /// Library and list endpoints read the managed library.
    pub(crate) fn is_managed(&self) -> bool {
        matches!(self, Self::Library | Self::List { .. })
    }

    fn name(&self, side: &str) -> String {
        let kind = match self {
            Self::Library => "managed library",
            Self::List { .. } => "ROM list",
            Self::Directory { .. } => "directory",
            Self::Card { .. } => "SD card",
        };
        format!("{side} {kind}")
    }
}

/// A completed comparison. `items` and `statuses` are in result row order.
#[derive(Clone, Debug)]
pub(crate) struct Session {
    pub(crate) id: String,
    pub(crate) source: Endpoint,
    pub(crate) destination: Endpoint,
    pub(crate) items: Vec<ListItem>,
    pub(crate) statuses: Vec<&'static str>,
    /// Volume identities of directory endpoints, to detect a swapped drive.
    source_volume: Option<String>,
    destination_volume: Option<String>,
}

impl Session {
    /// The card a managed source uploads to; artwork, BIOS and removal need one.
    pub(crate) fn managed_card(&self) -> Option<(&Path, &str)> {
        match &self.destination {
            Endpoint::Card { root, identity, .. } if self.source.is_managed() => {
                Some((root, identity))
            }
            _ => None,
        }
    }

    pub(crate) fn list_id(&self) -> Option<&str> {
        match &self.source {
            Endpoint::List { profile_id } => Some(profile_id),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct CompareState {
    session: Mutex<Option<Session>>,
    running: Mutex<Option<ActiveCopy>>,
}

impl CompareState {
    pub(crate) fn session(&self, id: &str) -> Outcome<Session> {
        self.session
            .lock()
            .map_err(|_| "Comparison state unavailable.")?
            .as_ref()
            .filter(|session| session.id == id)
            .cloned()
            .ok_or_else(|| "This comparison is out of date. Compare again.".into())
    }

    fn replace(&self, session: Option<Session>) -> Outcome<()> {
        *self
            .session
            .lock()
            .map_err(|_| "Comparison state unavailable.")? = session;
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Capabilities {
    /// Additive ROM transfer from source to destination.
    copy: bool,
    /// Why ROM transfer is unavailable.
    copy_blocker: Option<String>,
    /// Stored artwork and reviewed BIOS uploads (managed source to SD card).
    card_extras: bool,
    /// Removal of unlisted ROMs (nonempty saved list to SD card).
    removal: bool,
}

pub(crate) fn capabilities(session: &Session, blocker: Option<String>) -> Capabilities {
    let copy = blocker.is_none();
    Capabilities {
        copy,
        card_extras: copy && session.managed_card().is_some(),
        removal: copy
            && session.list_id().is_some()
            && !session.items.is_empty()
            && session.managed_card().is_some(),
        copy_blocker: blocker,
    }
}

/// The volume a local path is on. `None` for network and other unsupported paths.
fn volume_of(path: &Path) -> Option<native::MountedDrive> {
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return None;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return None;
    };
    native::mounted_drive(Path::new(&format!("{}:\\", letter as char))).ok()
}

/// Rejects destinations that would write into a managed library without the
/// reviewed importer.
pub(crate) fn library_conflict(active: Option<&Path>, destination: &Path) -> Option<String> {
    if destination
        .ancestors()
        .any(|folder| folder.join(".romnomicon").join("library.json").exists())
    {
        return Some(
            "The destination is inside a managed library. Add ROMs through Setup instead.".into(),
        );
    }
    if active.is_some_and(|root| root.exists() && library_core::separate(root, destination).is_err())
    {
        return Some(
            "The destination overlaps the managed library. Choose a separate folder.".into(),
        );
    }
    None
}

/// Resolves an endpoint to its ROM folder, revalidating a card and its folder.
pub(crate) fn resolve_root(settings: &Settings, endpoint: &Endpoint) -> Outcome<PathBuf> {
    match endpoint {
        Endpoint::Library | Endpoint::List { .. } => Ok(managed::active(settings)?.roms()),
        Endpoint::Directory { path } => {
            if !path.is_absolute() || !path.is_dir() {
                return Err("The chosen directory is unavailable. Choose it again.".into());
            }
            let _guard = native::lock_path(path)?;
            Ok(path.clone())
        }
        Endpoint::Card {
            root,
            identity,
            fallback,
            folder,
        } => {
            let current = checked_sd_folder(root, identity, fallback.as_deref())?
                .ok_or("Choose the ROM folder on the SD card.")?;
            if &current != folder {
                return Err("The SD card ROM folder changed. Refresh the drive list.".into());
            }
            Ok(current)
        }
    }
}

/// Both ROM folders of a comparison. A managed endpoint excludes a card on the
/// library's own volume.
fn resolve_pair(
    settings: &Settings,
    source: &Endpoint,
    destination: &Endpoint,
) -> Outcome<(PathBuf, PathBuf)> {
    if source.is_managed() || destination.is_managed() {
        for endpoint in [source, destination] {
            if let Endpoint::Card { identity, .. } = endpoint {
                managed::card_library(settings, identity)?;
            }
        }
    }
    Ok((
        resolve_root(settings, source)
            .map_err(|error| format!("{}: {error}", source.name("Source")))?,
        resolve_root(settings, destination)
            .map_err(|error| format!("{}: {error}", destination.name("Destination")))?,
    ))
}

/// Confirms an endpoint is still the same volume that was compared.
fn check_live(endpoint: &Endpoint, volume: Option<&str>) -> Outcome<()> {
    match endpoint {
        Endpoint::Card { root, identity, .. } => check_card(root, identity),
        Endpoint::Directory { path } => {
            if volume_of(path).map(|drive| drive.identity).as_deref() != volume {
                return Err("The drive holding a chosen directory changed. Compare again.".into());
            }
            Ok(())
        }
        Endpoint::Library | Endpoint::List { .. } => Ok(()),
    }
}

/// Every check that must hold immediately before writing to the destination.
pub(crate) fn check_destination(state: &State, session: &Session) -> Outcome<()> {
    match &session.destination {
        Endpoint::Card { root, identity, .. } => {
            check_card(root, identity)?;
            state.check_metadata_write(root, identity)
        }
        Endpoint::Directory { path } => {
            let drive = volume_of(path).ok_or("Choose a destination on a local drive.")?;
            if Some(&drive.identity) != session.destination_volume.as_ref() {
                return Err("The destination drive changed. Compare again.".into());
            }
            // A directory on an SD card obeys the same card identity rules.
            state.check_metadata_write(&drive.root, &drive.identity)
        }
        Endpoint::Library | Endpoint::List { .. } => {
            Err("The managed library is read-only here. Add ROMs through Setup.".into())
        }
    }
}

/// Source and destination checks used during a transfer.
pub(crate) fn check_transfer(state: &State, session: &Session) -> Outcome<()> {
    check_live(&session.source, session.source_volume.as_deref())?;
    check_destination(state, session)
}

fn transfer_blocker(
    state: &State,
    settings: &Settings,
    session: &Session,
    source: &Path,
    destination: &Path,
) -> Option<String> {
    if session.destination.is_managed() {
        return Some("The managed library is read-only here. Use Import to add ROMs through Setup.".into());
    }
    let active = settings.managed.as_ref().map(|binding| binding.root.as_path());
    if let Some(conflict) = library_conflict(active, destination) {
        return Some(conflict);
    }
    if library_core::separate(source, destination).is_err() {
        return Some("Source and destination overlap. Choose separate folders to transfer.".into());
    }
    check_destination(state, session).err()
}

/// Resolves a session's folders again for a read-only review.
pub(crate) fn session_roots(
    settings: &Settings,
    session: &Session,
) -> Outcome<(PathBuf, PathBuf)> {
    let roots = resolve_pair(settings, &session.source, &session.destination)?;
    check_live(&session.source, session.source_volume.as_deref())?;
    check_live(&session.destination, session.destination_volume.as_deref())?;
    Ok(roots)
}

/// The artwork setting saved with a list source.
pub(crate) fn list_artwork(
    settings: &Settings,
    session: &Session,
) -> Outcome<Option<core::ListArtwork>> {
    let Some(id) = session.list_id() else {
        return Ok(None);
    };
    Ok(find_profile(&managed::active(settings)?.lists()?, id)?.artwork_type)
}

/// Resolves a session's folders again and confirms a transfer is allowed.
pub(crate) fn transfer_roots(
    state: &State,
    settings: &Settings,
    session: &Session,
) -> Outcome<(PathBuf, PathBuf)> {
    let (source, destination) = session_roots(settings, session)?;
    match transfer_blocker(state, settings, session, &source, &destination) {
        Some(blocker) => Err(blocker),
        None => Ok((source, destination)),
    }
}

/// Confirms managed source entries are still what was compared and available.
pub(crate) fn check_managed_source(
    settings: &Settings,
    session: &Session,
    selections: &[CopySelection],
) -> Outcome<()> {
    match &session.source {
        Endpoint::List { profile_id } => {
            let lib = managed::active(settings)?;
            let items = profile_items(&lib.lists()?, profile_id)?;
            if items != session.items {
                return Err("The ROM list changed. Compare again.".into());
            }
            lib.check_list(&items)
        }
        Endpoint::Library => {
            let items = selections
                .iter()
                .filter_map(|selection| session.items.get(selection.index).cloned())
                .collect::<Vec<_>>();
            managed::active(settings)?.check_list(&items)
        }
        Endpoint::Directory { .. } | Endpoint::Card { .. } => Ok(()),
    }
}

/// Only rows the owner reviewed as present in the source and absent from the
/// destination may be transferred.
pub(crate) fn check_selections(session: &Session, selections: &[CopySelection]) -> Outcome<()> {
    for selection in selections {
        if selection.direction != core::CopyDirection::ToCard {
            return Err("Use Import, which opens the reviewed import on the Setup page.".into());
        }
        if session.statuses.get(selection.index) != Some(&"only-a") {
            return Err("A selected ROM is not ready to copy. Compare again.".into());
        }
    }
    Ok(())
}

/// Folders with ROM-like files and unknown names block comparison until mapped.
fn check_layout(
    endpoint: &Endpoint,
    side: &str,
    root: &Path,
    mappings: &core::FolderMappings,
) -> Outcome<()> {
    if endpoint.is_managed() {
        return Ok(());
    }
    let unresolved = layout(root, mappings)
        .map_err(|error| format!("{}: {error}", endpoint.name(side)))?
        .into_iter()
        .filter(|folder| folder.status == "unresolved")
        .count();
    if unresolved > 0 {
        return Err(format!(
            "{}: map or ignore {unresolved} unrecognized ROM folder(s) before comparing.",
            endpoint.name(side)
        ));
    }
    Ok(())
}

/// Folder classification of a ROM root. A folder that is itself a system folder
/// has no system folders to identify.
fn layout(
    root: &Path,
    mappings: &core::FolderMappings,
) -> Outcome<Vec<core::FolderClassification>> {
    if root
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| core::mapped_system(name, mappings).is_some())
    {
        return Ok(Vec::new());
    }
    core::classify_folders(root, mappings)
}

#[tauri::command]
pub(crate) async fn scan_directory_layout(
    app: AppHandle,
    path: PathBuf,
) -> Outcome<Vec<core::FolderClassification>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let root = resolve_root(&state.snapshot()?, &Endpoint::Directory { path })?;
        layout(&root, &state.mappings_snapshot()?)
    })
    .await
    .map_err(describe)?
}

/// The folder layout of an already validated card ROM folder.
pub(crate) fn card_layout(
    root: &Path,
    mappings: &core::FolderMappings,
) -> Outcome<Vec<core::FolderClassification>> {
    layout(root, mappings)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CompareResponse {
    session: String,
    capabilities: Capabilities,
    #[serde(flatten)]
    results: CompareResults,
}

fn indexed_items(lib: &Library) -> Outcome<Vec<ListItem>> {
    lib.records()?
        .into_iter()
        .filter(|record| record.available)
        .map(|record| ListItem::from_library(&record.path))
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn run_comparison(
    state: &State,
    source: Endpoint,
    destination: Endpoint,
    artwork_firmware: Option<core::bios::Firmware>,
    transfer_artwork: Option<core::TransferArtwork>,
    progress: &dyn Fn(ComparisonProgress),
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<CompareResponse> {
    if matches!(destination, Endpoint::List { .. }) {
        return Err("A ROM list can only be a source.".into());
    }
    let _access = state.card_access()?;
    let settings = state.snapshot()?;
    let mappings = state.mappings_snapshot()?;
    let (source_root, destination_root) = resolve_pair(&settings, &source, &destination)?;
    check_layout(&source, "Source", &source_root, &mappings)?;
    check_layout(&destination, "Destination", &destination_root, &mappings)?;
    let volume = |endpoint: &Endpoint| match endpoint {
        Endpoint::Directory { path } => volume_of(path).map(|drive| drive.identity),
        _ => None,
    };
    let source_volume = volume(&source);
    let destination_volume = volume(&destination);
    let source_name = source.name("Source");
    let destination_name = destination.name("Destination");

    let mut list_artwork = None;
    let (items, result) = if let Endpoint::List { profile_id } = &source {
        let lists = managed::active(&settings)?.lists()?;
        let profile = find_profile(&lists, profile_id)?;
        list_artwork = profile.artwork_type;
        let items = list_items(profile)?;
        let result = core::compare_with(
            (&source_root, &source_name),
            (&destination_root, &destination_name),
            &items,
            progress,
            check,
        )?;
        (items, result)
    } else {
        let indexed = |endpoint: &Endpoint| -> Outcome<Option<Vec<ListItem>>> {
            match endpoint {
                Endpoint::Library => Ok(Some(indexed_items(&managed::active(&settings)?)?)),
                _ => Ok(None),
            }
        };
        core::compare_inventories(
            core::InventorySide {
                root: &source_root,
                items: indexed(&source)?,
                name: &source_name,
            },
            core::InventorySide {
                root: &destination_root,
                items: indexed(&destination)?,
                name: &destination_name,
            },
            progress,
            check,
        )?
    };
    check_live(&source, source_volume.as_deref())?;
    check_live(&destination, destination_volume.as_deref())?;
    check()?;

    let session = Session {
        id: Uuid::new_v4().to_string(),
        statuses: result.rows.iter().map(|row| row.status).collect(),
        source,
        destination,
        items,
        source_volume,
        destination_volume,
    };
    let blocker = transfer_blocker(state, &settings, &session, &source_root, &destination_root);
    let capabilities = capabilities(&session, blocker);
    // Stored artwork only exists for managed entries going to a card.
    let resolved = if session.managed_card().is_some() {
        transfer_artwork
            .unwrap_or_default()
            .resolve(artwork_firmware, list_artwork)
    } else {
        core::ResolvedTransferArtwork {
            kind: None,
            app_fallback: false,
        }
    };
    #[cfg(windows)]
    let results = if session.managed_card().is_some() {
        let store = artwork::managed_store(state, &source_root)?;
        let art = artwork::proposed_art(
            &store,
            resolved.kind,
            &source_root,
            &result,
            &BTreeMap::new(),
            true,
            artwork_firmware == Some(core::bios::Firmware::Minui),
        );
        state
            .artworks()?
            .comparison(result, art, &store, resolved, &source_root)
    } else {
        state.artworks()?.plain(result, resolved)
    };
    #[cfg(not(windows))]
    let results = state.artworks()?.plain(result, resolved);
    let response = CompareResponse {
        session: session.id.clone(),
        capabilities,
        results,
    };
    state.compare.replace(Some(session))?;
    Ok(response)
}

/// Read-only comparison of two endpoints.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn compare_endpoints(
    app: AppHandle,
    source: Endpoint,
    destination: Endpoint,
    job_id: u32,
    artwork_firmware: Option<core::bios::Firmware>,
    transfer_artwork: Option<core::TransferArtwork>,
    progress: Channel<ComparisonProgress>,
) -> Outcome<CompareResponse> {
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let state = app.state::<State>();
        let mut running = state
            .compare
            .running
            .lock()
            .map_err(|_| "Comparison state unavailable.")?;
        if running.is_some() {
            return Err("A comparison is already running.".into());
        }
        *running = Some(ActiveCopy {
            id: job_id,
            cancelled: cancelled.clone(),
        });
        state.compare.replace(None)?;
    }
    let worker = app.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let state = worker.state::<State>();
        run_comparison(
            &state,
            source,
            destination,
            artwork_firmware,
            transfer_artwork,
            &|update| {
                let _ = progress.send(update);
            },
            &|| {
                if cancelled.load(Ordering::Relaxed) {
                    Err("Comparison cancelled.".into())
                } else {
                    Ok(())
                }
            },
        )
    })
    .await;
    *app.state::<State>()
        .compare
        .running
        .lock()
        .map_err(|_| "Comparison state unavailable.")? = None;
    outcome.map_err(describe)?
}

#[tauri::command]
pub(crate) fn cancel_compare(state: tauri::State<'_, State>, job_id: u32) -> Outcome<bool> {
    let running = state
        .compare
        .running
        .lock()
        .map_err(|_| "Comparison state unavailable.")?;
    let Some(job) = running.as_ref().filter(|job| job.id == job_id) else {
        return Ok(false);
    };
    job.cancelled.store(true, Ordering::Relaxed);
    Ok(true)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn fixture() -> tempfile::TempDir {
        let parent = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("target/test-fixtures");
        fs::create_dir_all(&parent).unwrap();
        tempfile::tempdir_in(parent).unwrap()
    }

    fn put(root: &Path, relative: &str, bytes: &[u8]) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn state(root: &Path) -> State {
        State {
            path: root.join("managed-settings.json"),
            data: Mutex::new(Settings::default()),
            mappings: Mutex::new(core::FolderMappings::default()),
            mappings_path: root.join("folder-mappings.json"),
            _instance: fs::File::create(root.join("instance.lock")).unwrap(),
            copying: Mutex::new(None),
            compare: CompareState::default(),
            card_write: Mutex::new(()),
            card_access: RwLock::new(()),
            artwork: Mutex::new(ArtworkRegistry::default()),
        }
    }

    fn directory(path: &Path) -> Endpoint {
        Endpoint::Directory { path: path.into() }
    }

    fn compare(state: &State, source: Endpoint, destination: Endpoint) -> Outcome<CompareResponse> {
        run_comparison(state, source, destination, None, None, &|_| {}, &|| Ok(()))
    }

    fn copy_selection(index: usize) -> CopySelection {
        CopySelection {
            index,
            direction: core::CopyDirection::ToCard,
        }
    }

    #[test]
    fn endpoints_deserialize_from_the_frontend_shape() {
        let card: Endpoint = serde_json::from_value(serde_json::json!({
            "kind": "card", "root": "E:\\", "identity": "volume", "folder": "E:\\Roms"
        }))
        .unwrap();
        assert!(matches!(card, Endpoint::Card { fallback: None, .. }));
        let list: Endpoint =
            serde_json::from_value(serde_json::json!({"kind": "list", "profileId": "games"}))
                .unwrap();
        assert_eq!(list, Endpoint::List { profile_id: "games".into() });
        let library: Endpoint =
            serde_json::from_value(serde_json::json!({"kind": "library"})).unwrap();
        assert!(library.is_managed());
    }

    #[test]
    fn directories_compare_without_a_library_and_allow_only_reviewed_rows() {
        let temp = fixture();
        let (a, b) = (temp.path().join("a"), temp.path().join("b"));
        put(&a, "GB/New.gb", b"new");
        put(&a, "GB/Both.gb", b"both");
        put(&b, "GB/Both.gb", b"both");
        let state = state(temp.path());
        let response = compare(&state, directory(&a), directory(&b)).unwrap();
        assert!(response.capabilities.copy, "{:?}", response.capabilities.copy_blocker);
        assert!(!response.capabilities.card_extras && !response.capabilities.removal);
        assert!(!b.join("GB/New.gb").exists(), "comparison is read-only");
        let session = state.compare.session(&response.session).unwrap();
        assert_eq!(session.statuses, ["matching", "only-a"]);
        assert!(check_selections(&session, &[copy_selection(1)]).is_ok());
        assert!(check_selections(&session, &[copy_selection(0)]).is_err());
        assert!(check_selections(&session, &[copy_selection(2)]).is_err());
        assert!(check_selections(
            &session,
            &[CopySelection { index: 1, direction: core::CopyDirection::ToLibrary }]
        )
        .is_err());
        transfer_roots(&state, &state.snapshot().unwrap(), &session).unwrap();
        // A newer comparison makes the earlier review stale.
        let next = compare(&state, directory(&a), directory(&b)).unwrap();
        assert!(state.compare.session(&response.session).is_err());
        assert!(state.compare.session(&next.session).is_ok());
    }

    #[test]
    fn overlapping_and_library_destinations_cannot_be_written() {
        let temp = fixture();
        let (a, library) = (temp.path().join("a"), temp.path().join("library"));
        put(&a, "GB/Game.gb", b"game");
        put(&a, "nested/GB/Other.gb", b"other");
        put(&library, ".romnomicon/library.json", b"{}");
        fs::create_dir_all(library.join("Roms")).unwrap();
        let state = state(temp.path());
        for destination in [a.clone(), library.join("Roms")] {
            let mappings = core::FolderMappings {
                aliases: BTreeMap::from([("nested".to_owned(), None)]),
            };
            *state.mappings.lock().unwrap() = mappings;
            let response = compare(&state, directory(&a), directory(&destination)).unwrap();
            assert!(!response.capabilities.copy);
            let session = state.compare.session(&response.session).unwrap();
            assert!(transfer_roots(&state, &state.snapshot().unwrap(), &session).is_err());
        }
        assert!(library_conflict(None, &library.join("Roms/GB")).is_some());
        assert!(library_conflict(None, &a).is_none());
        assert!(library_conflict(Some(&a), temp.path()).is_some());
    }

    #[test]
    fn a_swapped_destination_volume_and_missing_folders_are_rejected() {
        let temp = fixture();
        let (a, b) = (temp.path().join("a"), temp.path().join("b"));
        put(&a, "GB/Game.gb", b"game");
        fs::create_dir_all(&b).unwrap();
        let state = state(temp.path());
        let response = compare(&state, directory(&a), directory(&b)).unwrap();
        let mut session = state.compare.session(&response.session).unwrap();
        check_destination(&state, &session).unwrap();
        session.destination_volume = Some("another volume".into());
        assert!(check_destination(&state, &session).is_err());
        fs::remove_dir(&b).unwrap();
        assert!(transfer_roots(&state, &state.snapshot().unwrap(), &session).is_err());
    }

    #[test]
    fn unresolved_folders_lists_as_destinations_and_cancel_stop_comparison() {
        let temp = fixture();
        let (a, b) = (temp.path().join("a"), temp.path().join("b"));
        put(&a, "Mystery/Game.gb", b"game");
        fs::create_dir_all(&b).unwrap();
        let state = state(temp.path());
        let error = compare(&state, directory(&a), directory(&b)).err().unwrap();
        assert!(error.contains("unrecognized"), "{error}");
        assert!(compare(&state, directory(&a), Endpoint::List { profile_id: "x".into() }).is_err());
        assert!(compare(&state, Endpoint::Library, directory(&b)).is_err());
        fs::remove_dir_all(a.join("Mystery")).unwrap();
        put(&a, "GB/Game.gb", b"game");
        let cancelled = run_comparison(
            &state,
            directory(&a),
            directory(&b),
            None,
            None,
            &|_| {},
            &|| Err("Comparison cancelled.".into()),
        );
        assert!(cancelled.err().unwrap().contains("cancelled"));
    }
}
