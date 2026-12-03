import type { Provider } from '@angular/core';
import { Backend, DemoMode, NativePlatform } from '../backend/backend';
import { DemoBackend } from './demo-backend';
import { DemoPlatform } from './demo-platform';

/**
 * Web demo build: in-memory simulated backend and browser-safe platform. The
 * `demo` build configuration in angular.json swaps this file in for
 * `backend/providers.ts`, which is why it exports the same `provideBackend` name.
 */
export function provideBackend(): Provider[] {
  const backend = new DemoBackend();
  const demo: DemoMode = {
    // Reloading rebuilds the backend from the seed and clears every page's
    // state, running jobs and dialogs together; nothing survives in storage.
    reset: () => {
      backend.reset();
      window.location.reload();
    },
    setCardConnected: (cardId, connected) => backend.setCardConnected(cardId, connected),
  };
  return [
    { provide: DemoBackend, useValue: backend },
    { provide: Backend, useValue: backend },
    { provide: NativePlatform, useValue: new DemoPlatform(backend.state) },
    { provide: DemoMode, useValue: demo },
  ];
}
