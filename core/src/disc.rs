//! Per-track digests of CD images held in MAME CHD files, in the form Redump
//! lists them: one raw `.bin` per track (2352-byte sectors, little-endian audio,
//! pregap data included when the CHD stores it). The CHD is only read.
use crate::{
    fingerprint::RawHashes,
    native::{describe, Outcome},
};
use chd::Chd;
use md5::{Digest, Md5};
use sha1::Sha1;
use sha2::Sha256;
use std::{
    fs::File,
    io::{BufReader, Seek, SeekFrom},
};

/// Raw sector plus subcode, as stored per CD frame in a CHD.
const FRAME_BYTES: u32 = 2352 + 96;
/// CHD v4+ pads every track to a multiple of this many frames.
const TRACK_PADDING: u32 = 4;
const MAX_TRACKS: usize = 99;

#[derive(Debug, PartialEq, Eq)]
struct Track {
    number: u32,
    kind: String,
    frames: u32,
}

impl Track {
    /// Bytes of sector data each frame stores for this track type.
    fn data_bytes(&self) -> Outcome<usize> {
        Ok(match self.kind.as_str() {
            "MODE1_RAW" | "MODE2_RAW" | "AUDIO" => 2352,
            "MODE1" | "MODE2_FORM1" => 2048,
            "MODE2" | "MODE2_FORM_MIX" => 2336,
            "MODE2_FORM2" => 2324,
            other => return Err(format!("Unsupported CHD track type {other}.")),
        })
    }
}

/// Parse one `CHTR`/`CHT2` metadata value such as
/// `TRACK:1 TYPE:MODE2_RAW SUBTYPE:NONE FRAMES:1234 PREGAP:0 ...`.
fn parse_track(text: &str) -> Outcome<Track> {
    let field = |key: &str| {
        text.split_whitespace()
            .find_map(|w| w.strip_prefix(key).and_then(|v| v.strip_prefix(':')))
            .map(|v| v.trim_end_matches('\0'))
            .ok_or_else(|| format!("CHD track metadata has no {key}."))
    };
    let number = field("TRACK")?.parse().map_err(|_| "Invalid CHD track number.")?;
    let frames = field("FRAMES")?.parse().map_err(|_| "Invalid CHD track length.")?;
    Ok(Track { number, kind: field("TYPE")?.to_owned(), frames })
}

fn tag(name: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*name)
}

