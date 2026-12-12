import type { IdentityState } from './account/identity';

export interface Capabilities {
  /** The device service is bundled and wired in this build. */
  devices: boolean;
  /** The build knows both addresses of its server pair. */
  notebook: boolean;
  pair?: 'test' | 'release' | 'local' | null;
}

export type TileId = 'thingblock' | 'devices' | 'notebook';

/**
 * Which tiles exist. A tile that does not really work is not shown: no "coming soon", no gap.
 * ThingBlock always. Devices only when the build carries the device service and the person is
 * not a student (the service needs a Rogo adult account); a guest sees it, locked. Notebook only
 * when the build has a server pair; a student sees it (it opens the Notebook login page).
 */
export function visibleTiles(caps: Capabilities, identity: Pick<IdentityState, 'kind'>): TileId[] {
  const tiles: TileId[] = ['thingblock'];
  if (caps.devices && identity.kind !== 'student') tiles.push('devices');
  if (caps.notebook) tiles.push('notebook');
  return tiles;
}
