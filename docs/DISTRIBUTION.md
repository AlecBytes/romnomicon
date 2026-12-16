# Desktop distribution

Local desktop candidates are for testing. The repository is public and the [browser demo](DEPLOYMENT.md) has its own release process. Keep candidate files, credentials and audit output out of Git.

## Desktop release checklist

- [ ] **Artwork.** Confirm the candidate displays all 28 reviewed icons and ten MinUI defaults. Test user image selection and reset. The candidate excludes the [38 original images](DESKTOP_ARTWORK.md) from its build and source archive. The separate review of the public Git tree remains open.
- [ ] **Licenses and source.** Finish the native review below. Include full required third-party texts and any additional corresponding source. Record the reviewed commit.
- [ ] **Candidate.** Build Setup and the ZIP from that clean commit. Check its executable, revision, notices, inventory and source. Rebuild from the enclosed source and verify that the archive contains no personal paths, credentials, user media or unapproved assets.
- [ ] **Windows acceptance.** Complete the [installer VM checklist](../testing/UI/windows-installer-manual-tests.html) with synthetic data and disposable media. Export results for this exact pair. Follow the [testing plan](TESTING.md) for import, library browsing, comparison, upload, backups and restore. Record failures and results separately from browser CI.
- [ ] **Approval.** Record both SHA-256 hashes, version, matching source and release notes. Obtain owner approval for this exact candidate before publishing.

## Prepare a local candidate

