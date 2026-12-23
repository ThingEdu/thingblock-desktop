import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const read = (name: string) => readFileSync(resolve(__dirname, name), 'utf8');

describe('direction A tokens', () => {
  const tokens = read('tokens.css');

  it.each([
    ['bg', '#f2f3f5'],
    ['surface', '#ffffff'],
    ['ink', '#10151f'],
    ['sub', '#525b6b'],
    ['faint', '#5f6878'],
    ['pri', '#1f5fd6'],
    ['on-pri', '#ffffff'],
    ['pri-tint', '#e8effc'],
    ['sec', '#e3e6ec'],
    ['bad', '#b3261e'],
    ['ok', '#12704f'],
    ['ok-bg', '#e2f3ec'],
    ['off', '#6b7385'],
    ['sep', '#e1e4ea'],
    ['field-border', '#768094'],
    ['placeholder', '#6b7484'],
    ['toggle-off', '#8a92a1'],
    ['chevron', '#7d8696'],
    ['fs-display', '32px'],
    ['fs-title', '26px'],
    ['fs-headline', '19px'],
    ['fs-body', '17px'],
    ['fs-callout', '15.5px'],
    ['fs-caption', '14px'],
    ['r-field', '12px'],
    ['r-button', '14px'],
    ['r-card', '18px'],
  ])('--te-%s is %s', (name, value) => {
    expect(tokens).toContain(`--te-${name}: ${value};`);
  });

  it('every variable used by the components exists', () => {
    const used = new Set(read('ui.css').match(/var\(--te-[a-z0-9-]+/g)?.map((v) => v.slice(4)));
    for (const name of used) expect(tokens, name).toContain(`${name}:`);
  });

  it('loads nothing from the network', () => {
    expect(tokens + read('ui.css')).not.toMatch(/url\(|@import|https?:/);
  });
});
