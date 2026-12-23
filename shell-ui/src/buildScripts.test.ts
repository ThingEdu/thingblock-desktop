import { execFileSync, spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';

import { afterEach, beforeEach, describe, expect, it } from 'vitest';

// scripts/stage-frontend.sh and check-components.sh, run against a throwaway pair of checkouts.
const DESKTOP = resolve(__dirname, '../..');

let root: string;
const desktop = (...p: string[]) => join(root, 'thingblock-desktop', ...p);
const editor = (...p: string[]) => join(root, 'thingblock-editor', ...p);

function write(path: string, content: string) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, content);
}

function git(...args: string[]) {
  return execFileSync('git', ['-C', editor(), '-c', 'user.name=t', '-c', 'user.email=t@t', ...args])
    .toString()
    .trim();
}

function pin(commit: string) {
  write(desktop('components.lock.json'), JSON.stringify({ editor: { sibling: 'thingblock-editor', commit } }));
}

function editorBuild(assetBase: string) {
  write(
    editor('apps/thingblock/dist/index.html'),
    `<html><head><script type="module" src="${assetBase}assets/index.js"></script></head></html>`,
  );
}

const stage = () => spawnSync('bash', [desktop('scripts/stage-frontend.sh')], { encoding: 'utf8' });

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'stage-'));
  mkdirSync(desktop('scripts'), { recursive: true });
  for (const name of ['stage-frontend.sh', 'check-components.sh']) {
    copyFileSync(join(DESKTOP, 'scripts', name), desktop('scripts', name));
  }
  execFileSync('chmod', ['+x', desktop('scripts/check-components.sh')]);
  write(desktop('shell-ui/dist/index.html'), '<html></html>');
  write(editor('.gitignore'), 'dist\n');
  write(editor('source.txt'), 'one');
  write(editor('packages/thingblock-resource/dist/thingblock-resource/index.json'), '{}');
  editorBuild('/editor/');
  git('init', '-q');
  git('add', '.');
  git('commit', '-qm', 'one');
  pin(git('rev-parse', 'HEAD'));
});

afterEach(() => rmSync(root, { recursive: true, force: true }));

describe('staging the editor into the frontend', () => {
  it('stages a build made for /editor/ and points it at the resource pack', () => {
    const run = stage();
    expect(run.stderr).toBe('');
    expect(run.status).toBe(0);
    expect(readFileSync(desktop('frontend/editor/index.html'), 'utf8')).toContain(
      '__THINGBLOCK_RESOURCE_BASE__="/thingblock-resource"',
    );
  });

  it('stops when the build addresses its assets from the root (blank window)', () => {
    editorBuild('/');
    const run = stage();
    expect(run.status).not.toBe(0);
    expect(run.stderr).toContain('--base=/editor/');
  });

  it('stops when the editor is at another commit than the pinned one', () => {
    write(editor('source.txt'), 'two');
    git('commit', '-qam', 'two');
    const run = stage();
    expect(run.status).not.toBe(0);
    expect(run.stderr).toContain('components.lock.json pins editor');
  });

  it('stops when the pinned editor checkout has uncommitted changes', () => {
    write(editor('source.txt'), 'edited');
    const run = stage();
    expect(run.status).not.toBe(0);
    expect(run.stderr).toContain('uncommitted changes');
  });
});

describe('the pinned components', () => {
  it('are full commit ids of the editor and the link', () => {
    const lock = JSON.parse(readFileSync(join(DESKTOP, 'components.lock.json'), 'utf8'));
    // Which commits they are is the lock file's business; here only that they are exact.
    for (const name of ['editor', 'link']) {
      expect(lock[name].commit, name).toMatch(/^[0-9a-f]{40}$/);
    }
  });

  it('are checked before anything is built from them', () => {
    const script = (name: string) => readFileSync(join(DESKTOP, 'scripts', name), 'utf8');
    expect(script('stage-sidecar.sh')).toContain('check-components.sh" editor link');
    expect(script('build-macos.sh')).toContain('check-components.sh" editor link');
  });

  it('are built for /editor/', () => {
    const { scripts } = JSON.parse(readFileSync(join(DESKTOP, 'package.json'), 'utf8'));
    expect(scripts['build:editor']).toMatch(/-- --base=\/editor\/$/);
  });
});

describe('the version number', () => {
  const read = (name: string) => readFileSync(join(DESKTOP, name), 'utf8');

  it('is the same everywhere it is written', () => {
    const { version } = JSON.parse(read('src-tauri/tauri.conf.json'));
    const lock = JSON.parse(read('package-lock.json'));
    expect({
      package: JSON.parse(read('package.json')).version,
      shellUi: JSON.parse(read('shell-ui/package.json')).version,
      lock: lock.version,
      lockRoot: lock.packages[''].version,
      lockShellUi: lock.packages['shell-ui'].version,
      cargo: read('src-tauri/Cargo.toml').match(/^version = "([^"]+)"/m)?.[1],
      cargoLock: read('src-tauri/Cargo.lock').match(/name = "app"\nversion = "([^"]+)"/)?.[1],
    }).toEqual({
      package: version,
      shellUi: version,
      lock: version,
      lockRoot: version,
      lockShellUi: version,
      cargo: version,
      cargoLock: version,
    });
  });
});

describe('the third-party notices shipped in the app', () => {
  it('name MediaPipe and its two models, with owner, source and the licence text', () => {
    const notices = readFileSync(join(DESKTOP, 'THIRD-PARTY-NOTICES.md'), 'utf8');
    for (const wanted of [
      '@mediapipe/tasks-vision',
      '0.10.21',
      'https://github.com/google-ai-edge/mediapipe',
      'https://storage.googleapis.com/mediapipe-models/gesture_recognizer/gesture_recognizer/float16/1/gesture_recognizer.task',
      'https://storage.googleapis.com/mediapipe-models/pose_landmarker/pose_landmarker_lite/float16/1/pose_landmarker_lite.task',
      'Google LLC',
      'TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION',
      'END OF TERMS AND CONDITIONS',
    ]) {
      expect(notices).toContain(wanted);
    }
  });
});
