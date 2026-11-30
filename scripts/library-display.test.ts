import assert from 'node:assert/strict';
import test from 'node:test';
import { initialLibrarySystem, libraryDisplayName } from '../src/library-display.ts';

const path = 'psx/Example/Managed Filename.m3u';
const name = (status: string, evidence: unknown) =>
  libraryDisplayName('canonical', { path, status, evidence: JSON.stringify(evidence) });
const strong = (filename: string) => ({ filename, strongHash: true });

test('canonical Library names use one confirmed cartridge or disc reference', () => {
  assert.equal(name('identified', { profile: 'raw-v1', candidates: [strong('Official Title (Rev 1.1).gba')] }),
    'Official Title (Rev 1.1)');
  assert.equal(name('identified', { profile: 'disc-v1', candidates: [strong('Official Disc Vol. 1')] }),
    'Official Disc Vol. 1');
});

test('unconfirmed and legacy records show their exact managed filename', () => {
  const fallback = 'Managed Filename.m3u';
  const candidate = { profile: 'disc-v1', candidates: [strong('Possible Disc')] };
  for (const status of ['ambiguous', 'unidentified', 'unsupported identification']) {
    assert.equal(name(status, candidate), fallback);
  }
  assert.equal(name('identified', { profile: 'disc-v1', candidates: [strong('Disc 1'), strong('Disc 2')] }), fallback);
  assert.equal(name('identified', { profile: 'raw-v1', candidates: [{ filename: 'Weak.gb', strongHash: false }] }), fallback);
  assert.equal(name('identified', { profile: 'raw-v1', candidates: [strong(' ')] }), fallback);
  assert.equal(name('identified', null), fallback);
  assert.equal(libraryDisplayName('canonical', { path, status: 'identified', evidence: 'raw-v1' }), fallback);
});

test('explicit Library destinations take precedence over remembered systems', () => {
  const systems = ['gb', 'gba', 'snes'];
  assert.equal(initialLibrarySystem(systems, 'snes', 'gba', true), 'snes');
  assert.equal(initialLibrarySystem(systems, 'snes', 'gba', false), 'snes');
  assert.equal(initialLibrarySystem(systems, 'nes', 'gba', true), 'gba');
  assert.equal(initialLibrarySystem(systems, null, 'gba', false), 'gb');
  assert.equal(initialLibrarySystem(systems, null, 'nes', true), 'gb');
  assert.equal(initialLibrarySystem([], 'snes', 'gba', true), null);
});
