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

/// A connected registered card: its root, volume identity and display name.
fn connected(state: &State, card_id: &str) -> Outcome<(PathBuf, String, String)> {
    let settings = state.snapshot()?;
    let (root, identity, record) = registered_card(&settings.cards, card_id, &native::mounted_drives(), core::cards::inspect)
        .map_err(|error| error.replace("before looking for its saves", "first").replace(", so its saves cannot be read", ""))?;
    Ok((root, identity, record.name))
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
pub(crate) async fn import_minui_from_card(app: AppHandle, card_id: String) -> Outcome<KitUpdate> {
    blocking(app, move |state| {
        let _access = state.card_access()?;
        let (root, identity, name) = connected(state, &card_id)?;
        let summary = kit(state)?.import_card(&root, &name, || check_card(&root, &identity))?;
        update(state, Some(summary))
    })
    .await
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
pub(crate) async fn rotate_minui_boot_logo(app: AppHandle, id: String) -> Outcome<KitUpdate> {
    blocking(app, move |state| {
        kit(state)?.rotate_logo(&id)?;
        update(state, None)
    })
    .await
}

#[tauri::command]
pub(crate) async fn remove_minui_boot_logo(app: AppHandle, id: String) -> Outcome<KitUpdate> {
    blocking(app, move |state| {
        kit(state)?.remove_logo(&id)?;
        update(state, None)
    })
    .await
}

#[tauri::command]
pub(crate) async fn preview_minui_plan(app: AppHandle, card_id: String, request: PlanRequest) -> Outcome<PreviewView> {
    blocking(app, move |state| {
        let _access = state.card_access()?;
        let (root, identity, _) = connected(state, &card_id)?;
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
        let (root, identity, _) = connected(state, &bound.card_id)?;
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
