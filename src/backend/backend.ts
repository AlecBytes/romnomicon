import type { CallArgs, CommandName, ResultOf } from './commands';

/**
 * Backend commands for the shared UI. Inject this instead of calling a native
 * runtime directly; the build selects the implementation in `providers.ts`.
 * A call rejects with the backend's error value unchanged, and progress sinks
 * in the payload receive updates only until the call settles.
 */
export abstract class Backend {
  abstract call<K extends CommandName>(command: K, ...args: CallArgs<K>): Promise<ResultOf<K>>;
}

export interface FolderPickerOptions { title: string; defaultPath?: string; }
export interface FilePickerOptions extends FolderPickerOptions {
  filters: { name: string; extensions: string[] }[];
  /** Allow choosing several files (default true). */
  multiple?: boolean;
}

/** Desktop shell capabilities that are not backend commands: pickers and the window. */
export abstract class NativePlatform {
  /** Whether the app controls its own window size (false in a browser, where the browser window decides). */
  readonly resizableWindow: boolean = true;
  /** Asks for one folder; `null` when the picker is dismissed. */
  abstract chooseFolder(options: FolderPickerOptions): Promise<string | null>;
  /** Asks for one or more folders; `null` when the picker is dismissed. */
  abstract chooseFolders(options: FolderPickerOptions): Promise<string[] | null>;
  /** Asks for one or more files; `null` when the picker is dismissed. */
  abstract chooseFiles(options: FilePickerOptions): Promise<string[] | null>;
  /** Calls `listener` whenever the app window is resized. Resolves to an unsubscribe function. */
  abstract onWindowResized(listener: () => void): Promise<() => void>;
  /** Current inner window size in logical pixels. */
  abstract windowLogicalSize(): Promise<{ width: number; height: number }>;
}

/**
 * Provided only by the web demo build. Its presence shows the demo banner;
 * `reset()` discards every simulated change and starts again from the sample data.
 */
export abstract class DemoMode {
  abstract reset(): void;
  /**
   * Simulates removing or inserting a registered card so the demo can show
   * automatic backups on connection. The desktop detects real drives instead.
   */
  abstract setCardConnected(cardId: string, connected: boolean): Promise<void>;
}
