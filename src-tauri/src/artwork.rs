use super::*;
use rom_curator_core::{ArtworkKind, ArtworkSource, Comparison, ComparisonRow};

#[derive(Default)]
pub struct ArtworkRegistry {
    compare: Batch,
    lists: Batch,
    art: Batch,
    library: Batch,
    library_id: Option<String>,
}

#[derive(Default)]
struct Batch {
    id: Uuid,
    entries: Vec<Vec<ArtworkSource>>,
}

impl Batch {
    fn replace(&mut self, entries: Vec<Vec<ArtworkSource>>) -> Vec<Option<String>> {
        self.id = Uuid::new_v4();
        self.entries = entries;
        self.entries
            .iter()
            .enumerate()
            .map(|(index, entry)| (!entry.is_empty()).then(|| format!("{}:{index}", self.id)))
            .collect()
    }
}

#[derive(Serialize)]
pub struct ListRow {
    #[serde(flatten)]
    item: ListItem,
    #[serde(skip_serializing_if = "Option::is_none")]
    artwork: Option<String>,
    #[serde(rename = "artworkTypes", skip_serializing_if = "Option::is_none")]
    artwork_types: Option<Vec<ArtworkKind>>,
}

#[cfg(windows)]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LibraryArtworkRow {
    id: String,
    listing: Option<String>,
    details: Option<String>,
}

#[derive(Serialize)]
pub struct CompareRow {
    #[serde(flatten)]
    row: ComparisonRow,
    #[serde(skip_serializing_if = "Option::is_none")]
    artwork: Option<String>,
    #[cfg(windows)]
    #[serde(rename = "cardArt", skip_serializing_if = "Option::is_none")]
    card_art: Option<core::art_library::CardArt>,
}

#[derive(Serialize)]
pub struct CompareResults {
    rows: Vec<CompareRow>,
    issues: Vec<String>,
    #[serde(rename = "transferArtwork")]
    transfer_artwork: core::ResolvedTransferArtwork,
}

impl ArtworkRegistry {
    pub fn clear_card(&mut self, root: &Path) {
        self.compare = Batch::default();
        for sources in &mut self.lists.entries {
            sources.retain(|source| !source.is_on_drive(root));
        }
    }

    #[cfg(not(windows))]
    pub fn comparison(
        &mut self,
        result: Comparison,
        transfer_artwork: core::ResolvedTransferArtwork,
    ) -> CompareResults {
        let entries =
            result
                .rows
                .iter()
                .map(|row| {
                    if transfer_artwork.kind.is_none() {
                        return Vec::new();
                    }
                    row.left
                        .iter()
                        .filter_map(|path| ArtworkSource::from_scanned(&result.library_base, path))
                        .chain(row.right.iter().filter_map(|path| {
                            ArtworkSource::from_scanned(&result.card_base, path)
                        }))
                        .collect()
                })
                .collect();
        let rows = result
            .rows
            .into_iter()
            .zip(self.compare.replace(entries))
            .map(|(row, artwork)| CompareRow { row, artwork })
            .collect();
        CompareResults {
            rows,
            issues: result.issues,
            transfer_artwork,
        }
    }

    #[cfg(windows)]
    pub fn comparison(
        &mut self,
        result: Comparison,
        art: Vec<ArtUploadRow>,
        store: &core::art_library::ArtLibrary,
        transfer_artwork: core::ResolvedTransferArtwork,
        library: &Path,
    ) -> CompareResults {
        let sources = result
            .rows
            .iter()
            .map(|row| {
                let Some(kind) = transfer_artwork.kind else { return Vec::new() };
                let [source] = row.left.as_slice() else {
                    return Vec::new();
                };
                store
                    .source(scanned_relative(library, source), kind)
                    .into_iter()
                    .collect()
            })
            .collect();
        let mut statuses: BTreeMap<_, _> =
            art.into_iter().map(|row| (row.index, row.art)).collect();
        let rows = result
            .rows
            .into_iter()
            .zip(self.compare.replace(sources))
            .enumerate()
            .map(|(index, (row, artwork))| CompareRow {
                row,
                artwork,
                card_art: statuses.remove(&index),
            })
            .collect();
        CompareResults {
            rows,
            issues: result.issues,
            transfer_artwork,
        }
    }

