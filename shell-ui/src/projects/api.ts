import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

/** One saved project, as the list shows it. Never a content, never a token. */
export interface ProjectRow {
  id: string;
  title: string;
  rev: number;
  sizeBytes: number;
  updatedAt: string;
}

export interface ProjectList {
  projects: ProjectRow[];
  canSave: boolean;
}

/** The code a `projects_*` command rejects with: the service's, or `offline`, `other_account`, `off`. */
export function problemCode(error: unknown): string {
  const code = (error as { code?: unknown } | null | undefined)?.code;
  return typeof code === 'string' ? code : 'UNAVAILABLE';
}

export const projects = {
  list: () => invoke<ProjectList>('projects_list'),
  cancelOpen: () => invoke<void>('projects_cancel_open'),
  open: (id: string, title: string) => invoke<void>('projects_open', { id, title }),
  rename: (id: string, title: string) => invoke<unknown>('projects_rename', { id, title }),
  remove: (id: string) => invoke<void>('projects_delete', { id }),
  download: (id: string, title: string) => invoke<'saved' | 'cancelled'>('projects_download', { id, title }),
};

export type HomeTarget = 'devices' | 'projects' | 'sign_in';

/** The programming window asked for one of the home screen's places. */
export function onHomeTarget(handler: (target: HomeTarget) => void): Promise<UnlistenFn> {
  return listen<HomeTarget>('shell://home-target', (event) => handler(event.payload));
}
