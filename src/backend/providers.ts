import type { Provider } from '@angular/core';
import { Backend, NativePlatform } from './backend';
import { TauriBackend } from './tauri-backend';
import { TauriPlatform } from './tauri-platform';

/** Desktop build: Tauri commands, pickers and window. A web demo build replaces this file. */
export function provideBackend(): Provider[] {
  return [
    { provide: Backend, useClass: TauriBackend },
    { provide: NativePlatform, useClass: TauriPlatform },
  ];
}