    #[cfg(windows)]
    fn library_display(
        &mut self,
        library_id: String,
        records: BTreeMap<String, String>,
        store: &core::art_library::ArtLibrary,
        display: crate::library_display::LibraryDisplay,
    ) -> Vec<LibraryArtworkRow> {
        let entries = records
            .keys()
            .flat_map(|path| {
                [display.listing_art, display.details_art].map(|art| {
                    library_sources(store, path, art.kind(), display.artwork_fallback)
                })
            })
            .collect();
        self.library_id = Some(library_id);
        let mut references = self.library.replace(entries).into_iter();
        records
            .into_values()
            .map(|id| LibraryArtworkRow {
                id,
                listing: references.next().flatten(),
                details: references.next().flatten(),
            })
            .collect()
    }

    pub fn sources(&self, reference: &str, active_library_id: Option<&str>) -> Option<Vec<ArtworkSource>> {
        let (batch, index) = reference.split_once(':')?;
        let batch = Uuid::parse_str(batch).ok()?;
        let index = index.parse::<usize>().ok()?;
        if self.library.id == batch {
            return (self.library_id.as_deref() == active_library_id)
                .then(|| self.library.entries.get(index).cloned())
                .flatten();
        }
        [&self.compare, &self.lists, &self.art]
            .into_iter()
            .find(|candidate| candidate.id == batch)?
            .entries
            .get(index)
            .cloned()
    }
}

#[cfg(windows)]
fn library_sources(
    store: &core::art_library::ArtLibrary,
    path: &str,
    requested: Option<ArtworkKind>,
    fallback: bool,
) -> Vec<ArtworkSource> {
    let Some(requested) = requested else {
        return Vec::new();
    };
    std::iter::once(requested)
        .chain(
            ArtworkKind::ALL
                .into_iter()
                .filter(|&kind| fallback && kind != requested),
        )
        .filter_map(|kind| store.source(path, kind))
        .collect()
}

#[cfg(windows)]
#[tauri::command]
pub(crate) async fn library_artwork(app: AppHandle, library_id: String) -> Outcome<Vec<LibraryArtworkRow>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let lib = super::managed::active(&settings)?;
        if lib.binding.id != library_id {
            return Err("The active library changed.".into());
        }
        let records: BTreeMap<_, _> = lib.records()?.into_iter().map(|r| (r.path, r.id)).collect();
        let store = core::art_library::ArtLibrary::managed(&lib.binding.root, records.clone());
        let rows = state.artworks()?.library_display(library_id, records, &store, settings.library_display);
        Ok(rows)
    })
    .await
    .map_err(describe)?
}

#[cfg(windows)]
pub fn managed_store(state: &State, library: &Path) -> Outcome<core::art_library::ArtLibrary> {
    let settings=state.snapshot()?;
    #[cfg(test)]
    if settings.managed.is_none(){return core::art_library::ArtLibrary::new(state.path.parent().unwrap(),library)}
    let lib=super::managed::active(&settings)?;
    if lib.roms()!=library{return Err("Library changed.".into())}
    Ok(core::art_library::ArtLibrary::managed(&lib.binding.root,lib.records()?.into_iter().map(|r|(r.path,r.id)).collect()))
}

#[cfg(windows)]
pub(crate) fn library_rows(state: &State, library: &Path, media: ArtworkKind) -> Outcome<Vec<ListRow>> {
    let store = managed_store(state, library)?;
    let single = core::catalogue_single_system(library).is_some();
    let mut rows = Vec::new();
    let mut sources = Vec::new();
    for (item, _) in catalogue_entries(library)? {
        let relative = rom_relative(&item, single);
        sources.push(store.source(relative, media).into_iter().collect());
        let artwork_types = Some(store.kinds(relative));
        rows.push(ListRow {
            item,
            artwork: None,
            artwork_types,
        });
    }
    for (row, reference) in rows.iter_mut().zip(state.artworks()?.art.replace(sources)) {
        row.artwork = reference;
    }
    Ok(rows)
}

