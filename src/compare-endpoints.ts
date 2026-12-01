import type { Backend } from './backend/backend';
import type { EndpointRequest } from './backend/contracts';
import type { Drive } from './cards-shared';

/** Compare's independent Source and Destination selections. */
export type EndpointKind = 'list' | 'library' | 'directory' | 'card';
export type EndpointRole = 'source' | 'destination';
export interface FolderClassification {
  name: string; system: string | null;
  status: 'recognized' | 'custom' | 'non-rom' | 'unresolved' | 'ignored'; romLikeFiles: number;
}
/** What the backend allows for one completed comparison. */
export interface Capabilities { copy: boolean; copyBlocker: string | null; cardExtras: boolean; removal: boolean; }

export const endpointKinds: Record<EndpointRole, readonly { id: EndpointKind; label: string }[]> = {
  source: [
    { id: 'list', label: 'Saved ROM list' }, { id: 'library', label: 'Managed library' },
    { id: 'directory', label: 'Custom directory' }, { id: 'card', label: 'SD card' },
  ],
  destination: [
    { id: 'card', label: 'SD card' }, { id: 'directory', label: 'Custom directory' },
    { id: 'library', label: 'Managed library (read-only)' },
  ],
};

export const isManaged = (kind: EndpointKind) => kind === 'list' || kind === 'library';

/** One side's selection. These are session choices and are never saved to a card. */
export class CompareEndpoint {
  drive: Drive | null = null;
  /** ROM folder on the selected card. */
  folder: string | null = null;
  fallback: string | null = null;
  needsFolder = false;
  directory: string | null = null;
  layout: FolderClassification[] = [];

  constructor(private readonly backend: Backend, readonly role: EndpointRole, public kind: EndpointKind) {}

  get title() { return this.role === 'source' ? 'Source' : 'Destination'; }
  /** ROM folder of a card or directory selection. */
  get path() { return this.kind === 'card' ? this.folder : this.kind === 'directory' ? this.directory : null; }
  get unresolved() {
    return isManaged(this.kind) ? [] : this.layout.filter(folder => folder.status === 'unresolved');
  }

  clearCard() {
    this.drive = null;
    this.folder = null;
    this.fallback = null;
    this.needsFolder = false;
    if (this.kind === 'card') this.layout = [];
  }

  /** Why this side cannot be compared yet, without the list choice. */
  blocker(hasLibrary: boolean) {
    if (isManaged(this.kind)) return hasLibrary ? '' : `${this.title}: choose or create a managed library on Setup.`;
    if (this.kind === 'directory') return this.directory ? '' : `${this.title}: choose a directory.`;
    if (!this.drive) return `${this.title}: select an SD card.`;
    if (!this.folder) return `${this.title}: ${this.needsFolder ? 'choose the ROM folder on the SD card.' : 'select or refresh the SD card.'}`;
    return '';
  }

  /** The typed endpoint the backend resolves and validates. */
  request(listId: string): EndpointRequest {
    if (this.kind === 'library') return { kind: 'library' };
    if (this.kind === 'list') return { kind: 'list', profileId: listId };
    if (this.kind === 'directory') return { kind: 'directory', path: this.directory };
    return {
      kind: 'card', root: this.drive?.root, identity: this.drive?.identity,
      fallback: this.fallback, folder: this.folder,
    };
  }

  async resolveCardFolder(drive: Drive, fallback: string | null = null) {
    this.folder = await this.backend.call('resolve_sd_folder', { root: drive.root, identity: drive.identity, fallback });
    this.needsFolder = !this.folder || this.folder === fallback;
    this.fallback = fallback;
    await this.scanLayout();
  }

  /** Finds folders whose names still need a system choice. */
  async scanLayout() {
    this.layout = [];
    if (this.kind === 'directory' && this.directory) {
      this.layout = await this.backend.call('scan_directory_layout', { path: this.directory });
    } else if (this.kind === 'card' && this.drive && this.folder) {
      this.layout = await this.backend.call('scan_folder_layout', {
        root: this.drive.root, identity: this.drive.identity, fallback: this.fallback, sdFolder: this.folder,
      });
    }
  }
}
