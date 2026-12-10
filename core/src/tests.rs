use super::*;

#[test]
fn guards_relative_rom_paths_and_descriptor_references() {
    for value in [
        "../game.gb",
        "gb/../game.gb",
        "C:/game.gb",
        "gb/NUL.gb",
        "gb/game.gb:stream",
    ] {
        assert!(relative(value).is_err(), "{value}");
    }
    assert!(relative("gb/Game (USA).gb").is_ok());
    assert_eq!(
        descriptor_refs("m3u", "#EXTM3U\nDisc 1.cue\nDisc 2.chd").unwrap(),
        ["Disc 1.cue", "Disc 2.chd"]
    );
    assert!(descriptor_refs("cue", "FILE \"../Track.bin\" BINARY").is_err());
}

#[cfg(windows)]
pub(crate) mod windows {
    use super::*;

    /// [`copy_missing_with`] without cancellation, progress or remembered destinations.
    fn copy_missing(
        library: &Path,
        card: &Path,
        items: &[ListItem],
        selections: &[CopySelection],
        check_card: impl Fn() -> Outcome<()>,
    ) -> Outcome<CopyReport> {
        copy_missing_with(
            library,
            card,
            items,
            selections,
            check_card,
            &CopyControl {
                cancelled: &|| false,
                progress: &|_| {},
                destinations: &BTreeMap::new(),
            },
        )
    }

