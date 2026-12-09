import { ChangeDetectorRef, Component, EventEmitter, inject, Input, OnInit, Output } from '@angular/core';
import { Backend } from './backend/backend';
import type { LibraryArtworkRow } from './backend/contracts';
import { initialLibrarySystem, libraryDisplayDefaults, libraryDisplayName, type LibraryDisplaySettings } from './library-display';
import { RomThumbnail } from './rom-thumbnail';
import { systemArtwork } from './system-artwork';
import {
  LibraryProgress, LibraryStatus, ProgressTracker, RecordRow, STATUS, SystemOption,
  formatDate, statusHelp, statusLabel,
} from './library-shared';
import { errorMessage, formatBytes, systemLabel } from './ui-shared';

interface SystemGroup { id: string; name: string; records: RecordRow[]; unavailable: number; bytes: number; }
interface Evidence { reference?: { provider: string; snapshot: string } | null; dataset?: string | null; candidates?: { filename: string; strongHash: boolean }[]; }

/** Library page: browse the managed collection by system, inspect ROMs, run index maintenance. */
@Component({ selector: 'library-browser', imports: [RomThumbnail, LibraryProgress], templateUrl: './library-browser.html' })
export class LibraryBrowser implements OnInit {
  @Input() systems: SystemOption[] = [];
  @Input() display: LibraryDisplaySettings = libraryDisplayDefaults;
  @Input() initialSystem: string | null = null;
  @Output() importRequested = new EventEmitter<void>();
  @Output() changed = new EventEmitter<void>();
  @Output() activity = new EventEmitter<string>();
  @Output() systemVisited = new EventEmitter<{ libraryId: string; system: string }>();
  private cd = inject(ChangeDetectorRef);
  private readonly backend = inject(Backend);
  readonly tracker = new ProgressTracker();
  readonly statuses = Object.entries(STATUS).map(([id, s]) => ({ id, ...s }));
  readonly systemArtwork = systemArtwork;
  readonly failedLogos = new Set<string>();
  statusLabel = statusLabel; statusHelp = statusHelp; formatBytes = formatBytes; date = formatDate;

  status: LibraryStatus | null = null;
  private artwork = new Map<string, LibraryArtworkRow>();
  private titles = new Map<string, string>();
  groups: SystemGroup[] = [];
  current: string | null = null;
  selectedId: string | null = null;
  query = ''; identification = ''; unavailableOnly = false;
  busy = ''; error = ''; notes: string[] = []; copied = '';

  async ngOnInit() { await this.run('Loading library', () => this.load(this.initialSystem)); }

  private async load(requestedSystem: string | null = null) {
    this.status = await this.backend.call('library_status');
    this.artwork.clear();
    const binding = this.status.binding;
    if (this.status.online && binding && (this.display.listingArt !== 'none' || this.display.detailsArt !== 'none')) {
      try {
        const rows = await this.backend.call('library_artwork', { libraryId: binding.id });
        this.artwork = new Map(rows.map(row => [row.id, row]));
      } catch { /* Thumbnails are optional; the collection still loads. */ }
    }
    this.titles = new Map(this.status.records.map(r => [r.id, libraryDisplayName(this.display.displayNames, r)]));
    const bySystem = new Map<string, SystemGroup>();
    for (const r of this.status.records) {
      const id = this.systemOf(r);
      let g = bySystem.get(id);
      if (!g) { g = { id, name: systemLabel(this.systems, id), records: [], unavailable: 0, bytes: 0 }; bySystem.set(id, g); }
      g.records.push(r);
      g.bytes += r.files.reduce((n, f) => n + f.hashes.size, 0) || r.hashes.size;
      if (!r.available) g.unavailable++;
    }
    for (const g of bySystem.values()) {
      g.records.sort((a, b) => this.title(a).localeCompare(this.title(b)) || a.path.localeCompare(b.path));
    }
    this.groups = [...bySystem.values()].sort((a, b) => a.name.localeCompare(b.name));
    if (!this.current || !bySystem.has(this.current)) {
      this.current = initialLibrarySystem(
        this.groups.map(g => g.id), requestedSystem, this.status.last_system, this.display.rememberLastSystem,
      );
    }
    if (requestedSystem && this.current === requestedSystem) this.recordVisit(requestedSystem);
    if (this.selectedId && !this.group?.records.some(r => r.id === this.selectedId)) this.selectedId = null;
  }

  async run(label: string, task: () => Promise<void>) {
    if (this.busy) return;
    this.busy = label; this.tracker.reset(); this.error = ''; this.activity.emit(label);
    try { await task(); } catch (e) { this.error = errorMessage(e); }
    finally { this.busy = ''; this.activity.emit(''); this.cd.markForCheck(); }
  }

  maintenance(action: 'scan' | 'verify' | 'backup', label: string) {
    return this.run(label, async () => {
      this.notes = [];
      const notes = await this.backend.call('library_maintenance', { action, progress: this.tracker.sink(() => this.cd.markForCheck()) });
      this.notes = notes.length ? notes : [action === 'scan' ? 'Scan complete. No changes found.' : action === 'verify' ? 'Every file verified.' : 'Done.'];
      await this.load();
      this.changed.emit();
    });
  }
  cancel() { void this.backend.call('cancel_library_job'); }

  systemOf(r: RecordRow) { return r.path.slice(0, r.path.indexOf('/')); }
  title(r: RecordRow) { return this.titles.get(r.id) ?? r.path; }
  thumbnail(r: RecordRow, slot: 'listing' | 'details') { return this.artwork.get(r.id)?.[slot] ?? undefined; }
  get group() { return this.groups.find(g => g.id === this.current) ?? null; }
  get visible() {
    const q = this.query.trim().toLowerCase();
    return (this.group?.records ?? []).filter(r =>
      (!q || this.title(r).toLowerCase().includes(q) || r.path.toLowerCase().includes(q)) &&
      (!this.identification || r.status === this.identification) &&
      (!this.unavailableOnly || !r.available));
  }
  get selected() { return this.status?.records.find(r => r.id === this.selectedId) ?? null; }
  get totalBytes() { return this.groups.reduce((n, g) => n + g.bytes, 0); }
  get totalRoms() { return this.status?.records.length ?? 0; }
  pickSystem(id: string) {
    if (this.busy) return;
    this.current = id;
    this.selectedId = null;
    this.recordVisit(id);
  }
  private recordVisit(system: string) {
    const binding = this.status?.binding;
    if (this.display.rememberLastSystem && binding) this.systemVisited.emit({ libraryId: binding.id, system });
  }
  select(r: RecordRow) { this.selectedId = this.selectedId === r.id ? null : r.id; }
  evidence(r: RecordRow): Evidence { try { return JSON.parse(r.evidence) as Evidence; } catch { return {}; } }
  async copy(label: string, value: string) {
    try { await navigator.clipboard.writeText(value); this.copied = label; } catch { this.copied = ''; }
    this.cd.markForCheck();
    setTimeout(() => { if (this.copied === label) { this.copied = ''; this.cd.markForCheck(); } }, 1500);
  }
}
