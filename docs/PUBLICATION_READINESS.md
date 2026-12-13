# Open-source publication readiness

**Status: BLOCKED — do not change repository visibility or publish a desktop release yet.** Review date: 2026-12-12. Reviewed main at `2a64dabff6aaeee20e5e1a659427d08cf4bcab13`. Retain GPL-3.0 for ROMnomicon-owned code; do not claim third-party content is GPL merely because it resides here.

The hold applies to desktop releases and opening this repository. The [web-only deployment](DEPLOYMENT.md) has an independent asset manifest and source download.

## Remediation on the review branches (2026-12-12)

**Publication remains blocked.** #51 replaces demo covers and MinUI menu tiles, removes legacy screenshots
from the tracked tree, restricts bundled reference data to No-Intro and disables the
demo publish job. The live demo was paused separately with owner approval.
The original 28 console logos and 10 MinUI system PNGs were restored at owner
request. Keep the upstream notice and verify permission for these specific images
before distribution. ScreenScraper requires individually authorized local
credentials. Provider approval for a public client has not been established.

For #50 the private audit covered a fresh non-shallow mirror, PR refs and local refs.
Redacted full-history, merge and separate blob scans did not establish a credential
exposure. The old database, imagery and personal demo remain in history. Some logs
were empty or inaccessible. Identifier matches, past workflow artifacts, screenshot
contents, ownership and any absent/deleted refs require manual clearance. No scanner
can establish redistribution rights. Keep the raw inventory and reports private.

Recommend a separate public repository from a reviewed, allowlisted source snapshot,
with no inherited history, Actions or issues. Keep this repository private. Do not push
backup refs, PR refs, deploy history or audit reports into that repository. If retaining
history, first obtain owner approval for an explicit ref-by-ref replacement plan and
coordinate cached objects, PR refs, forks and clones with GitHub. Before public access
verify contributor grants, private reporting, scanning, push protection and required CI
reviews on the destination. Recheck hosting after these PRs and rotate any confirmed
credential before other remediation.

Run `python scripts/check-publication.py` from a checkout (Python 3.11+ and Node 22).
It checks tracked path exclusions, the empty environment template, the reviewed
reference digest and contents, deterministic demo seed and local covers. It is a
regression check only. Retain all release gates below.

## Evidence collected before remediation

