/**
 * A rejection as text for the page. Native commands reject with plain strings;
 * a thrown `Error` contributes only its message, never an "Error: " prefix.
 */
export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Systems the folder catalogue does not list but reference data can name. */
const EXTRA_SYSTEM_LABELS: Readonly<Record<string, string>> = { unidentified: 'Unidentified', ps2: 'PlayStation 2' };

/** A system's display name from the `system_options` list. */
export function systemLabel(systems: readonly (readonly [string, string, ...unknown[]])[], id: string): string {
  if (!id) return 'Unknown system';
  return systems.find(([system]) => system === id)?.[1] ?? EXTRA_SYSTEM_LABELS[id] ?? id;
}

/** The last component of a `/` or `\\` separated path. */
export function baseName(path: string): string {
  return path.slice(Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1);
}

/** A path's file name without its extension. A leading dot belongs to the name. */
export function stem(path: string): string {
  const name = baseName(path);
  const dot = name.lastIndexOf('.');
  return dot > 0 ? name.slice(0, dot) : name;
}

const BYTE_UNITS = ['B', 'KB', 'MB', 'GB', 'TB'];

/**
 * A decimal byte size, as card makers and drive labels count it: 512 B,
 * 3.4 MB, 12 GB. Below 10 of a unit it keeps one decimal.
 */
export function formatBytes(bytes: number): string {
  let value = bytes;
  let unit = 0;
  while (value >= 999.5 && unit < BYTE_UNITS.length - 1) {
    value /= 1000;
    unit++;
  }
  return `${Number(value.toFixed(unit === 0 || value >= 9.95 ? 0 : 1))} ${BYTE_UNITS[unit]}`;
}
