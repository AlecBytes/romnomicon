//! Save discovery tests. Every card is a synthetic fixture: empty or tiny
//! placeholder files named like firmware output, never real saves or ROMs.
use super::*;
use std::fs;

fn fixture() -> tempfile::TempDir {
    let parent = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("target")
        .join("test-fixtures");
    fs::create_dir_all(&parent).unwrap();
    tempfile::tempdir_in(parent).unwrap()
}

fn put(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn dir(root: &Path, relative: &str) {
    fs::create_dir_all(root.join(relative)).unwrap();
}

fn card(firmware: Firmware, version: &str) -> CardLayout {
    CardLayout {
        firmware: Some(firmware),
        firmware_version: (!version.is_empty()).then(|| version.to_owned()),
        ..CardLayout::default()
    }
}

fn run(root: &Path, card: &CardLayout, request: &DiscoveryRequest) -> Discovery {
    discover(root, card, request, None, &|| Ok(())).unwrap()
}

fn file<'a>(found: &'a Discovery, path: &str) -> &'a SaveFile {
    found
        .files
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| panic!("{path} not found in {:#?}", found.files.iter().map(|f| &f.path).collect::<Vec<_>>()))
}

fn paths(found: &Discovery) -> Vec<&str> {
    found.files.iter().map(|file| file.path.as_str()).collect()
}

/// Every path, size and modification time below `root`, to prove nothing was written.
fn snapshot(root: &Path) -> Vec<(String, u64, std::time::SystemTime)> {
    let mut out = Vec::new();
    let mut queue = vec![root.to_path_buf()];
    while let Some(folder) = queue.pop() {
        for item in fs::read_dir(&folder).unwrap() {
            let item = item.unwrap();
            let meta = fs::symlink_metadata(item.path()).unwrap();
            out.push((item.path().display().to_string(), meta.len(), meta.modified().unwrap()));
            if meta.is_dir() && !native::is_link(&meta) {
                queue.push(item.path());
            }
        }
    }
    out.sort();
    out
}

fn custom(id: &str, root: &str, kind: SaveFamily, layout: Layout, patterns: &str) -> CustomMapping {
    CustomMapping {
        id: id.into(),
        root: root.into(),
        kind,
        layout,
        patterns: patterns.into(),
        system: None,
        core: None,
        exclude: Vec::new(),
    }
}

#[test]
fn bundled_catalog_is_valid_and_every_rule_cites_sources() {
    let catalog = catalog();
    assert_eq!(catalog.schema_version, 1);
    assert_eq!(catalog_version(), catalog.catalog_version);
    for firmware in [Firmware::Onion, Firmware::Minui, Firmware::Tortos, Firmware::Generic] {
        let rule = catalog.rules.iter().find(|rule| rule.firmware == firmware).unwrap();
        assert!(!rule.sources.is_empty() && !rule.verified_release.is_empty());
        assert!(!rule.card_verified, "no rule has been confirmed on a mounted card yet");
        assert!(rule.sources.iter().all(|source| source.starts_with("https://")));
    }
    assert!(catalog.pattern_sets.iter().all(|set| set.sources.iter().all(|s| s.starts_with("https://"))));
    for firmware in [Firmware::Allium, Firmware::Adam] {
        assert!(!catalog.rules.iter().any(|rule| rule.firmware == firmware), "unverified firmware has no rule");
    }

    let parse = || serde_json::from_str::<Catalog>(include_str!("../save-rules.json")).unwrap();
    let mut traversal = parse();
    traversal.rules[0].locations[0].root = "{profile}/../outside".into();
    assert!(validate_catalog(&traversal).is_err());
    let mut wifi = parse();
    wifi.rules[2].locations[1].root = ".userdata/brick/wifi".into();
    assert!(validate_catalog(&wifi).is_err());
    let mut duplicate = parse();
    duplicate.rules[1].id = duplicate.rules[0].id.clone();
    assert!(validate_catalog(&duplicate).is_err());
    let mut unknown = parse();
    unknown.rules[0].locations[0].patterns = "missing".into();
    assert!(validate_catalog(&unknown).is_err());
    let mut family = parse();
    family.pattern_sets[0].files[0].kind = SaveKind::State;
    assert!(validate_catalog(&family).is_err());
    let mut unsourced = parse();
    unsourced.rules[0].sources.clear();
    assert!(validate_catalog(&unsourced).is_err());
}

#[test]
fn patterns_match_names_and_bounded_slots_only() {
    let pattern = |pattern: &str, slots: Option<[u32; 2]>, slot: Option<&str>| {
        Matcher::compile(&FilePattern {
            pattern: pattern.into(),
            kind: SaveKind::State,
            slot: slot.map(str::to_owned),
            slots,
            auto: false,
            compiled: Default::default(),
        })
    };
    let state = pattern("{name}.state{n}", Some([1, 999]), None).unwrap();
    assert_eq!(state.matches("Game (USA).state12"), Some(("Game (USA)".into(), Some("12".into()))));
    for name in ["Game.state", "Game.state0", "Game.state01", "Game.state1000", ".state1", "Game.state1.png"] {
        assert_eq!(state.matches(name), None, "{name}");
    }
    let tortos = pattern("{name}.{n}.state", Some([1, 6]), None).unwrap();
    assert_eq!(tortos.matches("Game 2.gb.3.state"), Some(("Game 2.gb".into(), Some("3".into()))));
    assert_eq!(tortos.matches("Game.gb.7.state"), None);
    let save = pattern("{name}.srm", None, None).unwrap();
    assert_eq!(save.matches("Pokemon Red (USA).srm"), Some(("Pokemon Red (USA)".into(), None)));
    assert_eq!(save.matches("Pokemon Red (USA).SRM"), None, "firmware names are case-sensitive");
    assert!(pattern("{name}.st{n}", None, None).is_err());
    assert!(pattern("{name}.st", Some([0, 9]), None).is_err());
    assert!(pattern("prefix{name}.st", None, None).is_err());
    assert!(pattern("{name}/../x", None, None).is_err());
}

