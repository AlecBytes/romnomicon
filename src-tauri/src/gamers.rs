//! Settings > Gamers and per-card gamer assignments.
//!
//! Gamer identity lives in the active managed library's portable Saves catalog
//! (`core::gamers`). Card assignments are local, library-scoped preferences in
//! `CardBinding.gamers`, never in the portable `card.json`. Every write here is
//! a targeted command, so it cannot overwrite unrelated preferences.
use super::*;
use rom_curator_core::gamers::{self as store, Gamer, GamerDraft, ReattachPreview, StoreState};

/// One card's gamer assignment for one library. Stored locally only.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CardAssignment {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) gamer_id: Option<String>,
    /// Shared or ambiguous cards are manual-backup only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) shared: bool,
    /// Owner opted in to automatic backups. Off by default.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) auto_backup: bool,
    /// The Windows volume identity the automatic-backup choice was confirmed for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) confirmed_identity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) updated_at: Option<String>,
}

impl CardAssignment {
    /// Whether an automatic backup may run for this card. Requires an explicit
    /// opt-in confirmed for the card's current volume identity, a non-shared card
    /// and an assigned gamer. Callers also require an active gamer and a healthy
    /// card status (see `auto_backup_state`).
    pub(crate) fn auto_backup_confirmed(&self, volume_identity: &str) -> bool {
        self.auto_backup
            && !self.shared
            && self.gamer_id.is_some()
            && self.confirmed_identity.as_deref() == Some(volume_identity)
    }
}

/// Deserializes stored assignments, dropping any that no longer parse instead of
/// failing the whole settings file.
pub(crate) fn lenient_assignments<'de, D>(deserializer: D) -> Result<BTreeMap<String, CardAssignment>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let values = Option::<BTreeMap<String, serde_json::Value>>::deserialize(deserializer)?.unwrap_or_default();
    Ok(values
        .into_iter()
        .filter_map(|(library, value)| serde_json::from_value(value).ok().map(|assignment| (library, assignment)))
        .collect())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum GamerState {
    Ok,
    Archived,
    /// The assigned gamer is not in the active library's catalog.
    Missing,
    /// The Saves catalog could not be read; the assignment is kept as-is.
    Unavailable,
    /// No gamer assigned (a shared card).
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum AutoBackupState {
    Off,
    Ready,
    /// Opted in, but the card identity or assignment changed since it was confirmed.
    NeedsConfirmation,
    /// Opted in, but the gamer, card status or shared flag prevents it.
    Blocked,
}

/// The active library's gamer assignment of one card, as SD Cards shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CardGamerView {
    gamer_id: Option<String>,
    pub(crate) name: Option<String>,
    color: Option<String>,
    avatar: Option<String>,
    pub(crate) state: GamerState,
    pub(crate) shared: bool,
    pub(crate) auto_backup: AutoBackupState,
}

/// The active library's ID and its gamers, or why they are unavailable.
pub(crate) struct LibraryGamers {
    pub(crate) id: String,
    pub(crate) gamers: Result<BTreeMap<String, Gamer>, String>,
}

pub(crate) fn library_gamers(settings: &Settings) -> Option<LibraryGamers> {
    let id = settings.managed.as_ref()?.id.clone();
    let gamers = managed::active(settings)
        .and_then(|lib| store::status(&lib.binding.root, &lib.binding.id))
        .and_then(ready_gamers);
    Some(LibraryGamers { id, gamers })
}

/// Gamers of a usable store (ready, or missing and therefore empty).
pub(crate) fn ready_gamers(status: store::StoreStatus) -> Outcome<BTreeMap<String, Gamer>> {
    match status.state {
        StoreState::Ready | StoreState::Missing => {
            Ok(status.gamers.into_iter().map(|gamer| (gamer.id.clone(), gamer)).collect())
        }
        StoreState::ForeignLibrary => {
            Err("The library's Saves catalog belongs to another library. Review it in Settings > Gamers.".into())
        }
        _ => Err(status.error.unwrap_or_else(|| "The Saves catalog is unavailable.".into())),
    }
}

