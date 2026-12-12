import { invoke } from '@tauri-apps/api/core';

/** Tell the shell which language the home screen shows (the window title follows). */
export function setHomeLanguage(lang: 'vi' | 'en'): Promise<void> {
  return invoke<void>('home_language', { lang });
}

/** Ask the shell to open (or bring forward) the programming window. */
export function openEditor(): Promise<void> {
  return invoke<void>('open_editor');
}
