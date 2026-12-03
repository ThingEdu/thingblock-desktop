import { invoke } from '@tauri-apps/api/core';

/** Ask the shell to open (or bring forward) the programming window. */
export function openEditor(): Promise<void> {
  return invoke<void>('open_editor');
}
