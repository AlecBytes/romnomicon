# Contributing to ROMnomicon

Thanks for helping improve ROMnomicon. It is a local Windows desktop application for managing retro gaming libraries and handheld SD cards.

## Getting started

Fork [AlecBytes/romnomicon](https://github.com/AlecBytes/romnomicon), create a branch from `main` and open a pull request against `main`. This repository, including PR discussions and CI logs, is public. Remove local paths, account details and real library data from examples and screenshots.

- Read [the developer guide](docs/DEVELOPMENT.md), [architecture](docs/ARCHITECTURE.md), [feature reference](docs/FEATURES.md) and [agent instructions](AGENTS.md).
- Discuss substantial changes in an issue first; keep pull requests focused and explain the user-facing behavior and testing.
- Use the shared Angular backend contract for both desktop and demo. Update tests and documentation with behavior changes.
- Preserve user data: preview destructive actions, verify writes and never silently overwrite ROMs or saves.

## Testing

Include the exact commands you ran, results and any checks you could not perform. Identify whether you tested the demo, a Windows build or a physical device.

- For shared UI changes, run the [frontend and browser checks](docs/DEVELOPMENT.md#install-and-validate). Merging to `main` updates the live demo. If demo artwork, fonts or licenses change, review their rights and update the affected digests in [the web manifest](scripts/web-files.json). Use `npm.cmd run start:demo` during development and a clean checkout for the packaged demo.
- For Rust changes, run `cargo test --workspace --locked` on Windows with synthetic fixtures.
- For documentation-only changes, check links and commands. No release build is required.

Follow [the testing plan](docs/TESTING.md) and existing CI. Run relevant Angular, Rust and browser checks. Test device-specific behavior with disposable media or a backup, never the only copy of a collection.

## Third-party content

Do not submit ROMs, BIOS files, credentials, private saves, personal file paths, firmware binaries, or artwork/databases without documented redistribution rights. Use synthetic fixtures. Record the source, version, license and attribution for new dependencies and assets in the appropriate notices. Public availability is not permission to redistribute.

By submitting a contribution, you confirm that you have the right to submit it under the project's [GPL-3.0 license](LICENSE), subject to separately documented third-party terms.

Report vulnerabilities [privately](https://github.com/AlecBytes/romnomicon/security/advisories/new). See [SECURITY.md](SECURITY.md) for what to include.
