//! Reviewed save restoration to a registered SD card (see `core::saves::restore`).
//!
//! `preview_save_restore` resolves the destination gamer, runs a fresh save
//! discovery on the card and keeps one backend-owned plan (the latest review
//! only), bound to the library, line, version, card, volume identity, mount
//! root, card record details, gamer and every target's reviewed state.
//! `run_save_restore` takes that plan only when its ID and the confirmed gamer
//! match, and a cross-gamer plan only with explicit confirmation. The run holds
//! the card write lock (no other card operation), the card-access gate (eject
//! waits) and the library's writer lock, and rechecks the library, card identity,
//! root and record before the core revalidates the sources and targets.
use super::*;
use crate::saves::{card_layout, registered_card, resolve_gamer, source_card};
use rom_curator_core::gamers as store;
use rom_curator_core::saves::history::Scope;
use rom_curator_core::saves::restore::{
    self, PreviewRequest, RestorePlan, RestoreProgress, RunRequest, SaveRestorePreview, SaveRestoreReport,
};
use rom_curator_core::saves::DiscoveryRequest;
use std::collections::BTreeSet;

const REVIEW_AGAIN: &str = "This restore review is no longer current. Review the restore again.";

/// The restore review or run in progress, if any.
static RESTORE: Mutex<Option<ActiveCopy>> = Mutex::new(None);
/// The latest restore review. A run consumes it.
static RESTORE_PLAN: Mutex<Option<BoundPlan>> = Mutex::new(None);

#[derive(Debug)]
struct BoundPlan {
    plan: RestorePlan,
    card_id: String,
    volume_identity: String,
}

fn start(job_id: u32) -> Outcome<Arc<AtomicBool>> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let mut active = RESTORE.lock().map_err(|_| "Save restore is unavailable.")?;
    if active.is_some() {
        return Err("A save restore is already running.".into());
    }
    *active = Some(ActiveCopy { id: job_id, cancelled: cancelled.clone() });
    Ok(cancelled)
}

/// Whether a restore review or run is in progress.
pub(crate) fn restore_active() -> bool {
    RESTORE.lock().map_or(true, |active| active.is_some())
}

fn finish() -> Outcome<()> {
    *RESTORE.lock().map_err(|_| "Save restore is unavailable.")? = None;
    Ok(())
}

fn store_plan(plan: Option<BoundPlan>) -> Outcome<()> {
    *RESTORE_PLAN.lock().map_err(|_| "Save restore is unavailable.")? = plan;
    Ok(())
}

/// Takes the reviewed plan when the confirmation matches it exactly. A stale
/// plan ID leaves the current review; a different gamer discards it; a
/// cross-gamer plan without confirmation stays so the owner can confirm.
fn take_plan(plan_id: &str, gamer_id: &str, cross_gamer_confirmed: bool) -> Outcome<BoundPlan> {
    let mut stored = RESTORE_PLAN.lock().map_err(|_| "Save restore is unavailable.")?;
    let current = stored.as_ref().filter(|bound| bound.plan.id == plan_id).ok_or(REVIEW_AGAIN)?;
    if current.plan.gamer_id != gamer_id {
        *stored = None;
        return Err("The confirmed gamer does not match the review. Review the restore again.".into());
    }
    if current.plan.cross_gamer && !cross_gamer_confirmed {
        return Err(format!(
            "Confirm restoring {}'s save for {}.",
            current.plan.source_gamer_name, current.plan.gamer_name
        ));
    }
    stored.take().ok_or_else(|| REVIEW_AGAIN.into())
}

