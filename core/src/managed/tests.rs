use super::*;
fn tempdir() -> std::io::Result<tempfile::TempDir> {
    let parent = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("target/test-fixtures");
    fs::create_dir_all(&parent)?;
    tempfile::tempdir_in(parent)
}
/// Build a synthetic bundled-reference database and attach it, as the app does at startup.
fn use_dat(lib: &mut Library, dir: &Path, system: &str, roms: &str) {
    use crate::reference::{build, BuildInput, BuildOptions, BuildSource, Mapping, Reference};
    let out = dir.join(format!("reference-{}.db", uid()));
    let name = format!("Synthetic {system}");
    let mapping = Mapping {
        provider: "Synthetic".into(),
        homepage: String::new(),
        terms: String::new(),
        license: String::new(),
        systems: [(name.clone(), system.to_string())].into(),
    };
    let input = BuildInput {
        source: "synthetic.dat".into(),
        bytes: format!("<datafile><header><name>{name}</name><version>1</version></header>{roms}</datafile>").into_bytes(),
    };
    let options = BuildOptions {
        snapshot: "Synthetic".into(),
        archive: "synthetic".into(),
        archive_sha256: uid(),
        generator: "test".into(),
    };
    build(vec![BuildSource { mapping, options, inputs: vec![Ok(input)] }], &out, &|| Ok(())).unwrap();
    lib.set_reference(Some(Reference::open(&out).unwrap()));
}
fn mkdir(p: &Path) {
    fs::create_dir_all(p).unwrap();
}

#[test]
fn creates_a_named_child_and_imports_from_its_sibling() {
    let t = tempdir().unwrap();
    let parent = t.path();
    let source = parent.join("gb");
    mkdir(&source);
    let original = source.join("Example.gb");
    fs::write(&original, b"synthetic ROM").unwrap();
    fs::write(parent.join("keep.txt"), b"unrelated file").unwrap();

    let drive_root = parent.ancestors().last().unwrap();
    let drive_preview = LibraryCreation::resolve(drive_root, &format!("Library-{}", uid())).unwrap();
    assert_eq!(drive_preview.location.root.parent(), Some(drive_root));

    let creation = LibraryCreation::resolve(parent, "ROMnomicon-Library").unwrap();
    assert_eq!(creation.location.root, parent.join("ROMnomicon-Library"));
    creation.separate_from(&source, "another folder").unwrap();
    assert!(creation.separate_from(parent, "another folder").is_err());
    assert!(!creation.location.root.exists());

    let mut expected = LibraryCreation::resolve(parent, "My Games").unwrap().location;
    expected.volume.push_str("-changed");
    let creation = LibraryCreation::resolve(parent, "My Games").unwrap();
    assert!(creation.create(&expected).err().unwrap().contains("changed"));
    assert!(!expected.root.exists());

    let expected = LibraryCreation::resolve(parent, "My Games").unwrap().location;
    let mut lib = LibraryCreation::resolve(parent, "My Games").unwrap().create(&expected).unwrap();
    for overlap in [parent.to_owned(), lib.binding.root.clone(), lib.roms()] {
        let error = lib.preview(vec![overlap.clone()], false, &|| Ok(()), &|_| {}).err().unwrap();
        assert!(error.contains("overlaps the library"));
        assert!(error.contains(overlap.to_str().unwrap()));
        assert!(error.contains(expected.root.to_str().unwrap()));
    }
    let plan = lib.preview(vec![source.clone()], false, &|| Ok(()), &|_| {}).unwrap();
    let result = lib.execute(&plan, &[0], &|| Ok(()), &|_| {}).unwrap();
    assert_eq!(result.imported, 1);
    assert_eq!(fs::read(&original).unwrap(), b"synthetic ROM");
    assert_eq!(fs::read_dir(&source).unwrap().count(), 1);
    assert_eq!(fs::read(parent.join("keep.txt")).unwrap(), b"unrelated file");

    let binding = lib.binding.clone();
    drop(lib);
    assert_eq!(Library::open(&expected.root, Some(&binding)).unwrap().binding, binding);
    assert!(LibraryCreation::resolve(parent, "My Games").is_err());
}

#[test]
fn rejects_invalid_names_and_preserves_occupied_destinations() {
    let t = tempdir().unwrap();
    let parent = t.path();
    for name in ["", "  ", ".", "..", "sub/folder", r"sub\folder", "game ", "game.", "NUL.txt", "game?"] {
        assert!(LibraryCreation::resolve(parent, name).is_err(), "{name:?}");
    }
    let empty = parent.join("Empty");
    mkdir(&empty);
    let nonempty = parent.join("Occupied");
    mkdir(&nonempty);
    let kept = nonempty.join("keep.txt");
    fs::write(&kept, b"keep me").unwrap();
    fs::write(parent.join("File"), b"already here").unwrap();
    for name in ["Empty", "Occupied", "File"] {
        let error = LibraryCreation::resolve(parent, name).err().unwrap();
        assert!(error.contains("already in use"));
        assert!(error.contains(parent.join(name).to_str().unwrap()));
    }
    assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);
    assert_eq!(fs::read(kept).unwrap(), b"keep me");
    assert_eq!(fs::read(parent.join("File")).unwrap(), b"already here");

    let expected = LibraryCreation::resolve(parent, "Late").unwrap().location;
    let creation = LibraryCreation::resolve(parent, "Late").unwrap();
    mkdir(&expected.root);
    let error = creation.create(&expected).err().unwrap();
    assert!(error.contains("already in use"));
    assert_eq!(fs::read_dir(&expected.root).unwrap().count(), 0);
}

