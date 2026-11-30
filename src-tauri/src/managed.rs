use super::*;
use rom_curator_core::managed::{Binding, ImportPlan, ImportResult, Library, Record};

#[derive(Default)]
pub struct Jobs {
    plan: Mutex<Option<ImportPlan>>,
    cancelled: AtomicBool,
}
#[derive(Serialize)]
pub struct LibraryStatus {
    recoverable: bool,
    retry: Vec<PathBuf>,
    binding: Option<Binding>,
    records: Vec<Record>,
    online: bool,
    message: String,
    scanned: u64,
}
pub fn active(settings: &Settings) -> Outcome<Library> {
    let b = settings
        .managed
        .as_ref()
        .ok_or("Create or open a managed library first.")?;
    let lib = Library::open(&b.root, Some(b))?;
    if settings.left != Some(lib.roms()) {
        return Err("Managed ROM location changed. Open the library again.".into());
    }
    Ok(lib)
}
pub fn card_library(settings: &Settings, identity: &str) -> Outcome<Library> {
    let lib = active(settings)?;
    if lib.binding.volume == identity {
        return Err("Select a card separate from the managed library volume.".into());
    }
    Ok(lib)
}
fn cache_path(state: &State, b: &Binding) -> Outcome<PathBuf> {
    let id = Uuid::parse_str(&b.id).map_err(describe)?;
    Ok(state.path.with_file_name(format!("library-{id}.json")))
}
fn refresh(state: &State, lib: &Library) -> Outcome<Vec<Record>> {
    let records = lib.records()?;
    let profiles = lib.lists()?;
    let scanned = lib.last_scan()?;
    let path = cache_path(state, &lib.binding)?;
    let temp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let bytes = serde_json::to_vec(&records).map_err(describe)?;
    if fs::read(&path).ok().as_ref() != Some(&bytes) {
        let mut out = fs::File::create_new(&temp).map_err(describe)?;
        out.write_all(&bytes)
            .and_then(|_| out.sync_all())
            .map_err(describe)?;
        drop(out);
        fs::rename(temp, path).map_err(describe)?;
    }
    state.update(|s| {
        s.left = Some(lib.roms());
        s.managed = Some(lib.binding.clone());
        s.profiles = profiles;
        s.scanned = scanned;
        Ok(())
    })?;
    Ok(records)
}
#[tauri::command]
pub fn library_status(state: tauri::State<'_, State>) -> Outcome<LibraryStatus> {
    let s = state.snapshot()?;
    let mut retry = Vec::new();
    let (online, message, records) = match active(&s) {
        Ok(mut lib) => {
            let _exclusive = state
                .card_access
                .try_write()
                .map_err(|_| "Finish active library jobs first.")?;
            retry = lib.recover(&|| Ok(()))?;
            let records = refresh(&state, &lib)?;
            (
                true,
                if retry.is_empty() {
                    "Online".into()
                } else {
                    "Interrupted import. Review remaining source files to retry.".into()
                },
                records,
            )
        }
        Err(e) => {
            let records = if let Some(b) = &s.managed {
                match fs::read(cache_path(&state, b)?) {
                    Ok(bytes) => serde_json::from_slice(&bytes).map_err(describe)?,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => vec![],
                    Err(error) => return Err(describe(error)),
                }
            } else {
                vec![]
            };
            (false, e, records)
        }
    };
    let s = state.snapshot()?;
    let recoverable = s.managed.as_ref().is_some_and(Library::volume_present);
    Ok(LibraryStatus {
        recoverable,
        retry,
        binding: s.managed,
        records,
        online,
        message,
        scanned: s.scanned,
    })
}
#[tauri::command]
pub fn activate_library(
    state: tauri::State<'_, State>,
    jobs: tauri::State<'_, Jobs>,
    folder: PathBuf,
    create: bool,
) -> Outcome<()> {
    let _exclusive = state
        .card_access
        .try_write()
        .map_err(|_| "Finish active jobs first.")?;
    let exe = std::env::current_exe().map_err(describe)?;
    core::managed::separate(&folder, exe.parent().ok_or("Missing installation folder")?)?;
    core::managed::separate(&folder, state.path.parent().ok_or("Missing app data")?)?;
    if let Some(bios) = state.snapshot()?.bios_folder {
        core::managed::separate(&folder, &bios)?;
    }
    let lib = if create {
        Library::create(&folder)?
    } else {
        Library::open(&folder, None)?
    };
    let _writer = lib.writer()?;
    refresh(&state, &lib)?;
    *jobs.plan.lock().map_err(describe)? = None;
    Ok(())
}
#[tauri::command]
pub fn cancel_library_job(jobs: tauri::State<'_, Jobs>) {
    jobs.cancelled.store(true, Ordering::Release)
}
#[tauri::command]
pub async fn preview_library_import(
    app: AppHandle,
    roots: Vec<PathBuf>,
    art: bool,
    progress: Channel<String>,
) -> Outcome<ImportPlan> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let jobs = app.state::<Jobs>();
        let _exclusive = state
            .card_access
            .try_write()
            .map_err(|_| "Another library or card job is active.")?;
        let settings = state.snapshot()?;
        let lib = active(&settings)?;
        for root in &roots {
            if let Some(bios) = &settings.bios_folder {
                core::managed::separate(root, bios)?;
            }
        }
        jobs.cancelled.store(false, Ordering::Release);
        let plan = lib.preview(roots, art, &|| check(&jobs), &|p| {
            let _ = progress.send(p.into());
        })?;
        *jobs.plan.lock().map_err(describe)? = Some(plan.clone());
        Ok(plan)
    })
    .await
    .map_err(describe)?
}
fn check(jobs: &Jobs) -> Outcome<()> {
    if jobs.cancelled.load(Ordering::Acquire) {
        Err("Job cancelled. Completed files are preserved.".into())
    } else {
        Ok(())
    }
}
#[tauri::command]
pub async fn execute_library_import(
    app: AppHandle,
    id: String,
    selected: Vec<usize>,
    progress: Channel<String>,
) -> Outcome<ImportResult> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let jobs = app.state::<Jobs>();
        let _exclusive = state
            .card_access
            .try_write()
            .map_err(|_| "Another library or card job is active.")?;
        let mut lib = active(&state.snapshot()?)?;
        let mut guard = jobs.plan.lock().map_err(describe)?;
        let plan = guard
            .as_ref()
            .filter(|p| p.id == id)
            .ok_or("Review the import again.")?;
        jobs.cancelled.store(false, Ordering::Release);
        if let Some(bios) = state.snapshot()?.bios_folder {
            for root in plan.sources() {
                core::managed::separate(root, &bios)?;
            }
        }
        let result = lib.execute(plan, &selected, &|| check(&jobs), &|p| {
            let _ = progress.send(p.into());
        });
        refresh(&state, &lib)?;
        if result.is_ok() {
            *guard = None
        }
        result
    })
    .await
    .map_err(describe)?
}
#[tauri::command]
pub async fn library_maintenance(
    app: AppHandle,
    action: String,
    system: Option<String>,
    file: Option<PathBuf>,
    progress: Channel<String>,
) -> Outcome<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let jobs = app.state::<Jobs>();
        let _exclusive = state
            .card_access
            .try_write()
            .map_err(|_| "Another library or card job is active.")?;
        jobs.cancelled.store(false, Ordering::Release);
        let s = state.snapshot()?;
        *jobs.plan.lock().map_err(describe)? = None;
        if action == "rebuild" {
            let lib = Library::rebuild(
                s.managed.as_ref().ok_or("Choose a library first.")?,
                &|| check(&jobs),
                &|p| {
                    let _ = progress.send(p.into());
                },
            )?;
            refresh(&state, &lib)?;
            return Ok(vec![
                "Index rebuilt from managed ROM files. The previous database is preserved.".into(),
            ]);
        }
        let mut lib = active(&s)?;
        let result = match action.as_str() {
            "backup" => vec![format!("Snapshot saved to {}", lib.backup()?.display())],
            "dat" => vec![format!(
                "Loaded {} reference records.",
                lib.import_dat(
                    system.as_deref().ok_or("Choose a system")?,
                    file.as_deref().ok_or("Choose a DAT")?,
                    &|| check(&jobs)
                )?
            )],
            "scan" | "verify" => {
                lib.scan_changes(action != "scan", false, &|| check(&jobs), &|p| {
                    let _ = progress.send(p.into());
                })?
            }
            _ => return Err("Unknown maintenance action.".into()),
        };
        refresh(&state, &lib)?;
        Ok(result)
    })
    .await
    .map_err(describe)?
}
