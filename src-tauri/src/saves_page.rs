//! The Saves page: the active library's save history, owner edits, export and
//! removal (see `core::saves::history`).
//!
//! History is derived from the library's Saves store alone; cards are never
//! read or written here. The backend supplies the library's available ROMs and
//! this PC's registered card IDs as plain data. Edits are written under the
//! library's writer lock. Removal is reviewed first: `preview_save_removal`
//! keeps a backend-owned plan bound to the library, the line and the exact
//! removable versions, and `remove_save_versions` consumes it once.
use super::*;
use rom_curator_core::managed::Library;
use rom_curator_core::saves::backup::Session;
use rom_curator_core::saves::history::{
    self, AvailableRom, LibraryRom, SaveExportReport, SaveLineDetail, SaveRemovalPreview, SaveVersionEdit, SavesOverview,
    Scope,
};
use std::collections::BTreeSet;

const REVIEW_AGAIN: &str = "Review the removal again.";

/// The latest removal review. A confirmation consumes it.
static REMOVAL: Mutex<Option<RemovalPlan>> = Mutex::new(None);

#[derive(Debug, Clone, PartialEq, Eq)]
struct RemovalPlan {
    token: String,
    library_id: String,
    line_id: String,
    removable: Vec<String>,
}

/// Takes the reviewed removal when the token and library match it exactly. A
/// stale token leaves the current review; a changed library discards it.
fn take_removal(token: &str, library_id: &str) -> Outcome<RemovalPlan> {
    let mut stored = REMOVAL.lock().map_err(|_| "Save removal is unavailable.")?;
    let plan = stored.take_if(|plan| plan.token == token).ok_or(REVIEW_AGAIN)?;
    if plan.library_id != library_id {
        return Err(REVIEW_AGAIN.into());
    }
    Ok(plan)
}

/// The active library's available ROMs, as `catalogue` lists them, with their SHA-1.
pub(crate) fn library_roms(lib: &Library) -> Outcome<Vec<AvailableRom>> {
    Ok(lib
        .records()?
        .into_iter()
        .filter(|record| record.available)
        .filter_map(|record| {
            let item = ListItem::from_library(&record.path).ok()?;
            Some(AvailableRom {
                rom: LibraryRom { system: item.system, path: item.path },
                sha1: Some(record.hashes.sha1).filter(|sha1| !sha1.is_empty()),
            })
        })
        .collect())
}

/// Runs a Saves page job off the UI thread while no exclusive library or card job runs.
async fn blocking<T: Send + 'static>(
    app: AppHandle,
    job: impl FnOnce(&Settings) -> Outcome<T> + Send + 'static,
) -> Outcome<T> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state
            .card_access
            .try_read()
            .map_err(|_| "Finish the active library or card job, then try again.")?;
        let settings = state.snapshot()?;
        job(&settings)
    })
    .await
    .map_err(describe)?
}

