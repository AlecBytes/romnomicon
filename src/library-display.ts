import type { ScrapeMedia } from './artwork-scraper';
import { baseName } from './ui-shared';

export type LibraryRomArt = ScrapeMedia | 'none';
export type LibraryNameConvention = 'canonical';

export interface LibraryDisplaySettings {
  listingArt: LibraryRomArt;
  detailsArt: LibraryRomArt;
  systemArt: 'none' | 'logo';
  displayNames: LibraryNameConvention;
  artworkFallback: boolean;
  density: 'compact' | 'standard' | 'comfortable';
  rememberLastSystem: boolean;
}

export const libraryDisplayDefaults: LibraryDisplaySettings = {
  listingArt: 'boxArt',
  detailsArt: 'boxArt',
  systemArt: 'logo',
  displayNames: 'canonical',
  artworkFallback: false,
  density: 'standard',
  rememberLastSystem: true,
};

interface NameEvidence {
  profile?: string;
  candidates?: { filename?: string; strongHash?: boolean }[];
}

function canonicalTitle(status: string, evidence: string): string | undefined {
  if (status !== 'identified') return;

  let match: NameEvidence | null;
  try {
    match = JSON.parse(evidence);
  } catch {
    return;
  }
  if (!Array.isArray(match?.candidates) || match.candidates.length !== 1) return;

  const [candidate] = match.candidates;
  if (candidate?.strongHash !== true || typeof candidate.filename !== 'string') return;
  const name = candidate.filename.trim();
  if (match.profile === 'disc-v1') return name || undefined;
  if (match.profile === 'raw-v1') return name.replace(/\.[^.]+$/, '') || undefined;
}

export function libraryDisplayName(
  convention: LibraryNameConvention,
  record: { status: string; evidence: string; path: string },
): string {
  const filename = baseName(record.path);
  switch (convention) {
    case 'canonical':
      return canonicalTitle(record.status, record.evidence) ?? filename;
  }
}

export function initialLibrarySystem(
  systems: readonly string[],
  requested: string | null,
  remembered: string | null,
  remember: boolean,
): string | null {
  if (requested && systems.includes(requested)) return requested;
  if (remember && remembered && systems.includes(remembered)) return remembered;
  return systems[0] ?? null;
}