#[tauri::command]
pub(crate) async fn preview_save_restore(
    app: AppHandle,
    line_id: String,
    session_id: String,
    card_id: String,
    gamer_id: Option<String>,
    request: DiscoveryRequest,
    job_id: u32,
) -> Outcome<SaveRestorePreview> {
    let cancelled = start(job_id)?;
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        store_plan(None)?;
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let lib = managed::active(&settings)?;
        let gamers = gamers::ready_gamers(store::status(&lib.binding.root, &lib.binding.id)?)?;
        let binding = settings
            .cards
            .get(&card_id)
            .ok_or("Register this card on this PC before restoring saves to it.")?;
        let (gamer, gamer_source) = resolve_gamer(binding, &lib.binding.id, gamer_id.as_deref(), &gamers)?;
        let (root, identity, record) =
            registered_card(&settings.cards, &card_id, &native::mounted_drives(), core::cards::inspect)?;
        if identity == lib.binding.volume {
            return Err("Select a card separate from the managed library volume.".into());
        }
        let reference = managed::open_reference().ok();
        let roms = saves_page::library_roms(&lib)?;
        let registered = settings.cards.keys().cloned().collect::<BTreeSet<_>>();
        let library_root = lib.binding.root.clone();
        let scope = Scope { library_root: &library_root, library_id: &lib.binding.id, roms: &roms, registered: &registered };
        let check = || {
            if cancelled.load(Ordering::Relaxed) {
                return Err("Save restore review cancelled.".into());
            }
            check_card(&root, &identity)
        };
        let reviewed = restore::preview(
            &PreviewRequest {
                scope: &scope,
                line_id: &line_id,
                session_id: &session_id,
                card_root: &root,
                card: source_card(&record),
                layout: card_layout(&record),
                request,
                reference: reference.as_ref(),
                gamer_id: &gamer.id,
                gamer_source,
            },
            &check,
        )?;
        check()?;
        store_plan(reviewed.plan.map(|plan| BoundPlan { plan, card_id: card_id.clone(), volume_identity: identity }))?;
        Ok(reviewed.preview)
    })
    .await;
    finish()?;
    outcome.map_err(describe)?
}

#[tauri::command]
pub(crate) async fn run_save_restore(
    app: AppHandle,
    plan_id: String,
    confirm_gamer_id: String,
    cross_gamer_confirmed: bool,
    job_id: u32,
    progress: Channel<RestoreProgress>,
) -> Outcome<SaveRestoreReport> {
    let cancelled = start(job_id)?;
    let bound = match take_plan(&plan_id, &confirm_gamer_id, cross_gamer_confirmed) {
        Ok(bound) => bound,
        Err(error) => {
            finish()?;
            return Err(error);
        }
    };
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _write = state.card_write.try_lock().map_err(|_| "Another card operation is active.")?;
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let plan = &bound.plan;
        let lib = managed::card_library(&settings, &bound.volume_identity)?;
        if lib.binding.id != plan.library_id {
            return Err("The active library changed. Review the restore again.".into());
        }
        let (root, identity, record) =
            registered_card(&settings.cards, &bound.card_id, &native::mounted_drives(), core::cards::inspect)?;
        if identity != bound.volume_identity || root != plan.card_root || source_card(&record) != plan.card {
            return Err("The card or its details changed since the review. Review the restore again.".into());
        }
        let gamers = gamers::ready_gamers(store::status(&lib.binding.root, &lib.binding.id)?)?;
        let binding = settings.cards.get(&bound.card_id).ok_or("This card is no longer registered on this PC.")?;
        let (_, gamer_source) = resolve_gamer(binding, &lib.binding.id, Some(&plan.gamer_id), &gamers)?;
        if gamer_source != plan.gamer_source {
            return Err("The card's gamer changed since the review. Review the restore again.".into());
        }
        let _writer = lib.writer()?;
        let check = || {
            if cancelled.load(Ordering::Relaxed) {
                return Err("Save restore cancelled.".into());
            }
            check_card(&root, &identity)
        };
        restore::run(
            &RunRequest {
                library_root: &lib.binding.root,
                library_id: &lib.binding.id,
                card_root: &root,
                plan,
                cross_gamer_confirmed,
            },
            &check,
            &mut |update| {
                let _ = progress.send(update.clone());
            },
        )
    })
    .await;
    finish()?;
    outcome.map_err(describe)?
}