- Current tree: 346 entries; no tracked root .env (only an empty-value .env.example). .gitignore excludes local environment files, raw reference inputs, hardware photos/backgrounds and manual test output. This is not a full content or history scan.
- 34 remote branches including three backup branches. Their tip trees were checked for raw DAT/ZIP/EXE files, .env, and previously excluded image folders; one backup has the generated reference database. All older commits, other refs and pull-request refs still require review.
- Most recent 100 main commits list one author account, AlecBytes. This does not establish ownership of every copied asset or earlier contribution.
- 48 issue/PR summaries, 28 PR bodies and six issue comments were screened with limited patterns for common secrets and user paths; no matches. Manual context review, inline reviews, attachments, author emails and historical edits remain outstanding.
- 45 workflow runs enumerated, logs/artifacts not exhaustively read. GitHub warns that Actions history/logs become visible on publication ([visibility docs](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/managing-repository-settings/setting-repository-visibility)).
- npm package-lock: 11 non-root, non-dev entries; MIT (6), MIT/Apache dual (2), BSD-2-Clause (1), Apache-2.0 (1), 0BSD (1). No missing license fields in that subset. Verify actual bundled JS, build-generated code and required notice texts.
- Cargo.lock contains 481 package entries across workspace and targets. A complete Windows runtime/build dependency license audit has not run; platform-only and dev-only packages must be distinguished.
- No-Intro terms rechecked: [data license](https://datomatic.no-intro.org/terms.html) permits redistribution within provider-controlled rights. Redump's [current wiki](https://wiki.redump.info/Redump) describes metadata as reusable, but [the original domain](https://redump.org/) and [successor project](https://redump.info/) describe a split; do not assume the wiki binds the original provider. Exact snapshots in reference/NOTICE.md remain uncleared.
- The MinUI defaults provenance lists assets copied from an owner's SD card. Upstream [MinUI](https://github.com/shauninman/MinUI) does not provide a clear repository-wide grant for those images; [NextUI's notice](https://github.com/LoveRetro/NextUI/blob/main/NOTICE) also notes no formal upstream license.
- [Console-logos upstream](https://github.com/PRO100BYTE/console-logos) publishes MIT but reserves original logo rights. Use original neutral icons or document a specific lawful basis, rather than relying on MIT alone.
- Demo seed is derived from the owner's library and contains real filenames, hashes and art URLs. See DEMO_DATA.md. Replace with deterministic fictional data and original art for public demo; audit screenshots and test data too.
- ScreenScraper developer credentials are read from .env beside the executable (debug: project root). Do not distribute this file. Review provider API authorization for public clients; without approved credentials, disable the provider or make it explicitly unavailable. Never embed secret credentials in binaries or browser bundles.

## Mandatory release gates

1. **Private full-history security review.** On a fresh authenticated mirror, run Gitleaks with full history/all refs and redacted output, inventory every historical path, inspect binary/archived files separately, scan working tree and generated artifacts for secrets, private paths and personal identifiers. Review commit author emails and all remote branches, tags and PR refs; check local branches before pushing. Revoke/rotate any exposed key first. Do not upload reports or findings containing secrets to GitHub.
2. **Rights and data cleanup.** Retain No-Intro data with provenance. Obtain permission for the exact Redump data or regenerate without it and support locally supplied DATs. Preserve matching and import behavior where possible. Document redistribution rights for the retained console logos and MinUI system images; synthetic demo artwork/metadata only. Inspect all historical copies, documentation screenshots and release assets. Do not rely on a .gitignore change to remove previously committed objects.
3. **Dependency verification.** In a locked Windows build run `cargo metadata --locked --filter-platform x86_64-pc-windows-msvc --format-version 1` and `cargo deny check licenses` with reviewed GPL-compatible policy; inspect license files for exact resolved crate versions and features. Use `npm ci` and a production license inventory plus the emitted browser license file; distinguish build-only/dev packages and bundled output. Review unknown, custom and incompatible licenses individually. Generate complete notice texts and verify inclusion/accessibility in both desktop and demo.
4. **Hosting and collaboration review.** Inspect all issue/PR comments and reviews, screenshots/attachments, Actions logs/artifacts and release uploads. Remove or redact sensitive material before visibility change; rotate affected secrets. Enable private vulnerability reporting, secret scanning/push protection, and branch protections as available. Verify the project's license statement and contributor rights. Do not expose private deployment secrets.
5. **Corresponding source.** If demo frontend is conveyed under GPL, provide the preferred source for modification and build scripts matching the deployed revision, plus applicable notices, as required by GPLv3. Address the existing private-source demo promptly (publish a cleared corresponding-source snapshot or pause distribution while resolving it; no visibility change by this document). For desktop releases attach or link exact corresponding source and required notices; confirm the license and build provenance.
6. **Final review.** All checks must pass and rights exceptions be resolved and documented; run full CI and smoke-test an actual release archive. Owner approves visibility change. No automatic publication or history rewrite as part of the audit.

## Local audit starting commands

Run privately, outside the repository for output files; install trusted versions of Git, Gitleaks, cargo-deny, Rust and Node first. A mirror does not include unpushed local refs; review those separately.

```powershell
git clone --mirror https://github.com/AlecBytes/romnomicon.git ROMnomicon-audit.git
Set-Location ROMnomicon-audit.git
git for-each-ref --format='%(refname)'
git log --all --format= --name-only | Sort-Object -Unique
gitleaks git --log-opts="--all" --redact=100 .
```

A clean Gitleaks report does not establish absence of credentials or copyrighted assets. Review binary objects and archived content independently. If historical cleanup is required, prefer a separate sanitized public repository with a clean initial snapshot while keeping the original private, or use a coordinated history rewrite only with explicit owner approval. GitHub PR refs, cached objects, forks and artifacts can survive rewrites; follow GitHub's sensitive-data removal guidance. Avoid committing audit outputs.