#[test]
fn onion_profiles_slots_companions_and_exclusions() {
    let root = fixture();
    let r = root.path();
    // Guest mode was used once, so the main profile is active and the guest profile is stored.
    put(r, "Saves/CurrentProfile/saves/Gambatte/Tetris (World).srm", b"s");
    put(r, "Saves/CurrentProfile/saves/Gambatte/Tetris (World).rtc", b"r");
    put(r, "Saves/CurrentProfile/saves/playActivity.db", b"x");
    put(r, "Saves/CurrentProfile/saves/PlayActivityBackup/playActivity1.db", b"x");
    put(r, "Saves/CurrentProfile/saves/PICO-8/.lexaloffle/pico-8/config.txt", b"x");
    put(r, "Saves/CurrentProfile/saves/Gambatte/notes.txt", b"x");
    put(r, "Saves/CurrentProfile/states/Gambatte/Tetris (World).state", b"0");
    put(r, "Saves/CurrentProfile/states/Gambatte/Tetris (World).state1", b"1");
    put(r, "Saves/CurrentProfile/states/Gambatte/Tetris (World).state1.png", b"p");
    put(r, "Saves/CurrentProfile/states/Gambatte/Tetris (World).state.auto", b"a");
    put(r, "Saves/CurrentProfile/states/Drastic/Game.dsv", b"x");
    put(r, "Saves/CurrentProfile/config/Gambatte/Gambatte.opt", b"x");
    put(r, "Saves/GuestProfile/saves/Gambatte/Tetris (World).srm", b"guest");
    put(r, "RetroArch/.retroarch/saves/Gambatte/Old Game.srm", b"old");
    put(r, "Roms/GB/Tetris (World).gb", b"rom");
    let before = snapshot(r);
    let found = run(r, &card(Firmware::Onion, "v4.3.1-1"), &DiscoveryRequest::default());
    assert_eq!(snapshot(r), before, "discovery never writes");

    assert_eq!(found.status, DiscoveryStatus::Scanned);
    let rule = found.rule.as_ref().unwrap();
    assert_eq!((rule.id.as_str(), rule.release_verified, rule.card_verified), ("onion", true, false));
    assert_eq!(found.files.len(), 8, "{:#?}", paths(&found));
    assert!(!paths(&found).iter().any(|path| path.contains("playActivity") || path.contains("PICO-8") || path.contains("Drastic") || path.contains("config") || path.ends_with(".txt")));

    let save = file(&found, "Saves/CurrentProfile/saves/Gambatte/Tetris (World).srm");
    let rtc = file(&found, "Saves/CurrentProfile/saves/Gambatte/Tetris (World).rtc");
    assert_eq!((save.kind, save.primary, save.core.as_deref()), (SaveKind::Save, true, Some("Gambatte")));
    assert_eq!((save.profile.as_deref(), save.subprofile.as_deref()), (Some("current"), Some("main")));
    assert_eq!((rtc.kind, rtc.primary, &rtc.group), (SaveKind::Rtc, false, &save.group));

    let guest = file(&found, "Saves/GuestProfile/saves/Gambatte/Tetris (World).srm");
    assert_eq!((guest.profile.as_deref(), guest.subprofile.as_deref()), (Some("guest"), Some("inactive")));
    assert_ne!(guest.group, save.group, "profiles are never combined");

    let slot0 = file(&found, "Saves/CurrentProfile/states/Gambatte/Tetris (World).state");
    let slot1 = file(&found, "Saves/CurrentProfile/states/Gambatte/Tetris (World).state1");
    let preview = file(&found, "Saves/CurrentProfile/states/Gambatte/Tetris (World).state1.png");
    let auto = file(&found, "Saves/CurrentProfile/states/Gambatte/Tetris (World).state.auto");
    assert_eq!((slot0.slot.as_deref(), slot1.slot.as_deref()), (Some("0"), Some("1")));
    assert_eq!((preview.kind, &preview.group), (SaveKind::StatePreview, &slot1.group));
    assert_ne!(slot0.group, slot1.group);
    assert!(auto.auto_slot && auto.slot.as_deref() == Some("auto"));

    let legacy = file(&found, "RetroArch/.retroarch/saves/Gambatte/Old Game.srm");
    assert_eq!(legacy.profile.as_deref(), Some("legacy"));
    assert_eq!(legacy.rom.status, MatchStatus::Unmatched, "saves without ROMs stay recoverable");

    // RetroArch names saves by ROM stem, so the match is low confidence without verification.
    assert_eq!(save.rom.status, MatchStatus::Matched);
    assert_eq!((save.rom.method, save.rom.confidence), (Some(MatchMethod::Stem), MatchConfidence::Low));
    assert_eq!(save.rom.candidates[0].path, "Roms/GB/Tetris (World).gb");
    assert_eq!(save.rom.candidates[0].system.as_deref(), Some("gb"));
    assert!(save.rom.identity.is_none(), "no identity without a hash check");

    let current = found.locations.iter().find(|l| l.id == "onion:saves:current").unwrap();
    assert_eq!((current.state, current.files), (LocationState::Found, 2));
    assert!(current.skipped >= 3);
    let main = found.locations.iter().find(|l| l.id == "onion:saves:main").unwrap();
    assert_eq!(main.state, LocationState::Missing);
}

