# Desktop distribution

Local desktop candidates are for testing. The repository is public and the [browser demo](DEPLOYMENT.md) has its own release process. Keep candidate ZIPs, credentials and audit output out of Git.

## Desktop release checklist

- [ ] **Artwork.** Confirm the candidate displays all 28 reviewed icons and ten MinUI defaults. Test user image selection and reset. The candidate excludes the [38 original images](DESKTOP_ARTWORK.md) from its build and source archive. The separate review of the public Git tree remains open.
- [ ] **Licenses and source.** Finish the native review below. Include full required third-party texts and any additional corresponding source. Record the reviewed commit.
- [ ] **Candidate.** Build the ZIP from that clean commit. Check its executable, revision, notices, inventory and source. Rebuild from the enclosed source and verify that the archive contains no personal paths, credentials, user media or unapproved assets.
- [ ] **Windows acceptance.** Exercise the packaged app on Windows x64 with WebView2, synthetic data and disposable media. Follow the [testing plan](TESTING.md) for import, library browsing, comparison, upload, backups and restore. Record failures and results separately from browser CI.
- [ ] **Approval.** Record the ZIP SHA-256, version, matching source and release notes. Obtain owner approval for this exact candidate before publishing.

## Prepare a local candidate

Use a clean Git checkout, the [Windows prerequisites](DEVELOPMENT.md#prerequisites) with cargo-deny 0.22.3 and Python 3.11+ with Pillow (tested with 11.3.0). Start in a shell without custom Rust flags. From the repository root run the following commands, stopping on any failure.

```powershell
python scripts/test-desktop-source.py
npm.cmd run package:windows
```

[The packaging script](../scripts/package-windows.py) checks publication inputs and runs cargo-deny. It extracts the filtered source archive into a new temporary directory, runs `npm.cmd ci` and the locked inventory comparison there, remaps build paths and invokes the local release builder in that directory. Angular copies the staged icons and Rust embeds the staged defaults. The developer checkout and local executable are untouched. It checks the executable for profile paths and verifies the ZIP members against their inputs. The resulting `target/ROMnomicon-<commit>-private.zip` is a test candidate. These checks do not establish rights to the contents.

Extract `SOURCE.zip` into an empty folder. Check `REVISION.txt` against the candidate and the ZIP digest against `NOTICES.txt`. Run `npm.cmd ci` and `npm.cmd --silent run release` there to test a rebuild. Pillow and Git history are only required to prepare the package. The browser archive has [separate instructions](WEB_SOURCE.md).

## License review

The inventory records the Windows MSVC feature graph with custom protocol enabled.
Roles follow normal and build edges including procedural macros and may overlap.
The remaining workspace/test entry is included conservatively. This is not a
binary linker map. Other platforms need their own checks. Both lockfiles are pinned
by digest, including dev packages. The npm notice set covers non-dev packages,
including peers, plus Angular's actual emitted list. Angular omits plugin-dialog
text. The package SPDX declaration is supplemented by Tauri MIT terms.
The automated checks reject changes to the lockfiles, package sets, selected
features and notice texts. After reviewing upstream changes, `python scripts/licenses.py --propose` writes candidates to `target/`. Review the diffs, missing notices and
license combinations before updating `notices/`. Never auto-accept a new baseline.

Retain both notices for brotli (BSD and MIT) and dpi (Apache and MIT), plus
Unicode terms for unicode-ident. Preserve alternative terms where supplied.
For selectors, use the standard MPL 2.0 text also shipped with cssparser.
Other missing crate-root texts are under `notices/upstream/` at the recorded
crate VCS revisions. Unmodified MPL files retain their license. Exact source is
available from https://crates.io/crates/NAME/VERSION/download for cssparser 0.37.0,
cssparser-macros 0.7.1, dtoa-short 0.3.5, option-ext 0.2.0 and selectors 0.38.0.
Check file-level obligations and source availability again before release.

## Native review still open

Check the generated native code, SQLite integration, WebView2 loader and static MSVC runtime for additional notices or redistribution conditions. Confirm coverage of code embedded by dependencies and build tools. The current source archive resolves dependencies from registries. Document whether any additional dependency source needs to accompany the binary. Track these findings in [#52](https://github.com/AlecBytes/romnomicon/issues/52).
