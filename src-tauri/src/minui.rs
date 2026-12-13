//! MinUI card setup commands (see `core::minui`).
//!
//! The kit lives in the app data folder beside the settings file and changes
//! only through explicit imports. Card work is reviewed first:
//! `preview_minui_plan` reads a registered card and keeps the result as a
//! backend-owned plan; `apply_minui_plan` runs that plan only if the card,
//! its volume identity and record still match, revalidating before each step.
use super::*;
use rom_curator_core::minui::{self, ApplyProgress, ApplyReport, ImportSummary, Kit, KitStatus, Plan, PlanRequest, PreviewView};
use saves::registered_card;

/// The latest reviewed plan. Applying consumes it.
static PLAN: Mutex<Option<BoundPlan>> = Mutex::new(None);
/// The `map.txt` copy saved last, whose folder the page may open.
static LAST_EXPORT: Mutex<Option<PathBuf>> = Mutex::new(None);
/// A MinUI plan being applied.
static APPLY: JobSlot = JobSlot::new("MinUI setup is unavailable.", "MinUI setup is already running.");

struct BoundPlan {
    card_id: String,
    root: PathBuf,
    identity: String,
    plan: Plan,
}

fn kit(state: &State) -> Outcome<Kit> {
    let data = state.path.parent().ok_or("The app data folder is unavailable.")?;
    Ok(Kit::new(data))
}

/// The kit and what an import did.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct KitUpdate {
    status: KitStatus,
    summary: Option<ImportSummary>,
}

fn update(state: &State, summary: Option<ImportSummary>) -> Outcome<KitUpdate> {
    Ok(KitUpdate { status: kit(state)?.status()?, summary })
}

/// A connected registered card: its root and volume identity.
fn connected(state: &State, card_id: &str) -> Outcome<(PathBuf, String)> {
    let settings = state.snapshot()?;
    let (root, identity, _) = registered_card(&settings.cards, card_id, &native::mounted_drives(), core::cards::inspect)
        .map_err(|error| error.replace("before looking for its saves", "first").replace(", so its saves cannot be read", ""))?;
    Ok((root, identity))
}

/// Runs a kit change and returns the kit afterwards.
async fn change(app: AppHandle, work: impl FnOnce(&Kit) -> Outcome<()> + Send + 'static) -> Outcome<KitUpdate> {
    blocking(app, move |state| {
        work(&kit(state)?)?;
        update(state, None)
    })
    .await
}

#[tauri::command]
pub(crate) async fn minui_kit_status(app: AppHandle) -> Outcome<KitUpdate> {
    blocking(app, |state| update(state, None)).await
}

#[tauri::command]
pub(crate) async fn import_minui_kit(app: AppHandle, folder: PathBuf) -> Outcome<KitUpdate> {
    blocking(app, move |state| {
        let summary = kit(state)?.import_folder(&folder)?;
        update(state, Some(summary))
    })
    .await
}

#[tauri::command]
pub(crate) async fn set_default_minui_release(app: AppHandle, version: String) -> Outcome<KitUpdate> {
    change(app, move |kit| kit.set_default_release(&version)).await
}

#[tauri::command]
pub(crate) async fn add_minui_boot_logos(app: AppHandle, paths: Vec<PathBuf>) -> Outcome<KitUpdate> {
    blocking(app, move |state| {
        if paths.is_empty() || paths.len() > 50 {
            return Err("Choose between 1 and 50 images.".into());
        }
        let summary = kit(state)?.add_logos(&paths)?;
        update(state, Some(summary))
    })
    .await
}

#[tauri::command]
pub(crate) async fn select_minui_boot_logo(app: AppHandle, id: String) -> Outcome<KitUpdate> {
    change(app, move |kit| kit.select_logo(&id)).await
}

#[tauri::command]
pub(crate) async fn flip_minui_boot_logo(app: AppHandle, id: String) -> Outcome<KitUpdate> {
    change(app, move |kit| kit.flip_logo(&id)).await
}

/// `slot` is `menu/<Collections.png|Recently Played.png>` or `system/<folder key>`.
#[tauri::command]
pub(crate) async fn set_minui_image(app: AppHandle, slot: String, path: PathBuf) -> Outcome<KitUpdate> {
    change(app, move |kit| kit.set_image(&slot, &path)).await
}

#[tauri::command]
pub(crate) async fn flip_minui_image(app: AppHandle, slot: String) -> Outcome<KitUpdate> {
    change(app, move |kit| kit.flip_image(&slot)).await
}

#[tauri::command]
pub(crate) async fn reset_minui_image(app: AppHandle, slot: String) -> Outcome<KitUpdate> {
    change(app, move |kit| kit.reset_image(&slot)).await
}

/// Uses a saved menu image for a menu image slot.
#[tauri::command]
pub(crate) async fn use_saved_minui_image(app: AppHandle, slot: String, id: String) -> Outcome<KitUpdate> {
    change(app, move |kit| kit.use_saved_image(&slot, &id)).await
}

