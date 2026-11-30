import { ChangeDetectorRef, Component, EventEmitter, inject, Input, OnInit, Output } from '@angular/core';
import { invoke } from '@tauri-apps/api/core';
import { RomThumbnail } from './rom-thumbnail';
import { systemArtwork } from './system-artwork';
import {
  LibraryProgress, LibraryStatus, ProgressTracker, RecordRow, STATUS, SystemOption,
  formatDate, gigabytes, statusHelp, statusLabel, systemName,
} from './library-shared';

interface CatalogueRow { system: string; path: string; artwork?: string; }
interface SystemGroup { id: string; name: string; records: RecordRow[]; unavailable: number; bytes: number; }
interface Evidence { reference?: { provider: string; snapshot: string } | null; dataset?: string | null; candidates?: { filename: string; strongHash: boolean }[]; }

/** Library page: browse the managed collection by system, inspect ROMs, run index maintenance. */
@Component({ selector: 'library-browser', imports: [RomThumbnail, LibraryProgress], templateUrl: './library-browser.html' })
export class LibraryBrowser implements OnInit {
  @Input() systems: SystemOption[] = [];
  @Input() sidebarWidth = 260;
  @Input() romRoot: string | null = null;
  @Input() initialSystem: string | null = null;
  @Output() importRequested = new EventEmitter<void>();
  @Output() changed = new EventEmitter<void>();
  @Output() activity = new EventEmitter<string>();
  private cd = inject(ChangeDetectorRef);
  readonly tracker = new ProgressTracker();
  readonly statuses = Object.entries(STATUS).map(([id, s]) => ({ id, ...s }));
  readonly systemArtwork = systemArtwork;
  readonly failedLogos = new Set<string>();
  statusLabel = statusLabel; statusHelp = statusHelp; gigabytes = gigabytes; date = formatDate;

  status: LibraryStatus | null = null;
  artwork = new Map<string, string>();
  groups: SystemGroup[] = [];
  current: string | null = null;
  selectedId: string | null = null;
  query = ''; identification = ''; unavailableOnly = false;
  busy = ''; error = ''; notes: string[] = []; copied = '';

  async ngOnInit() { await this.run('Loading library', () => this.load()); }

  async load() {
    this.status = await invoke<LibraryStatus>('library_status');
    this.artwork.clear();
    if (this.status.online && this.romRoot) {
      try {
        for (const row of await invoke<CatalogueRow[]>('catalogue', { folder: this.romRoot }))
          if (row.artwork) this.artwork.set(`${row.system}/${row.path}`, row.artwork);
      } catch { /* Thumbnails are optional; the collection still loads. */ }
    }
    const bySystem = new Map<string, SystemGroup>();
    for (const r of this.status.records) {
      const id = this.systemOf(r);
      let g = bySystem.get(id);
      if (!g) { g = { id, name: systemName(this.systems, id), records: [], unavailable: 0, bytes: 0 }; bySystem.set(id, g); }
      g.records.push(r);
      g.bytes += r.files.reduce((n, f) => n + f.hashes.size, 0) || r.hashes.size;
      if (!r.available) g.unavailable++;
    }
    for (const g of bySystem.values()) g.records.sort((a, b) => this.filename(a).localeCompare(this.filename(b)));
    this.groups = [...bySystem.values()].sort((a, b) => a.name.localeCompare(b.name));
    if (!this.current || !bySystem.has(this.current))
      this.current = this.initialSystem && bySystem.has(this.initialSystem) ? this.initialSystem : this.groups[0]?.id ?? null;
    if (this.selectedId && !this.status.records.some(r => r.id === this.selectedId)) this.selectedId = null;
  }

  async run(label: string, task: () => Promise<void>) {
    if (this.busy) return;
    this.busy = label; this.tracker.reset(); this.error = ''; this.activity.emit(label);
    try { await task(); } catch (e) { this.error = String(e); }
    finally { this.busy = ''; this.activity.emit(''); this.cd.markForCheck(); }
  }

  maintenance(action: 'scan' | 'verify' | 'backup', label: string) {
    return this.run(label, async () => {
      this.notes = [];
      const notes = await invoke<string[]>('library_maintenance', { action, progress: this.tracker.channel(() => this.cd.markForCheck()) });
      this.notes = notes.length ? notes : [action === 'scan' ? 'Scan complete. No changes found.' : action === 'verify' ? 'Every file verified.' : 'Done.'];
      await this.load();
      this.changed.emit();
    });
  }
  cancel() { void invoke('cancel_library_job'); }

  systemOf(r: RecordRow) { return r.path.slice(0, r.path.indexOf('/')); }
  filename(r: RecordRow) { return r.path.slice(r.path.lastIndexOf('/') + 1); }
  thumbnail(r: RecordRow) { return this.artwork.get(r.path); }
  get group() { return this.groups.find(g => g.id === this.current) ?? null; }
  get visible() {
    const q = this.query.trim().toLowerCase();
    return (this.group?.records ?? []).filter(r =>
      (!q || r.path.toLowerCase().includes(q)) &&
      (!this.identification || r.status === this.identification) &&
      (!this.unavailableOnly || !r.available));
  }
  get selected() { return this.status?.records.find(r => r.id === this.selectedId) ?? null; }
  get totalBytes() { return this.groups.reduce((n, g) => n + g.bytes, 0); }
  get totalRoms() { return this.status?.records.length ?? 0; }
  pickSystem(id: string) { this.current = id; this.selectedId = null; }
  select(r: RecordRow) { this.selectedId = this.selectedId === r.id ? null : r.id; }
  evidence(r: RecordRow): Evidence { try { return JSON.parse(r.evidence) as Evidence; } catch { return {}; } }
  async copy(label: string, value: string) {
    try { await navigator.clipboard.writeText(value); this.copied = label; } catch { this.copied = ''; }
    this.cd.markForCheck();
    setTimeout(() => { if (this.copied === label) { this.copied = ''; this.cd.markForCheck(); } }, 1500);
  }
}
