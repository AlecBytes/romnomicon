/** MinUI card setup contracts; mirrors `core/src/minui` and `src-tauri/src/minui.rs`. */

export interface MinuiBootLogoSpec {
  file: string; width: number; height: number; rotation: number;
}
export interface MinuiDevice {
  id: string; label: string; bootstrap: string; platform: string; flags: string[]; bootLogo: MinuiBootLogoSpec;
}
/** The bundled setup defaults (`core/src/minui-layout.json`). */
export interface MinuiConfig {
  devices: MinuiDevice[];
  folders: string[];
  keepTools: string[];
  shortcuts: { tags: string[]; binds: { name: string; button: string }[] };
}
export interface MinuiReleaseView { version: string; source: string; importedAt: string; }
export interface MinuiAssetsView {
  source: string; importedAt: string; collections: string[]; collectionImages: number; genericImages: number; menuImages: string[];
}
export interface MinuiBootLogo {
  id: string; name: string;
  /** Turned 180° because the chosen file is stored upside down. */
  flipped: boolean;
  /** A PNG preview as a data URL, the way the logo looks on the device's screen. */
  thumbnail: string | null;
  /** Per device: why the logo cannot be used there, or `null` when it is ready. */
  devices: { device: string; issue: string | null }[];
}
export interface MinuiKitStatus {
  config: MinuiConfig;
  /** The release card setup uses (the default). */
  release: MinuiReleaseView | null;
  /** Every imported release, oldest first. */
  releases: MinuiReleaseView[];
  assets: MinuiAssetsView | null;
  selectedLogoId: string | null;
  logos: MinuiBootLogo[];
  /** `.res/Collections.png` and `.res/Recently Played.png`. */
  menu: MinuiImageSlot[];
  /** Menu images chosen before, newest first; either menu image can use them again. */
  savedImages: MinuiSavedImage[];
  /** `Roms/.res/<folder>.png`, one per layout folder. */
  systems: MinuiImageSlot[];
  maps: MinuiMap[];
  /** Tools the release does not include. */
  paks: MinuiPak[];
}
/** The menu images MinUI reads from the card's `.res` folder. */
export type MinuiMenuName = 'Collections.png' | 'Recently Played.png';
/** `menu/<MinuiMenuName>` or `system/<folder key>`. */
export type MinuiImageSlotId = `menu/${MinuiMenuName}` | `system/${string}`;
export interface MinuiImageSlot {
  slot: MinuiImageSlotId;
  name: string;
  /** `custom` (chosen on the page), `folder` (import), `local` (user default), `default` (built into the app) or `none`. */
  source: 'custom' | 'folder' | 'local' | 'default' | 'none';
  /** The chosen file's name, for a custom image. */
  sourceName: string | null;
  flipped: boolean;
  thumbnail: string | null;
}
export interface MinuiSavedImage { id: string; name: string; thumbnail: string | null; addedAt: string; }
export interface MinuiMap {
  /** The folder's display key, such as `nes`. */
  key: string;
  folder: string;
  name: string;
  source: 'custom' | 'default' | 'none';
  sourceName: string | null;
  /** Lines naming a ROM. */
  entries: number;
}
export interface MinuiPak {
  platform: string;
  name: string;
  /** Built into the app: Reset goes back to the built-in copy. Otherwise the owner added it and Remove drops it. */
  bundled: boolean;
  source: 'custom' | 'default';
  sourceName: string | null;
  addedAt: string | null;
}
export interface MinuiImportSummary { imported: string[]; skipped: string[]; }
export interface MinuiKitUpdate { status: MinuiKitStatus; summary: MinuiImportSummary | null; }

export type MinuiAction = 'install' | 'bootLogo' | 'customizations' | 'tools' | 'shortcuts';
export interface MinuiPlanRequest {
  action: MinuiAction; device: string; logoId?: string | null; keepTools?: string[] | null;
}
export type MinuiRowKind = 'add' | 'keep' | 'replace' | 'rename' | 'note';
export interface MinuiPlanRow { kind: MinuiRowKind; path: string; detail: string | null; }
export interface MinuiPreview {
  planId: string; action: MinuiAction; device: string; rows: MinuiPlanRow[];
  adds: number; replaces: number; renames: number; keeps: number;
  /** Bytes the plan writes. */
  bytes: number;
}
export interface MinuiApplyProgress { done: number; total: number; path: string; }
export interface MinuiApplyReport { folders: number; files: number; replaced: number; renamed: number; }
