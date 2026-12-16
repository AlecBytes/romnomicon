#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use core::{
    native::{self, describe, Outcome},
    ArtworkSource, ComparisonProgress, CopyProgress, CopyReport, CopySelection, ListItem, Profile,
    RemovalPreview, RemovalReport,
};
mod artwork;
mod bios_commands;
mod cards;
mod compare;
mod fsutil;
mod gamers;
mod jobs;
mod library_display;
mod lists;
mod managed;
mod mappings;
#[cfg(windows)]
mod minui;
mod saves;
mod saves_automation;
mod saves_page;
mod saves_restore;
#[cfg(windows)]
mod scrape;
mod settings;
#[cfg(windows)]
mod shell;
mod transfer;
use artwork::{ArtworkRegistry, CompareResults, ListRow};
use bios_commands::{bios_inputs, BiosScan};
use cards::{check_card, checked_sd_folder, drive_views};
use jobs::{Job, JobSlot};
use lists::{catalogue_entries, find_profile, list_items, profile_items};
use settings::*;
use transfer::{validate_destination_approvals, CopyRequest};
use core::bios::{self, BiosInputs, BiosInventory, BiosOptions, BiosPreview};
use rom_curator_core as core;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, RwLock,
    },
};
use tauri::{ipc::Channel, AppHandle, Manager};
use uuid::Uuid;

