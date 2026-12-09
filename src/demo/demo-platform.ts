import { NativePlatform, type FilePickerOptions, type FolderPickerOptions } from '../backend/backend';
import type { DemoState } from './demo-state';

/**
 * Browser stand-in for native pickers and the app window. A browser cannot open
 * a real folder picker, so each picker answers with the scenario's fictional
 * folder for its title; card ROM folder pickers answer `<card root>Roms`.
 * Unknown pickers behave as if the owner cancelled.
 */
export class DemoPlatform extends NativePlatform {
  override readonly resizableWindow = false;

  constructor(private readonly state: DemoState) {
    super();
  }

  async chooseFolder({ title, defaultPath }: FolderPickerOptions) {
    if (/^Choose the ROM folder on (this|the SD) card$/.test(title) && defaultPath) return `${defaultPath}Roms`;
    if (title === 'Choose the SD card BIOS folder' && defaultPath) return `${defaultPath}BIOS`;
    const answer = this.state.pickers[title];
    return typeof answer === 'string' ? answer : Array.isArray(answer) ? answer[0] ?? null : null;
  }

  async chooseFolders({ title }: FolderPickerOptions) {
    const answer = this.state.pickers[title];
    return typeof answer === 'string' ? [answer] : Array.isArray(answer) && answer.length ? [...answer] : null;
  }

  async chooseFiles({ title }: FilePickerOptions) {
    const answer = this.state.pickers[title];
    return typeof answer === 'string' ? [answer] : Array.isArray(answer) && answer.length ? [...answer] : null;
  }

  async onWindowResized(listener: () => void) {
    const handler = () => listener();
    window.addEventListener('resize', handler);
    return () => window.removeEventListener('resize', handler);
  }

  async windowLogicalSize() {
    return { width: Math.round(window.innerWidth), height: Math.round(window.innerHeight) };
  }
}
