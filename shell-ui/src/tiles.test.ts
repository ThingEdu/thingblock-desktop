import { describe, expect, it } from 'vitest';

import { visibleTiles } from './tiles';

const caps = (devices: boolean, notebook = true) => ({ devices, notebook });

describe('which tiles are shown', () => {
  it.each([
    ['guest', null, false, ['thingblock', 'notebook']],
    ['adult', 'adult', false, ['thingblock', 'notebook']],
    ['student', 'student', false, ['thingblock', 'notebook']],
    ['guest', null, true, ['thingblock', 'devices', 'notebook']],
    ['adult', 'adult', true, ['thingblock', 'devices', 'notebook']],
    ['student', 'student', true, ['thingblock', 'notebook']],
  ] as const)('%s, device service in the build: %s', (_who, kind, devices, want) => {
    expect(visibleTiles(caps(devices), { kind })).toEqual(want);
  });

  it('hides Notebook when the build has no server pair', () => {
    expect(visibleTiles(caps(false, false), { kind: null })).toEqual(['thingblock']);
  });

  it('never shows a tile that is not real: ThingBlock alone is the floor', () => {
    expect(visibleTiles(caps(false, false), { kind: 'student' })).toEqual(['thingblock']);
  });
});
