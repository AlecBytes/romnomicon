# Private distribution checks

**Private desktop candidates only.** See [web deployment](DEPLOYMENT.md) for the independent browser path. Run from a disposable clean checkout.
Packaging remaps compiler paths and refuses profile paths in the executable. Use Python 3.11+, Node 22, the Windows Rust MSVC toolchain and cargo-deny 0.22.3.
Check Git identity, submodule status and ignored inputs separately. Never copy the
working directory into a release. Do not add local credentials.

`npm ci` installs the locked packages. Run `cargo deny --locked check licenses`,
`python scripts/licenses.py`, `npm run build:demo` and `npm run package:windows`.
These commands do not deploy. The final command invokes the release builder locally.
The private ZIP in `target/` contains the executable, inventory, revision, full notices
and a matching source ZIP. The demo has a separate web-only source manifest and notices in
`dist/romnomicon-demo/browser/`. Only use the complete directory. Local `ng serve`
does not assemble downloadable distribution files. For development from extracted
source use `npm ci`, `npx ng build --configuration demo` or `npm run release`.
A Git checkout is required for creating new distribution candidates.

## License review

The inventory records the Windows MSVC feature graph with custom protocol enabled.
Roles follow normal and build edges including procedural macros and may overlap.
The remaining workspace/test entry is included conservatively. This is not a
binary linker map. Other platforms need their own checks. Both lockfiles are pinned
by digest, including dev packages. The npm notice set covers non-dev packages,
including peers, plus Angular's actual emitted list. Angular omits plugin-dialog
text. The package SPDX declaration is supplemented by Tauri MIT terms.
The automated checks reject changes to the lockfiles, package sets, selected
features and notice texts. After reviewing upstream changes, `python scripts/licenses.py
--propose` writes candidates to `target/`. Review the diffs, missing notices and
license combinations before updating `notices/`. Never auto-accept a new baseline.

Retain both notices for brotli (BSD and MIT) and dpi (Apache and MIT), plus
Unicode terms for unicode-ident. Preserve alternative terms where supplied.
For selectors, use the standard MPL 2.0 text also shipped with cssparser.
Other missing crate-root texts are under `notices/upstream/` at the recorded
crate VCS revisions. Unmodified MPL files retain their license. Exact source is
available from https://crates.io/crates/NAME/VERSION/download for cssparser 0.37.0,
cssparser-macros 0.7.1, dtoa-short 0.3.5, option-ext 0.2.0 and selectors 0.38.0.
Check file-level obligations and source availability again before release.

## Outstanding

Review generated native code, bundled SQLite, WebView2 loader and static MSVC runtime
terms, transitive embedded notices, build tools, branding and any third-party source
that must accompany the application. Dependency sources are resolved from registries,
not vendored in SOURCE.zip. Verify whether additional source must be hosted. Review
all archives and compiled paths privately, smoke-test the GUI and keep the original
repository and audit files private. Desktop readiness does not gate the independently reviewed web demo.