#[test]
fn onion_guest_active_and_conflicting_profiles_are_reported() {
    let root = fixture();
    let r = root.path();
    put(r, "Saves/CurrentProfile/saves/mGBA/Game.srm", b"s");
    dir(r, "Saves/MainProfile/saves");
    let found = run(r, &card(Firmware::Onion, "v4.3.1"), &DiscoveryRequest::default());
    assert_eq!(file(&found, "Saves/CurrentProfile/saves/mGBA/Game.srm").subprofile.as_deref(), Some("guest"));
    assert_eq!(found.rom_inventory.state, InventoryState::Missing, "a saves-only card needs no ROMs");

    dir(r, "Saves/GuestProfile");
    let found = run(r, &card(Firmware::Onion, "v4.3.1"), &DiscoveryRequest::default());
    assert_eq!(file(&found, "Saves/CurrentProfile/saves/mGBA/Game.srm").subprofile, None);
    assert!(found.warnings.iter().any(|w| w.contains("could not tell which profile")));
}

#[test]
fn minui_saves_states_previews_multidisc_and_versions() {
    let root = fixture();
    let r = root.path();
    put(r, "Roms/Game Boy (GB)/Same Name.gb", b"gb");
    put(r, "Roms/Game Boy Color (GBC)/Same Name.gbc", b"gbc");
    put(r, "Roms/Game Boy Advance (GBA)/Advance Wars (USA).gba", b"a");
    put(r, "Roms/Game Boy Advance (GBA)/Advance Wars (USA) (Rev 1).gba", b"b");
    put(r, "Roms/Sony PlayStation (PS)/Quest (USA)/Quest (USA) (Disc 1).chd", b"1");
    put(r, "Roms/Sony PlayStation (PS)/Quest (USA)/Quest (USA) (Disc 2).chd", b"2");
    put(r, "Roms/Sony PlayStation (PS)/Quest (USA)/Quest (USA).m3u", b"Quest (USA) (Disc 1).chd\nQuest (USA) (Disc 2).chd\n");
    put(r, "Saves/GB/Same Name.gb.sav", b"s");
    put(r, "Saves/GB/Same Name.gb.rtc", b"r");
    put(r, "Saves/GBC/Same Name.gbc.sav", b"s");
    put(r, "Saves/GBA/Advance Wars (USA) (Rev 1).gba.sav", b"s");
    put(r, "Saves/PS/Quest (USA).m3u.sav", b"s");
    put(r, "Saves/GB/Same Name.srm", b"wrong firmware naming");
    put(r, ".userdata/shared/GB-gambatte/Same Name.gb.st0", b"0");
    put(r, ".userdata/shared/GB-gambatte/Same Name.gb.st9", b"9");
    put(r, ".userdata/shared/.minui/GB/Same Name.gb.0.bmp", b"p");
    put(r, ".userdata/shared/.minui/GB/Same Name.gb.0.txt", b"disc");
    put(r, ".userdata/shared/.minui/GB/Same Name.gb.txt", b"0");
    put(r, ".userdata/shared/.minui/recent.txt", b"x");
    put(r, ".userdata/shared/.minui/auto_resume.txt", b"x");
    put(r, ".userdata/rg35xx/GB-gambatte/minarch.cfg", b"x");
    put(r, ".userdata/rg35xx/GB-gambatte/Same Name.gb.st1", b"old platform states");
    let found = run(r, &card(Firmware::Minui, "MinUI-20251127-1"), &DiscoveryRequest::default());
    assert_eq!(found.status, DiscoveryStatus::Scanned);
    assert!(found.rule.as_ref().unwrap().release_verified);
    assert_eq!(found.files.len(), 9, "{:#?}", paths(&found));
    assert!(!paths(&found).iter().any(|path| path.contains("rg35xx") || path.ends_with("recent.txt") || path.ends_with(".gb.txt") || path.ends_with(".srm")));

    // Same basename on two systems: the MinUI tag and full filename keep them apart.
    let gb = file(&found, "Saves/GB/Same Name.gb.sav");
    assert_eq!((gb.tag.as_deref(), gb.system.as_deref()), (Some("GB"), Some("gb")));
    assert_eq!((gb.rom.status, gb.rom.method, gb.rom.confidence), (MatchStatus::Matched, Some(MatchMethod::FileName), MatchConfidence::Medium));
    assert_eq!(gb.rom.candidates[0].path, "Roms/Game Boy (GB)/Same Name.gb");
    let gbc = file(&found, "Saves/GBC/Same Name.gbc.sav");
    assert_eq!(gbc.rom.candidates[0].path, "Roms/Game Boy Color (GBC)/Same Name.gbc");
    assert_eq!(file(&found, "Saves/GB/Same Name.gb.rtc").group, gb.group);

    // Exact ROM revisions stay distinct.
    let rev = file(&found, "Saves/GBA/Advance Wars (USA) (Rev 1).gba.sav");
    assert_eq!(rev.rom.candidates.len(), 1);
    assert_eq!(rev.rom.candidates[0].path, "Roms/Game Boy Advance (GBA)/Advance Wars (USA) (Rev 1).gba");

    // Multi-disc games save under the M3U name.
    let disc = file(&found, "Saves/PS/Quest (USA).m3u.sav");
    assert_eq!(disc.rom.candidates[0].path, "Roms/Sony PlayStation (PS)/Quest (USA)/Quest (USA).m3u");
    assert_eq!(disc.rom.method, Some(MatchMethod::FileName));

    let state = file(&found, ".userdata/shared/GB-gambatte/Same Name.gb.st0");
    assert_eq!((state.tag.as_deref(), state.core.as_deref(), state.slot.as_deref()), (Some("GB"), Some("gambatte"), Some("0")));
    let resume = file(&found, ".userdata/shared/GB-gambatte/Same Name.gb.st9");
    assert!(resume.auto_slot);
    let preview = file(&found, ".userdata/shared/.minui/GB/Same Name.gb.0.bmp");
    let disc_note = file(&found, ".userdata/shared/.minui/GB/Same Name.gb.0.txt");
    assert_eq!((preview.kind, &preview.group), (SaveKind::StatePreview, &state.group));
    assert_eq!((disc_note.kind, &disc_note.group), (SaveKind::StateDisc, &state.group));
    assert_eq!(state.rom.candidates[0].path, "Roms/Game Boy (GB)/Same Name.gb");
}

