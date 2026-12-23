import { spawnSync } from 'node:child_process';
import { chmodSync, copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, dirname, join, resolve } from 'node:path';

import { afterEach, beforeEach, describe, expect, it } from 'vitest';

// The pin check looks at the sources only. These keep an older build of the same checkouts from
// being packaged; the tools they call are stand-ins that record what they were asked to do.
const DESKTOP = resolve(__dirname, '../..');

let root: string;
const at = (...p: string[]) => join(root, ...p);

function write(path: string, content: string, mode?: number) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, content);
  if (mode) chmodSync(path, mode);
}

const tool = (name: string, body: string) => write(at('bin', name), `#!/bin/sh\n${body}\n`, 0o755);

function script(name: string) {
  mkdirSync(at('thingblock-desktop/scripts'), { recursive: true });
  copyFileSync(join(DESKTOP, 'scripts', name), at('thingblock-desktop/scripts', name));
  chmodSync(at('thingblock-desktop/scripts', name), 0o755);
}

function run(name: string, args: string[], env: Record<string, string> = {}) {
  const clean: NodeJS.ProcessEnv = { ...process.env };
  delete clean.CARGO_TARGET_DIR;
  delete clean.FULL;
  return spawnSync('bash', [at('thingblock-desktop/scripts', name), ...args], {
    encoding: 'utf8',
    env: { ...clean, PATH: `${at('bin')}${delimiter}${process.env.PATH}`, ...env },
  });
}

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'stale-'));
});

afterEach(() => rmSync(root, { recursive: true, force: true }));

describe.skipIf(process.platform === 'win32')('the link staged next to the app', () => {
  beforeEach(() => {
    script('stage-sidecar.sh');
    write(at('thingblock-desktop/scripts/check-components.sh'), '#!/bin/sh\n', 0o755);
    write(at('thingblock-link/target/release/thingblock-link'), 'left by an earlier build');
    write(at('thingblock-link/arduino-cli.yaml'), '');
    for (const dir of ['mac_arm64', 'linux_arm64', 'linux_64bit']) {
      write(at(`thingblock-link/arduino-cli-binaries/arduino-cli_${dir}/arduino-cli`), '#!/bin/sh\n', 0o755);
    }
    write(at('thingblock-editor/packages/thingblock-resource/dist/thingblock-resource/index.json'), '{}');
    mkdirSync(at('thingblock-desktop/src-tauri/resources/arduino/data/packages/arduino'), { recursive: true });
    tool('rustc', 'echo "host: aarch64-apple-darwin"');
    tool('npm', 'exit 0');
    tool(
      'cargo',
      `out="\${CARGO_TARGET_DIR:-${at('thingblock-link/target')}}/release"; mkdir -p "$out"; printf 'just built' > "$out/thingblock-link"`,
    );
  });

  const staged = () =>
    readFileSync(at('thingblock-desktop/src-tauri/binaries/thingblock-link-aarch64-apple-darwin'), 'utf8');

  it('is the one just built', () => {
    expect(run('stage-sidecar.sh', []).status).toBe(0);
    expect(staged()).toBe('just built');
  });

  it('is the one just built when CARGO_TARGET_DIR sends the build elsewhere', () => {
    expect(run('stage-sidecar.sh', [], { CARGO_TARGET_DIR: at('elsewhere') }).status).toBe(0);
    expect(staged()).toBe('just built');
  });
});

describe.skipIf(process.platform === 'win32')('what build-macos.sh builds before packaging', () => {
  beforeEach(() => {
    script('build-macos.sh');
    for (const name of ['check-components.sh', 'stage-device-service.sh', 'check-bundle-keys.sh', 'check-bundle.sh']) {
      write(at('thingblock-desktop/scripts', name), '#!/bin/sh\n', 0o755);
    }
    // `npx tauri build ... --config <json>`: keep the json.
    tool('npx', `while [ $# -gt 1 ]; do shift; done; printf '%s' "$1" > "${at('config.json')}"
mkdir -p "${at('thingblock-desktop/src-tauri/target/release/bundle/dmg')}"
touch "${at('thingblock-desktop/src-tauri/target/release/bundle/dmg/ThingEdu.dmg')}"`);
  });

  const before = (args: string[], env?: Record<string, string>): string => {
    const result = run('build-macos.sh', args, env);
    expect(result.status, result.stderr).toBe(0);
    return JSON.parse(readFileSync(at('config.json'), 'utf8')).build.beforeBuildCommand;
  };

  it('checks the app and the dmg it just made, and fails when the check does', () => {
    write(
      at('thingblock-desktop/scripts/check-bundle.sh'),
      `#!/bin/sh\nprintf '%s\\n' "$@" > "${at('checked')}"\nexit 1\n`,
      0o755,
    );
    expect(run('build-macos.sh', ['--profile', 'release']).status).not.toBe(0);
    const bundle = 'thingblock-desktop/src-tauri/target/release/bundle';
    expect(readFileSync(at('checked'), 'utf8').trim().split('\n')).toEqual([
      expect.stringContaining(`${bundle}/macos/ThingEdu.app`),
      expect.stringContaining(`${bundle}/dmg/ThingEdu.dmg`),
      '--profile',
      'release',
    ]);
  });

  const everything = [
    'npm --prefix ../thingblock-editor ci',
    'npm --prefix ../thingblock-editor run build:libs',
    'npm run stage:sidecar',
    'npm run build:editor',
    'npm run build:shell-ui',
    'npm run stage:frontend',
  ].join(' && ');

  it('is everything for a release, without being asked', () => {
    expect(before(['--profile', 'release'])).toBe(everything);
  });

  it('is everything for a test build with FULL=1, and only the shell without it', () => {
    expect(before(['--profile', 'test'], { FULL: '1' })).toBe(everything);
    expect(before(['--profile', 'test'])).toBe('npm run build:shell-ui && npm run stage:frontend');
  });
});
