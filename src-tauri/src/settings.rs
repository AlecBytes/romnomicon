//! Desktop settings, shared app state, and the appearance and window commands.
use super::*;

pub(crate) const DEFAULT_SYSTEMS_SIDEBAR_WIDTH: u32 = 380;
pub(crate) const MIN_SYSTEMS_SIDEBAR_WIDTH: u32 = 260;
pub(crate) const MAX_SYSTEMS_SIDEBAR_WIDTH: u32 = 560;
pub(crate) const DEFAULT_WINDOW_WIDTH: u32 = 1050;
pub(crate) const DEFAULT_WINDOW_HEIGHT: u32 = 760;
pub(crate) const MIN_WINDOW_WIDTH: u32 = 760;
pub(crate) const MIN_WINDOW_HEIGHT: u32 = 560;
pub(crate) const MAX_WINDOW_WIDTH: u32 = 7680;
pub(crate) const MAX_WINDOW_HEIGHT: u32 = 4320;

pub(crate) fn default_systems_sidebar_width() -> u32 {
    DEFAULT_SYSTEMS_SIDEBAR_WIDTH
}

pub(crate) fn deserialize_systems_sidebar_width<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(u32::deserialize(deserializer)?.clamp(MIN_SYSTEMS_SIDEBAR_WIDTH, MAX_SYSTEMS_SIDEBAR_WIDTH))
}

pub(crate) fn default_window_width() -> u32 {
    DEFAULT_WINDOW_WIDTH
}

pub(crate) fn default_window_height() -> u32 {
    DEFAULT_WINDOW_HEIGHT
}

pub(crate) fn deserialize_window_width<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(u32::deserialize(deserializer)?.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_WIDTH))
}

pub(crate) fn deserialize_window_height<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(u32::deserialize(deserializer)?.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT))
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Settings {
    #[serde(default, alias = "library")]
    pub(crate) left: Option<PathBuf>,
    #[serde(default)]
    pub(crate) managed: Option<core::managed::Binding>,
    #[serde(default)]
    pub(crate) scanned: u64,
    #[serde(default)]
    pub(crate) menu_position: MenuPosition,
    // Older files without this field showed every page.
    #[serde(default)]
    pub(crate) hidden_pages: Vec<String>,
    #[serde(default)]
    pub(crate) theme: Theme,
    #[serde(default)]
    pub(crate) library_display: library_display::LibraryDisplay,
    #[serde(default)]
    pub(crate) library_last_systems: BTreeMap<String, String>,
    #[serde(
        default = "default_systems_sidebar_width",
        deserialize_with = "deserialize_systems_sidebar_width"
    )]
    pub(crate) systems_sidebar_width: u32,
    #[serde(
        default = "default_window_width",
        deserialize_with = "deserialize_window_width"
    )]
    pub(crate) window_width: u32,
    #[serde(
        default = "default_window_height",
        deserialize_with = "deserialize_window_height"
    )]
    pub(crate) window_height: u32,
    #[serde(default)]
    pub(crate) bios_folder: Option<PathBuf>,
    #[serde(default)]
    pub(crate) bios_scan: Option<BiosScan>,
    #[serde(default)]
    pub(crate) profiles: Vec<Profile>,
    #[serde(default)]
    pub(crate) cards: BTreeMap<String, CardBinding>,
    #[serde(default)]
    pub(crate) devices: BTreeMap<String, DeviceProfile>,
    /// Save retention policy per managed library: library ID to policy.
    #[serde(default, deserialize_with = "saves_automation::lenient_policies", skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) retention: BTreeMap<String, core::saves::retention::RetentionPolicy>,
    #[cfg(windows)]
    #[serde(default)]
    pub(crate) scraper: scrape::Preferences,
}