#[tauri::command]
pub(crate) fn cancel_save_restore(job_id: u32) -> Outcome<bool> {
    let active = RESTORE.lock().map_err(|_| "Save restore is unavailable.")?;
    let Some(job) = active.as_ref().filter(|job| job.id == job_id) else {
        return Ok(false);
    };
    job.cancelled.store(true, Ordering::Relaxed);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rom_curator_core::saves::backup::SourceCard;

    const LIBRARY: &str = "6f1f6f0e-6a55-4a59-8a2f-0e4b8d3cf111";
    const CARD: &str = "cc321f17-b8d6-4815-abd6-6f767c35ec83";
    const RILEY: &str = "1b4e28ba-2fa1-4d3b-a3f5-ef19b5a7633b";
    const SAM: &str = "8d0c6a52-3e1f-4b7a-9c2d-5f6e7a8b9c0d";

    fn card() -> SourceCard {
        SourceCard {
            card_id: CARD.into(),
            name: "Lyla".into(),
            device: None,
            firmware: Some(bios::Firmware::Minui),
            firmware_version: Some("MinUI-20251127-1".into()),
            slot: Some(core::cards::CardSlot::Single),
        }
    }

    fn bound(id: &str, gamer: &str, source: &str) -> BoundPlan {
        BoundPlan {
            plan: RestorePlan::placeholder(id, LIBRARY, gamer, source, card(), PathBuf::from("F:\\")),
            card_id: CARD.into(),
            volume_identity: "vol-a".into(),
        }
    }

    /// The plan statics are shared, so both scenarios run in one test.
    #[test]
    fn a_restore_runs_only_the_latest_review_with_its_gamer_and_confirmation() {
        store_plan(Some(bound("plan-1", RILEY, RILEY))).unwrap();
        assert_eq!(take_plan("plan-0", RILEY, false).unwrap_err(), REVIEW_AGAIN);
        assert!(RESTORE_PLAN.lock().unwrap().is_some(), "a stale confirmation leaves the current review");
        assert!(take_plan("plan-1", SAM, false).unwrap_err().contains("gamer does not match"));
        assert!(RESTORE_PLAN.lock().unwrap().is_none(), "a mismatched gamer discards the review");

        // A newer review replaces the older one, and a plan runs once.
        store_plan(Some(bound("plan-2", RILEY, RILEY))).unwrap();
        store_plan(Some(bound("plan-3", RILEY, RILEY))).unwrap();
        assert!(take_plan("plan-2", RILEY, false).is_err());
        let taken = take_plan("plan-3", RILEY, false).unwrap();
        assert_eq!((taken.card_id.as_str(), taken.volume_identity.as_str()), (CARD, "vol-a"));
        assert!(take_plan("plan-3", RILEY, false).is_err());

        // A cross-gamer plan needs explicit confirmation; without it the review stays.
        store_plan(Some(bound("plan-4", SAM, RILEY))).unwrap();
        let refused = take_plan("plan-4", SAM, false).unwrap_err();
        assert_eq!(refused, "Confirm restoring Source's save for Destination.");
        assert!(RESTORE_PLAN.lock().unwrap().is_some());
        let taken = take_plan("plan-4", SAM, true).unwrap();
        assert!(taken.plan.cross_gamer);
        assert_eq!(taken.plan.gamer_id, SAM, "the confirmed destination gamer owns the run");
        store_plan(None).unwrap();
    }

    #[test]
    fn cancelling_an_unknown_restore_reports_false() {
        assert!(!cancel_save_restore(987_654).unwrap());
    }

    #[test]
    fn arguments_and_results_use_the_frontend_shape() {
        let request: DiscoveryRequest = serde_json::from_value(serde_json::json!({ "custom": [], "retroarch": null, "verifyRoms": false })).unwrap();
        assert!(!request.verify_roms);
        let progress = RestoreProgress { phase: restore::RestorePhase::Rollback, done: 1, total: 2, path: None };
        assert_eq!(serde_json::to_value(progress).unwrap(), serde_json::json!({ "phase": "rollback", "done": 1, "total": 2, "path": null }));
        let report = SaveRestoreReport {
            id: "r".into(),
            status: restore::RestoreStatus::RolledBack,
            files: vec![restore::RestoreFileReport {
                target: "Saves/GB/Quest.gb.sav".into(),
                action: restore::RestoreAction::Replace,
                outcome: restore::RestoreFileOutcome::NotWritten,
                message: None,
            }],
            pre_restore_session: None,
            message: None,
        };
        assert_eq!(
            serde_json::to_value(report).unwrap(),
            serde_json::json!({
                "id": "r", "status": "rolledBack", "preRestoreSession": null, "message": null,
                "files": [{ "target": "Saves/GB/Quest.gb.sav", "action": "replace", "outcome": "notWritten", "message": null }]
            })
        );
    }
}
