use super::*;
use quick_xml::{events::Event, Reader};
impl Library {
    pub fn import_dat(&mut self, system: &str, path: &Path, check: Check) -> Outcome<usize> {
        let _writer = self.writer()?;
        if known_system(system) != Some(system) {
            return Err("Choose a canonical system.".into());
        }
        let _guard = native::lock_path(path.parent().ok_or("Invalid DAT path")?)?;
        let mut bytes = Vec::new();
        native::open_regular(path)?
            .take(64 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(describe)?;
        if bytes.len() > 64 * 1024 * 1024 {
            return Err("DAT exceeds 64 MiB.".into());
        }
        let digest = format!("{:x}", Sha256::digest(&bytes));
        let mut reader = Reader::from_reader(bytes.as_slice());
        reader.config_mut().expand_empty_elements = true;
        let tx = self.db.transaction().map_err(describe)?;
        tx.execute("DELETE FROM release WHERE system=?", [system])
            .map_err(describe)?;
        let (mut name, mut version, mut count) = (String::new(), String::new(), 0);
        let mut stack: Vec<Vec<u8>> = Vec::new();
        loop {
            check()?;
            match reader.read_event().map_err(describe)? {
                Event::Start(e) => {
                    let tag = e.name().as_ref().as_bytes().to_vec();
                    if stack.len() > 32
                        || e.len() > 8192
                        || (stack.is_empty() && tag != b"datafile")
                    {
                        return Err("Invalid DAT structure.".into());
                    }
                    if tag == b"rom"
                        && stack.len() == 2
                        && matches!(stack[1].as_slice(), b"game" | b"machine")
                    {
                        let mut attrs = BTreeMap::new();
                        for attr in e.attributes() {
                            let attr = attr.map_err(describe)?;
                            #[allow(deprecated)]
                            let value = attr.unescape_value().map_err(describe)?.into_owned();
                            attrs.insert(attr.key.as_ref().as_bytes().to_vec(), value);
                        }
                        let attr = |key: &[u8]| attrs.get(key).map(String::as_str).unwrap_or("");
                        let size = attr(b"size").parse::<i64>().map_err(describe)?;
                        let filename = attr(b"name");
                        if size < 0 || filename.is_empty() {
                            return Err("Invalid DAT ROM record.".into());
                        }
                        let mut hashes = Vec::new();
                        for (key, n) in [("crc", 8), ("md5", 32), ("sha1", 40), ("sha256", 64)] {
                            let s = attr(key.as_bytes()).to_ascii_lowercase();
                            if !s.is_empty()
                                && (s.len() != n || !s.bytes().all(|b| b.is_ascii_hexdigit()))
                            {
                                return Err("Invalid DAT digest.".into());
                            }
                            hashes.push(s);
                        }
                        if attr(b"status") != "nodump" && attr(b"status") != "baddump" {
                            tx.execute(
                                "INSERT INTO release VALUES(?,?,?,?,?,?,?)",
                                params![
                                    system, filename, size, hashes[0], hashes[1], hashes[2],
                                    hashes[3]
                                ],
                            )
                            .map_err(describe)?;
                            count += 1;
                        }
                        if count > 500000 {
                            return Err("Too many DAT records.".into());
                        }
                    }
                    stack.push(tag);
                }
                Event::End(_) => {
                    stack.pop().ok_or("Invalid DAT closing tag")?;
                }
                Event::Text(t) if stack.len() == 3 && stack[1] == b"header" => {
                    let value = t.as_ref();
                    if value.len() > 4096 {
                        return Err("DAT header is too long.".into());
                    }
                    match stack[2].as_slice() {
                        b"name" => name = value.into(),
                        b"version" => version = value.into(),
                        _ => (),
                    }
                }
                Event::DocType(t) if t.as_ref().contains('[') => {
                    return Err("DAT internal entity definitions are unsupported.".into())
                }
                Event::Eof => break,
                _ => (),
            }
        }
        if !stack.is_empty() || count == 0 {
            return Err("No complete DAT records found.".into());
        }
        tx.execute(
            "INSERT OR REPLACE INTO dataset VALUES(?,?,?,?,?)",
            params![system, name, version, path.to_str(), digest],
        )
        .map_err(describe)?;
        tx.execute("UPDATE library SET dat_revision=dat_revision+1", [])
            .map_err(describe)?;
        tx.commit().map_err(describe)?;
        Ok(count)
    }
    pub(super) fn identify(
        &self,
        system: &str,
        path: &str,
        h: &RawHashes,
    ) -> Outcome<(String, Option<String>, String)> {
        if crate::fingerprint::lookup_format(system, Path::new(path)) != Some("rom") {
            return Ok(("unsupported identification".into(), None, "raw-v1".into()));
        }
        let mut stmt=self.db.prepare("SELECT name,crc,md5,sha1,sha256 FROM release WHERE system=? AND size=? AND (crc='' OR crc=?) AND (md5='' OR md5=?) AND (sha1='' OR sha1=?) AND (sha256='' OR sha256=?) AND (crc<>'' OR md5<>'' OR sha1<>'' OR sha256<>'') LIMIT 32").map_err(describe)?;
        let matches = stmt
            .query_map(
                params![system, h.size, h.crc, h.md5, h.sha1, h.sha256],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(2)? != ""
                            || r.get::<_, String>(3)? != ""
                            || r.get::<_, String>(4)? != "",
                    ))
                },
            )
            .map_err(describe)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(describe)?;
        let dataset: Option<(String, String, String)> = self
            .db
            .query_row(
                "SELECT name,version,digest FROM dataset WHERE system=?",
                [system],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(describe)?;
        let evidence = json(&serde_json::json!({"profile":"raw-v1","system":system,
            "dataset":dataset.map(|(name,version,sha256)|serde_json::json!({ "name":name,"version":version,"sha256":sha256 })),
            "raw":h,"candidates":matches.iter().map(|(name,strong)|serde_json::json!({"filename":name,"strongHash":strong})).collect::<Vec<_>>() }))?;
        Ok(match matches.as_slice() {
            [(name, true)] => ("identified".into(), Some(name.clone()), evidence),
            [] => ("unidentified".into(), None, evidence),
            _ => ("ambiguous".into(), None, evidence),
        })
    }
}
