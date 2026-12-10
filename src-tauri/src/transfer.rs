//! Copy previews, copies to cards and folders, and unlisted ROM removal.
use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CopyRequest {
    /// The comparison being acted on; it supplies the endpoints and items.
    pub(crate) session: String,
    pub(crate) selections: Vec<CopySelection>,
    pub(crate) bios: Option<BiosOptions>,
    pub(crate) bios_plan_id: Option<String>,
    pub(crate) artwork_firmware: Option<core::bios::Firmware>,
    #[serde(default)]
    pub(crate) transfer_artwork: core::TransferArtwork,
    #[serde(default)]
    pub(crate) artwork_only: bool,
    /// Upload the reviewed BIOS proposal without copying the selected ROMs.
    #[serde(default)]
    pub(crate) bios_only: bool,
    #[cfg(windows)]
    #[serde(default)]
    pub(crate) art_approval: Vec<artwork::ArtApproval>,
    #[cfg(windows)]
    pub(crate) art_review: Option<artwork::ArtReview>,
    #[serde(default)]
    pub(crate) destinations: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) existing_destinations: std::collections::BTreeSet<String>,
}

impl CopyRequest {
    pub(crate) fn minui_art(&self) -> bool {
        self.artwork_firmware == Some(core::bios::Firmware::Minui)
    }
}
pub(crate) fn validate_destination_approvals(request: &CopyRequest, destination: &std::path::Path) -> Outcome<()> {
    for (key, folder) in &request.destinations {
        let (direction, system) = key.split_once(':').ok_or("Invalid approved destination.")?;
        if direction != "to-card" {
            return Err("Invalid approved destination direction.".into());
        }
        let mut components = std::path::Path::new(folder).components();
        if !matches!(components.next(), Some(std::path::Component::Normal(_))) || components.next().is_some() {
            return Err("Approved destinations must be folders directly inside the destination root.".into());
        }
        if core::system_id(folder) != system {
            return Err("The approved folder does not match the requested system.".into());
        }
        let path = destination.join(folder);
        if request.existing_destinations.contains(key) {
            let metadata = std::fs::symlink_metadata(&path).map_err(|_| "The approved folder no longer exists. Review destinations again.")?;
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                return Err("The approved folder is no longer a safe directory. Review destinations again.".into());
            }
        } else if std::fs::symlink_metadata(&path).is_ok() {
            return Err("The suggested folder appeared after approval. Review destinations again.".into());
        }
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CopyFolderPlan {
    pub(crate) key: String,
    pub(crate) direction: &'static str,
    pub(crate) system: String,
    pub(crate) label: String,
    pub(crate) candidates: Vec<String>,
    pub(crate) proposed: Option<String>,
    pub(crate) create_options: Vec<String>,
}

#[tauri::command]
pub(crate) async fn preview_copy_folders(
    app: AppHandle,
    request: CopyRequest,
) -> Outcome<Vec<CopyFolderPlan>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let session = state.compare.session(&request.session)?;
        compare::check_selections(&session, &request.selections)?;
        let (_, destination) = compare::transfer_roots(&state, &settings, &session)?;
        compare::check_managed_source(&settings, &session, &request.selections)?;
        let mut seen = std::collections::BTreeSet::new();
        let mut plans = Vec::new();
        for selection in &request.selections {
            let item = session
                .items
                .get(selection.index)
                .ok_or("Compare again.")?;
            let direction = "to-card";
            let key = format!("{direction}:{}", item.system);
            if !seen.insert(key.clone()) {
                continue;
            }
            let root_is_system = destination
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|folder| core::system_id(folder) == item.system);
            let candidates = if root_is_system {
                Vec::new()
            } else {
                core::matching_system_folders(&destination, &item.system)?
            };
            if root_is_system || candidates.len() == 1 {
                continue;
            }
            // A card set up with the MinUI layout gets the layout's folder name.
            #[cfg(windows)]
            let layout_folder = if candidates.is_empty() {
                core::minui::layout_folder_for(&destination, &item.system)?
            } else {
                None
            };
            #[cfg(not(windows))]
            let layout_folder: Option<String> = None;
            let mut create_options = if candidates.is_empty() {
                core::system_folder_options(&item.system)
            } else {
                Vec::new()
            };
            if let Some(folder) = &layout_folder {
                create_options.retain(|option| !option.eq_ignore_ascii_case(folder));
                create_options.insert(0, folder.clone());
            }
            plans.push(CopyFolderPlan {
                key,
                direction,
                system: item.system.clone(),
                label: core::system_label(&item.system).to_owned(),
                proposed: candidates.is_empty().then(|| {
                    layout_folder.clone().unwrap_or_else(|| {
                        core::preferred_folder(&item.system)
                            .unwrap_or(&item.system)
                            .to_owned()
                    })
                }),
                create_options,
                candidates,
            });
        }
        compare::check_destination(&state, &session)?;
        Ok(plans)
    })
    .await
    .map_err(describe)?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CopyResponse {
    #[serde(flatten)]
    pub(crate) report: CopyReport,
    pub(crate) card_warning: Option<String>,
}

