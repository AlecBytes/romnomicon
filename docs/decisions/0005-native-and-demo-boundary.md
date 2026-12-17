# 0005 Desktop and demo backend boundary

**Status** Accepted. Retrospective record.

## Context

The shared Angular UI runs on Windows and in a browser with different capabilities.

## Decision and consequences

### Angular presentation, Tauri desktop integration, Rust core policy

Keep comparison and filesystem safety policy outside the UI. SQLite is bundled through `rusqlite`.

[Stack and boundaries](../ARCHITECTURE.md#tech-stack).

### Shared UI reaches native code only through injected `Backend` and `NativePlatform` contracts

One Angular UI serves the desktop app and the browser demo (originally planned in issue #9). A typed command map keyed by the exact Tauri command names keeps every implementation checked against the same payloads and results; only `src/backend/tauri-*.ts` imports Tauri, enforced by `npm run check:native-boundary`. Unsupported demo operations must fail explicitly.

[Frontend backend boundary](../architecture/frontend-backend-boundary.md#frontend-backend-boundary), issue #10.

### Demo remembers only menu visibility (#72)

Hidden page IDs survive reloads in browser storage. Reset demo clears them. All simulated data stays in memory. Unsupported operations reject explicitly.

[Web demo data](../DEMO_DATA.md#rules).

### Group desktop commands by subsystem

The owner deferred the frontend page split from the 2026-12-08 cleanup pass to a follow-up. The [desktop entry point](../../src-tauri/src/main.rs) registers commands, loads settings and mappings, initializes shared state and manages the save monitor.

[Project layout](../DEVELOPMENT.md#project-layout).

### Retain internal `rom-curator` names and app-data identifier

The current app is ROMnomicon; existing internal names are not instructions to rename persistence or build paths.

[Project layout](../DEVELOPMENT.md#project-layout).

## Related history and supersession

Browser support moved from planned to implemented. The frontend page split mentioned in the cleanup record remains a historical proposal.

## Implementation and issue evidence

[Typed command map](../../src/backend/commands.ts), [command registration](../../src-tauri/src/main.rs) and [demo source](../../src/demo).
