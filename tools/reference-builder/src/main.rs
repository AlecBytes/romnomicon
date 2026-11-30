//! Builds ROMnomicon's bundled ROM reference database from provider DAT
//! archives (.zip) or directories: No-Intro for cartridges, Redump for discs.
//! See docs/REFERENCE_DATA.md.
use rom_curator_core::reference::{build, BuildInput, BuildOptions, BuildReport, BuildSource, Mapping, MAX_DAT_BYTES};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write as _,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

const MAX_ENTRIES: usize = 20_000;
const HEADER_PREFIX: u64 = 1024 * 1024;

/// One provider: its mapping file and the archives or directories holding its DATs.
struct Group {
    mapping: PathBuf,
    inputs: Vec<PathBuf>,
    snapshot: Option<String>,
}

struct Args {
    groups: Vec<Group>,
    out: PathBuf,
    report: PathBuf,
}

fn usage() -> String {
    "Usage: cargo run -p reference-builder --release -- <No-Intro archive.zip | directory>... \
     [--mapping reference/redump-systems.json <Redump archive.zip | directory>...] \
     [--snapshot NAME] [--out reference/rom-reference.sqlite.gz] [--report reference/BUILD_REPORT.md]\n\
     Inputs before the first --mapping use reference/no-intro-systems.json. Each --mapping starts a\n\
     new provider group; --snapshot names the current group."
        .into()
}

fn parse_args() -> Result<Args, String> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.parent().and_then(Path::parent).unwrap_or(manifest);
    let mut args = Args {
        groups: vec![Group { mapping: root.join("reference/no-intro-systems.json"), inputs: vec![], snapshot: None }],
        out: root.join("reference/rom-reference.sqlite.gz"),
        report: root.join("reference/BUILD_REPORT.md"),
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{a} needs a value.\n{}", usage()));
        let group = args.groups.last_mut().unwrap();
        match a.as_str() {
            "--mapping" => {
                let mapping = value()?.into();
                if group.inputs.is_empty() {
                    group.mapping = mapping;
                } else {
                    args.groups.push(Group { mapping, inputs: vec![], snapshot: None });
                }
            }
            "--out" => args.out = value()?.into(),
            "--report" => args.report = value()?.into(),
            "--snapshot" => group.snapshot = Some(value()?),
            "-h" | "--help" => return Err(usage()),
            _ if !a.starts_with("--") => group.inputs.push(a.into()),
            _ => return Err(format!("Unexpected argument {a}.\n{}", usage())),
        }
    }
    if args.groups.iter().any(|g| g.inputs.is_empty()) {
        return Err(usage());
    }
    Ok(args)
}

fn read_bounded(reader: impl Read, what: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_DAT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{what}: {e}"))?;
    Ok(bytes)
}

fn zip_inputs(path: &Path) -> Result<Vec<Result<BuildInput, String>>, String> {
    let mut archive = zip::ZipArchive::new(File::open(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if archive.len() > MAX_ENTRIES {
        return Err("Archive has too many entries.".into());
    }
    let mut inputs = Vec::new();
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .enclosed_name()
            .ok_or_else(|| format!("Unsafe archive path: {}", entry.name()))?
            .to_string_lossy()
            .replace('\\', "/");
        let size = entry.size();
        if size > MAX_DAT_BYTES as u64 {
            // Read only the header of an oversized file. If it maps to a supported
            // system, the full parse fails as truncated and the build stops.
            let mut prefix = Vec::new();
            entry.take(HEADER_PREFIX).read_to_end(&mut prefix).map_err(|e| format!("{name}: {e}"))?;
            inputs.push(Ok(BuildInput { source: format!("{name} (oversized: {size} bytes)"), bytes: prefix }));
            continue;
        }
        inputs.push(read_bounded(entry, &name).map(|bytes| BuildInput { source: name, bytes }));
    }
    Ok(inputs)
}

fn dir_inputs(root: &Path) -> Result<Vec<Result<BuildInput, String>>, String> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let entry = entry.map_err(|e| e.to_string())?;
            let meta = fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
            if meta.file_type().is_symlink() {
                return Err(format!("Links are not followed: {}", entry.path().display()));
            }
            if meta.is_dir() {
                pending.push(entry.path());
            } else if meta.is_file() {
                files.push(entry.path());
            }
            if files.len() > MAX_ENTRIES {
                return Err("Directory has too many files.".into());
            }
        }
    }
    files.sort();
    Ok(files
        .into_iter()
        .map(|p| {
            let source = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            File::open(&p)
                .map_err(|e| format!("{source}: {e}"))
                .and_then(|f| read_bounded(f, &source))
                .map(|bytes| BuildInput { source, bytes })
        })
        .collect())
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", h.finalize()))
}