/// Whether a finished copy counts as a successful synchronization of the card.
pub(crate) fn synced_to_card(request: &CopyRequest, report: &CopyReport) -> bool {
    let uploads = request.artwork_only
        || request.bios.is_some()
        || request
            .selections
            .iter()
            .any(|selection| selection.direction == core::CopyDirection::ToCard);
    uploads && !report.cancelled && report.issues.is_empty()
}

/// Records `lastSyncedAt` on a registered card after a successful upload. Cards
/// without valid metadata are left unchanged. Failures are reported as warnings
/// because the copy itself already succeeded. Callers hold the card locks.
#[cfg(windows)]
pub(crate) fn record_card_sync(
    state: &State,
    root: &Path,
    identity: &str,
    request: &CopyRequest,
    report: &CopyReport,
) -> Option<String> {
    if !synced_to_card(request, report) {
        return None;
    }
    let current = core::cards::inspect(root);
    if current.status != core::CardStatus::Valid {
        return None;
    }
    let result = state
        .check_metadata_write(root, identity)
        .and_then(|_| {
            core::cards::update_on_volume(
                root,
                identity,
                core::CardChange::Synced,
                current.revision.as_deref(),
            )
        });
    card_sync_warning(result.map(|saved| saved.warning))
}

pub(crate) fn card_sync_warning(result: Outcome<Option<String>>) -> Option<String> {
    match result {
        Ok(None) => None,
        Ok(Some(warning)) => Some(warning),
        Err(error) => Some(format!(
            "The copy finished, but the card's last synchronization time could not be saved: {error}"
        )),
    }
}

/// Reviewed artwork a copy publishes to a card after its ROMs.
#[cfg(windows)]
struct ArtPlan {
    rows: Vec<artwork::ArtUploadRow>,
    store: core::art_library::ArtLibrary,
    kind: Option<core::ArtworkKind>,
}