#[test]
fn minui_disc_saves_without_a_playlist_match_the_disc_file() {
    let root = fixture();
    let r = root.path();
    put(r, "Roms/Sony PlayStation (PS)/Solo (USA)/Solo (USA).cue", b"FILE \"Solo (USA).bin\" BINARY\n");
    put(r, "Roms/Sony PlayStation (PS)/Solo (USA)/Solo (USA).bin", b"b");
    put(r, "Saves/PS/Solo (USA).cue.sav", b"s");
    let found = run(r, &card(Firmware::Minui, "MinUI-20251127-1"), &DiscoveryRequest::default());
    let save = file(&found, "Saves/PS/Solo (USA).cue.sav");
    assert_eq!(save.rom.candidates[0].path, "Roms/Sony PlayStation (PS)/Solo (USA)/Solo (USA).cue");
}

#[test]
fn retroarch_component_disc_saves_point_to_their_playlist() {
    let root = fixture();
    let r = root.path();
    put(r, "Roms/PS/Quest (USA)/Quest (USA) (Disc 1).chd", b"1");
    put(r, "Roms/PS/Quest (USA)/Quest (USA) (Disc 2).chd", b"2");
    put(r, "Roms/PS/Quest (USA)/Quest (USA).m3u", b"Quest (USA) (Disc 1).chd\nQuest (USA) (Disc 2).chd\n");
    put(r, "Saves/CurrentProfile/saves/PCSX-ReARMed/Quest (USA).srm", b"m3u");
    put(r, "Saves/CurrentProfile/saves/PCSX-ReARMed/Quest (USA) (Disc 2).srm", b"disc");
    let found = run(r, &card(Firmware::Onion, "v4.3.1-1"), &DiscoveryRequest::default());
    let playlist = file(&found, "Saves/CurrentProfile/saves/PCSX-ReARMed/Quest (USA).srm");
    assert_eq!(playlist.rom.method, Some(MatchMethod::Stem));
    let disc = file(&found, "Saves/CurrentProfile/saves/PCSX-ReARMed/Quest (USA) (Disc 2).srm");
    assert_eq!(disc.rom.method, Some(MatchMethod::ComponentStem));
    assert_eq!(disc.rom.candidates[0].path, "Roms/PS/Quest (USA)/Quest (USA).m3u");
}

#[test]
fn tortos_flat_saves_states_and_private_files() {
    let root = fixture();
    let r = root.path();
    put(r, "TortOS/tortos.elf", b"\x7fELF");
    put(r, "Roms/Game Boy/Twin.gb", b"1");
    put(r, "Roms/Game Boy Color/Twin.gbc", b"2");
    put(r, "Roms/Game Boy/Solo.gb", b"3");
    put(r, "Saves/Twin.srm", b"s");
    put(r, "Saves/Solo.srm", b"s");
    put(r, "Saves/Solo.sav", b"not a TortOS save");
    put(r, ".userdata/shared/.tortos/Game Boy/Solo.gb.auto.state", b"a");
    put(r, ".userdata/shared/.tortos/Game Boy/Solo.gb.auto.bmp", b"p");
    put(r, ".userdata/shared/.tortos/Game Boy/Solo.gb.2.state", b"2");
    put(r, ".userdata/shared/.tortos/Game Boy/Solo.gb.9.state", b"out of range");
    put(r, ".userdata/shared/.tortos/cheevos.cfg", b"secret progress queue");
    put(r, ".userdata/shared/.tortos/favorites.cfg", b"x");
    put(r, ".userdata/shared/.tortos/library.db", b"x");
    put(r, ".userdata/brick/wifi/home.conf", b"psk=never-read");
    put(r, ".userdata/brick/tortos.db", b"settings");
    let found = run(r, &card(Firmware::Tortos, "2.3.0"), &DiscoveryRequest::default());
    assert_eq!(found.status, DiscoveryStatus::Scanned);
    assert_eq!(paths(&found).len(), 5, "{:#?}", paths(&found));
    assert!(!paths(&found).iter().any(|p| p.contains("wifi") || p.contains("brick") || p.ends_with(".cfg") || p.ends_with(".db") || p.ends_with(".9.state")));

    // Flat battery saves use the ROM stem: one name on two systems is ambiguous.
    let twin = file(&found, "Saves/Twin.srm");
    assert_eq!((twin.rom.status, twin.rom.confidence, twin.rom.candidates.len()), (MatchStatus::Ambiguous, MatchConfidence::None, 2));
    let solo = file(&found, "Saves/Solo.srm");
    assert_eq!((solo.rom.status, solo.rom.method), (MatchStatus::Matched, Some(MatchMethod::Stem)));

    let auto = file(&found, ".userdata/shared/.tortos/Game Boy/Solo.gb.auto.state");
    let preview = file(&found, ".userdata/shared/.tortos/Game Boy/Solo.gb.auto.bmp");
    assert!(auto.auto_slot);
    assert_eq!((auto.rom_folder.as_deref(), auto.system.as_deref()), (Some("Game Boy"), Some("gb")));
    assert_eq!(preview.group, auto.group);
    assert_eq!((auto.rom.method, auto.rom.confidence), (Some(MatchMethod::FileName), MatchConfidence::Medium));
    assert_eq!(file(&found, ".userdata/shared/.tortos/Game Boy/Solo.gb.2.state").slot.as_deref(), Some("2"));
}

