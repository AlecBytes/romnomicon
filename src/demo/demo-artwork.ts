import { isCover } from './seed-validate';

/** Artwork reference for a library entry; resolved only by this backend. */
export const artReference = (entryId: string) => `demo:${entryId}`;
export const referenceEntry = (reference: string) => (reference.startsWith('demo:') ? reference.slice(5) : null);

const cache = new Map<string, Promise<Uint8Array>>();

/** Loads local box art once per page load. Rejects anything else. */
export function fetchArt(url: string, fetcher: typeof fetch = fetch): Promise<Uint8Array> {
  if (!isCover(url)) return Promise.reject('Demo artwork must be a local cover.');
  let pending = cache.get(url);
  if (!pending) {
    pending = fetcher(url, { redirect: "error", mode: "same-origin" }).then(async response => {
      if (!response.ok) throw `Artwork request returned HTTP ${response.status}.`;
      return new Uint8Array(await response.arrayBuffer());
    });
    pending.catch(() => cache.delete(url));
    cache.set(url, pending);
  }
  return pending;
}

/**
 * Builds the `read_rom_artwork` packet: a little-endian u32 next cursor followed
 * by the image bytes. A packet of 4 bytes or fewer means no further candidate.
 * The demo has one candidate per entry, so cursor 0 returns it and later cursors end.
 */
export function artworkPacket(image: Uint8Array | null): ArrayBuffer {
  if (!image) return new ArrayBuffer(0);
  const packet = new Uint8Array(4 + image.byteLength);
  new DataView(packet.buffer).setUint32(0, 1, true);
  packet.set(image, 4);
  return packet.buffer;
}

export function clearArtCache() {
  cache.clear();
}
