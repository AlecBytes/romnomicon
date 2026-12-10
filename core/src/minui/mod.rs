//! MinUI card setup: an app-owned kit of the owner's MinUI release and
//! customizations, and reviewed plans that install it on a registered card.
//!
//! The kit lives in the app data folder and is filled only by explicit imports
//! (`kit`). Card work is always previewed first (`plan`); applying a plan adds
//! files, replaces only the files its preview listed, and renames only the tool
//! folders its preview listed. Nothing here deletes from a card or writes outside
//! it. This is a deliberate firmware-specific workflow; general system folder
//! recognition stays in `systems`.
mod bootlogo;
mod collections;
mod kit;
mod minarch;
mod plan;

pub use kit::{
    BootLogoView, ImageSlotView, ImportSummary, Kit, KitStatus, MapView, PakView, SavedImageView, MENU_IMAGES,
};
pub use plan::{apply, preview, ApplyProgress, ApplyReport, PlanAction, PlanRequest, PlanRow, PlanRowKind, Plan, PreviewView};

use crate::systems;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::OnceLock;

/// How a device's Bootlogo pak expects its image.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootLogoSpec {
    /// The file name inside `Tools/<platform>/Bootlogo.pak`.
    pub file: String,
    /// The upright (landscape) frame the image is fitted into.
    pub width: u32,
    pub height: u32,
    /// Clockwise degrees applied to the upright image to match the screen.
    pub rotation: u16,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub label: String,
    /// The release folder that boots MinUI on this device, such as `miyoo354`.
    pub bootstrap: String,
    /// MinUI's platform name, used under `.system`, `Emus`, `Tools` and `.userdata`.
    pub platform: String,
    /// Empty files MinUI's README asks for on this device.
    pub flags: Vec<String>,
    pub boot_logo: BootLogoSpec,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bind {
    pub name: String,
    pub button: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shortcuts {
    pub tags: Vec<String>,
    pub binds: Vec<Bind>,
}

/// The bundled setup defaults (`minui-layout.json`).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub devices: Vec<Device>,
    pub folders: Vec<String>,
    pub keep_tools: Vec<String>,
    pub shortcuts: Shortcuts,
}

pub fn config() -> &'static Config {
    static CONFIG: OnceLock<Config> = OnceLock::new();
    CONFIG.get_or_init(|| {
        serde_json::from_str(include_str!("../minui-layout.json")).expect("valid MinUI layout")
    })
}

pub fn device(id: &str) -> Result<&'static Device, String> {
    config()
        .devices
        .iter()
        .find(|device| device.id == id)
        .ok_or_else(|| "Choose a supported MinUI device.".to_owned())
}

/// The MinUI platforms of the supported devices, each once. The Mini Plus and
/// Mini Flip share `miyoomini`.
pub(crate) fn platforms() -> Vec<&'static Device> {
    let mut seen: Vec<&'static Device> = Vec::new();
    for device in &config().devices {
        if !seen.iter().any(|other| other.platform == device.platform) {
            seen.push(device);
        }
    }
    seen
}

/// The layout folder for `system` when the ROM folder `root` already follows the
/// MinUI layout (a sort-prefixed folder whose display name is in the layout), so
/// Compare offers `09) Sega 32X (MD)` instead of a generic `32X` on such a card.
pub fn layout_folder_for(root: &Path, system: &str) -> crate::Outcome<Option<String>> {
    let layout = &config().folders;
    let follows_layout = crate::library_systems(root)?.iter().any(|folder| {
        systems::strip_sort_prefix(folder) != folder.as_str()
            && layout.iter().any(|entry| display_key(entry) == display_key(folder))
    });
    Ok(follows_layout
        .then(|| layout.iter().find(|entry| crate::system_id(entry) == system).cloned())
        .flatten())
}

/// The display name of a ROM folder without its sort prefix and `(TAG)`,
/// case-folded: `01) Game Boy (MGBA)` and `Game Boy (GB)` both give `game boy`.
/// MinUI merges folders with the same display name, so this is how a folder from
/// another card or collection is matched with the layout.
pub(crate) fn display_key(folder: &str) -> String {
    let unprefixed = systems::strip_sort_prefix(folder);
    systems::name_before_tag(unprefixed)
        .unwrap_or(unprefixed)
        .trim()
        .to_lowercase()
}

/// The emulator tag of a ROM folder, such as `GB`.
pub(crate) fn folder_tag(folder: &str) -> Option<&str> {
    systems::folder_tag(folder)
}

/// The tool name of a `Tools/<platform>` entry: `Clock` for `Clock.pak` or
/// `Clock.pak.disabled`, with whether it is disabled.
pub(crate) fn tool_name(entry: &str) -> Option<(&str, bool)> {
    if let Some(name) = entry.strip_suffix(".pak.disabled") {
        return (!name.is_empty()).then_some((name, true));
    }
    entry
        .strip_suffix(".pak")
        .filter(|name| !name.is_empty())
        .map(|name| (name, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_suggests_layout_folders_only_on_cards_that_use_the_layout() {
        use crate::tests::windows::{fixture, put};
        let (_temp, layout_card, other_card) = fixture();
        put(&layout_card, "01) Game Boy (MGBA)/game.gb", b"rom");
        put(&other_card, "GB/game.gb", b"rom");
        put(&other_card, "Sega Genesis (MD)/game.md", b"rom");
        assert_eq!(layout_folder_for(&layout_card, "sega32x").unwrap().as_deref(), Some("09) Sega 32X (MD)"));
        assert_eq!(layout_folder_for(&layout_card, "segacd").unwrap().as_deref(), Some("10) Sega CD (MD)"));
        assert_eq!(layout_folder_for(&layout_card, "atari2600").unwrap(), None);
        assert_eq!(layout_folder_for(&other_card, "sega32x").unwrap(), None);
    }

    #[test]
    fn layout_is_valid() {
        let config = config();
        assert_eq!(config.devices.len(), 2);
        for folder in &config.folders {
            crate::systems::folder_name(folder).unwrap();
            assert!(folder_tag(folder).is_some(), "{folder}");
        }
        for device in &config.devices {
            assert!(matches!(device.boot_logo.rotation, 0 | 90 | 180 | 270));
        }
    }

    #[test]
    fn folders_match_by_display_name() {
        assert_eq!(display_key("01) Game Boy (MGBA)"), "game boy");
        assert_eq!(display_key("Game Boy (GB)"), "game boy");
        assert_eq!(display_key("09) Sony Playstation 1 (PS)"), "sony playstation 1");
        assert_eq!(display_key("PORTS"), "ports");
        assert_eq!(tool_name("Clock.pak"), Some(("Clock", false)));
        assert_eq!(tool_name("Toggle 560p.pak.disabled"), Some(("Toggle 560p", true)));
        assert_eq!(tool_name("notes.txt"), None);
    }
}