/// Pure projection of a card's assignment for the active library.
pub(crate) fn card_gamer(
    binding: &CardBinding,
    status: cards::CardStatus,
    library: Option<&LibraryGamers>,
) -> Option<CardGamerView> {
    let library = library?;
    let assignment = binding.gamers.get(&library.id)?;
    let gamer = match (&assignment.gamer_id, &library.gamers) {
        (None, _) => None,
        (Some(_), Err(_)) => Some((None, GamerState::Unavailable)),
        (Some(id), Ok(gamers)) => Some(match gamers.get(id) {
            None => (None, GamerState::Missing),
            Some(gamer) if gamer.archived => (Some(gamer), GamerState::Archived),
            Some(gamer) => (Some(gamer), GamerState::Ok),
        }),
    };
    let state = gamer.map_or(GamerState::None, |(_, state)| state);
    let found = gamer.and_then(|(gamer, _)| gamer);
    let healthy = matches!(status, cards::CardStatus::Connected | cards::CardStatus::Disconnected);
    let auto_backup = if !assignment.auto_backup {
        AutoBackupState::Off
    } else if assignment.shared || state != GamerState::Ok || !healthy {
        AutoBackupState::Blocked
    } else if !assignment.auto_backup_confirmed(&binding.volume_identity) {
        AutoBackupState::NeedsConfirmation
    } else {
        AutoBackupState::Ready
    };
    Some(CardGamerView {
        gamer_id: assignment.gamer_id.clone(),
        name: found.map(|gamer| gamer.name.clone()),
        color: found.and_then(|gamer| gamer.color.clone()),
        avatar: found.and_then(|gamer| gamer.avatar.clone()),
        state,
        shared: assignment.shared,
        auto_backup,
    })
}

/// Stores or clears a card's gamer assignment for one library. Never infers or
/// substitutes a gamer. Reassignment resets automatic backups; turning them on
/// is always a separate, explicit confirmation for the current volume identity.
pub(crate) fn assign_gamer(
    settings: &mut Settings,
    card_id: &str,
    library_id: &str,
    gamer_id: Option<&str>,
    shared: bool,
    auto_backup: bool,
    gamers: &BTreeMap<String, Gamer>,
    conflict: Option<String>,
) -> Outcome<()> {
    let binding = settings
        .cards
        .get_mut(card_id)
        .ok_or("Register this card before assigning a gamer.")?;
    if let Some(id) = gamer_id {
        match gamers.get(id) {
            None => return Err("That gamer no longer exists. Choose another gamer.".into()),
            Some(gamer) if gamer.archived => {
                return Err(format!("{} is archived. Restore them in Settings or choose another gamer.", gamer.name))
            }
            Some(_) => {}
        }
    }
    let previous = binding.gamers.get(library_id);
    let changed = previous.map(|a| a.gamer_id.as_deref()) != Some(gamer_id);
    if auto_backup {
        if gamer_id.is_none() {
            return Err("Choose a gamer before allowing automatic backups.".into());
        }
        if shared {
            return Err("Shared cards are manual only, so automatic backups stay off.".into());
        }
        if changed {
            return Err("Assign the gamer first, then turn on automatic backups to confirm the assignment.".into());
        }
        if let Some(conflict) = conflict {
            return Err(conflict);
        }
    }
    if gamer_id.is_none() && !shared {
        binding.gamers.remove(library_id);
        return Ok(());
    }
    let assignment = CardAssignment {
        gamer_id: gamer_id.map(str::to_owned),
        shared,
        auto_backup,
        confirmed_identity: auto_backup.then(|| binding.volume_identity.clone()),
        updated_at: Some(core::cards::now_utc()),
    };
    binding.gamers.insert(library_id.to_owned(), assignment);
    Ok(())
}

/// Turns off automatic backups on every card assigned to `gamer_id` in one
/// library. The assignment itself stays, so the card shows the archived gamer.
pub(crate) fn disable_auto_backups(settings: &mut Settings, library_id: &str, gamer_id: &str) -> bool {
    let mut changed = false;
    for binding in settings.cards.values_mut() {
        if let Some(assignment) = binding
            .gamers
            .get_mut(library_id)
            .filter(|a| a.gamer_id.as_deref() == Some(gamer_id) && a.auto_backup)
        {
            assignment.auto_backup = false;
            assignment.confirmed_identity = None;
            changed = true;
        }
    }
    changed
}