fn render(report: &BuildReport, sources: &[(Mapping, BuildOptions)], out: &Path, size: u64) -> String {
    let mut md = String::new();
    let _ = writeln!(md, "# ROM reference database build report\n");
    let generator = sources.first().map_or("", |(_, o)| o.generator.as_str());
    let _ = writeln!(md, "Generated by `tools/reference-builder` ({generator}). Do not edit by hand.\n");
    let _ = writeln!(md, "| | |\n|---|---|");
    let _ = writeln!(md, "| Output | `{}` ({size} bytes) |", out.file_name().unwrap_or_default().to_string_lossy());
    let _ = writeln!(md, "| Records | {} |\n", report.records);
    for (mapping, options) in sources {
        let _ = writeln!(md, "## {}\n", mapping.provider);
        let _ = writeln!(md, "| | |\n|---|---|");
        let _ = writeln!(md, "| Provider | {} ({}) |", mapping.provider, mapping.homepage);
        let _ = writeln!(md, "| Snapshot | {} |", options.snapshot);
        let _ = writeln!(md, "| Source archives | `{}` |", options.archive);
        let _ = writeln!(md, "| Source SHA-256 | `{}` |", options.archive_sha256);
        let _ = writeln!(md, "| Terms | {} |\n", mapping.terms);
    }
    let _ = writeln!(md, "## Included datasets ({})\n", report.datasets.len());
    let _ = writeln!(md, "| Provider | System | DAT | Version | Records | Skipped (nodump/baddump/no digest) |\n|---|---|---|---|---:|---:|");
    for d in &report.datasets {
        let _ = writeln!(md, "| {} | {} | {} | {} | {} | {} |", d.provider, d.system, d.name, d.version, d.records, d.skipped);
    }
    let _ = writeln!(md, "\n## Mapped but not found ({})\n", report.missing.len());
    for m in &report.missing {
        let _ = writeln!(md, "- {m}");
    }
    let _ = writeln!(md, "\n## Conflicting entries ({})\n", report.conflicts.len());
    let _ = writeln!(md, "Cartridge systems only: identical size and digests listed under more than one filename. ROMs matching these are shown as possible matches and are never renamed automatically. Disc tracks shared between releases are expected and resolved per disc.\n");
    for c in report.conflicts.iter().take(200) {
        let _ = writeln!(md, "- {c}");
    }
    if report.conflicts.len() > 200 {
        let _ = writeln!(md, "- … {} more", report.conflicts.len() - 200);
    }
    let _ = writeln!(md, "\n## Unsupported DATs ({})\n", report.unsupported.len());
    let _ = writeln!(md, "Systems ROMnomicon does not identify yet (no canonical system or no cartridge/disc profile).\n");
    for u in &report.unsupported {
        let _ = writeln!(md, "- {u}");
    }
    let _ = writeln!(md, "\n## Ignored files ({})\n", report.ignored.len());
    for i in &report.ignored {
        let _ = writeln!(md, "- {i}");
    }
    md
}

/// Read every DAT of one input and return it with the input's SHA-256.
fn read_input(input: &Path) -> Result<(Vec<Result<BuildInput, String>>, String), String> {
    let meta = fs::metadata(input).map_err(|e| format!("{}: {e}", input.display()))?;
    if meta.is_dir() {
        let inputs = dir_inputs(input)?;
        let mut h = Sha256::new();
        for i in inputs.iter().flatten() {
            h.update(i.source.as_bytes());
            h.update(Sha256::digest(&i.bytes));
        }
        Ok((inputs, format!("{:x}", h.finalize())))
    } else {
        Ok((zip_inputs(input)?, sha256_file(input)?))
    }
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let mut sources = Vec::new();
    let mut described = Vec::new();
    for group in &args.groups {
        let mapping: Mapping = serde_json::from_slice(
            &fs::read(&group.mapping).map_err(|e| format!("{}: {e}", group.mapping.display()))?,
        )
        .map_err(|e| format!("{}: {e}", group.mapping.display()))?;
        let (mut inputs, mut archives, mut digests, mut stems) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for path in &group.inputs {
            let (dats, digest) = read_input(path)?;
            inputs.extend(dats);
            let archive = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            stems.push(Path::new(&archive).file_stem().unwrap_or_default().to_string_lossy().into_owned());
            archives.push(archive);
            digests.push(digest);
        }
        let options = BuildOptions {
            snapshot: group.snapshot.clone().unwrap_or_else(|| stems.join("; ")),
            archive: archives.join("; "),
            archive_sha256: digests.join("; "),
            generator: format!("reference-builder {}", env!("CARGO_PKG_VERSION")),
        };
        described.push((mapping.clone(), options.clone()));
        sources.push(BuildSource { mapping, options, inputs });
    }
    let dir = args.out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let stem = args.out.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let db = dir.join(format!(".{stem}.{}.partial-db", std::process::id()));
    let gz = dir.join(format!(".{stem}.{}.partial", std::process::id()));
    let result = (|| {
        let report = build(sources, &db, &|| Ok(()))?;
        let bytes = fs::read(&db).map_err(|e| e.to_string())?;
        let mut enc = flate2::GzBuilder::new()
            .mtime(0)
            .write(File::create_new(&gz).map_err(|e| e.to_string())?, flate2::Compression::best());
        enc.write_all(&bytes).map_err(|e| e.to_string())?;
        enc.finish().map_err(|e| e.to_string())?.sync_all().map_err(|e| e.to_string())?;
        // Prove the compressed file round-trips into a valid reference database.
        let check = dir.join(format!(".{stem}.{}.check", std::process::id()));
        let _ = fs::remove_file(&check);
        let installed = rom_curator_core::reference::install(&fs::read(&gz).map_err(|e| e.to_string())?, &check);
        let _ = fs::remove_dir_all(&check);
        installed?;
        fs::rename(&gz, &args.out).map_err(|e| format!("{}: {e}", args.out.display()))?;
        let size = fs::metadata(&args.out).map_err(|e| e.to_string())?.len();
        fs::write(&args.report, render(&report, &described, &args.out, size))
            .map_err(|e| format!("{}: {e}", args.report.display()))?;
        println!("Built {} ({size} bytes)", args.out.display());
        println!(
            "{} records from {} datasets; {} mapped DATs missing; {} conflicts; {} unsupported DATs; {} ignored files.",
            report.records,
            report.datasets.len(),
            report.missing.len(),
            report.conflicts.len(),
            report.unsupported.len(),
            report.ignored.len()
        );
        println!("Report: {}", args.report.display());
        Ok(())
    })();
    let _ = fs::remove_file(&db);
    let _ = fs::remove_file(&gz);
    result
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
