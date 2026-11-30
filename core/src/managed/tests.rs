use super::*;
fn tempdir() -> std::io::Result<tempfile::TempDir> {
    let parent = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("target/test-fixtures");
    fs::create_dir_all(&parent)?;
    tempfile::tempdir_in(parent)
}
fn mkdir(p: &Path) {
    fs::create_dir_all(p).unwrap();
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
    let dat = t.path().join("reference.dat");
    fs::write(&dat,br#"<datafile><header><name>Synthetic</name><version>1</version></header><game><rom name="Known.gb" size="3" md5="900150983cd24fb0d6963f7d28e17f72"/></game></datafile>"#).unwrap();
    lib.import_dat("gb", &dat, &|| Ok(())).unwrap();
    let plan = lib
        .preview(vec![gb.clone()], false, &|| Ok(()), &|_| {})
        .unwrap();
    assert_eq!(plan.items.len(), 2);
    assert_eq!(plan.bytes, 3);
    assert!(plan.items[1].duplicate);
    assert_eq!(plan.items[0].path, "gb/Known.gb");
    assert_eq!(fs::read_dir(lib.roms()).unwrap().count(), 0);
    let report = lib.execute(&plan, &[0, 1], &|| Ok(()), &|_| {}).unwrap();
    assert_eq!((report.imported, report.duplicates), (1, 1));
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
    assert_eq!(plan.items.len(), 1);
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
    let dat = t.path().join("crc.dat");
    fs::write(
        &dat,
        br#"<datafile><game><rom name="CRC.gb" size="3" crc="352441c2"/></game></datafile>"#,
    )
    .unwrap();
    lib.import_dat("gb", &dat, &|| Ok(())).unwrap();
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
    let rebuilt = Library::rebuild(&binding, &|| Ok(()), &|_| {}).unwrap();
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
    let dat = t.path().join("canonical.dat");
    fs::write(&dat,br#"<datafile><game><rom name="Canonical.gb" size="3" md5="900150983cd24fb0d6963f7d28e17f72"/></game></datafile>"#).unwrap();
    lib.import_dat("gb", &dat, &|| Ok(())).unwrap();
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