#[test]
fn unverified_releases_still_scan_with_a_warning() {
    let root = fixture();
    put(root.path(), "Saves/Game.srm", b"s");
    let found = run(root.path(), &card(Firmware::Tortos, "1.4.0"), &DiscoveryRequest::default());
    assert_eq!(found.status, DiscoveryStatus::Scanned);
    assert!(!found.rule.as_ref().unwrap().release_verified);
    assert!(found.warnings.iter().any(|w| w.contains("1.4.0") && w.contains("unverified")));
    let found = run(root.path(), &card(Firmware::Tortos, ""), &DiscoveryRequest::default());
    assert!(found.warnings.iter().any(|w| w.contains("no firmware version")));
}

#[test]
fn generic_retroarch_reads_only_allowlisted_settings() {
    let root = fixture();
    let r = root.path();
    put(
        r,
        "RetroArch/retroarch.cfg",
        b"savefile_directory = \"/mnt/SDCARD/Saves/ra\"\nsavestate_directory = \":/states\"\nsort_savefiles_enable = \"false\"\nsort_savestates_enable = \"true\"\nsort_savefiles_by_content_enable = \"false\"\nsort_savestates_by_content_enable = \"false\"\nsavefiles_in_content_dir = \"false\"\nsavestates_in_content_dir = \"false\"\nwifi_password = \"never-read\"\n",
    );
    put(r, "Saves/ra/Game.srm", b"s");
    put(r, "RetroArch/states/mGBA/Game.state2", b"2");
    put(r, "Roms/GBA/Game.gba", b"g");
    let config = |prefix: Option<&str>, app: Option<&str>| DiscoveryRequest {
        retroarch: Some(RetroArchConfig {
            config: "RetroArch/retroarch.cfg".into(),
            mount_prefix: prefix.map(str::to_owned),
            app_dir: app.map(str::to_owned),
        }),
        ..DiscoveryRequest::default()
    };
    let generic = card(Firmware::Generic, "");
    let found = run(r, &generic, &config(Some("/mnt/SDCARD"), Some("RetroArch")));
    assert_eq!(found.status, DiscoveryStatus::Scanned);
    assert_eq!(paths(&found), ["RetroArch/states/mGBA/Game.state2", "Saves/ra/Game.srm"]);
    let saves = found.locations.iter().find(|l| l.id == "retroarch:saves").unwrap();
    assert_eq!((saves.layout, saves.root.as_str()), (Layout::Flat, "Saves/ra"));
    let state = file(&found, "RetroArch/states/mGBA/Game.state2");
    assert_eq!((state.core.as_deref(), state.slot.as_deref()), (Some("mGBA"), Some("2")));
    assert_eq!(file(&found, "Saves/ra/Game.srm").rom.status, MatchStatus::Unmatched, "generic cards have no default ROM folder");

    // Device paths are used only with an explicit mount point and RetroArch folder.
    let found = run(r, &generic, &config(None, None));
    assert_eq!(found.status, DiscoveryStatus::NeedsConfiguration);
    assert!(found.warnings.iter().any(|w| w.contains("mount point")));
    assert!(found.warnings.iter().any(|w| w.contains("RetroArch folder")));

    let found = run(r, &generic, &DiscoveryRequest::default());
    assert_eq!((found.status, found.files.len()), (DiscoveryStatus::NeedsConfiguration, 0));

    let mut missing = config(Some("/mnt/SDCARD"), None);
    missing.retroarch.as_mut().unwrap().config = "missing/retroarch.cfg".into();
    let found = run(r, &generic, &missing);
    assert_eq!(found.status, DiscoveryStatus::NeedsConfiguration);
    assert!(found.issues.iter().any(|i| i.contains("was not found")));

    let mut traversal = config(None, None);
    traversal.retroarch.as_mut().unwrap().config = "../retroarch.cfg".into();
    assert!(discover(r, &generic, &traversal, None, &|| Ok(())).is_err());
    let mut bad_prefix = config(Some("mnt/SDCARD"), None);
    bad_prefix.retroarch.as_mut().unwrap().mount_prefix = Some("mnt/SDCARD".into());
    assert!(discover(r, &generic, &bad_prefix, None, &|| Ok(())).is_err());
}