/// Digests of each track of a CD CHD, in track order. Fails for non-CD CHDs,
/// CHDs that need a parent, and track types Redump does not dump.
pub fn chd_tracks(file: &mut File, check: &impl Fn() -> Outcome<()>) -> Outcome<Vec<RawHashes>> {
    let before = file.metadata().map_err(describe)?;
    file.seek(SeekFrom::Start(0)).map_err(describe)?;
    let mut reader = BufReader::new(&mut *file);
    let mut chd = Chd::open(&mut reader, None).map_err(|e| format!("Unreadable CHD: {e}"))?;
    if chd.header().has_parent() {
        return Err("CHD depends on a parent CHD.".into());
    }
    let hunk_bytes = chd.header().hunk_size();
    if chd.header().unit_bytes() != FRAME_BYTES || hunk_bytes % FRAME_BYTES != 0 {
        return Err("CHD is not a CD image.".into());
    }
    let metadata: Vec<chd::metadata::Metadata> = chd
        .metadata_refs()
        .try_into()
        .map_err(|e| format!("Unreadable CHD metadata: {e}"))?;
    let mut tracks = Vec::new();
    for m in metadata {
        if m.metatag == tag(b"CHT2") || m.metatag == tag(b"CHTR") {
            tracks.push(parse_track(&String::from_utf8_lossy(&m.value))?);
        } else if m.metatag == tag(b"CHCD") || m.metatag == tag(b"CHGD") || m.metatag == tag(b"CHGT") {
            return Err("Legacy or GD-ROM CHD layouts are not supported.".into());
        }
    }
    tracks.sort_by_key(|t| t.number);
    if tracks.is_empty() || tracks.len() > MAX_TRACKS || tracks.iter().enumerate().any(|(i, t)| t.number != i as u32 + 1) {
        return Err("CHD has no valid CD track list.".into());
    }
    let frames_per_hunk = hunk_bytes / FRAME_BYTES;
    let hunk_count = chd.header().hunk_count();
    let mut hunk = chd.get_hunksized_buffer();
    let mut compressed = Vec::new();
    let mut loaded = None;
    let mut frame = 0u64;
    let mut out = Vec::with_capacity(tracks.len());
    for track in &tracks {
        let bytes = track.data_bytes()?;
        let audio = track.kind == "AUDIO";
        let (mut crc, mut md5, mut sha1, mut sha256) =
            (crc32fast::Hasher::new(), Md5::new(), Sha1::new(), Sha256::new());
        let mut sector = vec![0u8; bytes];
        for _ in 0..track.frames {
            let index = u32::try_from(frame / frames_per_hunk as u64).map_err(|_| "CHD is too large.")?;
            if index >= hunk_count {
                return Err("CHD track list exceeds its data.".into());
            }
            if loaded != Some(index) {
                check()?;
                chd.hunk(index)
                    .and_then(|mut h| h.read_hunk_in(&mut compressed, &mut hunk))
                    .map_err(|e| format!("Damaged CHD: {e}"))?;
                loaded = Some(index);
            }
            let start = (frame % frames_per_hunk as u64) as usize * FRAME_BYTES as usize;
            sector.copy_from_slice(&hunk[start..start + bytes]);
            if audio {
                // CHD stores CD audio big-endian; Redump .bin tracks are little-endian.
                sector.chunks_exact_mut(2).for_each(|s| s.swap(0, 1));
            }
            crc.update(&sector);
            md5.update(&sector);
            sha1.update(&sector);
            sha256.update(&sector);
            frame += 1;
        }
        frame += ((TRACK_PADDING - track.frames % TRACK_PADDING) % TRACK_PADDING) as u64;
        out.push(RawHashes {
            size: track.frames as u64 * bytes as u64,
            crc: format!("{:08x}", crc.finalize()),
            md5: format!("{:x}", md5.finalize()),
            sha1: format!("{:x}", sha1.finalize()),
            sha256: format!("{:x}", sha256.finalize()),
        });
    }
    drop(chd);
    drop(reader);
    let after = file.metadata().map_err(describe)?;
    if before.len() != after.len() || before.modified().map_err(describe)? != after.modified().map_err(describe)? {
        return Err("File changed while hashing.".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_track_metadata() {
        let t = parse_track("TRACK:2 TYPE:AUDIO SUBTYPE:NONE FRAMES:1500 PREGAP:150 PGTYPE:VAUDIO PGSUB:RW POSTGAP:0\0").unwrap();
        assert_eq!(t, Track { number: 2, kind: "AUDIO".into(), frames: 1500 });
        assert_eq!(t.data_bytes().unwrap(), 2352);
        assert!(parse_track("TRACK:1 TYPE:MODE1_RAW").is_err());
        assert!(parse_track("TRACK:x TYPE:MODE1_RAW FRAMES:1").is_err());
        assert!(Track { number: 1, kind: "BOGUS".into(), frames: 1 }.data_bytes().is_err());
    }

    /// Developer check against real CHDs:
    /// `ROMNOMICON_CHD=path.chd cargo test -p rom-curator-core disc::tests::real_chd -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_chd() {
        let path = std::env::var("ROMNOMICON_CHD").expect("set ROMNOMICON_CHD");
        let mut f = File::open(path).unwrap();
        for (i, t) in chd_tracks(&mut f, &|| Ok(())).unwrap().iter().enumerate() {
            println!("track {:02} size={} crc={} sha1={}", i + 1, t.size, t.crc, t.sha1);
        }
    }
}