#[tauri::command]
pub(crate) async fn remove_saved_minui_image(app: AppHandle, id: String) -> Outcome<KitUpdate> {
    change(app, move |kit| kit.remove_saved_image(&id)).await
}

#[tauri::command]
pub(crate) async fn set_minui_map(app: AppHandle, key: String, path: PathBuf) -> Outcome<KitUpdate> {
    change(app, move |kit| kit.set_map(&key, &path)).await
}

#[tauri::command]
pub(crate) async fn reset_minui_map(app: AppHandle, key: String) -> Outcome<KitUpdate> {
    change(app, move |kit| kit.reset_map(&key)).await
}

/// Saves a copy of a folder's `map.txt` in `folder` and returns the new file's path.
#[tauri::command]
pub(crate) async fn export_minui_map(app: AppHandle, key: String, folder: PathBuf) -> Outcome<String> {
    blocking(app, move |state| {
        let saved = kit(state)?.export_map(&key, &folder)?;
        *LAST_EXPORT.lock().map_err(|_| "MinUI setup is unavailable.")? = Some(saved.clone());
        Ok(saved.display().to_string())
    })
    .await
}

/// Opens the folder holding the `map.txt` copy saved last in File Explorer.
#[tauri::command]
pub(crate) async fn open_minui_export_folder(app: AppHandle) -> Outcome<()> {
    blocking(app, |_| {
        let saved = LAST_EXPORT.lock().map_err(|_| "MinUI setup is unavailable.")?.clone().ok_or("Save a map.txt copy first.")?;
        let folder = saved.parent().ok_or("The saved file has no folder.")?;
        let meta = fs::symlink_metadata(folder).map_err(|_| "The folder is no longer there.".to_owned())?;
        if !meta.is_dir() {
            return Err("The folder is no longer there.".into());
        }
        if crate::shell::open(folder.as_os_str()) { Ok(()) } else { Err("Could not open the folder in File Explorer.".into()) }
    })
    .await
}

#[tauri::command]
pub(crate) async fn set_minui_pak(app: AppHandle, platform: String, name: String, folder: PathBuf) -> Outcome<KitUpdate> {
    change(app, move |kit| kit.set_pak(&platform, &name, &folder)).await
}

/// Adds a tool the release does not include from its `<Name>.pak` folder.
#[tauri::command]
pub(crate) async fn add_minui_pak(app: AppHandle, platform: String, folder: PathBuf) -> Outcome<KitUpdate> {
    blocking(app, move |state| {
        let name = kit(state)?.add_pak(&platform, &folder)?;
        update(state, Some(ImportSummary { imported: vec![name], skipped: Vec::new() }))
    })
    .await
}

#[tauri::command]
pub(crate) async fn reset_minui_pak(app: AppHandle, platform: String, name: String) -> Outcome<KitUpdate> {
    change(app, move |kit| kit.reset_pak(&platform, &name)).await
}

#[tauri::command]
pub(crate) async fn remove_minui_boot_logo(app: AppHandle, id: String) -> Outcome<KitUpdate> {
    change(app, move |kit| kit.remove_logo(&id)).await
}

#[tauri::command]
pub(crate) async fn preview_minui_plan(app: AppHandle, card_id: String, request: PlanRequest) -> Outcome<PreviewView> {
    blocking(app, move |state| {
        let _access = state.card_access()?;
        let (root, identity) = connected(state, &card_id)?;
        check_card(&root, &identity)?;
        let plan = minui::preview(&kit(state)?, &root, &request)?;
        check_card(&root, &identity)?;
        let view = plan.view.clone();
        *PLAN.lock().map_err(|_| "MinUI setup is unavailable.")? = Some(BoundPlan { card_id, root, identity, plan });
        Ok(view)
    })
    .await
}

#[tauri::command]
pub(crate) async fn apply_minui_plan(
    app: AppHandle,
    plan_id: String,
    progress: Channel<ApplyProgress>,
) -> Outcome<ApplyReport> {
    let _job = APPLY.start(0)?;
    blocking(app, move |state| {
        let bound = {
            let mut slot = PLAN.lock().map_err(|_| "MinUI setup is unavailable.")?;
            match slot.take() {
                Some(bound) if bound.plan.view.plan_id == plan_id => bound,
                other => {
                    *slot = other;
                    return Err("This preview is out of date. Preview again before applying.".into());
                }
            }
        };
        let _write = state.card_write.try_lock().map_err(|_| "Another card operation is active.")?;
        let _access = state.card_access()?;
        let (root, identity) = connected(state, &bound.card_id)?;
        if root != bound.root || identity != bound.identity {
            return Err("The card changed since the preview. Preview again before applying.".into());
        }
        let card_id = bound.card_id.clone();
        let check = || {
            check_card(&root, &identity)?;
            let file = core::cards::inspect(&root);
            if file.record.map(|record| record.card_id) != Some(card_id.clone()) {
                return Err("The connected card's details changed. Preview again before applying.".into());
            }
            Ok(())
        };
        minui::apply(&root, &bound.plan, check, |step| {
            let _ = progress.send(step);
        })
    })
    .await
}