/// Local registry record for a card, keyed by its portable `cardId`. It holds the
/// accepted Windows volume identity plus last-known observations and
/// library-scoped preferences that never belong in the portable marker.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CardBinding {
    pub(crate) volume_identity: String,
    pub(crate) last_root: PathBuf,
    pub(crate) last_label: String,
    /// Last verified portable details, shown while the card is disconnected.
    #[serde(default, deserialize_with = "cards::lenient_snapshot", skip_serializing_if = "Option::is_none")]
    pub(crate) snapshot: Option<core::CardRecord>,
    /// When this PC first registered the card (local only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) registered_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) last_capacity: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) last_available: Option<u64>,
    /// Default ROM list per managed library: library ID to list ID.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) default_lists: BTreeMap<String, String>,
    /// Gamer assignment per managed library: library ID to assignment.
    #[serde(default, deserialize_with = "gamers::lenient_assignments", skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) gamers: BTreeMap<String, gamers::CardAssignment>,
    /// Automatic-backup attempts per managed library: library ID to the last attempt and success.
    #[serde(default, deserialize_with = "saves_automation::lenient_records", skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) auto_backups: BTreeMap<String, saves_automation::AutoBackupRecord>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeviceProfile {
    pub(crate) name: String,
    pub(crate) variant: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            left: None,
            managed: None,scanned:0,
            menu_position: MenuPosition::default(),
            hidden_pages: vec!["minui".into()],
            theme: Theme::default(),
            library_display: library_display::LibraryDisplay::default(),
            library_last_systems: BTreeMap::new(),
            systems_sidebar_width: DEFAULT_SYSTEMS_SIDEBAR_WIDTH,
            window_width: DEFAULT_WINDOW_WIDTH,
            window_height: DEFAULT_WINDOW_HEIGHT,
            bios_folder: None,
            bios_scan: None,
            profiles: Vec::new(),
            cards: BTreeMap::new(),
            devices: BTreeMap::new(),
            retention: BTreeMap::new(),
            #[cfg(windows)]
            scraper: scrape::Preferences::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum MenuPosition {
    #[default]
    Top,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Theme {
    #[default]
    #[serde(alias = "default")]
    RetroVibes,
    RetroEmo,
    DarkMode,
    NintendoPurple,
    #[serde(alias = "neon-green")]
    Matrix,
}

pub(crate) struct State {
    pub(crate) data: Mutex<Settings>,
    pub(crate) path: PathBuf,
    pub(crate) mappings: Mutex<core::FolderMappings>,
    pub(crate) mappings_path: PathBuf,
    pub(crate) _instance: fs::File,
    pub(crate) copying: JobSlot,
    pub(crate) compare: compare::CompareState,
    pub(crate) card_write: Mutex<()>,
    pub(crate) card_access: RwLock<()>,
    pub(crate) artwork: Mutex<ArtworkRegistry>,
}

impl State {
    pub(crate) fn new(
        path: PathBuf,
        settings: Settings,
        mappings_path: PathBuf,
        mappings: core::FolderMappings,
        instance: fs::File,
    ) -> Self {
        Self {
            data: Mutex::new(settings),
            path,
            mappings: Mutex::new(mappings),
            mappings_path,
            _instance: instance,
            copying: JobSlot::new("Copy state unavailable.", "A copy is already running."),
            compare: Default::default(),
            card_write: Mutex::new(()),
            card_access: RwLock::new(()),
            artwork: Mutex::new(ArtworkRegistry::default()),
        }
    }

    /// State whose settings live at `path`, with the folder mappings and
    /// instance lock beside them and no mappings.
    #[cfg(test)]
    pub(crate) fn for_test(path: PathBuf, settings: Settings) -> Self {
        let instance = fs::File::create(path.with_file_name("instance.lock")).unwrap();
        let mappings_path = path.with_file_name("folder-mappings.json");
        Self::new(path, settings, mappings_path, core::FolderMappings::default(), instance)
    }

    /// Shared access for a library or card job. Eject and whole-library jobs
    /// (import, maintenance, activation) hold it exclusively.
    pub(crate) fn card_access(&self) -> Outcome<std::sync::RwLockReadGuard<'_, ()>> {
        self.card_access
            .try_read()
            .map_err(|_| "Finish the active library or card job, then try again.".into())
    }

    pub(crate) fn artworks(&self) -> Outcome<std::sync::MutexGuard<'_, ArtworkRegistry>> {
        self.artwork
            .lock()
            .map_err(|_| "Artwork is unavailable.".into())
    }
    pub(crate) fn update(&self, edit: impl FnOnce(&mut Settings) -> Outcome<()>) -> Outcome<()> {
        let mut current = self.data.lock().map_err(|_| "Settings unavailable.")?;
        let mut next = current.clone();
        edit(&mut next)?;
        fsutil::write_json_atomic(&self.path, &next)?;
        *current = next;
        Ok(())
    }

    pub(crate) fn snapshot(&self) -> Outcome<Settings> {
        self.data
            .lock()
            .map(|data| data.clone())
            .map_err(|_| "Settings unavailable.".into())
    }

    pub(crate) fn mappings_snapshot(&self) -> Outcome<core::FolderMappings> {
        self.mappings
            .lock()
            .map(|data| data.clone())
            .map_err(|_| "Folder mappings unavailable.".into())
    }

    pub(crate) fn update_mappings(
        &self,
        edit: impl FnOnce(&mut core::FolderMappings) -> Outcome<()>,
    ) -> Outcome<core::FolderMappings> {
        let mut current = self
            .mappings
            .lock()
            .map_err(|_| "Folder mappings unavailable.")?;
        let mut next = current.clone();
        edit(&mut next)?;
        core::validate_mappings(&next)?;
        fsutil::write_json_atomic(&self.mappings_path, &next)?;
        core::set_active_mappings(next.clone())?;
        *current = next.clone();
        Ok(next)
    }
}

