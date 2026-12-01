import { ChangeDetectionStrategy, Component, ElementRef, effect, inject, input, signal } from '@angular/core';
import { Backend } from './backend/backend';

const listeners = new WeakMap<Element, () => void>();
const viewport = new IntersectionObserver(entries => {
  for (const entry of entries) {
    if (!entry.isIntersecting) continue;
    viewport.unobserve(entry.target);
    const start = listeners.get(entry.target);
    listeners.delete(entry.target);
    start?.();
  }
}, { rootMargin: '140px' });

const queue: (() => Promise<void>)[] = [];
let inFlight = 0;

function loadQueued() {
  while (inFlight < 6 && queue.length) {
    const load = queue.shift()!;
    inFlight++;
    void load().finally(() => { inFlight--; loadQueued(); });
  }
}

@Component({
  selector: 'rom-thumbnail',
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: { 'aria-hidden': 'true' },
  template: `@if (url(); as image) { <img [src]="image" alt="" width="46" height="34" (error)="retry()"> }`,
})
export class RomThumbnail {
  readonly artwork = input<string>();
  readonly url = signal<string | null>(null);
  private readonly element = inject(ElementRef<HTMLElement>).nativeElement;
  private readonly backend = inject(Backend);
  retry = () => {};

  constructor() {
    effect(onCleanup => {
      const reference = this.artwork();
      this.url.set(null);
      if (!reference) return;

      let live = true;
      let cursor = 0;
      let objectUrl: string | null = null;
      const clear = () => {
        if (objectUrl) URL.revokeObjectURL(objectUrl);
        objectUrl = null;
      };
      const load = async () => {
        if (!live) return;
        try {
          const result = await this.backend.call('read_rom_artwork', { reference, cursor });
          const packet = Array.isArray(result) ? Uint8Array.from(result) : new Uint8Array(result);
          if (!live || packet.byteLength <= 4) return;
          const next = new DataView(packet.buffer, packet.byteOffset, 4).getUint32(0, true);
          if (next <= cursor) return;
          cursor = next;
          const bytes = packet.subarray(4);
          const mime = bytes[0] === 0x89 ? 'image/png' : bytes[0] === 0xff ? 'image/jpeg' : 'image/webp';
          objectUrl = URL.createObjectURL(new Blob([bytes], { type: mime }));
          this.url.set(objectUrl);
        } catch {
          // Unavailable artwork leaves the thumbnail slot empty.
        }
      };
      this.retry = () => {
        clear();
        this.url.set(null);
        queue.push(load);
        loadQueued();
      };
      listeners.set(this.element, () => { queue.push(load); loadQueued(); });
      viewport.observe(this.element);
      onCleanup(() => {
        live = false;
        viewport.unobserve(this.element);
        listeners.delete(this.element);
        clear();
        this.retry = () => {};
      });
    });
  }
}
