import type { IdentityState } from './account/identity';

export interface Capabilities {
  /** The device service is bundled and wired in this build. */
  devices: boolean;
  /** The build has the device service, running or not. */
  devicesBundled?: boolean;
  /** The build knows both addresses of its server pair. */
  notebook: boolean;
  pair?: 'test' | 'release' | 'local' | null;
  /** Devices and channels can be renamed. */
  deviceRename?: boolean;
}

export type TileId = 'thingblock' | 'notebook' | 'remote' | 'devices';

/**
 * What a signed-in person is offered, on the home screen and in the sidebar. The products first:
 * ThingBlock and Thing Remote always, Thing Notebook when the build has a server pair. The class
 * devices are not a product: only when the build carries the device service, and not for a student
 * (the service needs a Rogo adult account).
 */
export function visibleTiles(caps: Capabilities, identity: Pick<IdentityState, 'kind'>): TileId[] {
  const tiles: TileId[] = ['thingblock'];
  if (caps.notebook) tiles.push('notebook');
  tiles.push('remote');
  if (caps.devices && identity.kind !== 'student') tiles.push('devices');
  return tiles;
}