/// Opens the active library and calls `job` with its history scope.
fn with_scope<T>(settings: &Settings, job: impl FnOnce(&Scope<'_>, &Library) -> Outcome<T>) -> Outcome<T> {
    let lib = managed::active(settings)?;
    let roms = library_roms(&lib)?;
    let registered = settings.cards.keys().cloned().collect::<BTreeSet<_>>();
    let root = lib.binding.root.clone();
    let scope = Scope { library_root: &root, library_id: &lib.binding.id, roms: &roms, registered: &registered };
    job(&scope, &lib)
}

/// The library-wide save history. `noLibrary` without an active library.
#[tauri::command]
pub(crate) async fn list_saves(app: AppHandle) -> Outcome<SavesOverview> {
    blocking(app, |settings| {
        if settings.managed.is_none() {
            return Ok(history::no_library());
        }
        with_scope(settings, |scope, _| history::overview(scope))
    })
    .await
}

#[tauri::command]
pub(crate) async fn save_line(app: AppHandle, line_id: String) -> Outcome<SaveLineDetail> {
    blocking(app, move |settings| with_scope(settings, |scope, _| history::line(scope, &line_id))).await
}

#[tauri::command]
pub(crate) async fn save_session(app: AppHandle, gamer_id: String, session_id: String) -> Outcome<Session> {
    blocking(app, move |settings| {
        with_scope(settings, |scope, _| history::session(scope, &gamer_id, &session_id))
    })
    .await
}

#[tauri::command]
pub(crate) async fn annotate_save_version(
    app: AppHandle,
    line_id: String,
    session_id: String,
    edit: SaveVersionEdit,
) -> Outcome<SaveLineDetail> {
    blocking(app, move |settings| {
        with_scope(settings, |scope, lib| {
            let _writer = lib.writer()?;
            history::annotate(scope, &line_id, &session_id, &edit)
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn associate_save(app: AppHandle, line_id: String, rom: Option<LibraryRom>) -> Outcome<SaveLineDetail> {
    blocking(app, move |settings| {
        with_scope(settings, |scope, lib| {
            let _writer = lib.writer()?;
            history::associate(scope, &line_id, rom.as_ref())
        })
    })
    .await
}

/// Exports one version to a folder the owner chose; nothing is written to the
/// library or a card.
#[tauri::command]
pub(crate) async fn export_save(
    app: AppHandle,
    line_id: String,
    session_id: String,
    include_companions: bool,
    destination: PathBuf,
) -> Outcome<SaveExportReport> {
    blocking(app, move |settings| {
        with_scope(settings, |scope, _| history::export(scope, &line_id, &session_id, include_companions, &destination))
    })
    .await
}

#[tauri::command]
pub(crate) async fn preview_save_removal(
    app: AppHandle,
    line_id: String,
    session_ids: Vec<String>,
) -> Outcome<SaveRemovalPreview> {
    blocking(app, move |settings| {
        with_scope(settings, |scope, _| {
            let preview = history::preview_removal(scope, &line_id, &session_ids)?;
            *REMOVAL.lock().map_err(|_| "Save removal is unavailable.")? = Some(RemovalPlan {
                token: preview.token.clone(),
                library_id: scope.library_id.to_owned(),
                line_id: preview.line_id.clone(),
                removable: preview.removable.iter().map(|version| version.summary.session_id.clone()).collect(),
            });
            Ok(preview)
        })
    })
    .await
}

/// Hides the reviewed versions after re-deriving the line. Blobs stay on disk.
#[tauri::command]
pub(crate) async fn remove_save_versions(app: AppHandle, token: String) -> Outcome<SaveLineDetail> {
    blocking(app, move |settings| {
        with_scope(settings, |scope, lib| {
            let plan = take_removal(&token, scope.library_id)?;
            let _writer = lib.writer()?;
            history::remove_versions(scope, &plan.line_id, &plan.removable)
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBRARY: &str = "6f1f6f0e-6a55-4a59-8a2f-0e4b8d3cf111";
    const OTHER: &str = "0b9e7a3c-58f4-4c1e-9d0f-6a2b1c3d4e5f";

    fn plan(token: &str) -> RemovalPlan {
        RemovalPlan {
            token: token.into(),
            library_id: LIBRARY.into(),
            line_id: "1b4e28ba-2fa1-4d3b-a3f5-ef19b5a7633b|card|-|saves/gb/quest.gb.sav".into(),
            removable: vec!["8d0c6a52-3e1f-4b7a-9c2d-5f6e7a8b9c0d".into()],
        }
    }

    #[test]
    fn a_removal_runs_only_the_latest_review_once_in_its_library() {
        *REMOVAL.lock().unwrap() = Some(plan("token-1"));
        assert_eq!(take_removal("token-0", LIBRARY).unwrap_err(), REVIEW_AGAIN);
        assert!(REMOVAL.lock().unwrap().is_some(), "a stale confirmation leaves the current review");
        assert_eq!(take_removal("token-1", OTHER).unwrap_err(), REVIEW_AGAIN);
        assert!(REMOVAL.lock().unwrap().is_none(), "another library discards the review");

        *REMOVAL.lock().unwrap() = Some(plan("token-2"));
        // A newer review replaces the older one.
        *REMOVAL.lock().unwrap() = Some(plan("token-3"));
        assert!(take_removal("token-2", LIBRARY).is_err());
        assert_eq!(take_removal("token-3", LIBRARY).unwrap(), plan("token-3"));
        assert!(take_removal("token-3", LIBRARY).is_err(), "a review is confirmed once");
    }

    #[test]
    fn edit_arguments_deserialize_from_the_frontend_shape() {
        let edit: SaveVersionEdit =
            serde_json::from_value(serde_json::json!({ "label": "Boss", "note": null, "pinned": true })).unwrap();
        assert_eq!((edit.label.as_deref(), edit.note, edit.pinned), (Some("Boss"), None, true));
        let rom: Option<LibraryRom> =
            serde_json::from_value(serde_json::json!({ "system": "gb", "path": "Quest (World).gb" })).unwrap();
        assert_eq!(rom.unwrap().path, "Quest (World).gb");
        let cleared: Option<LibraryRom> = serde_json::from_value(serde_json::Value::Null).unwrap();
        assert!(cleared.is_none());
        assert!(serde_json::from_value::<LibraryRom>(serde_json::json!({ "system": "gb", "path": "x", "extra": 1 })).is_err());
    }
}