#[tauri::command]
pub(crate) fn dashboard(state: tauri::State<'_, State>) -> Outcome<Settings> {
    state.snapshot()
}

#[tauri::command]
pub(crate) fn update_navigation(
    state: tauri::State<'_, State>,
    hidden_pages: Vec<String>,
) -> Outcome<Settings> {
    state.update(|settings| {
        settings.hidden_pages = hidden_pages;
        Ok(())
    })?;
    state.snapshot()
}

#[tauri::command]
pub(crate) fn update_appearance(
    state: tauri::State<'_, State>,
    menu_position: MenuPosition,
    theme: Theme,
) -> Outcome<Settings> {
    state.update(|settings| {
        settings.menu_position = menu_position;
        settings.theme = theme;
        Ok(())
    })?;
    state.snapshot()
}

#[tauri::command]
pub(crate) fn update_systems_sidebar_width(state: tauri::State<'_, State>, width: u32) -> Outcome<Settings> {
    if !(MIN_SYSTEMS_SIDEBAR_WIDTH..=MAX_SYSTEMS_SIDEBAR_WIDTH).contains(&width) {
        return Err("The Systems panel width is outside the allowed range.".into());
    }
    state.update(|settings| {
        settings.systems_sidebar_width = width;
        Ok(())
    })?;
    state.snapshot()
}

pub(crate) fn validate_window_size(width: u32, height: u32) -> Outcome<()> {
    if !(MIN_WINDOW_WIDTH..=MAX_WINDOW_WIDTH).contains(&width)
        || !(MIN_WINDOW_HEIGHT..=MAX_WINDOW_HEIGHT).contains(&height)
    {
        return Err("The window size is outside the allowed range.".into());
    }
    Ok(())
}

pub(crate) fn persist_window_size(state: &State, width: u32, height: u32) -> Outcome<Settings> {
    validate_window_size(width, height)?;
    state.update(|settings| {
        settings.window_width = width;
        settings.window_height = height;
        Ok(())
    })?;
    state.snapshot()
}

pub(crate) fn apply_window_dimensions(
    window: &tauri::WebviewWindow,
    state: &State,
    width: u32,
    height: u32,
) -> Outcome<Settings> {
    validate_window_size(width, height)?;
    window
        .set_size(tauri::LogicalSize::new(f64::from(width), f64::from(height)))
        .map_err(describe)?;
    persist_window_size(state, width, height)
}

#[tauri::command]
pub(crate) fn save_window_size(state: tauri::State<'_, State>, width: u32, height: u32) -> Outcome<Settings> {
    persist_window_size(&state, width, height)
}

#[tauri::command]
pub(crate) fn apply_window_size(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, State>,
    width: u32,
    height: u32,
) -> Outcome<Settings> {
    apply_window_dimensions(&window, &state, width, height)
}

#[tauri::command]
pub(crate) fn reset_window_size(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, State>,
) -> Outcome<Settings> {
    apply_window_dimensions(&window, &state, DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT)
}

