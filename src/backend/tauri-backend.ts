import { Injectable } from '@angular/core';
import { Channel, invoke } from '@tauri-apps/api/core';
import { Backend } from './backend';
import type { CallArgs, CommandName, ResultOf } from './commands';

/**
 * Desktop backend: forwards each command to the Tauri command of the same name.
 * Function-valued payload fields (progress sinks) travel as Tauri channels that
 * are detached once the command settles. Errors are passed through unchanged.
 */
@Injectable()
export class TauriBackend extends Backend {
  async call<K extends CommandName>(command: K, ...[args]: CallArgs<K>): Promise<ResultOf<K>> {
    const channels: Channel<unknown>[] = [];
    let payload: Record<string, unknown> | undefined;
    if (args !== undefined) {
      payload = {};
      for (const [key, value] of Object.entries(args as Record<string, unknown>)) {
        if (typeof value === 'function') {
          const channel = new Channel<unknown>();
          channel.onmessage = value as (update: unknown) => void;
          channels.push(channel);
          payload[key] = channel;
        } else {
          payload[key] = value;
        }
      }
    }
    try {
      return await invoke<ResultOf<K>>(command, payload);
    } finally {
      for (const channel of channels) channel.onmessage = () => {};
    }
  }
}