#[cfg(windows)]
fn rom_relative(item: &ListItem, single: bool) -> &str {
    if single {
        &item.path
    } else {
        item.pc_hint.as_deref().unwrap_or(&item.path)
    }
}

#[cfg(windows)]
#[tauri::command]
pub(crate) async fn art_catalogue(app: AppHandle, media: ArtworkKind) -> Outcome<Vec<ListRow>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let library = settings
            .left
            .as_deref()
            .ok_or("Choose the Local ROM Library.")?;
        library_rows(&state, library, media)
    })
    .await
    .map_err(describe)?
}

#[cfg(windows)]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ArtImportRow {
    item: ListItem,
    kind: ArtworkKind,
    candidates: Vec<PathBuf>,
    issue: Option<String>,
}

#[cfg(windows)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ArtImportChoice {
    item: ListItem,
    kind: ArtworkKind,
    path: PathBuf,
}

#[cfg(windows)]
pub(crate) fn imports(state: &State, library: &Path) -> Outcome<Vec<ArtImportRow>> {
    use rom_curator_core::art_library::import_candidates;
    let store = managed_store(state, library)?;
    let single = core::catalogue_single_system(library).is_some();
    let mut rows = Vec::new();
    let mut uses = BTreeMap::<PathBuf, usize>::new();
    for (item, _) in catalogue_entries(library)? {
        let relative = rom_relative(&item, single);
        let rom = library.join(core::relative(relative)?);
        let system = if single {
            library.to_path_buf()
        } else {
            library.join(relative.split_once('/').ok_or("Missing system folder.")?.0)
        };
        for kind in ArtworkKind::ALL {
            match import_candidates(&system, &rom, kind) {
                Ok(candidates) => {
                    for path in &candidates {
                        *uses.entry(path.clone()).or_default() += 1;
                    }
                    if !candidates.is_empty() && !store.has(relative, kind) {
                        rows.push(ArtImportRow {
                            item: item.clone(),
                            kind,
                            candidates,
                            issue: None,
                        });
                    }
                }
                Err(issue) => rows.push(ArtImportRow {
                    item: item.clone(),
                    kind,
                    candidates: Vec::new(),
                    issue: Some(issue),
                }),
            }
        }
    }
    for row in &mut rows {
        let total = row.candidates.len();
        row.candidates.retain(|path| uses.get(path) == Some(&1));
        if row.candidates.len() != total {
            row.issue = Some("An image matches more than one ROM. Review its filename.".into());
        }
    }
    Ok(rows)
}

#[cfg(windows)]
fn scanned_relative<'a>(library: &Path, scanned: &'a str) -> &'a str {
    if core::catalogue_single_system(library).is_some() {
        scanned.split_once('/').map_or(scanned, |(_, file)| file)
    } else {
        scanned
    }
}

#[tauri::command]
pub fn firmware_artwork_defaults() -> &'static [(core::bios::Firmware, ArtworkKind)] {
    core::FIRMWARE_ARTWORK_DEFAULTS
}

#[cfg(windows)]
#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ArtReview {
    identity: String,
    profile_id: String,
    firmware: Option<core::bios::Firmware>,
    choice: core::TransferArtwork,
    pub(super) resolved: core::ResolvedTransferArtwork,
}

#[cfg(windows)]
impl ArtReview {
    pub(super) fn new(request: &CopyRequest, profile: &Profile) -> Self {
        Self {
            identity: request.identity.clone(),
            profile_id: profile.id.clone(),
            firmware: request.artwork_firmware,
            choice: request.transfer_artwork,
            resolved: request.transfer_artwork.resolve(request.artwork_firmware, profile.artwork_type),
        }
    }
}

#[cfg(windows)]
#[derive(Serialize)]
pub(crate) struct ArtUploadPreview {
    rows: Vec<ArtUploadRow>,
    review: ArtReview,
}

#[cfg(windows)]
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct ArtApproval {
    index: usize,
    kind: ArtworkKind,
    destination: PathBuf,
    digest: [u8; 32],
}

