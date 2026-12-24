import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import type { Lang } from './i18n';

/** Tell the shell which language the home screen shows (window title and system menu follow). */
export function setHomeLanguage(lang: Lang): Promise<void> {
  return invoke<void>('home_language', { lang });
}

/** Ask the shell to open (or bring forward) the programming window. */
export function openEditor(): Promise<void> {
  return invoke<void>('open_editor');
}

/** A language picked in the system menu. */
export function onLanguageChosen(handler: (lang: Lang) => void): Promise<UnlistenFn> {
  return listen<string>('shell://language', (event) => {
    if (event.payload === 'vi' || event.payload === 'en') handler(event.payload);
  });
}

/** Whether the home window is on screen: the shell hides it while the programming window is in front. */
export function onHomeVisible(handler: (visible: boolean) => void): Promise<UnlistenFn> {
  return listen<boolean>('shell://home-visible', (event) => handler(event.payload === true));
}