#[test]
fn retroarch_content_sorting_and_in_content_saves() {
    let root = fixture();
    let r = root.path();
    put(
        r,
        "ra.cfg",
        b"savefile_directory = \"/sd/saves\"\nsavestate_directory = \"default\"\nsort_savefiles_by_content_enable = \"true\"\nsort_savefiles_enable = \"true\"\n",
    );
    put(r, "saves/GBA/mGBA/Game.srm", b"s");
    put(r, "Roms/GBA/Game.gba", b"g");
    put(r, "Roms/GB/Game.gb", b"g");
    let request = DiscoveryRequest {
        retroarch: Some(RetroArchConfig { config: "ra.cfg".into(), mount_prefix: Some("/sd".into()), app_dir: None }),
        ..DiscoveryRequest::default()
    };
    let generic = CardLayout { rom_root: Some("Roms".into()), ..card(Firmware::Generic, "") };
    let found = run(r, &generic, &request);
    let save = file(&found, "saves/GBA/mGBA/Game.srm");
    assert_eq!((save.content_folder.as_deref(), save.core.as_deref()), (Some("GBA"), Some("mGBA")));
    assert_eq!(save.rom.candidates.len(), 1, "the content folder narrows the stem match");
    assert_eq!(save.rom.candidates[0].path, "Roms/GBA/Game.gba");
    assert!(found.warnings.iter().any(|w| w.contains("states beside the ROMs")));
    assert!(found.warnings.iter().any(|w| w.contains("savefiles_in_content_dir is not set")));
}

#[test]
fn same_named_saves_in_two_flat_folders_stay_separate_groups() {
    let root = fixture();
    let r = root.path();
    for folder in ["Emu/gb", "Emu/gba"] {
        put(r, &format!("{folder}/Quest.srm"), b"s");
        put(r, &format!("{folder}/Quest.rtc"), b"r");
    }
    let mut gb = custom("gb", "Emu/gb", SaveFamily::Save, Layout::Flat, "retroarch-savefile");
    gb.system = Some("gb".into());
    let mut gba = custom("gba", "Emu/gba", SaveFamily::Save, Layout::Flat, "retroarch-savefile");
    gba.system = Some("gba".into());
    let request = DiscoveryRequest { custom: vec![gb, gba], ..DiscoveryRequest::default() };
    let found = run(r, &CardLayout::default(), &request);
    assert_eq!(file(&found, "Emu/gb/Quest.srm").group, file(&found, "Emu/gb/Quest.rtc").group);
    assert_ne!(file(&found, "Emu/gb/Quest.srm").group, file(&found, "Emu/gba/Quest.srm").group);
}

#[test]
fn custom_mappings_are_validated_and_scanned() {
    let root = fixture();
    let r = root.path();
    put(r, "Emu/gpsp/Game.sav", b"x");
    put(r, "Emu/gpsp/Game.srm", b"s");
    put(r, "Emu/gpsp/skip/Other.srm", b"s");
    put(r, "Roms/GBA/Game.gba", b"g");
    put(r, "Roms/GB/Game.gb", b"g");
    let mut mapping = custom("gpsp", "Emu/gpsp", SaveFamily::Save, Layout::Flat, "retroarch-savefile");
    mapping.system = Some("gba".into());
    mapping.core = Some("gpSP".into());
    let request = DiscoveryRequest { custom: vec![mapping.clone()], ..DiscoveryRequest::default() };

    // Allium has no verified rule, but custom folders still work.
    let allium = CardLayout { rom_root: Some("Roms".into()), ..card(Firmware::Allium, "") };
    let found = run(r, &allium, &request);
    assert_eq!(found.status, DiscoveryStatus::Scanned);
    assert!(found.rule.is_none());
    assert_eq!(paths(&found), ["Emu/gpsp/Game.srm"]);
    let save = file(&found, "Emu/gpsp/Game.srm");
    assert_eq!((save.source, save.core.as_deref(), save.system.as_deref()), (LocationSource::Custom, Some("gpSP"), Some("gba")));
    assert_eq!(save.rom.candidates.len(), 1, "the mapping's system narrows the stem match");
    assert_eq!(found.locations[0].skipped, 2);

    let unknown = CardLayout { rom_root: Some("Roms".into()), ..CardLayout::default() };
    assert_eq!(run(r, &unknown, &request).status, DiscoveryStatus::Scanned);
    assert_eq!(run(r, &unknown, &DiscoveryRequest::default()).status, DiscoveryStatus::UnknownFirmware);
    assert_eq!(run(r, &allium, &DiscoveryRequest::default()).status, DiscoveryStatus::Unsupported);
    let mut excluded = request.clone();
    excluded.custom[0].exclude = vec!["Game.srm".into()];
    assert!(run(r, &allium, &excluded).files.is_empty());

    let rejected = |change: &dyn Fn(&mut CustomMapping)| {
        let mut mapping = mapping.clone();
        change(&mut mapping);
        let request = DiscoveryRequest { custom: vec![mapping], ..DiscoveryRequest::default() };
        discover(r, &allium, &request, None, &|| Ok(())).unwrap_err()
    };
    assert!(rejected(&|m| m.root = "../outside".into()).contains("Unsafe"));
    assert!(rejected(&|m| m.root = "C:/Windows".into()).contains("Unsafe"));
    assert!(rejected(&|m| m.root = "Emu\\gpsp".into()).contains("Unsafe"));
    assert!(rejected(&|m| m.root = ".userdata/brick/wifi".into()).contains("cannot hold saves"));
    assert!(rejected(&|m| m.root = ".romnomicon".into()).contains("cannot hold saves"));
    assert!(rejected(&|m| m.root = "Roms/GBA".into()).contains("overlap the ROM folder"));
    assert!(rejected(&|m| m.root = "Roms".into()).contains("overlap the ROM folder"));
    assert!(rejected(&|m| m.kind = SaveFamily::State).contains("do not match"));
    assert!(rejected(&|m| m.patterns = "anything".into()).contains("Unknown save pattern set"));
    assert!(rejected(&|m| m.system = Some("Game Boy".into())).contains("unknown system"));
    assert!(rejected(&|m| m.id = "bad id".into()).contains("unique ID"));
    assert!(rejected(&|m| m.layout = Layout::PerContentDir).contains("content-folder"));

    let mut nested = request.clone();
    nested.custom.push(custom("inner", "Emu/gpsp/skip", SaveFamily::Save, Layout::Flat, "retroarch-savefile"));
    assert!(discover(r, &allium, &nested, None, &|| Ok(())).unwrap_err().contains("overlaps"));
    let onion = CardLayout { rom_root: Some("Roms".into()), ..card(Firmware::Onion, "v4.3.1") };
    let duplicate = DiscoveryRequest {
        custom: vec![custom("dup", "saves/CurrentProfile/SAVES", SaveFamily::Save, Layout::PerCore, "retroarch-savefile")],
        ..DiscoveryRequest::default()
    };
    assert!(discover(r, &onion, &duplicate, None, &|| Ok(())).unwrap_err().contains("already reads"));
    // A core folder inside the rule's own per-core folder would be read twice.
    let inside = DiscoveryRequest {
        custom: vec![custom("inside", "saves/CurrentProfile/saves/gpSP", SaveFamily::Save, Layout::Flat, "retroarch-savefile")],
        ..DiscoveryRequest::default()
    };
    assert!(discover(r, &onion, &inside, None, &|| Ok(())).unwrap_err().contains("already reads"));
}