/// Runs a command body on a blocking worker so disk and database work never
/// stalls the window, which runs synchronous commands on its main thread.
pub(crate) async fn blocking<T: Send + 'static>(
    app: AppHandle,
    job: impl FnOnce(&State) -> Outcome<T> + Send + 'static,
) -> Outcome<T> {
    tauri::async_runtime::spawn_blocking(move || job(&app.state::<State>()))
        .await
        .map_err(describe)?
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let directory = app.path().app_data_dir()?;
            fs::create_dir_all(&directory)?;
            managed::init_reference(&directory);
            let mut writer = fs::OpenOptions::new();
            writer.write(true).create(true).truncate(false);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                writer.share_mode(0);
            }
            let instance = writer.open(directory.join("compare-instance.lock"))?;
            let path=directory.join("managed-settings.json");
            let settings=read_settings(&path)?.unwrap_or_default();
            let window = app
                .get_webview_window("main")
                .ok_or_else(|| std::io::Error::other("Main window is unavailable."))?;
            window.set_size(tauri::LogicalSize::new(
                f64::from(settings.window_width),
                f64::from(settings.window_height),
            ))?;
            let mappings_path = directory.join("folder-mappings.json");
            let mappings = if mappings_path.exists() {
                let loaded: core::FolderMappings =
                    serde_json::from_slice(&fs::read(&mappings_path)?)?;
                core::validate_mappings(&loaded).map_err(std::io::Error::other)?;
                loaded
            } else {
                core::FolderMappings::default()
            };
            core::set_active_mappings(mappings.clone()).map_err(std::io::Error::other)?;
            #[cfg(windows)]
            app.manage(scrape::ScrapeState::default());
            app.manage(managed::Jobs::default());
            app.manage(State::new(path, settings, mappings_path, mappings, instance));
            saves_automation::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            settings::dashboard,
            settings::update_appearance,
            settings::update_navigation,
            settings::update_systems_sidebar_width,
            settings::save_window_size,
            settings::apply_window_size,
            settings::reset_window_size,
            managed::preview_library_creation,
            managed::create_library,
            managed::activate_library,managed::library_status,managed::preview_library_import,managed::execute_library_import,managed::library_maintenance,
            managed::reference_status,managed::library_delete_preview,managed::delete_library,managed::cancel_library_job,
            bios_commands::scan_bios,
            cards::list_drives,
            cards::inspect_card,
            cards::save_card_metadata,
            cards::accept_card_identity,
            cards::assign_new_card_id,
            cards::eject_sd_card,
            cards::resolve_sd_folder,
            cards::list_cards,
            cards::open_card_in_explorer,
            cards::set_card_default_list,
            cards::forget_card,
            gamers::list_gamers,
            gamers::create_gamer,
            gamers::update_gamer,
            gamers::archive_gamer,
            gamers::restore_gamer,
            gamers::preview_saves_reattach,
            gamers::reattach_saves,
            gamers::set_card_gamer,
            cards::detect_card_firmware,
            cards::cancel_firmware_scan,
            mappings::scan_folder_layout,
            mappings::save_folder_mapping,
            lists::save_profile,
            lists::delete_profile,
            lists::system_options,
            lists::catalogue,
            lists::read_rom_artwork,
            library_display::update_library_display,
            library_display::reset_library_display,
            library_display::remember_library_system,
            #[cfg(windows)]
            artwork::library_artwork,
            #[cfg(windows)]
            artwork::art_catalogue,
            #[cfg(windows)]
            artwork::preview_art_import,
            #[cfg(windows)]
            artwork::import_artwork,
            #[cfg(windows)]
            artwork::preview_art_upload,
            artwork::firmware_artwork_defaults,
            #[cfg(windows)]
            scrape::scrape_artwork,
            #[cfg(windows)]
            scrape::cancel_scrape_artwork,
            #[cfg(windows)]
            scrape::update_scraper_settings,
            #[cfg(windows)]
            scrape::scraper_api_configured,
            #[cfg(windows)]
            scrape::scraper_account_status,
            #[cfg(windows)]
            scrape::open_screenscraper_registration,
            #[cfg(windows)]
            scrape::save_scraper_account,
            #[cfg(windows)]
            scrape::test_scraper_account,
            #[cfg(windows)]
            scrape::disconnect_scraper_account,
            compare::compare_endpoints,
            compare::cancel_compare,
            compare::scan_directory_layout,
            saves::preview_save_backup,
            saves::run_save_backup,
            saves::cancel_save_backup,
            saves::card_save_backups,
            saves_page::list_saves,
            saves_page::save_line,
            saves_page::save_session,
            saves_page::annotate_save_version,
            saves_page::associate_save,
            saves_page::export_save,
            saves_page::preview_save_removal,
            saves_page::remove_save_versions,
            saves_restore::preview_save_restore,
            saves_restore::run_save_restore,
            saves_restore::cancel_save_restore,
            saves_automation::save_automation_status,
            saves_automation::retry_auto_backup,
            saves_automation::retention_policy,
            saves_automation::set_retention_policy,
            saves_automation::preview_save_cleanup,
            saves_automation::run_save_cleanup,
            saves_automation::save_storage_report,
            saves_automation::verify_save_storage,
            saves_automation::cancel_save_maintenance,
            transfer::preview_copy_folders,
            transfer::copy_roms,
            bios_commands::preview_bios,
            transfer::cancel_copy,
            transfer::preview_removal,
            transfer::remove_unlisted,
            #[cfg(windows)]
            minui::minui_kit_status,
            #[cfg(windows)]
            minui::import_minui_kit,
            #[cfg(windows)]
            minui::set_default_minui_release,
            #[cfg(windows)]
            minui::add_minui_boot_logos,
            #[cfg(windows)]
            minui::select_minui_boot_logo,
            #[cfg(windows)]
            minui::flip_minui_boot_logo,
            #[cfg(windows)]
            minui::remove_minui_boot_logo,
            #[cfg(windows)]
            minui::set_minui_image,
            #[cfg(windows)]
            minui::flip_minui_image,
            #[cfg(windows)]
            minui::reset_minui_image,
            #[cfg(windows)]
            minui::use_saved_minui_image,
            #[cfg(windows)]
            minui::remove_saved_minui_image,
            #[cfg(windows)]
            minui::set_minui_map,
            #[cfg(windows)]
            minui::reset_minui_map,
            #[cfg(windows)]
            minui::export_minui_map,
            #[cfg(windows)]
            minui::open_minui_export_folder,
            #[cfg(windows)]
            minui::set_minui_pak,
            #[cfg(windows)]
            minui::add_minui_pak,
            #[cfg(windows)]
            minui::reset_minui_pak,
            #[cfg(windows)]
            minui::preview_minui_plan,
            #[cfg(windows)]
            minui::apply_minui_plan
        ])
        .build(tauri::generate_context!())
        .expect("Could not start ROMnomicon")
        .run(|_, event| {
            if let tauri::RunEvent::Exit = event {
                saves_automation::stop();
            }
        });
}
