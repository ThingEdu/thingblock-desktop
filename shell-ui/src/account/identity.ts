import { invoke } from '@tauri-apps/api/core';
import type { Capabilities } from '../tiles';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

/** Everything the home screen may know about the session. Never a token. */
export interface IdentityState {
  state: 'guest' | 'signed_in' | 'offline' | 'expired';
  sub?: string | null;
  kind?: 'adult' | 'student' | null;
  displayName?: string | null;
  /** An adult's own e-mail; after a session ran out, the one to fill in. */
  email?: string | null;
  remembered: boolean;
  /** `disabled` when the account was switched off while signed in. */
  reason?: string | null;
  /** The kept session is still being looked for: `guest` does not mean signed out yet. */
  restoring?: boolean;
}

export const GUEST: IdentityState = { state: 'guest', remembered: false };

export interface IdentityError {
  code: string;
  retryAfterSec?: number | null;
  scope?: string | null;
  attemptsLeft?: number | null;
  rule?: string | null;
}

export type LoginOutcome =
  | { next: 'signed_in' }
  | { next: 'need_code'; email: string }
  | { next: 'password_change'; expiresAt: number };

export type VerifyResult = { next: 'signed_in' } | { next: 'sign_in' };
export type ResetResult = { next: 'signed_in' } | { next: 'verify_email' } | { next: 'sign_in' };
export interface ResendResult {
  nextResendInSec?: number | null;
  resendsLeftThisHour?: number | null;
}
export type Power = 'on' | 'off' | 'unknown';

/** One channel of a device; `element` is sent back to switch just this one. */
export interface DeviceChannel {
  element: number;
  label: string;
  power: Power;
  /** `false`: taken as done without the device saying so. */
  confirmed?: boolean | null;
}

/** One device of the list. No token ever. */
export interface DeviceRow {
  id: string;
  name: string;
  kind: string;
  room?: string | null;
  /** `on` when any channel is on. */
  power: Power;
  channels?: DeviceChannel[];
  /** Only a device with `power` can be switched. */
  capabilities?: string[];
  /** 0 to 100, when the service reports one. */
  brightness?: number;
  /** `false` only when the service says so; `null` when it does not know. */
  online?: boolean | null;
  /** `false`: asked several times and heard nothing. */
  reachable?: boolean | null;
  /** `false`: the device has not said its state since the location was opened. */
  reported?: boolean | null;
  /** The service is asking it. */
  pending?: boolean | null;
}

export interface DevicesList {
  devices: DeviceRow[];
  /** The name of the open location; `null` when none could be opened or the service does not say. */
  location?: string | null;
  locationId?: string | null;
  /** Every location of the account; absent or empty from a service that cannot say. */
  locations?: LocationRow[];
  /** The account has no location at all. */
  noLocations?: boolean;
}

export interface LocationRow {
  id: string;
  name: string;
  deviceCount?: number | null;
}

/** The device service, as the home screen may know it. */
export interface DevicesState {
  state: 'absent' | 'starting' | 'ready' | 'mismatch' | 'failed' | 'stopped';
  reason?: string | null;
  signedIn: boolean;
  thingeduState: 'none' | 'opening' | 'active' | 'error';
  profile?: string | null;
  /** The service's own back-off after too many sign-ins. */
  retryAfterSec?: number | null;
  /** The shell is signing the service in right now. */
  signingIn?: boolean;
}

export interface NotebookResult {
  opened: 'handoff' | 'login' | 'none';
  notice?: 'rate_limited' | 'try_later' | 'signed_out' | 'not_configured' | 'browser' | null;
  retryAfterSec?: number | null;
}
/** A group of the open location. */
export interface Room {
  id: string;
  name: string;
}

/** A controller box of the open location. */
export interface Hub {
  id: string;
  name: string;
}

/** A device the search found. */
export interface Candidate {
  id: string;
  name: string;
  rssi: number;
  /** The last four characters of its address, when the service gives them. */
  suffix?: string | null;
}

/** A step of the addition under way. */
export interface PairEvent {
  session: string;
  step: string;
  percent: number;
  mayHaveChanged: boolean;
  candidates: Candidate[];
  error: string | null;
  deviceId: string | null;
}

export interface OpenedWeb {
  url: string;
  opened: boolean;
}