#[cfg(windows)]
#[derive(Serialize)]
pub(crate) struct ArtUploadRow {
    index: usize,
    rom: String,
    #[serde(flatten)]
    art: core::art_library::CardArt,
    pub(super) approval: Option<ArtApproval>,
    #[serde(skip)]
    paths: Option<(String, PathBuf, PathBuf)>,
}

#[cfg(windows)]
pub fn proposed_art(
    store: &core::art_library::ArtLibrary,
    kind: Option<ArtworkKind>,
    library: &Path,
    comparison: &Comparison,
    targets: &BTreeMap<usize, (PathBuf, PathBuf)>,
    include_existing: bool,
    minui: bool,
) -> Vec<ArtUploadRow> {
    use rom_curator_core::art_library::{card_art, CardArt};
    let Some(kind) = kind else { return Vec::new() };
    let mut rows = Vec::new();
    let mut seen = BTreeMap::new();
    for (index, row) in comparison.rows.iter().enumerate() {
        let location = targets.get(&index).cloned().or_else(|| {
            if !include_existing || row.status != "matching" {
                return None;
            }
            let [right] = row.right.as_slice() else {
                return None;
            };
            let (folder, _) = right.split_once('/')?;
            let path = comparison.card_base.join(core::relative(right).ok()?);
            Some((comparison.card_base.join(folder), path))
        });
        if location.is_none() && !include_existing {
            continue;
        }
        let [left] = row.left.as_slice() else {
            continue;
        };
        let source = scanned_relative(library, left);
        let mut output = ArtUploadRow {
            index,
            rom: row.path.clone(),
            art: CardArt::status("missing-local"),
            approval: None,
            paths: None,
        };
        if let Some(bytes) = store.png(source, kind) {
            if let Some((system, path)) = location {
                match card_art(&system, &path, &bytes, minui) {
                    Ok((art, _)) => {
                        if let Some(destination) = &art.destination {
                            let key = destination.to_string_lossy().to_uppercase();
                            *seen.entry(key).or_insert(0usize) += 1;
                            if let Some(digest) = art.digest.filter(|_| art.status == "ready") {
                                output.approval = Some(ArtApproval {
                                    index,
                                    kind,
                                    destination: destination.clone(),
                                    digest,
                                });
                            }
                        }
                        output.art = art;
                        output.paths = Some((source.to_owned(), system, path));
                    }
                    Err(issue) => output.art = CardArt::conflict(issue),
                }
            } else {
                output.art =
                    CardArt::status(if row.right.is_empty() && row.right_blocked.is_empty() {
                        "available"
                    } else {
                        "review-rom"
                    });
            }
        }
        rows.push(output);
    }
    for row in &mut rows {
        if row.art.destination.as_ref().is_some_and(|path| {
            seen.get(&path.to_string_lossy().to_uppercase())
                .is_some_and(|count| *count > 1)
        }) {
            row.approval = None;
            row.art.status = "conflict";
            row.art.message = Some("Several ROMs share this destination artwork filename.".into());
        }
    }
    rows
}

#[cfg(windows)]
pub fn art_targets(
    library: &Path,
    card: &Path,
    items: &[ListItem],
    selections: &[core::CopySelection],
    control: &core::CopyControl<'_>,
) -> Outcome<(core::Comparison, BTreeMap<usize, (PathBuf, PathBuf)>)> {
    let compare = core::compare(library, card, items, |_| {})?;
    let targets = core::art_upload_targets(card, items, selections, &compare, control)?;
    Ok((compare, targets))
}