Use a clean Git checkout, the [Windows prerequisites](DEVELOPMENT.md#prerequisites) with cargo-deny 0.22.3 and Python 3.11+, plus 7-Zip 26.06 on PATH (needed to inspect the nested NSIS uninstaller). Start in a shell without custom Rust flags. From the repository root run the following commands, stopping on any failure.

```powershell
python scripts/test-desktop-source.py
npm.cmd run package:windows
```

[The packaging script](../scripts/package-windows.py) checks publication inputs and runs cargo-deny. It extracts the filtered source archive into a new temporary directory, runs `npm.cmd ci` and the locked inventory comparison there, remaps build paths and invokes the local release builder in that directory. Angular copies the staged icons and Rust embeds the staged defaults. The developer checkout and local executable are untouched. The same staged build supplies the portable executable and the Tauri NSIS installer. The packager checks the rendered setup policy, compares the extracted application digest with the portable executable, pins every installer plugin and wizard bitmap, checks both executables for local paths and verifies the portable ZIP byte for byte against its inputs. Windows CI runs this workflow without uploading candidates or publishing releases.

Keep the complete `target/candidate-<commit>-<random>/` directory together. It contains `ROMnomicon-v<version>-Windows-x64-Setup.exe`, the portable `ROMnomicon-v<version>-Windows-x64.zip`, `SOURCE.zip`, `REVISION.txt`, `NOTICES.txt`, `inventory.json` and `SHA256SUMS.txt`. Compare each file with its recorded digest using `Get-FileHash`. Before approval, confirm the next version exceeds v1.3.0 and matches the tag, both executable properties and the portable package. Test and approve the exact files to publish. Rebuilding requires new hashes and approval.

Extract `SOURCE.zip` into an empty folder. Check `REVISION.txt` against the candidate and the ZIP digest against `NOTICES.txt`. Run `npm.cmd ci` and `npm.cmd --silent run release` there to test a rebuild. Git history is only required to prepare the package. The browser archive has [separate instructions](WEB_SOURCE.md).

## Release notes for the next Windows release

1. **Windows x64 Setup (recommended)** installs for the current user with shortcuts and a Windows uninstall entry. Setup silently downloads and installs Microsoft Edge WebView2 Evergreen only if missing. If setup fails, reconnect and rerun. Managed devices may require an administrator to allow downloads or provision the runtime. Ordinary local work runs offline.
2. **Portable ZIP** requires WebView2 already installed. Extract into a fresh directory. Both downloads are unsigned and may trigger SmartScreen. Verify checksums before running.
3. Close ROMnomicon before changing versions. Use the same Windows account, keep managed libraries outside the application directory and leave the uninstall data deletion box clear. Both formats share the existing `local.romcurator.desktop` data. Keep private credentials separate and back up personal files before upgrading.

## Manual publication

Keep numeric tags such as `v1.3.1` and `v1.4.0`. Public Beta describes product maturity. It requires no tag suffix, separate channel or major version change. The owner decides when beta ends.

- [ ] Keep [v1.3.0](https://github.com/AlecBytes/romnomicon/releases/tag/v1.3.0) and its assets intact. Never rebuild published files for a metadata change.
- [ ] Once [#52](https://github.com/AlecBytes/romnomicon/issues/52), VM review and exact owner approval are complete, publish manually. Select **Set as a pre-release** and title the release `ROMnomicon vX.Y.Z – Public Beta`. For GitHub CLI use `gh release create` with `--prerelease --verify-tag` against the reviewed numeric tag and attach the approved files and notes.
- [ ] Verify the published release shows **Pre-release**. While signed out, check source, notices and checksums and verify both public downloads against the approved hashes. Use versioned URLs or the [release list](https://github.com/AlecBytes/romnomicon/releases). GitHub's latest stable release may be absent or outdated.
- [ ] When Setup first ships, replace the README's installer availability note with Setup instructions and keep portable instructions secondary. Keep README download links pointed at the release list across versions. Switch the AlecBytes/portfolio download button to the verified versioned Setup asset and test both download paths. Leave demo deployment unchanged.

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

## Native inputs for Windows x64

The [inventory check](../scripts/licenses.py) compares two native inputs against the SHA-256 values verified on 2026-12-12. Repeat the comparison against the exact upstream releases before accepting changed hashes.

| Input | Evidence and packaging decision |
| --- | --- |
| SQLite 3.46.0 | The `sqlite3.c` file compiled by `libsqlite3-sys` 0.30.1 matches the [official amalgamation](https://www.sqlite.org/2024/sqlite-amalgamation-3460000.zip). SQLite identifies the [deliverable code as public domain](https://sqlite.org/copyright.html). Keep the Rust wrapper licenses in the inventory. |
| Setup | Review [Tauri CLI 2.12.6 template](https://github.com/tauri-apps/tauri/tree/tauri-cli-v2.12.6/crates/tauri-bundler/src/bundle/windows/nsis), [NSIS 3.13](https://github.com/tauri-apps/binary-releases/releases/tag/nsis-3.13) with zlib and NSISdl, and [nsis-tauri-utils 0.5.3](https://github.com/tauri-apps/nsis-tauri-utils/tree/nsis_tauri_utils-v0.5.3). Check the bundled MIT, NSIS and NSISdl texts in `notices/` and the plugin dependencies. The project hook is in `SOURCE.zip`. Review any additional source obligations under #52 before approval. Setup downloads the bootstrapper from Microsoft at install time. Neither download embeds it or the runtime. |
| WebView2 | The [MSVC bindings](https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/crates/bindings/src/lib.rs) link the static x64 loader. It matches `build/native/x64/WebView2LoaderStatic.lib` in [Microsoft.Web.WebView2 1.0.3800.47](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47). The inventory includes the [SDK license](../notices/native/WebView2-1.0.3800.47/LICENSE.txt) and [third-party notice](../notices/native/WebView2-1.0.3800.47/NOTICE.txt). The application uses the [installed WebView2 Runtime](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution). The ZIP contains no runtime installer or browser binaries. |
| Visual C++ | `dumpbin /dependents ROMnomicon.exe` on the `e18b62e` candidate showed Windows Universal CRT imports and no separate VCRUNTIME or WebView2Loader DLL. Repeat on the release build. Import inspection cannot identify all statically linked objects. Check the build toolchain's [Microsoft redistribution terms](https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files) before release. |

## Remaining release review

Keep the exact source ZIP, lockfiles, build scripts, generated artwork and notice bundle together. The source references external registries. Before distributing an executable, record the basis for any [GPL section 1](../LICENSE) System Library exclusions, particularly the compiler runtime and WebView2 loader. Review generated code and linked dependencies for any additional preferred source required under sections 1 and 6. Provide that source with the release where needed. A permissive binary license alone does not settle the corresponding source question. Track the release decision in [#52](https://github.com/AlecBytes/romnomicon/issues/52).
