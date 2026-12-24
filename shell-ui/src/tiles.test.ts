import { describe, expect, it } from 'vitest';

import { visibleTiles } from './tiles';

const caps = (devices: boolean, notebook = true) => ({ devices, notebook });

describe('what a signed-in person is offered', () => {
  it.each([
    ['adult', 'adult', false, ['thingblock', 'notebook', 'remote']],
    ['student', 'student', false, ['thingblock', 'notebook', 'remote']],
    ['adult', 'adult', true, ['thingblock', 'notebook', 'remote', 'devices']],
    ['student', 'student', true, ['thingblock', 'notebook', 'remote']],
  ] as const)('%s, device service in the build: %s', (_who, kind, devices, want) => {
    expect(visibleTiles(caps(devices), { kind })).toEqual(want);
  });

  it('hides Thing Notebook when the build has no server pair', () => {
    expect(visibleTiles(caps(false, false), { kind: null })).toEqual(['thingblock', 'remote']);
  });
});