/** What a failed command rejects with, as a plain error object. */
export function toIdentityError(e: unknown): IdentityError {
  if (e && typeof e === 'object' && typeof (e as IdentityError).code === 'string') {
    return e as IdentityError;
  }
  return { code: 'unknown' };
}

export const identity = {
  state: () => invoke<IdentityState>('identity_state'),
  login: (login: string, password: string) =>
    invoke<LoginOutcome>('identity_login', { login, password }),
  verifyEmail: (email: string, code: string) =>
    invoke<VerifyResult>('identity_verify_email', { email, code }),
  resendCode: (email: string) => invoke<ResendResult>('identity_resend_code', { email }),
  forgot: (email: string) => invoke<void>('identity_forgot', { email }),
  reset: (email: string, code: string, newPassword: string) =>
    invoke<ResetResult>('identity_reset', { email, code, newPassword }),
  completePasswordChange: (newPassword: string) =>
    invoke<void>('identity_complete_password_change', { newPassword }),
  logout: () => invoke<void>('identity_logout'),
  cancel: () => invoke<void>('identity_cancel'),
  /** Do not wait for the kept session any longer. */
  restoreSkip: () => invoke<void>('identity_restore_skip'),
  devicesProgram: (id: string) => invoke<void>('devices_program', { id, element: null }),
  devicesSignIn: (password: string, email?: string) =>
    invoke<void>('devices_sign_in', { password, email: email ?? null }),
  devicesList: () => invoke<DevicesList>('devices_list'),
  devicesSetLocation: (id: string) => invoke<void>('devices_set_location', { id }),
  devicesControl: (id: string, element: number | null, on: boolean) =>
    invoke<void>('devices_control', { id, element, on }),
  devicesRooms: () => invoke<Room[]>('devices_rooms'),
  devicesRename: (id: string, name: string) => invoke<void>('devices_rename', { id, name }),
  devicesRenameChannel: (id: string, element: number, name: string) =>
    invoke<void>('devices_rename_channel', { id, element, name }),
  devicesSetRoom: (id: string, room: string) => invoke<void>('devices_set_room', { id, room }),
  /** Only after the person answered the question on screen. */
  devicesDelete: (id: string) => invoke<void>('devices_delete', { id, confirm: true }),
  devicesSetBrightness: (id: string, value: number) => invoke<void>('devices_set_brightness', { id, value }),
  devicesPairHubs: () => invoke<Hub[]>('devices_pair_hubs'),
  devicesPairStart: (hub: string) => invoke<string>('devices_pair_start', { hub }),
  devicesPairScan: (session: string) => invoke<void>('devices_pair_scan', { session }),
  /** The service then writes the device to the controller: only after the person confirmed. */
  devicesPairSelect: (session: string, candidate: string) =>
    invoke<void>('devices_pair_select', { session, candidate, confirm: true }),
  devicesPairFinish: (session: string, name: string, room: string | null) =>
    invoke<void>('devices_pair_finish', { session, name, room }),
  devicesPairCancel: () => invoke<void>('devices_pair_cancel'),
  /** Have every device asked for its state again. */
  devicesRefresh: () => invoke<void>('devices_refresh'),
  devicesState: () => invoke<DevicesState>('devices_state'),
  capabilities: () => invoke<Capabilities>('shell_capabilities'),
  serverReachable: () => invoke<boolean>('identity_server_reachable'),
  openNotebook: () => invoke<NotebookResult>('notebook_open'),
  openWeb: (page: 'register' | 'join') => invoke<OpenedWeb>('identity_open_web', { page }),
  editorIsOpen: () => invoke<boolean>('editor_is_open'),
  closeEditorForSignOut: () => invoke<boolean>('close_editor_for_sign_out'),
};

export function onIdentityChanged(handler: (state: IdentityState) => void): Promise<UnlistenFn> {
  return listen<IdentityState>('identity://changed', (event) => handler(event.payload));
}

export function onDevicesChanged(handler: (state: DevicesState) => void): Promise<UnlistenFn> {
  return listen<DevicesState>('devices://changed', (event) => handler(event.payload));
}

export function onEditorOpen(handler: (open: boolean) => void): Promise<UnlistenFn> {
  return listen<boolean>('shell://editor-open', (event) => handler(event.payload));
}

export function onPair(handler: (event: PairEvent) => void): Promise<UnlistenFn> {
  return listen<PairEvent>('devices://pair', (event) => handler(event.payload));
}