#[cfg(windows)]
pub fn publish_art(
    rows: Vec<ArtUploadRow>,
    approved: &[ArtApproval],
    store: &core::art_library::ArtLibrary,
    kind: Option<ArtworkKind>,
    card: &Path,
    minui: bool,
    check: impl Fn() -> Outcome<()>,
    control: &core::CopyControl<'_>,
    report: &mut CopyReport,
) {
    let Some(kind) = kind else { return };
    for row in rows {
        if (control.cancelled)() {
            report.cancelled = true;
            break;
        }
        if matches!(row.art.status, "missing-local" | "conflict") {
            report.artwork_issues.push(format!(
                "{} — {}",
                row.rom,
                row.art
                    .message
                    .as_deref()
                    .unwrap_or(if row.art.status == "missing-local" {
                        "Selected artwork is missing locally."
                    } else {
                        "Existing card artwork differs."
                    })
            ));
        }
        let (Some(approval), Some((source, system, rom))) = (row.approval, row.paths) else {
            continue;
        };
        if !approved.contains(&approval) {
            continue;
        }
        let revalidate = || {
            if (control.cancelled)() {
                return Err("Artwork upload cancelled.".into());
            }
            check()?;
            let bytes = store
                .png(&source, kind)
                .ok_or("Local artwork is missing.")?;
            let (current, _) = core::art_library::card_art(&system, &rom, &bytes, minui)?;
            if current.status != "ready"
                || current.destination.as_ref() != Some(&approval.destination)
                || current.digest != Some(approval.digest)
            {
                return Err("Artwork changed after review. Compare again.".into());
            }
            Ok(())
        };
        let result = (|| {
            let _guard = native::lock_path(rom.parent().ok_or("Missing ROM directory.")?)?;
            let _game = native::open_regular(&rom)?;
            let bytes = store
                .png(&source, kind)
                .ok_or("Local artwork is missing.")?;
            let (current, bytes) = core::art_library::card_art(&system, &rom, &bytes, minui)?;
            if current.digest != Some(approval.digest) {
                return Err("Artwork changed after review.".into());
            }
            core::art_library::upload(card, &approval.destination, &bytes, revalidate)
        })();
        match result {
            Ok(()) => report.artwork_copied += 1,
            Err(_) if (control.cancelled)() => {
                report.cancelled = true;
                break;
            }
            Err(issue) => report.artwork_issues.push(format!("{} — {issue}", row.rom)),
        }
    }
}

#[cfg(windows)]
pub fn validate_art_upload(
    mut rows: Vec<ArtUploadRow>,
    comparison: &Comparison,
    request: &CopyRequest,
) -> Outcome<Vec<ArtUploadRow>> {
    only_matching(&mut rows, comparison, request);
    let ready: Vec<_> = rows
        .iter()
        .filter_map(|row| row.approval.as_ref())
        .collect();
    if ready.len() != request.art_approval.len()
        || ready
            .iter()
            .any(|approval| !request.art_approval.contains(approval))
    {
        return Err("The artwork proposal changed. Review the upload again.".into());
    }
    Ok(rows)
}

#[cfg(windows)]
fn only_matching(rows: &mut Vec<ArtUploadRow>, comparison: &Comparison, request: &CopyRequest) {
    if request.artwork_only {
        rows.retain(|row| comparison.rows[row.index].status == "matching");
    }
}

