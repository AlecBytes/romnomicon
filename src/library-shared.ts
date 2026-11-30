import { ChangeDetectionStrategy, Component, input, output } from '@angular/core';
import { Channel } from '@tauri-apps/api/core';

export type SystemOption = [string, string, string[]];
export interface Hashes { size: number; crc: string; md5: string; sha1: string; sha256: string; }
export interface RecordRow {
  id: string; path: string; status: string; evidence: string; available: boolean;
  sources: string[]; hashes: Hashes; files: { path: string; hashes: { size: number; sha256: string } }[];
}
export interface LibraryStatus {
  recoverable: boolean; retry: string[]; binding: { root: string; id: string } | null;
  online: boolean; message: string; records: RecordRow[]; scanned: number; last_system: string | null;
}
export interface Progress { phase: string; current: string; items_done: number; items_total: number; bytes_done: number; bytes_total: number; }

export const STATUS: Record<string, { label: string; help: string }> = {
  identified: { label: 'Identified', help: 'Matched the bundled reference data (No-Intro for cartridges, Redump for discs). Cartridges and single CHDs are copied under their official name; cue/bin and M3U sets keep their filenames.' },
  unidentified: { label: 'Unidentified', help: 'Not found in the bundled reference data (for example a hack, translation, bad dump, or a system it does not cover). Copied under its current filename.' },
  ambiguous: { label: 'Possible match', help: 'Only a weak (CRC-only) or conflicting reference match. Copied under its current filename.' },
  'unsupported identification': { label: 'Not identifiable', help: 'Archives, arcade sets, standalone ISOs and discs of systems without disc reference data cannot be identified in this release. Copied as-is.' },
};
export const statusLabel = (s: string) => STATUS[s]?.label ?? s;
export const statusHelp = (s: string) => STATUS[s]?.help ?? '';
export const systemName = (systems: SystemOption[], id: string) => systems.find(s => s[0] === id)?.[1] ?? id;

export function gigabytes(n: number) {
  return n >= 1e9 ? (n / 1e9).toFixed(1) + ' GB' : n >= 1e6 ? (n / 1e6).toFixed(0) + ' MB' : Math.round(n / 1e3) + ' KB';
}
export function formatDate(seconds: number) { return seconds ? new Date(seconds * 1000).toLocaleString() : 'Never'; }

/** Tracks progress messages from a library job: plain text or structured progress. */
export class ProgressTracker {
  progress: Progress | null = null;
  current = '';
  private phaseStarted = 0;
  reset() { this.progress = null; this.current = ''; }
  channel(onUpdate: () => void) {
    const c = new Channel<string | Progress>();
    c.onmessage = p => {
      if (typeof p === 'string') this.current = p;
      else {
        if (p.phase !== this.progress?.phase) this.phaseStarted = Date.now();
        this.progress = p;
      }
      onUpdate();
    };
    return c;
  }
  remaining(p: Progress) {
    const elapsed = Date.now() - this.phaseStarted;
    if (!p.bytes_done || elapsed < 3000 || p.bytes_done >= p.bytes_total) return '';
    const s = Math.round(elapsed * (p.bytes_total - p.bytes_done) / p.bytes_done / 1000);
    return ' · about ' + (s < 60 ? s + ' s' : Math.round(s / 60) + ' min') + ' left';
  }
}

@Component({
  selector: 'library-progress',
  changeDetection: ChangeDetectionStrategy.Default,
  template: `<div role="status" class="message library-progress">
  <div class="library-progress-head"><strong [id]="labelId">{{ label() }}</strong><button type="button" (click)="cancel.emit()">Cancel</button></div>
  <progress [attr.aria-labelledby]="labelId" [attr.value]="tracker().progress?.bytes_total ? tracker().progress!.bytes_done : null" [attr.max]="tracker().progress?.bytes_total || 1"></progress>
  @if (tracker().progress; as p) {
    @if (p.bytes_total) {
      <p>{{ p.phase === 'import' ? 'Copying and verifying' : 'Fingerprinting' }} ROM {{ p.items_done + 1 > p.items_total ? p.items_total : p.items_done + 1 }} of {{ p.items_total }} · {{ gb(p.bytes_done) }} of {{ gb(p.bytes_total) }} ({{ percent(p) }}%){{ tracker().remaining(p) }}</p>
    } @else if (p.phase === 'discover') {
      <p>Finding ROMs… {{ p.items_done }} found so far</p>
    }
    <p class="result-path">{{ p.current }}</p>
  } @else if (tracker().current) {
    <p class="result-path">{{ tracker().current }}</p>
  }
</div>`,
})
export class LibraryProgress {
  readonly label = input.required<string>();
  readonly tracker = input.required<ProgressTracker>();
  readonly cancel = output<void>();
  readonly labelId = 'library-progress-' + Math.random().toString(36).slice(2);
  gb = gigabytes;
  percent(p: Progress) { return Math.min(100, Math.floor(p.bytes_done * 100 / (p.bytes_total || 1))); }
}