/// Rechecks a copy's reviewed artwork against the compared session. Artwork
/// travels only with managed entries going to a card; `None` means the
/// transfer carries none.
#[cfg(windows)]
fn plan_artwork(
    state: &State,
    settings: &Settings,
    session: &compare::Session,
    request: &CopyRequest,
    (left, right): (&Path, &Path),
    control: &core::CopyControl<'_>,
) -> Outcome<Option<ArtPlan>> {
    let Some((_, identity)) = session.managed_card() else {
        if request.art_approval.is_empty() && request.art_review.is_none() {
            return Ok(None);
        }
        return Err("Artwork is unavailable for this transfer.".into());
    };
    let review = artwork::ArtReview::new(
        request,
        identity,
        session.list_id().unwrap_or_default(),
        compare::list_artwork(settings, session)?,
    );
    let uploads = request.artwork_only || !request.selections.is_empty();
    if uploads && request.art_review.as_ref() != Some(&review) {
        return Err("The artwork selection changed. Review the upload again.".into());
    }
    let kind = review.resolved.kind;
    let store = artwork::managed_store(state, left)?;
    let rows = if kind.is_some() && uploads {
        let (comparison, targets) = artwork::art_targets(left, right, &session.items, &request.selections, control)?;
        let rows = artwork::proposed_art(
            &store,
            kind,
            left,
            &comparison,
            &targets,
            request.artwork_only,
            request.minui_art(),
        );
        artwork::validate_art_upload(rows, &comparison, request)?
    } else if request.art_approval.is_empty() && !request.artwork_only {
        Vec::new()
    } else {
        return Err("The artwork proposal changed. Review the upload again.".into());
    };
    Ok(Some(ArtPlan { rows, store, kind }))
}

#[tauri::command]
pub(crate) async fn copy_roms(
    app: AppHandle,
    request: CopyRequest,
    job_id: u32,
    progress: Channel<CopyProgress>,
) -> Outcome<CopyResponse> {
    if request.selections.iter().any(|s|s.direction==core::CopyDirection::ToLibrary){return Err("Use Import, which opens the reviewed import on the Setup page.".into())}
    #[cfg(not(windows))]
    return Err("ROM copying is available on Windows.".into());
    #[cfg(windows)]
    {
        let state = app.state::<State>();
        let job = state.copying.start(job_id)?;
        let cancelled = job.cancelled();
        let worker_app = app.clone();
        let outcome = tauri::async_runtime::spawn_blocking(move || {
            let state = worker_app.state::<State>();
            let _write = state
                .card_write
                .try_lock()
                .map_err(|_| "Another card operation is active.")?;
            let _access = state.card_access()?;
            let settings = state.snapshot()?;
            let session = state.compare.session(&request.session)?;
            compare::check_selections(&session, &request.selections)?;
            let (left, right) = compare::transfer_roots(&state, &settings, &session)?;
            compare::check_managed_source(&settings, &session, &request.selections)?;
            let card = session.managed_card();
            if (request.artwork_only || request.bios.is_some()) && card.is_none() {
                return Err("Artwork and BIOS uploads need a ROM list or library source and an SD card destination.".into());
            }
            validate_destination_approvals(&request, &right)?;
            if let Some((card_root, _)) = card {
                if let Some(folder) = settings.bios_folder.as_deref().filter(|path| path.exists()) {
                    bios::check_local_folder(folder, &left)?;
                    bios::check_local_folder(folder, card_root)?;
                }
            }
            let check = || compare::check_transfer(&state, &session);
            let control = core::CopyControl {
                cancelled: &|| cancelled.load(Ordering::Relaxed),
                progress: &|update| {
                    let _ = progress.send(update);
                },
                destinations: &request.destinations,
            };
            if request.bios_only && (request.bios.is_none() || request.artwork_only || request.art_review.is_some()) {
                return Err("A BIOS-only upload needs a reviewed BIOS proposal and nothing else.".into());
            }
            let report = match (&request.bios, &request.bios_plan_id) {
                // The proposal covers the selected ROMs; a BIOS-only upload adds just the BIOS.
                (Some(_), Some(id)) if request.bios_only => core::copy_bios_only(
                    &bios_inputs(&request, &settings, &session, &right)?,
                    id,
                    check,
                    &control,
                ),
                (bios, id) if bios.is_some() == id.is_some() => {
                    if request.artwork_only && (!request.selections.is_empty() || bios.is_some()) {
                        return Err("An artwork-only upload cannot include ROM selections or BIOS.".into());
                    }
                    check()?;
                    let artwork_plan = plan_artwork(&state, &settings, &session, &request, (&left, &right), &control)?;
                    // ROMs with their reviewed BIOS, or ROMs alone.
                    let mut report = match id {
                        Some(id) => core::copy_with_bios(
                            &bios_inputs(&request, &settings, &session, &right)?,
                            id,
                            check,
                            &control,
                        )?,
                        None => core::copy_missing_with(
                            &left,
                            &right,
                            &session.items,
                            &request.selections,
                            check,
                            &control,
                        )?,
                    };
                    if let Some(plan) = artwork_plan {
                        if !report.cancelled {
                            artwork::publish_art(
                                plan.rows,
                                &request.art_approval,
                                &plan.store,
                                plan.kind,
                                &right,
                                request.minui_art(),
                                check,
                                &control,
                                &mut report,
                            );
                        }
                    }
                    Ok(report)
                }
                _ => Err("Review the BIOS proposal before copying.".into()),
            }?;
            let card_warning = match &session.destination {
                compare::Endpoint::Card { root, identity, .. } => {
                    record_card_sync(&state, root, identity, &request, &report)
                }
                _ => None,
            };
            Ok(CopyResponse { report, card_warning })
        })
        .await;
        outcome.map_err(describe)?
    }
}