#[cfg(windows)]
#[tauri::command]
pub(crate) async fn preview_art_upload(
    app: AppHandle,
    request: CopyRequest,
) -> Outcome<ArtUploadPreview> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let lib = managed::card_library(&settings, &request.identity)?;
        let lists = lib.lists()?;
        let profile = find_profile(&lists, &request.profile_id)?;
        let items = list_items(profile)?;
        lib.check_list(&items)?;
        let library = settings
            .left
            .as_deref()
            .ok_or("Choose the Local ROM Library.")?;
        let card = checked_sd_folder(
            &request.root,
            &request.identity,
            request.fallback.as_deref(),
        )?
        .filter(|card| *card == request.sd_folder)
        .ok_or("The SD card ROM folder changed.")?;
        validate_destination_approvals(&request, &card, library)?;
        let review = ArtReview::new(&request, profile);
        if review.resolved.kind.is_none() {
            check_card(&request.root, &request.identity)?;
            return Ok(ArtUploadPreview { rows: Vec::new(), review });
        }
        let control = core::CopyControl {
            cancelled: &|| false,
            progress: &|_| {},
            destinations: &request.destinations,
        };
        let (comparison, targets) = art_targets(library, &card, &items, &request.selections, &control)?;
        let mut rows = proposed_art(
            &managed_store(&state, library)?,
            review.resolved.kind,
            library,
            &comparison,
            &targets,
            request.artwork_only,
            request.minui_art(),
        );
        only_matching(&mut rows, &comparison, &request);
        check_card(&request.root, &request.identity)?;
        Ok(ArtUploadPreview { rows, review })
    })
    .await
    .map_err(describe)?
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn library_slots_resolve_independently_and_keep_their_references() {
        let fixture_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("target/test-fixtures");
        fs::create_dir_all(&fixture_root).unwrap();
        let fixture = tempfile::tempdir_in(fixture_root).unwrap();
        let path = "gb/Example.gb";
        let id = Uuid::new_v4().to_string();
        let library_id = Uuid::new_v4().to_string();
        let records = BTreeMap::from([(path.to_owned(), id.clone())]);
        let store = core::art_library::ArtLibrary::managed(fixture.path(), records.clone());
        let images = fixture.path().join(".romnomicon/artwork").join(&id).join("Imgs");
        fs::create_dir_all(&images).unwrap();
        let box_art = b"\xff\xd8\xffbox\xff\xd9";
        let screenshot = b"\xff\xd8\xffscreenshot\xff\xd9";
        let title = b"\xff\xd8\xfftitle\xff\xd9";
        fs::write(images.join("BoxArt.jpg"), box_art).unwrap();
        fs::write(images.join("Screenshot.jpg"), screenshot).unwrap();
        fs::write(images.join("TitleScreen.jpg"), title).unwrap();

        let mut registry = ArtworkRegistry::default();
        let mut display = crate::library_display::LibraryDisplay::default();
        display.listing_art = core::ListArtwork::Screenshot;
        display.details_art = core::ListArtwork::BoxArt;
        let rows = registry.library_display(library_id.clone(), records.clone(), &store, display);
        assert_eq!(rows[0].id, id);
        let listing = rows[0].listing.as_deref().unwrap();
        let details = rows[0].details.as_deref().unwrap();
        assert_ne!(listing, details);
        let other_sources = vec![store.source(path, ArtworkKind::Screenshot).unwrap()];
        let art_ref = registry.art.replace(vec![other_sources.clone()])[0].clone().unwrap();
        registry.lists.replace(vec![other_sources.clone()]);
        registry.compare.replace(vec![other_sources]);
        let read = |registry: &ArtworkRegistry, reference: &str| {
            let sources = registry.sources(reference, Some(&library_id)).unwrap();
            core::read_artwork_from(&sources, 0).map(|(_, bytes)| bytes)
        };
        assert_eq!(read(&registry, listing).as_deref(), Some(screenshot.as_slice()));
        assert_eq!(read(&registry, details).as_deref(), Some(box_art.as_slice()));
        assert!(registry.sources(details, Some("different-library")).is_none());

        display.listing_art = core::ListArtwork::None;
        display.details_art = core::ListArtwork::Logo;
        let rows = registry.library_display(library_id.clone(), records.clone(), &store, display);
        assert!(rows[0].listing.is_none());
        assert!(read(&registry, rows[0].details.as_deref().unwrap()).is_none());
        assert_eq!(read(&registry, &art_ref).as_deref(), Some(screenshot.as_slice()));

        display.listing_art = core::ListArtwork::Screenshot;
        display.details_art = core::ListArtwork::None;
        display.artwork_fallback = true;
        let rows = registry.library_display(library_id.clone(), records.clone(), &store, display);
        assert!(rows[0].details.is_none());
        let sources = registry.sources(rows[0].listing.as_deref().unwrap(), Some(&library_id)).unwrap();
        let (cursor, bytes) = core::read_artwork_from(&sources, 0).unwrap();
        assert_eq!(bytes, screenshot);
        let (_, after_decode_failure) = core::read_artwork_from(&sources, cursor).unwrap();
        assert_eq!(after_decode_failure, box_art);
        fs::write(images.join("Screenshot.jpg"), b"unreadable artwork").unwrap();
        assert_eq!(read(&registry, rows[0].listing.as_deref().unwrap()).as_deref(), Some(box_art.as_slice()));
        fs::remove_file(images.join("BoxArt.jpg")).unwrap();
        assert_eq!(read(&registry, rows[0].listing.as_deref().unwrap()).as_deref(), Some(title.as_slice()));
    }

    #[test]
    fn artwork_review_changes_with_transfer_options_and_target() {
        let mut request: CopyRequest = serde_json::from_value(serde_json::json!({
            "profileId": "games",
            "root": "E:\\",
            "identity": "first-card",
            "sdFolder": "E:\\Roms",
            "selections": [],
            "transferArtwork": "firmware-default"
        }))
        .unwrap();
        let mut profile: Profile = serde_json::from_value(serde_json::json!({
            "schemaVersion": 2,
            "id": "games",
            "name": "Games",
            "artworkType": "boxArt"
        }))
        .unwrap();
        let original = ArtReview::new(&request, &profile);
        let round_trip: ArtReview =
            serde_json::from_value(serde_json::to_value(&original).unwrap()).unwrap();
        assert!(round_trip == original);

        request.artwork_firmware = Some(core::bios::Firmware::Minui);
        let minui = ArtReview::new(&request, &profile);
        assert_eq!(minui.resolved, original.resolved);
        assert!(minui != original);

        request.transfer_artwork =
            core::TransferArtwork::Mode(core::TransferArtworkMode::UseListSetting);
        let list_choice = ArtReview::new(&request, &profile);
        assert!(list_choice != minui);
        profile.artwork_type = Some(core::ListArtwork::None);
        assert!(ArtReview::new(&request, &profile) != list_choice);

        let before_swap = ArtReview::new(&request, &profile);
        request.identity = "second-card".into();
        assert!(ArtReview::new(&request, &profile) != before_swap);
    }
}