#[test]
fn missing_and_unreadable_layouts_are_not_empty_success() {
    let root = fixture();
    let r = root.path();
    put(r, "Roms/GB/Game.gb", b"g");
    let found = run(r, &card(Firmware::Minui, "MinUI-20251127-1"), &DiscoveryRequest::default());
    assert_eq!(found.status, DiscoveryStatus::NoSaveFolders);
    assert!(found.locations.iter().all(|l| l.state == LocationState::Missing));
    assert_eq!(found.rom_inventory.state, InventoryState::NotScanned);

    put(r, "Saves", b"a file where a folder belongs");
    let found = run(r, &card(Firmware::Tortos, "2.3.0"), &DiscoveryRequest::default());
    assert_eq!(found.status, DiscoveryStatus::Inaccessible);
    let saves = found.locations.iter().find(|l| l.id == "tortos:saves").unwrap();
    assert_eq!(saves.state, LocationState::Unreadable);
    assert!(saves.message.as_ref().unwrap().contains("expected a folder"));
}

#[test]
fn verified_identities_raise_confidence_and_need_reference_data() {
    use crate::reference::{build, BuildInput, BuildOptions, BuildSource, Mapping};
    let root = fixture();
    let r = root.path();
    put(r, "Roms/Game Boy (GB)/Known.gb", b"abc");
    put(r, "Roms/Game Boy (GB)/Unknown.gb", b"xyz");
    put(r, "Saves/GB/Known.gb.sav", b"s");
    put(r, "Saves/GB/Unknown.gb.sav", b"s");
    let reference_dir = fixture();
    let out = reference_dir.path().join("reference.db");
    let mapping = Mapping {
        provider: "Synthetic".into(),
        homepage: String::new(),
        terms: String::new(),
        license: String::new(),
        systems: [("Synthetic gb".to_owned(), "gb".to_owned())].into(),
    };
    let input = BuildInput {
        source: "synthetic.dat".into(),
        bytes: br#"<datafile><header><name>Synthetic gb</name><version>1</version></header><game name="Known"><rom name="Known (World).gb" size="3" md5="900150983cd24fb0d6963f7d28e17f72"/></game></datafile>"#.to_vec(),
    };
    let options = BuildOptions {
        snapshot: "Synthetic".into(),
        archive: "synthetic".into(),
        archive_sha256: "0".repeat(64),
        generator: "test".into(),
    };
    build(vec![BuildSource { mapping, options, inputs: vec![Ok(input)] }], &out, &|| Ok(())).unwrap();
    let reference = Reference::open(&out).unwrap();
    let request = DiscoveryRequest { verify_roms: true, ..DiscoveryRequest::default() };
    let minui = card(Firmware::Minui, "MinUI-20251127-1");
    let found = discover(r, &minui, &request, Some(&reference), &|| Ok(())).unwrap();
    assert!(found.rom_inventory.verified);
    let known = file(&found, "Saves/GB/Known.gb.sav");
    assert_eq!(known.rom.confidence, MatchConfidence::High);
    let identity = known.rom.identity.as_ref().unwrap();
    assert_eq!((identity.system.as_str(), identity.reference_name.as_str()), ("gb", "Known (World).gb"));
    assert_eq!(identity.sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
    let unknown = file(&found, "Saves/GB/Unknown.gb.sav");
    assert_eq!((unknown.rom.confidence, unknown.rom.identity.is_none()), (MatchConfidence::Medium, true));
    assert!(unknown.rom.note.as_ref().unwrap().contains("does not match"));

    let found = discover(r, &minui, &request, None, &|| Ok(())).unwrap();
    assert!(!found.rom_inventory.verified);
    assert!(found.rom_inventory.issues.iter().any(|i| i.contains("Reference data is unavailable")));
}

#[test]
fn removal_cancellation_and_raw_paths_end_without_a_result() {
    let root = fixture();
    let r = root.path();
    put(r, "Saves/CurrentProfile/saves/Gambatte/A.srm", b"s");
    put(r, "Saves/CurrentProfile/saves/Gambatte/B.srm", b"s");
    let onion = card(Firmware::Onion, "v4.3.1-1");
    let calls = std::cell::Cell::new(0);
    let removed = discover(r, &onion, &DiscoveryRequest::default(), None, &|| {
        calls.set(calls.get() + 1);
        if calls.get() > 4 { Err("The selected SD card changed. Refresh the drive list.".into()) } else { Ok(()) }
    });
    assert_eq!(removed.unwrap_err(), "The selected SD card changed. Refresh the drive list.");

    let gone = r.join("unplugged");
    assert!(discover(&gone, &onion, &DiscoveryRequest::default(), None, &|| Ok(())).unwrap_err().contains("unavailable"));
    #[cfg(windows)]
    for raw in [r"\\.\PhysicalDrive0", r"\\?\Volume{00000000-0000-0000-0000-000000000000}\", r"\\server\share\"] {
        let refused = discover(Path::new(raw), &onion, &DiscoveryRequest::default(), None, &|| Ok(())).unwrap_err();
        assert!(refused.contains("not a device or network path"), "{raw}: {refused}");
    }
}

#[cfg(windows)]
fn junction(link: &Path, target: &Path) {
    let created = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link.to_string_lossy().replace('/', "\\"))
        .arg(target.to_string_lossy().replace('/', "\\"))
        .output()
        .unwrap();
    assert!(created.status.success(), "{}", String::from_utf8_lossy(&created.stderr));
}