/// Why automatic backups cannot be confirmed for a mounted card right now.
fn live_conflict(state: &State, card_id: &str) -> Outcome<Option<String>> {
    let views = drive_views(state)?;
    let mounted = views
        .iter()
        .filter(|view| view.metadata.record.as_ref().is_some_and(|record| record.card_id == card_id));
    for view in mounted {
        if view.duplicate_id {
            return Ok(Some("This card ID is mounted more than once. Resolve the duplicate before allowing automatic backups.".into()));
        }
        if view.identity_changed {
            return Ok(Some("This card's Windows volume identity changed. Confirm the card identity on SD Cards first.".into()));
        }
    }
    Ok(None)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum OverviewState {
    /// No managed library is configured.
    NoLibrary,
    /// The configured library could not be opened.
    Unavailable,
    Missing,
    Ready,
    ForeignLibrary,
    Unrecognized,
    Invalid,
    Unsupported,
}

impl From<StoreState> for OverviewState {
    fn from(state: StoreState) -> Self {
        match state {
            StoreState::Missing => Self::Missing,
            StoreState::Ready => Self::Ready,
            StoreState::ForeignLibrary => Self::ForeignLibrary,
            StoreState::Unrecognized => Self::Unrecognized,
            StoreState::Invalid => Self::Invalid,
            StoreState::Unsupported => Self::Unsupported,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GamersOverview {
    library_id: Option<String>,
    state: OverviewState,
    gamers: Vec<Gamer>,
    /// Owning library ID of a foreign Saves catalog.
    owner: Option<String>,
    error: Option<String>,
    /// A completed change with a follow-up problem.
    warning: Option<String>,
}

fn library_access(state: &State) -> Outcome<std::sync::RwLockReadGuard<'_, ()>> {
    state
        .card_access
        .try_read()
        .map_err(|_| "Finish the active library or card job, then try again.".into())
}

fn overview(state: &State) -> Outcome<GamersOverview> {
    let settings = state.snapshot()?;
    let Some(binding) = settings.managed.as_ref() else {
        return Ok(GamersOverview {
            library_id: None,
            state: OverviewState::NoLibrary,
            gamers: Vec::new(),
            owner: None,
            error: None,
            warning: None,
        });
    };
    let status = managed::active(&settings).and_then(|lib| store::status(&lib.binding.root, &lib.binding.id));
    Ok(match status {
        Ok(status) => GamersOverview {
            library_id: Some(binding.id.clone()),
            state: status.state.into(),
            gamers: status.gamers,
            owner: status.owner,
            error: status.error,
            warning: None,
        },
        Err(error) => GamersOverview {
            library_id: Some(binding.id.clone()),
            state: OverviewState::Unavailable,
            gamers: Vec::new(),
            owner: None,
            error: Some(error),
            warning: None,
        },
    })
}

/// Runs a catalog write on the active library under the library writer lock.
fn write_catalog<T>(state: &State, write: impl FnOnce(&Path, &str) -> Outcome<T>) -> Outcome<T> {
    let _access = library_access(state)?;
    let lib = managed::active(&state.snapshot()?)?;
    let _writer = lib.writer()?;
    write(&lib.binding.root, &lib.binding.id)
}

#[tauri::command]
pub(crate) async fn list_gamers(app: AppHandle) -> Outcome<GamersOverview> {
    blocking(app, |state| {
        let _access = library_access(state)?;
        overview(state)
    })
    .await
}

#[tauri::command]
pub(crate) async fn create_gamer(app: AppHandle, draft: GamerDraft) -> Outcome<GamersOverview> {
    blocking(app, move |state| {
        write_catalog(state, |root, library| store::create_gamer(root, library, &draft))?;
        overview(state)
    })
    .await
}

#[tauri::command]
pub(crate) async fn update_gamer(app: AppHandle, id: String, draft: GamerDraft) -> Outcome<GamersOverview> {
    blocking(app, move |state| {
        write_catalog(state, |root, library| store::update_gamer(root, library, &id, &draft))?;
        overview(state)
    })
    .await
}

#[tauri::command]
pub(crate) async fn archive_gamer(app: AppHandle, id: String) -> Outcome<GamersOverview> {
    blocking(app, move |state| {
        let library = write_catalog(state, |root, library| {
            store::set_archived(root, library, &id, true).map(|_| library.to_owned())
        })?;
        let disabled = state.update(|settings| {
            disable_auto_backups(settings, &library, &id);
            Ok(())
        });
        let mut result = overview(state)?;
        if let Err(error) = disabled {
            result.warning = Some(format!(
                "The gamer was archived, but their cards' automatic-backup choices could not be cleared: {error}. They stay blocked while the gamer is archived."
            ));
        }
        Ok(result)
    })
    .await
}

#[tauri::command]
pub(crate) async fn restore_gamer(app: AppHandle, id: String) -> Outcome<GamersOverview> {
    blocking(app, move |state| {
        write_catalog(state, |root, library| store::set_archived(root, library, &id, false))?;
        overview(state)
    })
    .await
}

#[tauri::command]
pub(crate) async fn preview_saves_reattach(app: AppHandle) -> Outcome<ReattachPreview> {
    blocking(app, |state| {
        let _access = library_access(state)?;
        let lib = managed::active(&state.snapshot()?)?;
        store::reattach_preview(&lib.binding.root, &lib.binding.id)
    })
    .await
}

#[tauri::command]
pub(crate) async fn reattach_saves(app: AppHandle, token: String) -> Outcome<GamersOverview> {
    blocking(app, move |state| {
        write_catalog(state, |root, library| store::reattach(root, library, &token))?;
        overview(state)
    })
    .await
}

#[tauri::command]
pub(crate) async fn set_card_gamer(
    app: AppHandle,
    card_id: String,
    gamer_id: Option<String>,
    shared: bool,
    auto_backup: bool,
) -> Outcome<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = library_access(&state)?;
        let lib = managed::active(&state.snapshot()?)?;
        let library_id = lib.binding.id.clone();
        let gamers = ready_gamers(store::status(&lib.binding.root, &library_id)?)?;
        drop(lib);
        let conflict = if auto_backup { live_conflict(&state, &card_id)? } else { None };
        state.update(|settings| {
            assign_gamer(settings, &card_id, &library_id, gamer_id.as_deref(), shared, auto_backup, &gamers, conflict)
        })?;
        // Confirming automatic backups counts as the connection of a card that is connected now.
        if auto_backup {
            saves_automation::confirmed(&card_id);
        }
        Ok(())
    })
    .await
    .map_err(describe)?
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: &str = "cc321f17-b8d6-4815-abd6-6f767c35ec83";
    const LIBRARY: &str = "6f1f6f0e-6a55-4a59-8a2f-0e4b8d3cf111";
    const OTHER_LIBRARY: &str = "0b9e7a3c-58f4-4c1e-9d0f-6a2b1c3d4e5f";
    const RILEY: &str = "1b4e28ba-2fa1-4d3b-a3f5-ef19b5a7633b";
    const SAM: &str = "8d0c6a52-3e1f-4b7a-9c2d-5f6e7a8b9c0d";
    const GRANDPA: &str = "4a3b2c1d-0e9f-4876-a5b4-c3d2e1f0a9b8";

    fn gamer(id: &str, name: &str, archived: bool) -> Gamer {
        Gamer {
            id: id.into(),
            name: name.into(),
            color: Some("#38b764".into()),
            avatar: None,
            archived,
            created_at: "2026-11-30T00:00:00Z".into(),
            updated_at: "2026-11-30T00:00:00Z".into(),
            archived_at: archived.then(|| "2026-11-30T00:00:00Z".into()),
        }
    }

    fn family() -> BTreeMap<String, Gamer> {
        [gamer(RILEY, "Riley", false), gamer(SAM, "Sam", false), gamer(GRANDPA, "Grandpa Lou", true)]
            .into_iter()
            .map(|g| (g.id.clone(), g))
            .collect()
    }

    fn settings_with_card(identity: &str) -> Settings {
        let mut settings = Settings::default();
        settings.cards.insert(
            CARD.into(),
            CardBinding { volume_identity: identity.into(), ..CardBinding::default() },
        );
        settings
    }

    fn assign(settings: &mut Settings, gamer: Option<&str>, shared: bool, auto: bool) -> Outcome<()> {
        assign_gamer(settings, CARD, LIBRARY, gamer, shared, auto, &family(), None)
    }

    fn library(gamers: Result<BTreeMap<String, Gamer>, String>) -> LibraryGamers {
        LibraryGamers { id: LIBRARY.into(), gamers }
    }

    fn view(settings: &Settings, status: cards::CardStatus) -> Option<CardGamerView> {
        card_gamer(&settings.cards[CARD], status, Some(&library(Ok(family()))))
    }

    #[test]
    fn existing_settings_without_assignments_load_and_round_trip_unchanged() {
        let json = format!(r#"{{"cards":{{"{CARD}":{{"volumeIdentity":"vol-a","lastRoot":"E:\\","lastLabel":"CARD"}}}}}}"#);
        let settings: Settings = serde_json::from_str(&json).unwrap();
        assert!(settings.cards[CARD].gamers.is_empty());
        assert_eq!(
            serde_json::to_value(&settings).unwrap()["cards"][CARD],
            serde_json::json!({"volumeIdentity":"vol-a","lastRoot":"E:\\","lastLabel":"CARD"})
        );
        // A malformed assignment is dropped without failing the settings file.
        let json = format!(
            r#"{{"cards":{{"{CARD}":{{"volumeIdentity":"v","lastRoot":"E:\\","lastLabel":"","gamers":{{"{LIBRARY}":{{"gamerId":"{RILEY}"}},"{OTHER_LIBRARY}":{{"gamerId":7}}}}}}}}}}"#
        );
        let settings: Settings = serde_json::from_str(&json).unwrap();
        let gamers = &settings.cards[CARD].gamers;
        assert_eq!(gamers.len(), 1);
        assert_eq!(gamers[LIBRARY].gamer_id.as_deref(), Some(RILEY));
    }

    #[test]
    fn assignments_are_validated_and_never_substituted() {
        let mut settings = Settings::default();
        assert!(assign(&mut settings, Some(RILEY), false, false).is_err(), "unregistered card");
        let mut settings = settings_with_card("vol-a");
        assert!(assign(&mut settings, Some("1b4e28ba-0000-4d3b-a3f5-ef19b5a7633b"), false, false).is_err());
        assert!(assign(&mut settings, Some(GRANDPA), false, false).unwrap_err().contains("archived"));
        assert!(settings.cards[CARD].gamers.is_empty());
        assign(&mut settings, Some(RILEY), false, false).unwrap();
        let stored = &settings.cards[CARD].gamers[LIBRARY];
        assert_eq!(stored.gamer_id.as_deref(), Some(RILEY));
        assert!(!stored.auto_backup && stored.confirmed_identity.is_none(), "automatic backups are off by default");
        // Shared without a gamer is kept; unassigned and not shared clears the entry.
        assign(&mut settings, None, true, false).unwrap();
        assert!(settings.cards[CARD].gamers[LIBRARY].shared);
        assign(&mut settings, None, false, false).unwrap();
        assert!(settings.cards[CARD].gamers.is_empty());
    }

    #[test]
    fn automatic_backups_need_a_separate_confirmation_and_reset_on_reassignment() {
        let mut settings = settings_with_card("vol-a");
        assert!(assign(&mut settings, Some(RILEY), false, true).is_err(), "assign first, then confirm");
        assign(&mut settings, Some(RILEY), false, false).unwrap();
        assign(&mut settings, Some(RILEY), false, true).unwrap();
        let stored = settings.cards[CARD].gamers[LIBRARY].clone();
        assert_eq!(stored.confirmed_identity.as_deref(), Some("vol-a"));
        assert!(stored.auto_backup_confirmed("vol-a"));
        assert_eq!(view(&settings, cards::CardStatus::Connected).unwrap().auto_backup, AutoBackupState::Ready);

        // Shared cards are manual only.
        assert!(assign(&mut settings, Some(RILEY), true, true).is_err());
        // A live duplicate or identity conflict blocks the confirmation.
        let conflict = assign_gamer(&mut settings, CARD, LIBRARY, Some(RILEY), false, true, &family(), Some("dup".into()));
        assert_eq!(conflict.unwrap_err(), "dup");

        // Reassigning to another gamer turns automatic backups off.
        assert!(assign(&mut settings, Some(SAM), false, true).is_err());
        assign(&mut settings, Some(SAM), false, false).unwrap();
        let stored = &settings.cards[CARD].gamers[LIBRARY];
        assert!(!stored.auto_backup && stored.confirmed_identity.is_none());
        assert_eq!(view(&settings, cards::CardStatus::Connected).unwrap().auto_backup, AutoBackupState::Off);
    }

    #[test]
    fn identity_changes_and_conflicts_cannot_auto_backup() {
        let mut settings = settings_with_card("vol-a");
        assign(&mut settings, Some(RILEY), false, false).unwrap();
        assign(&mut settings, Some(RILEY), false, true).unwrap();
        for status in [cards::CardStatus::Duplicate, cards::CardStatus::IdentityChanged, cards::CardStatus::InvalidMarker] {
            assert_eq!(view(&settings, status).unwrap().auto_backup, AutoBackupState::Blocked, "{status:?}");
        }
        // Accepting a new volume identity keeps the assignment but requires reconfirmation.
        settings.cards.get_mut(CARD).unwrap().volume_identity = "vol-new".into();
        let shown = view(&settings, cards::CardStatus::Connected).unwrap();
        assert_eq!((shown.state, shown.auto_backup), (GamerState::Ok, AutoBackupState::NeedsConfirmation));
        assert!(!settings.cards[CARD].gamers[LIBRARY].auto_backup_confirmed("vol-new"));
        assign(&mut settings, Some(RILEY), false, true).unwrap();
        assert_eq!(view(&settings, cards::CardStatus::Disconnected).unwrap().auto_backup, AutoBackupState::Ready);
    }

    #[test]
    fn multiple_cards_share_one_gamer_and_archiving_disables_their_automatic_backups() {
        let mut settings = settings_with_card("vol-a");
        const SECOND: &str = "1b4e28ba-2fa1-4d3b-a3f5-000000000002";
        settings.cards.insert(SECOND.into(), CardBinding { volume_identity: "vol-b".into(), ..CardBinding::default() });
        for card in [CARD, SECOND] {
            assign_gamer(&mut settings, card, LIBRARY, Some(RILEY), false, false, &family(), None).unwrap();
            assign_gamer(&mut settings, card, LIBRARY, Some(RILEY), false, true, &family(), None).unwrap();
        }
        assert!(disable_auto_backups(&mut settings, LIBRARY, RILEY));
        assert!(!disable_auto_backups(&mut settings, LIBRARY, RILEY));
        let mut archived = family();
        archived.get_mut(RILEY).unwrap().archived = true;
        for card in [CARD, SECOND] {
            let stored = &settings.cards[card].gamers[LIBRARY];
            assert_eq!(stored.gamer_id.as_deref(), Some(RILEY), "the assignment is kept");
            assert!(!stored.auto_backup);
            let shown = card_gamer(&settings.cards[card], cards::CardStatus::Connected, Some(&library(Ok(archived.clone())))).unwrap();
            assert_eq!(shown.state, GamerState::Archived);
            assert_eq!(shown.name.as_deref(), Some("Riley"));
        }
    }

    #[test]
    fn assignments_are_scoped_to_their_library_and_report_missing_or_unavailable_gamers() {
        let mut settings = settings_with_card("vol-a");
        assign(&mut settings, Some(RILEY), false, false).unwrap();
        let binding = &settings.cards[CARD];
        let other = LibraryGamers { id: OTHER_LIBRARY.into(), gamers: Ok(family()) };
        assert!(card_gamer(binding, cards::CardStatus::Connected, Some(&other)).is_none(), "no leak across libraries");
        assert!(card_gamer(binding, cards::CardStatus::Connected, None).is_none());
        let missing = card_gamer(binding, cards::CardStatus::Connected, Some(&library(Ok(BTreeMap::new())))).unwrap();
        assert_eq!((missing.state, missing.name), (GamerState::Missing, None));
        let unavailable = card_gamer(binding, cards::CardStatus::Connected, Some(&library(Err("offline".into())))).unwrap();
        assert_eq!(unavailable.state, GamerState::Unavailable);
        assert_eq!(unavailable.gamer_id.as_deref(), Some(RILEY), "the assignment is kept as-is");
    }

    #[test]
    fn forgetting_a_card_drops_its_assignment_so_re_registration_starts_unassigned() {
        let mut settings = settings_with_card("vol-a");
        assign(&mut settings, Some(RILEY), false, false).unwrap();
        cards::forget(&mut settings, CARD).unwrap();
        settings.cards.insert(CARD.into(), CardBinding { volume_identity: "vol-a".into(), ..CardBinding::default() });
        assert!(settings.cards[CARD].gamers.is_empty());
    }

    #[test]
    fn foreign_or_invalid_stores_are_not_usable_for_assignments() {
        let ready = |state, gamers: Vec<Gamer>| store::StoreStatus { state, gamers, owner: None, error: None };
        assert_eq!(ready_gamers(ready(StoreState::Ready, vec![gamer(RILEY, "Riley", false)])).unwrap().len(), 1);
        assert!(ready_gamers(ready(StoreState::Missing, vec![])).unwrap().is_empty());
        for state in [StoreState::ForeignLibrary, StoreState::Invalid, StoreState::Unsupported, StoreState::Unrecognized] {
            assert!(ready_gamers(ready(state, vec![])).is_err(), "{state:?}");
        }
    }
}