#[cfg(windows)]
#[tauri::command]
pub(crate) async fn preview_art_import(
    app: AppHandle,
    library: PathBuf,
) -> Outcome<Vec<ArtImportRow>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        if state.snapshot()?.left.as_ref() != Some(&library) {
            return Err("The master library changed.".into());
        }
        imports(&state, &library)
    })
    .await
    .map_err(describe)?
}

#[cfg(windows)]
#[derive(Serialize)]
pub(crate) struct ArtImportReport {
    imported: usize,
    issues: Vec<String>,
}

#[cfg(windows)]
#[tauri::command]
pub(crate) async fn import_artwork(
    app: AppHandle,
    library: PathBuf,
    choices: Vec<ArtImportChoice>,
) -> Outcome<ArtImportReport> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        if state.snapshot()?.left.as_ref() != Some(&library) {
            return Err("The master library changed.".into());
        }
        let rows = imports(&state, &library)?;
        let allowed: BTreeMap<_, _> = rows
            .into_iter()
            .map(|row| {
                (
                    (
                        row.item.pc_hint.clone(),
                        row.item.identity(),
                        format!("{:?}", row.kind),
                    ),
                    row.candidates,
                )
            })
            .collect();
        let single = core::catalogue_single_system(&library).is_some();
        let store = managed_store(&state, &library)?;
        let mut report = ArtImportReport {
            imported: 0,
            issues: Vec::new(),
        };
        for choice in choices {
            let key = (
                choice.item.pc_hint.clone(),
                choice.item.identity(),
                format!("{:?}", choice.kind),
            );
            if !allowed
                .get(&key)
                .is_some_and(|paths| paths.contains(&choice.path))
            {
                report
                    .issues
                    .push(format!("{} must be reviewed again.", choice.item.path));
                continue;
            }
            let result = core::art_library::local_image(&choice.path).and_then(|image| {
                let settings = state.data.lock().map_err(|_| "Settings unavailable.")?;
                if settings.left.as_ref() != Some(&library) {
                    return Err("The master library changed.".into());
                }
                store.save(
                    rom_relative(&choice.item, single),
                    choice.kind,
                    &image,
                    false,
                    || false,
                )
            });
            match result {
                Ok(core::ArtworkPublication::Downloaded) => report.imported += 1,
                Ok(_) => (),
                Err(issue) => report
                    .issues
                    .push(format!("{} — {issue}", choice.item.path)),
            }
        }
        Ok(report)
    })
    .await
    .map_err(describe)?
}
