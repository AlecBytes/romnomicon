/** MinUI card setup contracts; mirrors `core/src/minui` and `src-tauri/src/minui.rs`. */

export type MinuiLogoFormat = 'jpeg' | 'bmp';
export interface MinuiBootLogoSpec {
  file: string; format: MinuiLogoFormat; width: number; height: number; rotation: number; gzipLimit: number | null;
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
export interface MinuiCardImportView {
  source: string; importedAt: string; maps: string[]; systemImages: string[]; paks: string[]; menuImages: string[];
}
export interface MinuiBootLogo {
  id: string; name: string; rotation: number;
  /** An upright PNG preview as a data URL. */
  thumbnail: string | null;
  /** Per device: why the logo cannot be used there, or `null` when it is ready. */
  devices: { device: string; issue: string | null }[];
}
export interface MinuiKitStatus {
  config: MinuiConfig;
  release: MinuiReleaseView | null;
  assets: MinuiAssetsView | null;
  card: MinuiCardImportView | null;
  logos: MinuiBootLogo[];
}
export interface MinuiImportSummary { imported: string[]; skipped: string[]; }
export interface MinuiKitUpdate { status: MinuiKitStatus; summary: MinuiImportSummary | null; }

export type MinuiAction = 'install' | 'bootLogo' | 'tools' | 'shortcuts';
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
