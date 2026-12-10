import { Injectable } from '@angular/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { open } from '@tauri-apps/plugin-dialog';
import { NativePlatform, type FilePickerOptions, type FolderPickerOptions } from './backend';

/** Desktop pickers and window access through Tauri. */
@Injectable()
export class TauriPlatform extends NativePlatform {
  async chooseFolder({ title, defaultPath }: FolderPickerOptions) {
    const folder = await open({ directory: true, multiple: false, title, defaultPath });
    return typeof folder === 'string' ? folder : null;
  }

  async chooseFolders({ title, defaultPath }: FolderPickerOptions) {
    const folders = await open({ directory: true, multiple: true, title, defaultPath });
    return folders ?? null;
  }

  async chooseFiles({ title, defaultPath, filters, multiple = true }: FilePickerOptions) {
    if (!multiple) {
      const file = await open({ directory: false, multiple: false, title, defaultPath, filters });
      return file ? [file] : null;
    }
    const files = await open({ directory: false, multiple: true, title, defaultPath, filters });
    return files ?? null;
  }

  onWindowResized(listener: () => void) {
    return getCurrentWindow().onResized(() => listener());
  }

  async windowLogicalSize() {
    const window = getCurrentWindow();
    const [physicalSize, scaleFactor] = await Promise.all([window.innerSize(), window.scaleFactor()]);
    return {
      width: Math.round(physicalSize.width / scaleFactor),
      height: Math.round(physicalSize.height / scaleFactor),
    };
  }
}