pub(crate) fn read_settings(path: &Path) -> std::io::Result<Option<Settings>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(std::io::Error::other),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn settings_without_a_bios_folder_still_load() {
        let settings: Settings =
            serde_json::from_str(r#"{"left":"D:/Library","profiles":[]}"#).unwrap();
        assert_eq!(settings.left.as_deref(), Some(Path::new("D:/Library")));
        assert_eq!(settings.menu_position, MenuPosition::Top);
        assert_eq!(settings.theme, Theme::RetroVibes);
        assert_eq!(
            settings.systems_sidebar_width,
            DEFAULT_SYSTEMS_SIDEBAR_WIDTH
        );
        assert_eq!(settings.window_width, DEFAULT_WINDOW_WIDTH);
        assert_eq!(settings.window_height, DEFAULT_WINDOW_HEIGHT);
        assert!(settings.bios_folder.is_none());
        assert!(settings.bios_scan.is_none());
    }

    #[test]
    fn saved_sidebar_widths_are_clamped_to_safe_limits() {
        let too_narrow: Settings = serde_json::from_str(r#"{"systems_sidebar_width":10}"#).unwrap();
        let too_wide: Settings =
            serde_json::from_str(r#"{"systems_sidebar_width":10000}"#).unwrap();
        assert_eq!(too_narrow.systems_sidebar_width, MIN_SYSTEMS_SIDEBAR_WIDTH);
        assert_eq!(too_wide.systems_sidebar_width, MAX_SYSTEMS_SIDEBAR_WIDTH);
    }

    #[test]
    fn saved_window_dimensions_are_clamped_and_validated() {
        let settings: Settings =
            serde_json::from_str(r#"{"window_width":10,"window_height":9000}"#).unwrap();
        assert_eq!(settings.window_width, MIN_WINDOW_WIDTH);
        assert_eq!(settings.window_height, MAX_WINDOW_HEIGHT);
        assert!(validate_window_size(MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT).is_ok());
        assert!(validate_window_size(MIN_WINDOW_WIDTH - 1, MIN_WINDOW_HEIGHT).is_err());
        assert!(validate_window_size(MIN_WINDOW_WIDTH, MAX_WINDOW_HEIGHT + 1).is_err());
    }

    #[test]
    fn old_default_theme_setting_loads_as_retro_vibes() {
        let settings: Settings = serde_json::from_str(r#"{"theme":"default"}"#).unwrap();
        assert_eq!(settings.theme, Theme::RetroVibes);
        assert!(settings.devices.is_empty());
        assert_eq!(
            serde_json::to_value(settings).unwrap()["theme"],
            "retro-vibes"
        );
    }

    #[test]
    fn old_neon_green_theme_setting_loads_as_matrix() {
        let settings: Settings = serde_json::from_str(r#"{"theme":"neon-green"}"#).unwrap();
        assert_eq!(settings.theme, Theme::Matrix);
        assert_eq!(
            serde_json::to_value(settings).unwrap()["theme"],
            serde_json::Value::String("matrix".into())
        );
    }

    #[test]
    fn navigation_defaults_only_apply_to_new_profiles() {
        assert_eq!(Settings::default().hidden_pages, ["minui"]);
        let legacy: Settings = serde_json::from_str(r#"{"theme":"matrix"}"#).unwrap();
        assert!(legacy.hidden_pages.is_empty());
        let bytes = serde_json::to_vec(&legacy).unwrap();
        let upgraded: Settings = serde_json::from_slice(&bytes).unwrap();
        assert!(upgraded.hidden_pages.is_empty());
    }

    #[test]
    fn appearance_sidebar_and_window_preferences_are_saved_and_restored() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("target")
            .join(format!("appearance-settings-test-{}", Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        let instance = directory.join("instance.lock");
        let state = State::for_test(directory.join("compare-settings.json"), Settings::default());

        for (menu_position, theme) in [
            (MenuPosition::Top, Theme::RetroVibes),
            (MenuPosition::Left, Theme::RetroEmo),
            (MenuPosition::Left, Theme::DarkMode),
            (MenuPosition::Right, Theme::NintendoPurple),
            (MenuPosition::Right, Theme::Matrix),
        ] {
            state
                .update(|settings| {
                    settings.menu_position = menu_position;
                    settings.theme = theme;
                    settings.hidden_pages = vec!["bios".into()];
                    settings.systems_sidebar_width = 440;
                    settings.window_width = 1280;
                    settings.window_height = 900;
                    Ok(())
                })
                .unwrap();

            let saved = read_settings(&state.path).unwrap().unwrap();
            assert_eq!(saved.menu_position, menu_position);
            assert_eq!(saved.theme, theme);
            assert_eq!(saved.systems_sidebar_width, 440);
            assert_eq!(saved.window_width, 1280);
            assert_eq!(saved.window_height, 900);
        }
        let saved = persist_window_size(&state, 1440, 900).unwrap();
        assert_eq!(saved.window_width, 1440);
        assert_eq!(saved.window_height, 900);
        let persisted = read_settings(&state.path).unwrap().unwrap();
        assert_eq!(persisted.hidden_pages, ["bios"]);
        assert_eq!(persisted.window_width, 1440);
        assert_eq!(persisted.window_height, 900);
        drop(state);
        fs::remove_file(instance).unwrap();
        fs::remove_file(directory.join("compare-settings.json")).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}
