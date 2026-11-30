# Bundled ROM reference data notice

`rom-reference.sqlite.gz` is derived from DAT files published by [No-Intro](https://www.no-intro.org) (DAT-o-MATIC) for 17 cartridge systems and by [Redump](http://redump.org) for PlayStation and Sega CD/Mega CD discs. It contains game and file names, file sizes and checksums (CRC32, MD5, SHA-1, and SHA-256 where provided). It contains no ROM or disc data.

## No-Intro

- **Provider:** No-Intro, https://www.no-intro.org
- **Snapshot:** No-Intro Love Pack (DAT) (Aftermarket), 2026-11-29. Exact versions, the source archive SHA-256 and record counts are in [BUILD_REPORT.md](BUILD_REPORT.md).
- **Terms:** https://datomatic.no-intro.org/terms.html. 34 of the 41 source DATs name these terms in a `<tos>` header field. The other 7 (Atari 5200, PC Engine SuperGrafx, Virtual Boy and 32X, including their aftermarket sets) have no `<tos>` field but are published by No-Intro under the same site.
- **License:** the No-Intro Data Usage License (last updated 2026-09-11) states that data made available through the website "may be freely used, copied, reproduced, modified, adapted, combined, published, distributed" for any lawful purpose, including commercial projects, and that attribution is not required. The license applies to rights No-Intro owns or controls. It does not grant rights in game titles, trademarks or the games themselves.
- **Trademarks:** some DATs include No-Intro's notice that product names are trademarks of their respective owners, with which No-Intro is not affiliated. The same applies to ROMnomicon.
- **Review note (2026-11-29):** the terms page does not name DAT files, Love Packs or aftermarket datasets specifically, and none of the 41 source DAT headers states dataset-specific terms. Recheck the terms whenever the snapshot is refreshed.

Thanks to No-Intro and its contributors, credited in each DAT's `<author>` field, for maintaining this preservation data. No-Intro does not endorse ROMnomicon.

## Redump

- **Provider:** Redump, http://redump.org
- **Snapshot:** Sony - PlayStation Datfile (2026-06-15 11-55-46, 10914 discs) and Sega - Mega CD & Sega CD Datfile (2026-05-28 18-06-58, 549 discs). Source SHA-256s and record counts are in [BUILD_REPORT.md](BUILD_REPORT.md).
- **Terms: not verified.** Neither DAT header states terms of use, and redump.org could not be reached when this data was added on 2026-11-30. The owner approved adding Redump on that date. Confirm Redump's terms for redistributing DAT-derived data, record them here and in `reference/redump-systems.json`, and adjust or remove this data if needed before publishing a release.
- **Trademarks:** game titles are trademarks of their respective owners.

Thanks to Redump and its dumpers, credited in each DAT's `<author>` field, for maintaining this preservation data. Redump does not endorse ROMnomicon.
