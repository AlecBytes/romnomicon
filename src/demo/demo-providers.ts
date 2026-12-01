import type { Provider } from '@angular/core';
import { Backend, NativePlatform } from '../backend/backend';
import { DemoBackend } from './demo-backend';
import { DemoPlatform } from './demo-platform';

/**
 * Web demo build: in-memory simulated backend and browser-safe platform. The
 * demo build configuration (issue #12) swaps this in for `backend/providers.ts`.
 * `DemoBackend` is also provided directly so the demo banner can reset it.
 */
export function provideBackend(): Provider[] {
  const backend = new DemoBackend();
  return [
    { provide: DemoBackend, useValue: backend },
    { provide: Backend, useValue: backend },
    { provide: NativePlatform, useValue: new DemoPlatform(backend.state) },
  ];
}
