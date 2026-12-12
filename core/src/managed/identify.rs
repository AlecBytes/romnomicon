use super::*;
use crate::reference::{Reference, ReferenceInfo};

/// One file of an entry being identified: its library-relative path (used for
/// the extension), where its bytes are now, and its whole-file digests.
pub(super) struct IdPart<'a> {
    pub path: &'a str,
    pub source: PathBuf,
    pub hashes: &'a RawHashes,
}

impl Library {
    /// Use bundled reference data for identification. `None` leaves every
    /// supported ROM unidentified and is reported in previews.
    pub fn set_reference(&mut self, reference: Option<Reference>) {
        self.reference = reference;
    }
    pub fn reference(&self) -> Option<&ReferenceInfo> {
        self.reference.as_ref().map(|r| &r.info)
    }
    pub(super) fn reference_id(&self) -> String {
        self.reference().map(|r| r.id.clone()).unwrap_or_default()
    }
    pub(super) fn reference_datasets(&self) -> Outcome<BTreeMap<String, String>> {
        self.reference
            .as_ref()
            .map_or_else(|| Ok(BTreeMap::new()), Reference::datasets)
    }
    /// Identify an entry whose launch file is the last part. Returns the status,
    /// an optional canonical filename for single-file entries, and evidence JSON.
    /// Files are only read.
    pub(super) fn identify(
        &self,
        system: &str,
        parts: &[IdPart],
        check: Check,
    ) -> Outcome<(String, Option<String>, String)> {
        let launch = parts.last().ok_or("Empty launch group")?;
        match crate::fingerprint::lookup_format(system, Path::new(launch.path)) {
            Some("rom") => self.identify_cartridge(system, launch, check),
            Some("disc") => self.identify_disc(system, parts, check),
            _ => Ok(("unsupported identification".into(), None, "raw-v1".into())),
        }
    }
    /// An NES file with no whole-file match is also looked up by the content
    /// after its iNES header, because dumps often carry a header that differs
    /// from No-Intro's. A headerless match keeps the file's own extension.
    fn identify_cartridge(
        &self,
        system: &str,
        launch: &IdPart,
        check: Check,
    ) -> Outcome<(String, Option<String>, String)> {
        let h = launch.hashes;
        let mut matches = match &self.reference {
            Some(r) => r.lookup(system, h)?,
            None => vec![],
        };
        let mut body = None;
        if let (Some(r), "nes", true) = (&self.reference, system, matches.is_empty()) {
            if let Some(b) = self.ines_body(&launch.source, check)? {
                let ext = extension(launch.path);
                matches = r
                    .lookup(system, &b)?
                    .into_iter()
                    .map(|(name, strong)| {
                        let stem = name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s);
                        (format!("{stem}.{ext}"), strong)
                    })
                    .collect();
                body = Some(b);
            }
        }
        let dataset = self.reference_datasets()?.remove(system);
        let evidence = json(&serde_json::json!({"profile":"raw-v1","system":system,
            "reference":self.reference().map(|r|serde_json::json!({"provider":r.provider,"snapshot":r.snapshot})),
            "dataset":dataset,"raw":h,
            "headerless":body.as_ref().map(|b|serde_json::json!({"skipped":crate::fingerprint::INES_HEADER,"hashes":b})),
            "candidates":matches.iter().map(|(name,strong)|serde_json::json!({"filename":name,"strongHash":strong})).collect::<Vec<_>>() }))?;
        Ok(match matches.as_slice() {
            [(name, true)] => ("identified".into(), Some(name.clone()), evidence),
            [] => ("unidentified".into(), None, evidence),
            _ => ("ambiguous".into(), None, evidence),
        })
    }
    /// Match every data track of a cue/bin set, CHD or M3U set against
    /// Redump-style disc records. Cue sheets are not compared, so regenerated
    /// cues still match. An unreadable CHD leaves the entry unidentified.
    fn identify_disc(
        &self,
        system: &str,
        parts: &[IdPart],
        check: Check,
    ) -> Outcome<(String, Option<String>, String)> {
        if !self.reference_datasets()?.contains_key(system) {
            let evidence = json(&serde_json::json!({"profile":"disc-v1","system":system,
                "problem":"No local disc reference for this system.","candidates":[]}))?;
            return Ok(("unidentified".into(), None, evidence));
        }
        let mut tracks = Vec::new();
        let mut problem = None;
        for p in parts {
            match extension(p.path).as_str() {
                "bin" => tracks.push(p.hashes.clone()),
                "chd" => match self.chd_tracks(&p.source, check) {
                    Ok(t) => tracks.extend(t),
                    Err(e) => {
                        check()?;
                        problem = Some(format!("{}: {e}", p.path));
                        break;
                    }
                },
                _ => {}
            }
        }
        let found = match (&self.reference, &problem, tracks.is_empty()) {
            (Some(r), None, false) => r.disc_games(system, &tracks)?,
            _ => Default::default(),
        };
        let dataset = self.reference_datasets()?.remove(system);
        let evidence = json(&serde_json::json!({"profile":"disc-v1","system":system,
            "reference":self.reference().map(|r|serde_json::json!({"provider":r.provider,"snapshot":r.snapshot})),
            "dataset":dataset,"tracks":tracks,"matchedTracks":found.matched_tracks,"problem":problem,
            "candidates":found.games.iter().map(|g|serde_json::json!({"filename":g,"strongHash":true})).collect::<Vec<_>>() }))?;
        let single_chd = parts.len() == 1 && extension(parts[0].path) == "chd";
        Ok(match (found.identified, found.games.as_slice()) {
            (true, [game]) if single_chd => ("identified".into(), Some(format!("{game}.chd")), evidence),
            (true, _) => ("identified".into(), None, evidence),
            (false, []) if found.matched_tracks == 0 => ("unidentified".into(), None, evidence),
            _ => ("ambiguous".into(), None, evidence),
        })
    }
    fn ines_body(&self, source: &Path, check: Check) -> Outcome<Option<RawHashes>> {
        let _guards = native::lock_path(source.parent().ok_or("Missing parent")?)?;
        let mut f = native::open_regular(source)?;
        crate::fingerprint::ines_body(&mut f, &|| check())
    }
}
