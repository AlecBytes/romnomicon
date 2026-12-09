import type { SaveBackupSummary, SessionStatus } from './backend/save-backup';
import type { SaveKind } from './backend/save-discovery';

/** Labels shared by the Saves page and a card's save backups. */
export const saveKindLabels: Readonly<Record<SaveKind, string>> = {
  save: 'Save', rtc: 'Clock', state: 'State', statePreview: 'State preview', stateDisc: 'Disc note',
};

export const sessionStatusLabels: Readonly<Record<SessionStatus, string>> = {
  complete: 'Complete', partial: 'Partial', interrupted: 'Interrupted',
};

/** "slot 2" or "auto-resume slot" for a numbered save; empty without a slot. */
export function saveSlotLabel(save: { slot: string | null; autoSlot?: boolean }): string {
  if (!save.slot) return '';
  return save.autoSlot ? 'auto-resume slot' : `slot ${save.slot}`;
}

/** "3 new · 1 changed · 2 unchanged" for the parts of a session that happened. */
export function countsLine(session: Pick<SaveBackupSummary, 'counts'>): string {
  const { counts } = session;
  const parts: [number, string][] = [
    [counts.new, 'new'], [counts.changed, 'changed'], [counts.unchanged, 'unchanged'], [counts.failed, 'failed'],
    [counts.missing, 'missing'], [counts.notCopied, 'not copied'],
  ];
  return parts.filter(([count]) => count > 0).map(([count, label]) => `${count} ${label}`).join(' · ') || 'No files';
}