    pub(crate) fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let parent = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("target/test-fixtures");
        fs::create_dir_all(&parent).unwrap();
        let temp = tempfile::tempdir_in(parent).unwrap();
        let a = temp.path().join("A");
        let b = temp.path().join("B");
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        (temp, a, b)
    }

    pub(crate) fn put(root: &Path, relative: &str, bytes: &[u8]) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn recognizes_sd_devices_without_including_generic_disks() {
        let mut descriptor = [0u8; 64];
        descriptor[28] = 12;
        assert!(native::sd_descriptor(&descriptor));
        descriptor[28] = 13;
        assert!(!native::sd_descriptor(&descriptor));
        descriptor[10] = 1;
        assert!(native::sd_descriptor(&descriptor));
        // A generic USB reader with removable media, such as "Generic MassStorageClass" with a blank card.
        descriptor[28] = 7;
        descriptor[16] = 36;
        descriptor[36..46].copy_from_slice(b"USB Reader");
        assert!(native::sd_descriptor(&descriptor));
        // A fixed USB disk is excluded unless its name says SD.
        descriptor[10] = 0;
        assert!(!native::sd_descriptor(&descriptor));
        descriptor[36..46].copy_from_slice(b"SD Reader ");
        assert!(native::sd_descriptor(&descriptor));
        descriptor[28] = 17;
        assert!(!native::sd_descriptor(&descriptor));
        assert!(!native::sd_descriptor(&descriptor[..15]));
    }

    #[test]
    fn copies_missing_list_entries_in_both_directions_with_disc_dependencies() {
        let (_guard, a, b) = fixture();
        put(&a, "MD/Sonic.md", b"library");
        put(&b, "Genesis/Other.md", b"unlisted");
        fs::create_dir(b.join("PS1")).unwrap();
        put(&a, "PS1/Disc.cue", b"FILE \"Track.bin\" BINARY\n");
        put(&a, "PS1/Track.bin", b"disc data");
        put(&a, "GB/Different.gb", b"local version");
        put(&b, "GB/Different.gb", b"card version");
        put(&b, "GB/Card.gb", b"from card");
        put(&b, "Saves/Keep.sav", b"save");
        let items = [
            "MD/Sonic.md",
            "PS1/Disc.cue",
            "GB/Card.gb",
            "GB/Different.gb",
        ]
        .map(|path| ListItem::from_library(path).unwrap());
        let selections = [
            CopyDirection::ToCard,
            CopyDirection::ToCard,
            CopyDirection::ToLibrary,
            CopyDirection::ToLibrary,
        ]
        .into_iter()
        .enumerate()
        .map(|(index, direction)| CopySelection { index, direction })
        .collect::<Vec<_>>();
        let report = copy_missing(&a, &b, &items, &selections, || Ok(())).unwrap();
        assert_eq!(report.copied, 3, "{:?}", report.issues);
        assert_eq!(report.issues.len(), 1);
        assert_eq!(fs::read(b.join("Genesis/Sonic.md")).unwrap(), b"library");
        assert_eq!(fs::read(b.join("PS1/Track.bin")).unwrap(), b"disc data");
        assert_eq!(fs::read(a.join("GB/Card.gb")).unwrap(), b"from card");
        assert_eq!(
            fs::read(a.join("GB/Different.gb")).unwrap(),
            b"local version"
        );
        assert_eq!(
            fs::read(b.join("GB/Different.gb")).unwrap(),
            b"card version"
        );
        assert_eq!(fs::read(b.join("Saves/Keep.sav")).unwrap(), b"save");
        assert!(!a.join("MD/Other.md").exists());
        assert_eq!(
            compare(&a, &b, &items, |_| {})
                .unwrap()
                .rows
                .iter()
                .map(|row| row.status)
                .collect::<Vec<_>>(),
            ["matching", "matching", "matching", "matching"]
        );
    }

    #[test]
    fn leaves_existing_dependencies_and_interrupted_copies_untouched() {
        let (_guard, a, b) = fixture();
        put(&a, "PSX/Disc.cue", b"FILE \"Track.bin\" BINARY\n");
        put(&a, "PSX/Track.bin", b"correct");
        put(&b, "PSX/Track.bin", b"different");
        let items = [ListItem::from_library("PSX/Disc.cue").unwrap()];
        let selections = [CopySelection {
            index: 0,
            direction: CopyDirection::ToCard,
        }];
        let result = copy_missing(&a, &b, &items, &selections, || Ok(())).unwrap();
        assert_eq!(result.copied, 0);
        assert!(result.issues[0].contains("dependency differs"));
        assert_eq!(fs::read(b.join("PSX/Track.bin")).unwrap(), b"different");
        assert!(!b.join("PSX/Disc.cue").exists());

        put(&b, "PSX/Track.bin", b"correct");
        let checks = std::cell::Cell::new(0);
        let result = copy_missing(&a, &b, &items, &selections, || {
            checks.set(checks.get() + 1);
            if checks.get() >= 4 {
                Err("Card disconnected.".into())
            } else {
                Ok(())
            }
        })
        .unwrap();
        assert_eq!(result.copied, 0);
        assert!(result.issues[0].contains("Card disconnected"));
        assert_eq!(fs::read_dir(b.join("PSX")).unwrap().count(), 1);
        assert_eq!(
            copy_missing(&a, &b, &items, &selections, || Ok(()))
                .unwrap()
                .copied,
            1
        );
    }

    #[test]
    fn does_not_replace_a_file_created_during_copy() {
        let (_guard, a, b) = fixture();
        put(&a, "GB/Game.gb", b"local");
        fs::create_dir(b.join("GB")).unwrap();
        let items = [ListItem::from_library("GB/Game.gb").unwrap()];
        let selections = [CopySelection {
            index: 0,
            direction: CopyDirection::ToCard,
        }];
        let checks = std::cell::Cell::new(0);
        let report = copy_missing(&a, &b, &items, &selections, || {
            checks.set(checks.get() + 1);
            if checks.get() == 4 {
                put(&b, "GB/Game.gb", b"existing");
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(report.copied, 0);
        assert_eq!(report.issues.len(), 1);
        assert_eq!(fs::read(b.join("GB/Game.gb")).unwrap(), b"existing");
        assert_eq!(fs::read_dir(b.join("GB")).unwrap().count(), 1);
    }

    #[test]
    fn cancels_a_staged_copy_and_keeps_completed_roms() {
        let (_guard, library, card) = fixture();
        put(&library, "GB/First.gb", b"first");
        put(&library, "GB/Second.gb", b"second");
        let items =
            ["GB/First.gb", "GB/Second.gb"].map(|path| ListItem::from_library(path).unwrap());
        let selections = [0, 1].map(|index| CopySelection {
            index,
            direction: CopyDirection::ToCard,
        });
        let current = std::cell::Cell::new(0);
        let cancelled = std::cell::Cell::new(false);
        let target = card.join("GB");
        fs::create_dir(&target).unwrap();
        let report = copy_missing_with(
            &library,
            &card,
            &items,
            &selections,
            || Ok(()),
            &CopyControl {
                cancelled: &|| {
                    if current.get() == 1
                        && fs::read_dir(&target).unwrap().flatten().any(|entry| {
                            entry
                                .file_name()
                                .to_string_lossy()
                                .ends_with(".romcurator-part")
                        })
                    {
                        cancelled.set(true);
                    }
                    cancelled.get()
                },
                progress: &|update| {
                    assert_eq!(update.total, 2);
                    current.set(update.checked);
                },
                destinations: &BTreeMap::new(),
            },
        )
        .unwrap();
        assert!(report.cancelled);
        assert!(report.issues.is_empty());
        assert_eq!(report.copied, 1);
        assert_eq!(fs::read(target.join("First.gb")).unwrap(), b"first");
        assert!(!target.join("Second.gb").exists());
        assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
        let retry = copy_missing(&library, &card, &items, &selections[1..], || Ok(())).unwrap();
        assert_eq!(retry.copied, 1);
        assert_eq!(fs::read(target.join("Second.gb")).unwrap(), b"second");
    }

    #[test]
    fn removes_only_reviewed_unlisted_files_and_keeps_shared_dependencies() {
        let (_guard, library, card) = fixture();
        put(&library, "GB/Extra.gb", b"pc version");
        put(&card, "GB/Extra.gb", b"sd version");
        put(&card, "GB/KEEP.gb", b"case variant");
        put(&card, "PS1/Keep.m3u", b"Shared.cue\n");
        put(&card, "PS1/Shared.cue", b"FILE \"Track.bin\" BINARY\n");
        put(&card, "PS1/Drop.m3u", b"Shared.cue\nDrop.cue\n");
        put(&card, "PS1/Drop.cue", b"FILE \"Unused.bin\" BINARY\n");
        put(&card, "PS1/Track.bin", b"shared");
        put(&card, "PS1/Unused.bin", b"unused");
        put(&card, "PS1/Orphan.bin", b"unowned");
        put(&card, "GB/Saves/Extra.gb", b"protected");
        put(&card, "Unknown/Extra.gb", b"unmanaged");
        let items = ["gb/Keep.gb", "psx/Keep.m3u"].map(|p| ListItem::from_library(p).unwrap());
        let review = preview_removal(&library, &card, &items).unwrap();
        assert_eq!(
            review
                .files
                .iter()
                .map(|file| file.path.as_str())
                .collect::<Vec<_>>(),
            [
                "PS1/Drop.m3u",
                "PS1/Drop.cue",
                "GB/Extra.gb",
                "PS1/Unused.bin"
            ]
        );
        assert!(card.join("GB/Extra.gb").exists());
        let report = remove_unlisted(&library, &card, &items, &review, || Ok(())).unwrap();
        assert_eq!(report.removed, 4, "{:?}", report.issues);
        assert!(report.issues.is_empty());
        for path in [
            "GB/KEEP.gb",
            "PS1/Keep.m3u",
            "PS1/Shared.cue",
            "PS1/Track.bin",
            "PS1/Orphan.bin",
            "GB/Saves/Extra.gb",
            "Unknown/Extra.gb",
        ] {
            assert!(card.join(path).is_file(), "{path}");
        }
        assert_eq!(
            fs::read(library.join("GB/Extra.gb")).unwrap(),
            b"pc version"
        );
    }

    #[test]
    fn card_metadata_directory_is_protected_from_scans_and_removal() {
        let (_guard, library, card) = fixture();
        assert!(protected(".romnomicon") && protected(".ROMNOMICON"));
        assert!(rom_path(".romnomicon/card.json").is_err());
        put(&card, ".romnomicon/card.json", b"{}");
        put(&card, ".romnomicon/GB/Extra.gb", b"not a rom");
        put(&card, "GB/Extra.gb", b"unlisted");
        let items = [ListItem::from_library("gb/Keep.gb").unwrap()];
        let review = preview_removal(&library, &card, &items).unwrap();
        assert_eq!(
            review.files.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(),
            ["GB/Extra.gb"]
        );
        remove_unlisted(&library, &card, &items, &review, || Ok(())).unwrap();
        assert!(card.join(".romnomicon/card.json").is_file());
        assert!(card.join(".romnomicon/GB/Extra.gb").is_file());
    }

    #[test]
    fn refuses_stale_removal_previews_and_incomplete_disc_sets() {
        let (_guard, library, card) = fixture();
        put(&card, "GB/Extra.gb", b"original");
        let items = [ListItem::from_library("gb/Keep.gb").unwrap()];
        let review = preview_removal(&library, &card, &items).unwrap();
        put(&card, "GB/Extra.gb", b"different length");
        assert!(remove_unlisted(&library, &card, &items, &review, || Ok(())).is_err());
        assert_eq!(
            fs::read(card.join("GB/Extra.gb")).unwrap(),
            b"different length"
        );
        assert!(preview_removal(&library, &card, &[]).is_err());
        assert!(preview_removal(&card, &card, &items).is_err());
        put(&card, "PSX/Broken.cue", b"FILE \"Missing.bin\" BINARY\n");
        let error = preview_removal(&library, &card, &items).unwrap_err();
        assert!(error.contains("PSX/Broken.cue"));
    }

    #[test]
    fn resolves_artwork_by_actual_system_folder_and_filename_stem() {
        let (_guard, library, card) = fixture();
        let local_png = include_bytes!("../../Imgs/logos/megadrive.png");
        let card_png = include_bytes!("../../Imgs/logos/gb.png");
        let jpeg = b"\xff\xd8\xff\xe0\xff\xd9";
        put(&library, "MD/Nested/Sonic (USA).md", b"local ROM");
        put(&library, "MD/Imgs/Sonic (USA).jpeg", jpeg);
        put(&library, "MD/.previews/Sonic (USA).png", local_png);
        put(&card, "Genesis/Sonic (USA).md", b"card ROM");
        put(&card, "Genesis/Imgs/Sonic (USA).png", card_png);

        let item = ListItem::from_library("megadrive/Sonic (USA).md").unwrap();
        let comparison = compare(&library, &card, &[item], |_| {}).unwrap();
        let row = &comparison.rows[0];
        let local = ArtworkSource::from_scanned(&comparison.library_base, &row.left[0]).unwrap();
        let sd = ArtworkSource::from_scanned(&comparison.card_base, &row.right[0]).unwrap();
        assert_eq!(read_artwork(&local).unwrap(), jpeg);
        let sources = [local.clone(), sd.clone()];
        let (next, first) = read_artwork_from(&sources, 0).unwrap();
        assert_eq!(first, jpeg);
        let (next, preview) = read_artwork_from(&sources, next).unwrap();
        assert_eq!(preview, local_png);
        let (next, fallback) = read_artwork_from(&sources, next).unwrap();
        assert_eq!(fallback, card_png);
        assert!(read_artwork_from(&sources, next).is_none());
        put(&library, "MD/Imgs/Sonic (USA).png", local_png);
        assert_eq!(read_artwork(&local).unwrap(), local_png);
        put(&library, "MD/Imgs/Sonic (USA).png", b"invalid image");
        assert_eq!(read_artwork(&local).unwrap(), jpeg);
        fs::remove_file(library.join("MD/Imgs/Sonic (USA).jpeg")).unwrap();
        assert_eq!(read_artwork(&local).unwrap(), local_png);
        fs::File::create(library.join("MD/.previews/Sonic (USA).png"))
            .unwrap()
            .set_len(4 * 1024 * 1024 + 1)
            .unwrap();
        assert_eq!(
            [&local, &sd].into_iter().find_map(read_artwork).unwrap(),
            card_png
        );

        let preview = preview_folder(&card.join("Genesis"), None).unwrap();
        assert_eq!(
            read_artwork(preview.artwork_sources[0].as_ref().unwrap()).unwrap(),
            card_png
        );
        assert!(ArtworkSource::from_scanned(&library, "../Sonic.md").is_none());
        let different = ArtworkSource::from_scanned(&card, "Genesis/Sonic.md").unwrap();
        assert!(read_artwork(&different).is_none());
    }

    #[test]
    fn finds_root_roms_before_using_a_folder_on_the_card() {
        let (_guard, other, card) = fixture();
        let manual = card.join("Games");
        fs::create_dir(&manual).unwrap();
        assert_eq!(native::sd_rom_folder(&card, None).unwrap(), None);
        assert!(!card.join("Roms").exists());
        assert!(native::sd_rom_folder(&card, Some(&other)).is_err());
        assert_eq!(
            native::sd_rom_folder(&card, Some(&manual)).unwrap(),
            Some(manual.clone())
        );
        fs::create_dir(card.join("ROMS")).unwrap();
        assert_eq!(
            native::sd_rom_folder(&card, Some(&manual)).unwrap(),
            Some(card.join("Roms"))
        );
    }

    #[test]
    fn compares_only_listed_titles_across_aliases_on_the_same_volume() {
        let (_guard, a, b) = fixture();
        put(&a, "MD/Sonic.md", b"same");
        put(&b, "Genesis/Action/Sonic.md", b"same");
        put(&a, "PS/Disc.chd", b"abc");
        put(&b, "PS1/Disc.chd", b"abd");
        put(&a, "gb/Left.gb", b"left");
        put(&b, "gb/Right.gb", b"right");
        put(&b, "gb/Unlisted.gb", b"skip");
        put(&a, "gb/Case.gb", b"a");
        put(&b, "gb/case.gb", b"b");
        let items = [
            "megadrive/Sonic.md",
            "psx/Disc.chd",
            "gb/Left.gb",
            "gb/Right.gb",
            "gb/Missing.gb",
            "gb/Case.gb",
        ]
        .map(|path| ListItem::from_library(path).unwrap());
        let mut progress = Vec::new();
        let result = compare(&a, &b, &items, |update| progress.push(update)).unwrap();
        assert_eq!(
            result.rows.iter().map(|row| row.status).collect::<Vec<_>>(),
            ["matching", "matching", "only-a", "only-b", "missing", "only-a"]
        );
        assert_eq!(result.rows[0].left, ["MD/Sonic.md"]);
        assert_eq!(result.rows[0].right, ["Genesis/Action/Sonic.md"]);
        assert!(matches!(
            progress.as_slice(),
            [
                ComparisonProgress::ScanSource,
                ComparisonProgress::ScanDestination,
                ComparisonProgress::MatchNames {
                    checked: 0,
                    total: 6
                },
                ComparisonProgress::MatchNames {
                    checked: 6,
                    total: 6
                }
            ]
        ));
        assert_eq!(fs::read(b.join("gb/Unlisted.gb")).unwrap(), b"skip");
        assert_eq!(fs::read(a.join("PS/Disc.chd")).unwrap(), b"abc");
        assert!(!b.join(".rom-curator-card.json").exists());
    }

    #[test]
    fn numbered_minui_game_boy_folders_each_match_their_own_system() {
        let (_guard, _library, card) = fixture();
        for folder in ["01) Game Boy (MGBA)", "02) Game Boy Color (MGBA)", "03) Game Boy Advance (MGBA)"] {
            fs::create_dir(card.join(folder)).unwrap();
        }
        assert_eq!(matching_system_folders(&card, "gb").unwrap(), ["01) Game Boy (MGBA)"]);
        assert_eq!(matching_system_folders(&card, "gbc").unwrap(), ["02) Game Boy Color (MGBA)"]);
        assert_eq!(matching_system_folders(&card, "gba").unwrap(), ["03) Game Boy Advance (MGBA)"]);
    }

    #[test]
    fn reuses_long_named_system_folders_and_requires_review_before_creation() {
        let (_guard, library, card) = fixture();
        put(&library, "GBA/Existing.gba", b"existing");
        put(&library, "GB/New.gb", b"new");
        put(&card, "Game Boy Advance (MGBA)/Other.gba", b"other");
        let items =
            ["gba/Existing.gba", "gb/New.gb"].map(|path| ListItem::from_library(path).unwrap());
        let selections = [0, 1].map(|index| CopySelection {
            index,
            direction: CopyDirection::ToCard,
        });
        let blocked = copy_missing(&library, &card, &items, &selections, || Ok(())).unwrap();
        assert_eq!(blocked.copied, 1, "{:?}", blocked.issues);
        assert_eq!(
            fs::read(card.join("Game Boy Advance (MGBA)/Existing.gba")).unwrap(),
            b"existing"
        );
        assert!(!card.join("GBA").exists());
        assert!(blocked
            .issues
            .iter()
            .any(|issue| issue.contains("Review and approve")));

        let destinations = BTreeMap::from([("to-card:gb".to_owned(), "GB".to_owned())]);
        let reviewed = [CopySelection {
            index: 1,
            direction: CopyDirection::ToCard,
        }];
        let report = copy_missing_with(
            &library,
            &card,
            &items,
            &reviewed,
            || Ok(()),
            &CopyControl {
                cancelled: &|| false,
                progress: &|_| {},
                destinations: &destinations,
            },
        )
        .unwrap();
        assert_eq!(report.copied, 1, "{:?}", report.issues);
        assert_eq!(fs::read(card.join("GB/New.gb")).unwrap(), b"new");
    }

    #[test]
    fn compares_descriptor_names_even_with_broken_dependencies() {
        let (_guard, a, b) = fixture();
        for path in [&a, &b] {
            put(path, "PSX/Disc.cue", b"invalid descriptor");
        }
        put(&a, "PSX/Track.bin", b"abc");
        let items = [ListItem::from_library("PS1/Disc.cue").unwrap()];
        let result = compare(&a, &b, &items, |_| {}).unwrap();
        assert_eq!(result.rows[0].status, "matching");
        assert!(result.issues.is_empty());
        fs::remove_file(b.join("PSX/Disc.cue")).unwrap();
        let selection = [CopySelection {
            index: 0,
            direction: CopyDirection::ToCard,
        }];
        let report = copy_missing(&a, &b, &items, &selection, || Ok(())).unwrap();
        assert_eq!(report.copied, 0);
        assert!(report.issues[0].contains("no file references"));
    }

    #[test]
    fn reports_the_ambiguous_side_and_copies_only_the_selected_row() {
        let (_guard, library, card) = fixture();
        put(&library, "PS1/Zebra.chd", b"unselected");
        put(&library, "PS1/Alpha.cue", b"FILE \"Track.bin\" BINARY\n");
        put(&library, "PS1/Track.bin", b"track");
        put(&card, "PS1/Europe/Other.chd", b"first");
        put(&card, "PS1/USA/Other.chd", b"second");
        let items = ["PSX/Zebra.chd", "PSX/Other.chd", "PSX/Alpha.cue"]
            .map(|path| ListItem::from_library(path).unwrap());
        let results = compare(&library, &card, &items, |_| {}).unwrap();
        let review = &results.rows[1];
        assert_eq!(review.status, "needs-review");
        assert!(!review.left_ambiguous);
        assert!(review.right_ambiguous);
        assert_eq!(review.right, ["PS1/Europe/Other.chd", "PS1/USA/Other.chd"]);
        let selection = [CopySelection {
            index: 2,
            direction: CopyDirection::ToCard,
        }];
        let report = copy_missing(&library, &card, &items, &selection, || Ok(())).unwrap();
        assert_eq!(report.copied, 1, "{:?}", report.issues);
        assert!(!card.join("PS1/Zebra.chd").exists());
        assert_eq!(fs::read(card.join("PS1/Track.bin")).unwrap(), b"track");
        assert_eq!(
            compare(&library, &card, &items, |_| {}).unwrap().rows[2].status,
            "matching"
        );
    }

    #[test]
    fn seeds_lists_and_compares_single_system_folders() {
        let (_guard, a, b) = fixture();
        put(&a, "MD/Game.md", b"game");
        put(&b, "Genesis/Game.md", b"game");
        let mixed = preview_folder(&a, None).unwrap();
        let one_system = preview_folder(&a.join("MD"), None).unwrap();
        assert_eq!(mixed.items, one_system.items);
        assert_eq!(mixed.items[0].path, "Game.md");
        assert_eq!(
            compare(&a.join("MD"), &b.join("Genesis"), &mixed.items, |_| {})
                .unwrap()
                .rows[0]
                .status,
            "matching"
        );
    }

    fn scanned<'a>(root: &'a Path, name: &'a str) -> InventorySide<'a> {
        InventorySide {
            root,
            items: None,
            name,
        }
    }

    fn statuses(comparison: &Comparison) -> Vec<(String, &'static str)> {
        comparison
            .rows
            .iter()
            .map(|row| (format!("{}/{}", row.system, row.path), row.status))
            .collect()
    }

    #[test]
    fn compares_whole_directories_by_system_and_filename_without_writing() {
        let (_guard, a, b) = fixture();
        put(&a, "GB/Both.gb", b"source bytes");
        put(&b, "Game Boy (GB)/Both.gb", b"different bytes");
        put(&a, "GB/Source.gb", b"source");
        put(&b, "Genesis/Destination.md", b"destination");
        put(&a, "PS/Disc.cue", b"FILE \"Track.bin\" BINARY\n");
        put(&a, "PS/Track.bin", b"track");
        put(&a, "Saves/Keep.gb", b"protected");
        let (items, comparison) = compare_inventories(
            scanned(&a, "Source"),
            scanned(&b, "Destination"),
            |_| {},
            &|| Ok(()),
        )
        .unwrap();
        assert_eq!(
            statuses(&comparison),
            [
                ("gb/Both.gb".to_owned(), "matching"),
                ("gb/Source.gb".to_owned(), "only-a"),
                ("megadrive/Destination.md".to_owned(), "only-b"),
                // The track belongs to the cue entry, so it has no row of its own.
                ("psx/Disc.cue".to_owned(), "only-a"),
            ]
        );
        assert_eq!(items.len(), comparison.rows.len());
        assert!(!b.join("GB").exists() && !b.join("PS").exists());

        // The same rows drive a reviewed additive export, dependencies included.
        let destinations = BTreeMap::from([("to-card:psx".to_owned(), "PS".to_owned())]);
        let selections = [1, 3].map(|index| CopySelection {
            index,
            direction: CopyDirection::ToCard,
        });
        let report = copy_missing_with(
            &a,
            &b,
            &items,
            &selections,
            || Ok(()),
            &CopyControl {
                cancelled: &|| false,
                progress: &|_| {},
                destinations: &destinations,
            },
        )
        .unwrap();
        assert_eq!(report.copied, 2, "{:?}", report.issues);
        assert_eq!(fs::read(b.join("Game Boy (GB)/Source.gb")).unwrap(), b"source");
        assert_eq!(fs::read(b.join("PS/Track.bin")).unwrap(), b"track");
        assert_eq!(fs::read(b.join("Game Boy (GB)/Both.gb")).unwrap(), b"different bytes");
        assert_eq!(fs::read(a.join("GB/Source.gb")).unwrap(), b"source");
    }

    #[test]
    fn inventory_comparison_flags_ambiguous_and_broken_entries_and_honors_cancel() {
        let (_guard, a, b) = fixture();
        put(&a, "GB/One/Twice.gb", b"one");
        put(&a, "GB/Two/Twice.gb", b"two");
        put(&a, "PS/Broken.cue", b"FILE \"Missing.bin\" BINARY\n");
        let (_, comparison) = compare_inventories(
            scanned(&a, "Source"),
            scanned(&b, "Destination"),
            |_| {},
            &|| Ok(()),
        )
        .unwrap();
        assert_eq!(
            statuses(&comparison),
            [
                ("gb/One/Twice.gb".to_owned(), "needs-review"),
                ("psx/Broken.cue".to_owned(), "needs-review"),
            ]
        );
        assert!(comparison.rows[0].left_ambiguous);
        assert!(!comparison.rows[1].left_blocked.is_empty());
        assert!(comparison.issues.iter().any(|issue| issue.starts_with("Source: ")));
        let cancelled = compare_inventories(
            scanned(&a, "Source"),
            scanned(&b, "Destination"),
            |_| {},
            &|| Err("Comparison cancelled.".into()),
        );
        assert!(cancelled.err().unwrap().contains("cancelled"));
    }

    #[test]
    fn inventory_comparison_uses_indexed_items_for_one_side() {
        let (_guard, a, b) = fixture();
        put(&a, "GB/Indexed.gb", b"indexed");
        put(&a, "GB/Unindexed.gb", b"unindexed");
        put(&b, "GB/Card.gb", b"card");
        let source = InventorySide {
            root: &a,
            items: Some(vec![ListItem::from_library("GB/Indexed.gb").unwrap()]),
            name: "Library",
        };
        let (_, comparison) =
            compare_inventories(source, scanned(&b, "Destination"), |_| {}, &|| Ok(())).unwrap();
        assert_eq!(
            statuses(&comparison),
            [
                ("gb/Card.gb".to_owned(), "only-b"),
                ("gb/Indexed.gb".to_owned(), "only-a"),
            ]
        );
    }
}