#[cfg(windows)]
#[test]
fn links_and_reparse_points_are_refused() {
    let outside = fixture();
    put(outside.path(), "Gambatte/Stolen.srm", b"outside");
    put(outside.path(), "Stolen.srm", b"outside");
    let root = fixture();
    let r = root.path();
    put(r, "Saves/CurrentProfile/saves/Gambatte/Real.srm", b"s");
    junction(&r.join("Saves/CurrentProfile/saves/Linked"), outside.path());
    junction(&r.join("Saves/CurrentProfile/states"), outside.path());
    dir(r, "Roms");
    junction(&r.join("Roms/GB"), outside.path());
    let found = run(r, &card(Firmware::Onion, "v4.3.1-1"), &DiscoveryRequest::default());
    assert_eq!(paths(&found), ["Saves/CurrentProfile/saves/Gambatte/Real.srm"]);
    assert!(found.issues.iter().any(|i| i.contains("Linked") && i.contains("link or reparse point")));
    let states = found.locations.iter().find(|l| l.id == "onion:states:current").unwrap();
    assert_eq!(states.state, LocationState::Refused);
    assert_eq!(found.status, DiscoveryStatus::Scanned);
    assert!(found.rom_inventory.issues.iter().any(|i| i.contains("link or reparse point")));

    let linked_custom = fixture();
    junction(&linked_custom.path().join("Saves"), outside.path());
    let tortos = run(linked_custom.path(), &card(Firmware::Tortos, "2.3.0"), &DiscoveryRequest::default());
    assert_eq!(tortos.status, DiscoveryStatus::Inaccessible);
    assert!(tortos.files.is_empty());
    for link in [r.join("Saves/CurrentProfile/saves/Linked"), r.join("Saves/CurrentProfile/states"), r.join("Roms/GB"), linked_custom.path().join("Saves")] {
        fs::remove_dir(link).unwrap();
    }
}

#[test]
fn results_serialize_as_typed_camel_case_data() {
    let root = fixture();
    put(root.path(), "Saves/GB/Game.gb.sav", b"s");
    let found = run(root.path(), &card(Firmware::Minui, "MinUI-20251127-1"), &DiscoveryRequest::default());
    let json = serde_json::to_value(&found).unwrap();
    assert_eq!(json["status"], "scanned");
    assert_eq!(json["romInventory"]["state"], "missing");
    assert_eq!(json["files"][0]["kind"], "save");
    assert_eq!(json["files"][0]["rom"]["status"], "unmatched");
    assert_eq!(json["rule"]["firmware"], "minui");
    let request: DiscoveryRequest = serde_json::from_value(serde_json::json!({
        "custom": [{ "id": "a", "root": "X", "type": "state", "layout": "perCore", "patterns": "retroarch-savestate" }],
        "retroarch": null, "verifyRoms": false
    }))
    .unwrap();
    assert_eq!(request.custom[0].kind, SaveFamily::State);
    assert!(serde_json::from_value::<DiscoveryRequest>(serde_json::json!({ "unknown": 1 })).is_err());
}

#[test]
fn paths_compare_without_case_beyond_ascii() {
    assert!(same_path("Saves/GB/Pokémon.sav", "saves/gb/POKÉMON.sav"));
    assert!(!same_path("Saves/GB/Quest.sav", "Saves/GB/Quest2.sav"));
}
