import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const read = (name: string) => readFileSync(resolve(__dirname, name), 'utf8');

describe('design tokens', () => {
  const tokens = read('tokens.css');
  // The defaults only: the media queries below them narrow a few for the smallest window.
  const base = tokens.slice(0, tokens.indexOf('@media'));

  it.each([
    ['ink', '#14213d'],
    ['brand', '#2563eb'],
    ['hero', '#14213d'],
    ['canvas', '#f5f7fb'],
    ['surface', '#ffffff'],
    ['muted', '#64748b'],
    ['soft-blue', '#e8f0ff'],
    ['soft-teal', '#e4f7f4'],
    ['soft-orange', '#fff1dd'],
    ['soft-purple', '#f1eaff'],
    ['teal', '#0f9b8e'],
    ['amber', '#f59e0b'],
    ['violet', '#8b5cf6'],
    ['danger', '#e85353'],
    ['error', '#d92d45'],
    ['error-container', '#fde8ea'],
    ['on-error-container', '#8a1c2b'],
    ['surface-variant', '#f0f3f8'],
    ['outline', '#c5cedb'],
    ['outline-variant', '#e3e8f0'],
    ['dialog', '#f7f9fc'],
    ['fs-hero', '29px'],
    ['lh-hero', '35px'],
    ['fs-hero-form', '28px'],
    ['lh-hero-form', '34px'],
    ['fs-screen', '23px'],
    ['fs-block', '17px'],
    ['fs-group', '15px'],
    ['fs-body', '13px'],
    ['fs-body-small', '12px'],
    ['fs-caption', '11px'],
    ['fs-micro', '10px'],
    ['fs-input', '14px'],
    ['fs-clock', '22px'],
    ['r-field', '14px'],
    ['r-menu', '14px'],
    ['r-card', '16px'],
    ['r-choice', '18px'],
    ['r-glass', '20px'],
    ['r-glass-cell', '13px'],
    ['r-iconbox', '13px'],
    ['iconbox', '42px'],
    ['r-dialog', '28px'],
    ['dialog-pad', '24px'],
    ['button-pad', '13px'],
    ['sidebar', '248px'],
    ['sidebar-pad', '16px'],
    ['topbar', '64px'],
    ['content-x', '28px'],
    ['content-y', '18px'],
    ['gap', '14px'],
    ['card-min', '225px'],
    ['hero-pad', '34px'],
  ])('--te-%s is %s', (name, value) => {
    expect(base).toContain(`--te-${name}: ${value};`);
  });

  it('narrows the frame for the smallest window', () => {
    const small = tokens.slice(tokens.indexOf('@media (max-width: 1000px)'));
    for (const line of ['--te-sidebar: 208px;', '--te-topbar: 56px;', '--te-card-min: 260px;']) {
      expect(small).toContain(line);
    }
  });

  it('every variable used by the components exists', () => {
    const used = new Set(read('ui.css').match(/var\(--te-[a-z0-9-]+/g)?.map((v) => v.slice(4)));
    for (const name of used) expect(tokens, name).toContain(`${name}:`);
  });

  it('a card with several channels is two columns wide, its channels two by two', () => {
    const rule = (selector: string) => read('ui.css').split(`\n${selector} {`)[1].split('}')[0];
    expect(rule('.te-dev-multi')).toContain('grid-column: span 2;');
    expect(rule('.te-dev-channels')).toContain('grid-template-columns: repeat(2, minmax(0, 1fr));');
  });

  it('loads nothing from the network', () => {
    expect(tokens + read('ui.css')).not.toMatch(/url\(|@import|https?:/);
  });
});