#[tauri::command]
pub(crate) fn cancel_copy(state: tauri::State<'_, State>, job_id: u32) -> Outcome<bool> {
    state.copying.cancel(&job_id)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RemovalRequest {
    pub(crate) session: String,
}

/// A removal is only available for a saved list compared with an SD card.
#[cfg(windows)]
pub(crate) fn removal_session(state: &State, request: &RemovalRequest) -> Outcome<compare::Session> {
    let session = state.compare.session(&request.session)?;
    if session.list_id().is_none() || session.managed_card().is_none() {
        return Err("Removal needs a saved ROM list compared with an SD card.".into());
    }
    Ok(session)
}

#[tauri::command]
pub(crate) async fn preview_removal(app: AppHandle, request: RemovalRequest) -> Outcome<RemovalPreview> {
    #[cfg(not(windows))]
    return Err("ROM removal is available on Windows.".into());
    #[cfg(windows)]
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _write = state
            .card_write
            .try_lock()
            .map_err(|_| "Another card operation is active.")?;
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let session = removal_session(&state, &request)?;
        let (library, card) = compare::session_roots(&settings, &session)?;
        compare::check_managed_source(&settings, &session, &[])?;
        let preview = core::preview_removal(&library, &card, &session.items)?;
        compare::session_roots(&settings, &session)?;
        Ok(preview)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub(crate) async fn remove_unlisted(
    app: AppHandle,
    request: RemovalRequest,
    approved: RemovalPreview,
) -> Outcome<RemovalReport> {
    #[cfg(not(windows))]
    return Err("ROM removal is available on Windows.".into());
    #[cfg(windows)]
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _write = state
            .card_write
            .try_lock()
            .map_err(|_| "Another card operation is active.")?;
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let session = removal_session(&state, &request)?;
        let (library, card) = compare::transfer_roots(&state, &settings, &session)?;
        compare::check_managed_source(&settings, &session, &[])?;
        core::remove_unlisted(&library, &card, &session.items, &approved, || {
            compare::check_transfer(&state, &session)
        })
    })
    .await
    .map_err(describe)?
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn sync_timestamp_failures_are_warnings_not_copy_errors() {
        assert_eq!(card_sync_warning(Ok(None)), None);
        assert_eq!(
            card_sync_warning(Ok(Some("recheck".into()))).as_deref(),
            Some("recheck")
        );
        assert!(card_sync_warning(Err("Access is denied.".into()))
            .unwrap()
            .contains("last synchronization time could not be saved: Access is denied."));
        let response = serde_json::to_value(CopyResponse {
            report: CopyReport::default(),
            card_warning: Some("w".into()),
        })
        .unwrap();
        assert_eq!(response["cardWarning"], "w");
        assert_eq!(response["copied"], 0);
    }
}
