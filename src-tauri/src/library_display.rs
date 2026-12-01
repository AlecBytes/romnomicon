use super::*;
use rom_curator_core::ListArtwork;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum SystemArt {
    None,
    #[default]
    Logo,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum NameConvention {
    #[default]
    Canonical,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum ListingDensity {
    Compact,
    #[default]
    Standard,
    Comfortable,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct LibraryDisplay {
    pub(crate) listing_art: ListArtwork,
    pub(crate) details_art: ListArtwork,
    system_art: SystemArt,
    display_names: NameConvention,
    pub(crate) artwork_fallback: bool,
    density: ListingDensity,
    pub(crate) remember_last_system: bool,
}

impl Default for LibraryDisplay {
    fn default() -> Self {
        Self {
            listing_art: ListArtwork::BoxArt,
            details_art: ListArtwork::BoxArt,
            system_art: SystemArt::Logo,
            display_names: NameConvention::Canonical,
            artwork_fallback: false,
            density: ListingDensity::Standard,
            remember_last_system: true,
        }
    }
}

fn save_display(state: &State, display: Option<LibraryDisplay>) -> Outcome<LibraryDisplay> {
    let next = display.unwrap_or_default();
    state.update(|settings| {
        settings.library_display = next;
        if display.is_none() || !next.remember_last_system {
            settings.library_last_systems.clear();
        }
        Ok(())
    })?;
    Ok(next)
}

#[tauri::command]
pub(crate) fn update_library_display(
    state: tauri::State<'_, State>,
    display: LibraryDisplay,
) -> Outcome<LibraryDisplay> {
    save_display(&state, Some(display))
}

#[tauri::command]
pub(crate) fn reset_library_display(state: tauri::State<'_, State>) -> Outcome<LibraryDisplay> {
    save_display(&state, None)
}

fn remember_system(state: &State, library_id: String, system: String) -> Outcome<()> {
    if system.contains('/') || core::relative(&system).is_err() {
        return Err("Invalid Library system.".into());
    }
    state.update(|settings| {
        if settings.managed.as_ref().map(|binding| &binding.id) != Some(&library_id) {
            return Err("The active library changed.".into());
        }
        if settings.library_display.remember_last_system {
            settings.library_last_systems.insert(library_id, system);
        }
        Ok(())
    })
}

#[tauri::command]
pub(crate) fn remember_library_system(
    state: tauri::State<'_, State>,
    library_id: String,
    system: String,
) -> Outcome<()> {
    remember_system(&state, library_id, system)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn state(root: &Path) -> State {
        State {
            path: root.join("managed-settings.json"),
            data: Mutex::new(Settings::default()),
            mappings: Mutex::new(core::FolderMappings::default()),
            mappings_path: root.join("folder-mappings.json"),
            _instance: fs::File::create(root.join("instance.lock")).unwrap(),
            copying: Mutex::new(None),
            compare: Default::default(),
            card_write: Mutex::new(()),
            card_access: RwLock::new(()),
            artwork: Mutex::new(ArtworkRegistry::default()),
        }
    }

    fn bind(state: &State, id: &str) {
        state
            .update(|settings| {
                settings.managed = Some(core::managed::Binding {
                    root: state.path.parent().unwrap().join(id),
                    id: id.into(),
                    volume: "test volume".into(),
                });
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn absent_and_partial_library_settings_use_defaults() {
        let defaults = json!({
            "listingArt": "boxArt", "detailsArt": "boxArt", "systemArt": "logo",
            "displayNames": "canonical", "artworkFallback": false, "density": "standard",
            "rememberLastSystem": true
        });
        let legacy: Settings = serde_json::from_value(json!({"theme": "matrix"})).unwrap();
        assert_eq!(
            serde_json::to_value(legacy.library_display).unwrap(),
            defaults
        );
        assert_eq!(legacy.theme, Theme::Matrix);
        assert!(legacy.library_last_systems.is_empty());

        let partial: Settings = serde_json::from_value(json!({
            "library_display": { "detailsArt": "none", "rememberLastSystem": false }
        }))
        .unwrap();
        assert_eq!(
            partial.library_display,
            LibraryDisplay {
                details_art: ListArtwork::None,
                remember_last_system: false,
                ..LibraryDisplay::default()
            }
        );
    }

    #[test]
    fn library_settings_persist_and_reset_independently() {
        let fixture = tempfile::tempdir().unwrap();
        let state = state(fixture.path());
        let library_id = Uuid::new_v4().to_string();
        bind(&state, &library_id);
        state
            .update(|settings| {
                let profile: Profile = serde_json::from_value(json!({
                "id": "weekend", "name": "Weekend picks", "schemaVersion": 2, "artworkType": "logo"
            })).unwrap();
                settings.profiles.push(profile);
                settings.theme = Theme::Matrix;
                #[cfg(windows)]
                {
                    settings.scraper = serde_json::from_value(json!({
                        "provider": "libretro", "media": "titleScreen", "fallback": false
                    }))
                    .unwrap();
                }
                Ok(())
            })
            .unwrap();
        let original = serde_json::to_value(state.snapshot().unwrap()).unwrap();
        remember_system(&state, library_id.clone(), "gb".into()).unwrap();
        let custom = LibraryDisplay {
            listing_art: ListArtwork::Screenshot,
            details_art: ListArtwork::Cartridge,
            system_art: SystemArt::None,
            artwork_fallback: true,
            density: ListingDensity::Compact,
            ..LibraryDisplay::default()
        };
        save_display(&state, Some(custom)).unwrap();
        let persisted = read_settings(&state.path).unwrap().unwrap();
        assert_eq!(persisted.library_display, custom);
        assert_eq!(
            persisted.library_last_systems.get(&library_id).unwrap(),
            "gb"
        );
        assert_eq!(persisted.profiles[0].artwork_type, Some(ListArtwork::Logo));
        assert_eq!(
            serde_json::to_value(&persisted).unwrap()["scraper"],
            original["scraper"]
        );

        save_display(&state, None).unwrap();
        assert_eq!(
            serde_json::to_value(read_settings(&state.path).unwrap().unwrap()).unwrap(),
            original
        );
    }

    #[test]
    fn history_is_bound_to_the_active_library_and_respects_the_toggle() {
        let fixture = tempfile::tempdir().unwrap();
        let state = state(fixture.path());
        let first = Uuid::new_v4().to_string();
        let second = Uuid::new_v4().to_string();
        bind(&state, &first);
        remember_system(&state, first.clone(), "gb".into()).unwrap();
        remember_system(&state, first.clone(), "gba".into()).unwrap();
        bind(&state, &second);
        assert!(remember_system(&state, first.clone(), "snes".into()).is_err());
        remember_system(&state, second.clone(), "nes".into()).unwrap();
        let settings = read_settings(&state.path).unwrap().unwrap();
        assert_eq!(
            settings.library_last_systems,
            BTreeMap::from([(first, "gba".into()), (second.clone(), "nes".into())])
        );

        let off = LibraryDisplay {
            remember_last_system: false,
            ..LibraryDisplay::default()
        };
        save_display(&state, Some(off)).unwrap();
        remember_system(&state, second, "gba".into()).unwrap();
        let settings = read_settings(&state.path).unwrap().unwrap();
        assert_eq!(settings.library_display, off);
        assert!(settings.library_last_systems.is_empty());
    }

    #[test]
    fn failed_settings_write_preserves_the_active_preferences() {
        let fixture = tempfile::tempdir().unwrap();
        let state = state(fixture.path());
        fs::create_dir(&state.path).unwrap();
        let custom = LibraryDisplay {
            density: ListingDensity::Comfortable,
            ..LibraryDisplay::default()
        };
        assert!(save_display(&state, Some(custom)).is_err());
        assert_eq!(
            state.snapshot().unwrap().library_display,
            LibraryDisplay::default()
        );
    }
}