#[test]
fn library_creation_refuses_junctions() {
    let t = tempdir().unwrap();
    let target = t.path().join("Target");
    let junction = t.path().join("Redirect");
    mkdir(&target);
    let output = std::process::Command::new("cmd.exe")
        .args(["/D", "/C", "mklink", "/J"])
        .arg(junction.to_str().unwrap().replace('/', "\\"))
        .arg(target.to_str().unwrap().replace('/', "\\"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(LibraryCreation::resolve(&junction, "Library").is_err());
    assert!(LibraryCreation::resolve(t.path(), "Redirect").err().unwrap().contains("already in use"));
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
}

#[test]
fn reviewed_import_preserves_sources_and_resolves_lists_after_rename() {
    let t = tempdir().unwrap();
    let root = t.path().join("managed");
    mkdir(&root);
    let mut lib = Library::create(&root).unwrap();
    let gb = t.path().join("source/gb");
    mkdir(&gb);
    fs::write(gb.join("original.gb"), b"abc").unwrap();
    fs::write(gb.join("second.gb"), b"abc").unwrap();
    use_dat(&mut lib, t.path(), "gb", r#"<game><rom name="Known.gb" size="3" md5="900150983cd24fb0d6963f7d28e17f72"/></game>"#);
    let events = std::cell::RefCell::new(Vec::new());
    let plan = lib
        .preview(vec![gb.clone()], false, &|| Ok(()), &|p| events.borrow_mut().push(p.clone()))
        .unwrap();
    let hashing: Vec<_> = events.borrow().iter().filter(|p| p.phase == "hash").cloned().collect();
    assert_eq!((hashing.len(), hashing[0].items_total, hashing[0].bytes_total), (2, 2, 6));
    assert_eq!((hashing[1].items_done, hashing[1].bytes_done), (1, 3));
    assert!(events.borrow().iter().any(|p| p.phase == "discover"));
    assert_eq!(plan.items.len(), 2);
    assert_eq!(plan.datasets.get("gb").map(String::as_str), Some("Synthetic 1"));
    assert!(!plan.datasets.contains_key("gbc"));
    assert_eq!(plan.bytes, 3);
    assert!(plan.items[1].duplicate);
    assert_eq!(plan.items[0].path, "gb/Known.gb");
    assert_eq!(fs::read_dir(lib.roms()).unwrap().count(), 0);
    let events = std::cell::RefCell::new(Vec::new());
    let report = lib
        .execute(&plan, &[0, 1], &|| Ok(()), &|p| events.borrow_mut().push(p.clone()))
        .unwrap();
    assert_eq!((report.imported, report.duplicates), (1, 1));
    let last = events.borrow().last().cloned().unwrap();
    assert_eq!((last.phase, last.items_done, last.items_total, last.bytes_total), ("import", 1, 2, 6));
    let rec = lib.records().unwrap().pop().unwrap();
    assert_eq!(rec.sources.len(), 2);
    let p = Profile {
        schema_version: 2,
        id: uid(),
        name: "Example".into(),
        artwork_type: None,
        entries: vec![],
        items: vec![ListItem::from_library(&rec.path).unwrap()],
    };
    lib.save_list(&p).unwrap();
    fs::rename(
        lib.roms().join("gb/Known.gb"),
        lib.roms().join("gb/Renamed.gb"),
    )
    .unwrap();
    lib.scan_changes(true, false, &|| Ok(()), &|_| {}).unwrap();
    assert_eq!(lib.records().unwrap()[0].id, rec.id);
    assert_eq!(lib.lists().unwrap()[0].items[0].path, "Renamed.gb");
    let snapshot = lib.backup().unwrap();
    assert!(snapshot.is_file());
    let repeat = lib
        .preview(vec![gb.clone()], false, &|| Ok(()), &|_| {})
        .unwrap();
    assert_eq!(repeat.bytes, 0);
    assert_eq!(fs::read(gb.join("original.gb")).unwrap(), b"abc");
}
#[test]
fn preserves_disc_graph_and_rejects_stale_source_or_destination() {
    let t = tempdir().unwrap();
    let root = t.path().join("managed");
    mkdir(&root);
    let mut lib = Library::create(&root).unwrap();
    let ps = t.path().join("source/psx");
    mkdir(&ps);
    fs::write(ps.join("disc.cue"), b"FILE \"track.bin\" BINARY\n").unwrap();
    fs::write(ps.join("track.bin"), b"track").unwrap();
    fs::write(ps.join("game.m3u"), b"disc.cue\n").unwrap();
    let plan = lib
        .preview(vec![ps.clone()], false, &|| Ok(()), &|_| {})
        .unwrap();
    assert_eq!(plan.items.len(), 1, "{:?} {:?}", plan.issues, plan.unmapped);
    assert_eq!(plan.items[0].parts.len(), 3);
    fs::write(ps.join("track.bin"), b"new").unwrap();
    assert!(lib.execute(&plan, &[0], &|| Ok(()), &|_| {}).is_err());
    assert!(!lib.roms().join("psx/game.m3u").exists());
    let plan = lib
        .preview(vec![ps.clone()], false, &|| Ok(()), &|_| {})
        .unwrap();
    lib.execute(&plan, &[0], &|| Ok(()), &|_| {}).unwrap();
    fs::write(ps.join("track.bin"), b"different track").unwrap();
    let plan = lib.preview(vec![ps], false, &|| Ok(()), &|_| {}).unwrap();
    assert!(plan.items[0].path.starts_with("psx/set-"));
    lib.execute(&plan, &[0], &|| Ok(()), &|_| {}).unwrap();
    assert_eq!(lib.records().unwrap().len(), 2);
    assert_eq!(fs::read(lib.roms().join("psx/track.bin")).unwrap(), b"new");
}
#[test]
fn handles_collision_without_renaming_existing_files() {
    let t = tempdir().unwrap();
    let root = t.path().join("managed");
    mkdir(&root);
    let mut lib = Library::create(&root).unwrap();
    let dirs = [t.path().join("a/gb"), t.path().join("b/gb")];
    for (i, d) in dirs.iter().enumerate() {
        mkdir(d);
        fs::write(d.join("a.gb"), [i as u8]).unwrap();
    }
    let plan = lib
        .preview(dirs.to_vec(), false, &|| Ok(()), &|_| {})
        .unwrap();
    assert_eq!(plan.items[0].path, "gb/a.gb");
    assert_eq!(
        plan.items[1].path,
        format!("gb/a-{}.gb", &plan.items[1].parts[0].hashes.sha256[..8])
    );
    mkdir(&lib.roms().join("gb"));
    fs::write(lib.roms().join("gb/a.gb"), [8]).unwrap();
    assert!(lib.execute(&plan, &[0], &|| Ok(()), &|_| {}).is_err());
    assert_eq!(fs::read(lib.roms().join("gb/a.gb")).unwrap(), [8]);
}

#[test]
fn recovers_verified_publication_and_never_deletes_unowned_staging() {
    let t = tempdir().unwrap();
    let root = t.path().join("managed");
    mkdir(&root);
    let mut lib = Library::create(&root).unwrap();
    let gb = t.path().join("gb");
    mkdir(&gb);
    fs::write(gb.join("Game.gb"), b"recover me").unwrap();
    let plan = lib.preview(vec![gb], false, &|| Ok(()), &|_| {}).unwrap();
    // Stop on the first integrity read after durable publication, before indexing.
    let target = lib.roms().join("gb/Game.gb");
    assert!(lib
        .execute(
            &plan,
            &[0],
            &|| if target.exists() {
                Err("Injected interruption".into())
            } else {
                Ok(())
            },
            &|_| {}
        )
        .is_err());
    assert!(target.exists());
    assert!(lib.records().unwrap().is_empty());
    drop(lib);
    let user_file = root.join(".romnomicon/staging/unrelated.txt");
    fs::write(&user_file, b"keep").unwrap();
    let mut reopened = Library::open(&root, None).unwrap();
    assert!(reopened.recover(&|| Ok(())).unwrap().is_empty());
    assert_eq!(reopened.records().unwrap().len(), 1);
    assert_eq!(fs::read(user_file).unwrap(), b"keep");
    assert!(reopened.recover(&|| Ok(())).unwrap().is_empty());
}
#[test]
fn a_reported_item_failure_does_not_leave_an_interrupted_import() {
    let t = tempdir().unwrap();
    let root = t.path().join("managed");
    mkdir(&root);
    let mut lib = Library::create(&root).unwrap();
    let gb = t.path().join("gb");
    mkdir(&gb);
    fs::write(gb.join("Kept.gb"), b"kept").unwrap();
    fs::write(gb.join("Gone.gb"), b"gone").unwrap();
    let plan = lib.preview(vec![gb.clone()], false, &|| Ok(()), &|_| {}).unwrap();
    fs::remove_file(gb.join("Gone.gb")).unwrap();
    let all = (0..plan.items.len()).collect::<Vec<_>>();
    let result = lib.execute(&plan, &all, &|| Ok(()), &|_| {}).unwrap();
    assert_eq!((result.imported, result.issues.len()), (1, 1));
    // The missing source can never be retried and nothing of it was published.
    assert!(lib.recover(&|| Ok(())).unwrap().is_empty());
}
#[test]
fn interrupted_stage_can_be_retried_and_writer_is_exclusive() {
    let t = tempdir().unwrap();
    let root = t.path().join("managed");
    mkdir(&root);
    let mut lib = Library::create(&root).unwrap();
    let gb = t.path().join("gb");
    mkdir(&gb);
    fs::write(gb.join("Game.gb"), vec![7; 300_000]).unwrap();
    let other = Library::open(&root, Some(&lib.binding)).unwrap();
    let guard = lib.writer().unwrap();
    assert!(other.writer().is_err());
    drop(guard);
    drop(other);
    let plan = lib
        .preview(vec![gb.clone()], false, &|| Ok(()), &|_| {})
        .unwrap();
    let stage = root.join(".romnomicon/staging");
    let result = lib.execute(
        &plan,
        &[0],
        &|| {
            if fs::read_dir(&stage).unwrap().next().is_some() {
                Err("Injected disk-full write failure".into())
            } else {
                Ok(())
            }
        },
        &|_| {},
    );
    assert!(result.is_err());
    assert_eq!(fs::read_dir(stage).unwrap().count(), 0);
    assert_eq!(lib.recover(&|| Ok(())).unwrap(), vec![gb.clone()]);
    let retry = lib.preview(vec![gb], false, &|| Ok(()), &|_| {}).unwrap();
    lib.execute(&retry, &[0], &|| Ok(()), &|_| {}).unwrap();
    assert!(lib.recover(&|| Ok(())).unwrap().is_empty());
}
#[test]
fn rejects_foreign_roots_and_stale_dat_approvals_and_rebuilds_missing_database() {
    let t = tempdir().unwrap();
    let root = t.path().join("managed");
    mkdir(&root);
    let foreign = t.path().join("foreign");
    mkdir(&foreign);
    fs::write(foreign.join("keep"), b"keep").unwrap();
    assert!(Library::create(&foreign).is_err());
    let mut lib = Library::create(&root).unwrap();
    assert!(lib
        .preview(vec![root.clone()], false, &|| Ok(()), &|_| {})
        .is_err());
    let gb = t.path().join("gb");
    mkdir(&gb);
    fs::write(gb.join("Unknown.gb"), b"abc").unwrap();
    fs::write(gb.join("archive.zip"), b"abc").unwrap();
    let plan = lib
        .preview(vec![gb.clone()], false, &|| Ok(()), &|_| {})
        .unwrap();
    assert!(plan.issues.iter().any(|i| i.contains("reference data is unavailable")));
    use_dat(&mut lib, t.path(), "gb", r#"<game><rom name="CRC.gb" size="3" crc="352441c2"/></game>"#);
    assert!(lib.execute(&plan, &[0], &|| Ok(()), &|_| {}).is_err());
    let plan = lib.preview(vec![gb], false, &|| Ok(()), &|_| {}).unwrap();
    assert!(plan.items.iter().any(|i| i.status == "ambiguous"));
    assert!(plan
        .items
        .iter()
        .any(|i| i.status == "unsupported identification"));
    lib.execute(&plan, &[0, 1], &|| Ok(()), &|_| {}).unwrap();
    let binding = lib.binding.clone();
    drop(lib);
    fs::rename(
        root.join(".romnomicon/library.db"),
        root.join(".romnomicon/old.db"),
    )
    .unwrap();
    assert!(Library::open(&root, Some(&binding)).is_err());
    let rebuilt = Library::rebuild(&binding, None, &|| Ok(()), &|_| {}).unwrap();
    assert_eq!(rebuilt.records().unwrap().len(), 2);
    drop(rebuilt);
    assert_eq!(
        Library::open(&root, Some(&binding))
            .unwrap()
            .records()
            .unwrap()
            .len(),
        2
    );
    assert!(root.join(".romnomicon/old.db").is_file());
}
#[test]
fn source_artwork_binds_to_entry_before_naming_and_stays_intact() {
    let t = tempdir().unwrap();
    let root = t.path().join("managed");
    mkdir(&root);
    let mut lib = Library::create(&root).unwrap();
    let gb = t.path().join("gb");
    mkdir(&gb.join("Imgs"));
    fs::write(gb.join("Original.gb"), b"abc").unwrap();
    let art = gb.join("Imgs/Original.png");
    image::RgbImage::new(2, 2).save(&art).unwrap();
    let bytes = fs::read(&art).unwrap();
    use_dat(&mut lib, t.path(), "gb", r#"<game><rom name="Canonical.gb" size="3" md5="900150983cd24fb0d6963f7d28e17f72"/></game>"#);
    let plan = lib
        .preview(vec![gb.clone()], true, &|| Ok(()), &|_| {})
        .unwrap();
    assert_eq!(plan.items[0].artwork.len(), 1);
    let report = lib.execute(&plan, &[0], &|| Ok(()), &|_| {}).unwrap();
    assert!(report.issues.is_empty(), "{:?}", report.issues);
    let record = lib.records().unwrap().pop().unwrap();
    let store = art_library::ArtLibrary::managed(
        &root,
        [(record.path.clone(), record.id)].into_iter().collect(),
    );
    assert!(store.has("gb/Canonical.gb", ArtworkKind::BoxArt));
    assert_eq!(fs::read(&art).unwrap(), bytes);
    let second = lib.preview(vec![gb], true, &|| Ok(()), &|_| {}).unwrap();
    assert!(!lib
        .execute(&second, &[0], &|| Ok(()), &|_| {})
        .unwrap()
        .issues
        .is_empty());
}
#[test]
fn deletes_only_the_confirmed_library_and_keeps_sources() {
    let t = tempdir().unwrap();
    let root = t.path().join("managed");
    mkdir(&root);
    let mut lib = Library::create(&root).unwrap();
    let gb = t.path().join("gb");
    mkdir(&gb);
    fs::write(gb.join("Game.gb"), b"keep my source").unwrap();
    let plan = lib.preview(vec![gb.clone()], false, &|| Ok(()), &|_| {}).unwrap();
    lib.execute(&plan, &[0], &|| Ok(()), &|_| {}).unwrap();
    let binding = lib.binding.clone();
    drop(lib);
    fs::write(root.join("notes.txt"), b"user file").unwrap();

    let preview = Library::delete_preview(&binding).unwrap();
    assert_eq!(preview.rom_files, 1);
    assert!(preview.metadata_files >= 2);
    assert_eq!(preview.kept, vec!["notes.txt"]);
    // Any change after the preview invalidates the confirmation and deletes nothing.
    fs::write(root.join("Roms/gb/Extra.gb"), b"new").unwrap();
    assert!(Library::delete(&binding, &preview.token, &|| Ok(())).is_err());
    assert!(root.join("Roms/gb/Game.gb").is_file());
    let foreign = Binding { id: uid(), ..binding.clone() };
    assert!(Library::delete_preview(&foreign).is_err());

    let preview = Library::delete_preview(&binding).unwrap();
    assert_eq!(preview.rom_files, 2);
    Library::delete(&binding, &preview.token, &|| Ok(())).unwrap();
    assert!(!root.join("Roms").exists() && !root.join(".romnomicon").exists());
    assert_eq!(fs::read(root.join("notes.txt")).unwrap(), b"user file");
    assert_eq!(fs::read(gb.join("Game.gb")).unwrap(), b"keep my source");
    assert!(Library::open(&root, Some(&binding)).is_err());

    // Without unrelated files the emptied library folder is removed too.
    let other = t.path().join("other");
    mkdir(&other);
    let b = Library::create(&other).unwrap().binding.clone();
    let p = Library::delete_preview(&b).unwrap();
    Library::delete(&b, &p.token, &|| Ok(())).unwrap();
    assert!(!other.exists());
}
#[test]
fn detects_systems_from_files_not_folder_names() {
    let t = tempdir().unwrap();
    let root = t.path().join("managed");
    mkdir(&root);
    let mut lib = Library::create(&root).unwrap();
    let src = t.path().join("mixed");
    let put = |rel: &str, bytes: &[u8]| {
        let path = src.join(rel);
        mkdir(path.parent().unwrap());
        fs::write(path, bytes).unwrap();
    };
    let mut genesis = vec![0u8; 0x400];
    genesis[0x100..0x10F].copy_from_slice(b"SEGA MEGA DRIVE");
    let mut master = vec![0u8; 0x8000];
    master[0x7FF0..0x7FF8].copy_from_slice(b"TMR SEGA");
    master[0x7FFF] = 0x4C; // export SMS region
    let mut disc = vec![0u8; 0x9400];
    disc[0x9320..0x932B].copy_from_slice(b"PLAYSTATION");
    put("Tetris.gb", b"loose game boy");
    put("misc/Sonic.bin", &genesis);
    put("loose/deep/Alex.bin", &master);
    put("discs/Saga/Saga.cue", b"FILE \"Saga.bin\" BINARY\n");
    put("discs/Saga/Saga.bin", &disc);
    put("misc/Pitfall.bin", b"atari cart");
    put("atari2600/Plain.bin", b"plain bytes");
    put("unknown/Thing.bin", b"no clue");
    // 'atari cart' md5 identifies Pitfall for the Atari 2600 only.
    let md5 = format!("{:x}", md5::Md5::digest(b"atari cart"));
    use_dat(&mut lib, t.path(), "atari2600", &format!(r#"<game><rom name="Pitfall (USA).bin" size="10" md5="{md5}"/></game>"#));
    let plan = lib.preview(vec![src.clone()], false, &|| Ok(()), &|_| {}).unwrap();
    let found: BTreeMap<_, _> = plan
        .items
        .iter()
        .map(|i| (i.path.as_str(), (i.system.as_str(), i.detected.as_str())))
        .collect();
    assert_eq!(found.get("gb/Tetris.gb"), Some(&("gb", "file type")), "{found:?}");
    assert_eq!(found.get("megadrive/Sonic.bin"), Some(&("megadrive", "file header")));
    assert_eq!(found.get("sms/Alex.bin"), Some(&("sms", "file header")));
    assert_eq!(found.get("psx/Saga/Saga.cue"), Some(&("psx", "file header")));
    assert_eq!(found.get("atari2600/Pitfall (USA).bin"), Some(&("atari2600", "reference match")));
    assert_eq!(found.get("atari2600/Plain.bin"), Some(&("atari2600", "folder name")));
    assert_eq!(plan.items.len(), 6, "{found:?}");
    assert_eq!(plan.unmapped, vec!["unknown"]);
    assert!(plan.issues.iter().any(|i| i == "Unknown system: unknown/Thing.bin"));
    // The disc set keeps its folder so the descriptor still finds its track.
    let saga = plan.items.iter().find(|i| i.system == "psx").unwrap();
    assert_eq!(saga.parts.iter().map(|p| p.path.as_str()).collect::<Vec<_>>(), ["psx/Saga/Saga.bin", "psx/Saga/Saga.cue"]);
    let all: Vec<usize> = (0..plan.items.len()).collect();
    lib.execute(&plan, &all, &|| Ok(()), &|_| {}).unwrap();
    assert!(lib.roms().join("psx/Saga/Saga.bin").is_file());
    assert!(lib.roms().join("megadrive/Sonic.bin").is_file());
}
#[test]
fn explains_exclusions_and_reports_unzipped_arcade_sets_once() {
    let t = tempdir().unwrap();
    let root = t.path().join("managed");
    mkdir(&root);
    let lib = Library::create(&root).unwrap();
    let src = t.path().join("roms");
    let put = |rel: &str, bytes: &[u8]| {
        let path = src.join(rel);
        mkdir(path.parent().unwrap());
        fs::write(path, bytes).unwrap();
    };
    // An unzipped merged set: chip files with known and unknown extensions, a clone folder and a readme.
    put("mame-libretro/galaga/gg1_1b.3p", b"chip");
    put("mame-libretro/galaga/galaga84/1c.bin", b"chip");
    put("mame-libretro/galaga/readme.txt", b"notes");
    put("mame-libretro/pacman/pacman.5e", b"chip");
    put("mame-libretro/loose.bin", b"chip");
    // Beside the sets, not part of any: stays silent.
    put("mame-libretro/notes.txt", b"notes");
    put("mame-libretro/Imgs/galaga.png", b"image");
    put("psx/Game/Game (Disc 1).7z", b"archive");
    put("megadrive/README.md", b"# Notes
");
    let plan = lib.preview(vec![src.clone()], false, &|| Ok(()), &|_| {}).unwrap();
    let excluded: Vec<&str> = plan.issues.iter().map(String::as_str).filter(|i| i.starts_with("Excluded")).collect();
    assert_eq!(
        excluded,
        [
            "Excluded: mame-libretro/galaga/ — an unzipped Arcade set (2 files). Arcade games must be one .zip or .7z per game, named after the set, such as galaga.zip.",
            "Excluded: mame-libretro/loose.bin — Arcade games must be zipped sets (.zip or .7z), not loose files.",
            "Excluded: mame-libretro/pacman/ — an unzipped Arcade set (1 file). Arcade games must be one .zip or .7z per game, named after the set, such as pacman.zip.",
            "Excluded: megadrive/README.md — a text file, not a Mega Drive ROM.",
            "Excluded: psx/Game/Game (Disc 1).7z — PlayStation (from the folder name) doesn't use .7z files; .7z is used by Arcade and Neo Geo.",
        ],
        "{:?}",
        plan.issues
    );
    assert!(plan.items.is_empty(), "{:?}", plan.items.iter().map(|i| &i.path).collect::<Vec<_>>());

    // Choosing the arcade folder itself as the source names sets from its top level.
    let plan = lib.preview(vec![src.join("mame-libretro")], false, &|| Ok(()), &|_| {}).unwrap();
    assert!(plan.issues.iter().any(|i| i.starts_with("Excluded: galaga/ — an unzipped Arcade set (2 files).")), "{:?}", plan.issues);
}
#[test]
fn identifies_nes_by_content_after_a_differing_ines_header() {
    let t = tempdir().unwrap();
    let root = t.path().join("managed");
    mkdir(&root);
    let mut lib = Library::create(&root).unwrap();
    let nes = t.path().join("source/nes");
    mkdir(&nes);
    let body = b"0123456789abcdef".repeat(2);
    let mut headered = b"NES\x1a\x02\x01".to_vec();
    headered.resize(16, 0);
    headered.extend_from_slice(&body);
    fs::write(nes.join("old dump.nes"), &headered).unwrap();
    // The same bytes without the magic are not treated as headered.
    let mut plain = vec![0u8; 16];
    plain.extend_from_slice(&body);
    fs::write(nes.join("no magic.nes"), &plain).unwrap();
    use_dat(&mut lib, t.path(), "nes", r#"<game><rom name="Known (USA).unh" size="32" crc="7759b50e" md5="8516ac99dc60603295de7bdb6a153530" sha1="b1775a785f09a6ebaf2dc33d6eaeb98974d9cdb8"/></game>"#);
    let plan = lib.preview(vec![nes.clone()], false, &|| Ok(()), &|_| {}).unwrap();
    let item = |name: &str| plan.items.iter().find(|i| i.source.ends_with(name)).unwrap();
    let known = item("old dump.nes");
    assert_eq!((known.status.as_str(), known.path.as_str()), ("identified", "nes/Known (USA).nes"));
    assert_eq!(item("no magic.nes").status, "unidentified");
    let index = plan.items.iter().position(|i| i.path == "nes/Known (USA).nes").unwrap();
    lib.execute(&plan, &[index], &|| Ok(()), &|_| {}).unwrap();
    assert_eq!(fs::read(lib.roms().join("nes/Known (USA).nes")).unwrap(), headered, "header is preserved");
    assert_eq!(fs::read(nes.join("old dump.nes")).unwrap(), headered);
    let rec = lib.records().unwrap().pop().unwrap();
    assert_eq!(rec.status, "identified");
    assert!(rec.evidence.contains("\"headerless\":{"));
}
#[test]
fn identifies_disc_sets_by_every_track_and_ignores_cue_sheets() {
    use md5::{Digest, Md5};
    let t = tempdir().unwrap();
    let root = t.path().join("managed");
    mkdir(&root);
    let mut lib = Library::create(&root).unwrap();
    let psx = t.path().join("source/psx");
    let (data, audio, rev1) = (b"data track".to_vec(), b"audio track".to_vec(), b"data track rev 1".to_vec());
    let rom = |name: &str, bytes: &[u8]| format!(r#"<rom name="{name}" size="{}" md5="{:x}"/>"#, bytes.len(), Md5::digest(bytes));
    let cue_rom = r#"<rom name="x.cue" size="1" md5="00000000000000000000000000000000"/>"#;
    use_dat(&mut lib, t.path(), "psx", &(format!(
        r#"<game name="Game (USA)">{cue_rom}{}{}</game><game name="Game (USA) (Rev 1)">{cue_rom}{}{}</game>"#,
        rom("Game (USA) (Track 1).bin", &data), rom("Game (USA) (Track 2).bin", &audio),
        rom("Game (USA) (Rev 1) (Track 1).bin", &rev1), rom("Game (USA) (Rev 1) (Track 2).bin", &audio))
        + &format!(r#"<game name="Duo (Disc 1)">{cue_rom}{}{}</game><game name="Duo (Disc 2)">{cue_rom}{}{}</game>"#,
            rom("Duo (Disc 1) (Track 1).bin", b"disc one"), rom("Duo (Disc 1) (Track 2).bin", b"shared audio"),
            rom("Duo (Disc 2) (Track 1).bin", b"disc two"), rom("Duo (Disc 2) (Track 2).bin", b"shared audio"))));
    let write_set = |folder: &str, tracks: &[(&str, &[u8])]| {
        let dir = psx.join(folder);
        mkdir(&dir);
        let mut cue = String::new();
        for (name, bytes) in tracks {
            fs::write(dir.join(name), bytes).unwrap();
            cue.push_str(&format!("FILE \"{name}\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n"));
        }
        fs::write(dir.join(format!("{folder}.cue")), cue).unwrap();
    };
    // A regenerated cue sheet and different filenames still match by track content.
    write_set("My Game", &[("t1.bin", &data), ("t2.bin", &audio)]);
    // Rev 1 shares the audio track; only its data track tells the two apart.
    write_set("Other", &[("a.bin", &rev1), ("b.bin", &audio)]);
    // A set missing a track is only a possible match.
    write_set("Partial", &[("only.bin", &rev1)]);
    fs::write(psx.join("Broken.chd"), b"not a chd").unwrap();
    // Two discs of one set share an identical audio track.
    write_set("Duo 1", &[("d1.bin", b"disc one"), ("d1a.bin", b"shared audio")]);
    write_set("Duo 2", &[("d2.bin", b"disc two"), ("d2a.bin", b"shared audio")]);
    let duo = psx.join("Duo");
    mkdir(&duo);
    for n in ["1", "2"] {
        for f in fs::read_dir(psx.join(format!("Duo {n}"))).unwrap() {
            let f = f.unwrap().path();
            fs::rename(&f, duo.join(f.file_name().unwrap())).unwrap();
        }
        fs::remove_dir(psx.join(format!("Duo {n}"))).unwrap();
    }
    fs::write(duo.join("Duo.m3u"), "Duo 1.cue
Duo 2.cue
").unwrap();
    let plan = lib.preview(vec![psx.clone()], false, &|| Ok(()), &|_| {}).unwrap();
    let status = |end: &str| plan.items.iter().find(|i| i.path.ends_with(end)).map(|i| i.status.clone()).unwrap();
    assert_eq!(status("My Game.cue"), "identified");
    assert_eq!(status("Other.cue"), "identified");
    assert_eq!(status("Partial.cue"), "ambiguous");
    assert_eq!(status("Broken.chd"), "unidentified");
    assert_eq!(status("Duo.m3u"), "identified");
    assert!(plan.items.iter().any(|i| i.path.ends_with("My Game/t1.bin") || i.parts.iter().any(|p| p.path.ends_with("t1.bin"))), "files keep their names");
    let all: Vec<usize> = (0..plan.items.len()).collect();
    lib.execute(&plan, &all, &|| Ok(()), &|_| {}).unwrap();
    let records = lib.records().unwrap();
    let mine = records.iter().find(|r| r.path.ends_with("My Game.cue")).unwrap();
    assert!(mine.evidence.contains("\"Game (USA)\"") && mine.evidence.contains("disc-v1"));
    let other = records.iter().find(|r| r.path.ends_with("Other.cue")).unwrap();
    assert!(other.evidence.contains("\"Game (USA) (Rev 1)\""));
    assert!(records.iter().find(|r| r.path.ends_with("Broken.chd")).unwrap().evidence.contains("problem\":\"Broken.chd"));
}
/// Developer dry run against real sources (read-only; the scratch library is disposable):
/// `ROMNOMICON_SOURCE=D:\ROMS\psx cargo test --release -p rom-curator-core real_source_preview -- --ignored --nocapture`
#[test]
#[ignore]
fn real_source_preview() {
    let source = PathBuf::from(std::env::var("ROMNOMICON_SOURCE").expect("set ROMNOMICON_SOURCE"));
    let t = tempdir().unwrap();
    let scratch = t.path().to_path_buf();
    let root = scratch.join("library");
    mkdir(&root);
    let mut lib = Library::create(&root).unwrap();
    let bundled = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../reference/rom-reference.sqlite.gz")).unwrap();
    let db = crate::reference::install(&bundled, &scratch.join("reference")).unwrap();
    lib.set_reference(Some(crate::reference::Reference::open(&db).unwrap()));
    let plan = lib.preview(vec![source], false, &|| Ok(()), &|_| {}).unwrap();
    for i in &plan.items {
        println!("{:<12} {:<11} {}", i.status, i.system, i.path);
    }
    for issue in &plan.issues {
        println!("issue: {issue}");
    }
}

#[test]
fn list_states_distinguish_archived_lists_from_missing_ones() {
    let t = tempdir().unwrap();
    let root = t.path().join("managed");
    mkdir(&root);
    let mut lib = Library::create(&root).unwrap();
    let keep = Profile {
        schema_version: 2,
        id: uid(),
        name: "Keep".into(),
        artwork_type: None,
        entries: vec![],
        items: vec![],
    };
    let archived = Profile { id: uid(), name: "Old".into(), ..keep.clone() };
    lib.save_list(&keep).unwrap();
    lib.save_list(&archived).unwrap();
    lib.archive_list(&archived.id).unwrap();
    let states = lib.list_states().unwrap();
    assert_eq!(states[&keep.id], ListState { name: "Keep".into(), archived: false });
    assert_eq!(states[&archived.id], ListState { name: "Old".into(), archived: true });
    assert!(!states.contains_key("missing"));
    assert_eq!(lib.lists().unwrap().len(), 1);
}

#[test]
fn the_saves_catalog_survives_index_rebuild_and_library_deletion() {
    use crate::gamers::{self, GamerDraft, StoreState};
    let t = tempdir().unwrap();
    let root = t.path().join("managed");
    mkdir(&root);
    let lib = Library::create(&root).unwrap();
    let binding = lib.binding.clone();
    let draft = GamerDraft { name: "Riley".into(), color: None, avatar: None };
    let (_, riley) = {
        let _writer = lib.writer().unwrap();
        gamers::create_gamer(&root, &binding.id, &draft).unwrap()
    };
    drop(lib);
    let catalog = fs::read(root.join("Saves/catalog.json")).unwrap();

    let rebuilt = Library::rebuild(&binding, None, &|| Ok(()), &|_| {}).unwrap();
    assert_eq!(rebuilt.binding.id, binding.id);
    drop(rebuilt);
    assert_eq!(fs::read(root.join("Saves/catalog.json")).unwrap(), catalog);
    let status = gamers::status(&root, &binding.id).unwrap();
    assert_eq!(status.state, StoreState::Ready);
    assert_eq!(status.gamers[0].id, riley);

    // Deleting the library removes only Roms and .romnomicon; Saves is kept and listed.
    let preview = Library::delete_preview(&binding).unwrap();
    assert_eq!(preview.kept, vec!["Saves"]);
    Library::delete(&binding, &preview.token, &|| Ok(())).unwrap();
    assert_eq!(fs::read(root.join("Saves/catalog.json")).unwrap(), catalog);

    // A new library never silently adopts the old store; it must be reattached.
    let next = t.path().join("next");
    mkdir(&next);
    let lib = Library::create(&next).unwrap();
    fs::create_dir(next.join("Saves")).unwrap();
    fs::copy(root.join("Saves/catalog.json"), next.join("Saves/catalog.json")).unwrap();
    let foreign = gamers::status(&next, &lib.binding.id).unwrap();
    assert_eq!(foreign.state, StoreState::ForeignLibrary);
    assert!(foreign.gamers.is_empty());
    let _writer = lib.writer().unwrap();
    let preview = gamers::reattach_preview(&next, &lib.binding.id).unwrap();
    let reattached = gamers::reattach(&next, &lib.binding.id, &preview.token).unwrap();
    assert_eq!(reattached.gamers[0].id, riley);
    assert_eq!(reattached.previous_library_ids, vec![binding.id.clone()]);
}
