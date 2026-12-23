import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, copyFileSync, cpSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';

import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';

// scripts/check-bundle.sh against a small stand-in app: real Mach-O files and signatures, made with
// the macOS tools the script itself uses.
const DESKTOP = resolve(__dirname, '../..');
const VERSION = '1.2.3';
const MODELS = ['gesture_recognizer.task', 'pose_landmarker_lite.task'];
const WASM = ['internal.js', 'internal.wasm', 'nosimd_internal.js', 'nosimd_internal.wasm'].map((n) => `vision_wasm_${n}`);
const IN_PROGRAM = [
  '/editor/index.html',
  '/editor/assets/index-AAAAAAAA.js',
  '/editor/assets/index-BBBBBBBB.css',
  '/assets/index-CCCCCCCC.js',
  '/assets/index-DDDDDDDD.css',
  '/editor/static/blocks-media/default/zoom-in.svg',
  ...MODELS.map((m) => `/editor/static/ai-models/${m}`),
  ...WASM.map((w) => `/editor/static/mediapipe/wasm/${w}`),
  'https://id.thing.ai.vn',
  'https://notebook.thing.ai.vn',
];

let made: string; // binaries compiled once
let root: string;
const repo = (...p: string[]) => join(root, 'thingblock-desktop', ...p);
const app = (...p: string[]) => join(root, 'out', 'ThingEdu.app', ...p);
const res = (...p: string[]) => app('Contents/Resources', ...p);

function write(path: string, content: string, mode?: number) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, content);
  if (mode) chmodSync(path, mode);
}
const sha = (content: string) => createHash('sha256').update(content).digest('hex');
const sign = () => execFileSync('codesign', ['--force', '--deep', '-s', '-', app()], { stdio: 'pipe' });

function compile(name: string, strings: string[]) {
  const source = join(made, `${name}.c`);
  const list = strings.map((s) => JSON.stringify(s)).join(',');
  writeFileSync(
    source,
    `#include <stdio.h>\nstatic const char *volatile s[] = {${list}};\nint main(void) { for (unsigned i = 0; i < sizeof s / sizeof *s; i++) puts(s[i]); return 0; }\n`,
  );
  execFileSync('cc', ['-arch', 'arm64', source, '-o', join(made, name)]);
}

function commitAndPublish(dir: string): string {
  const git = (...args: string[]) =>
    execFileSync('git', ['-C', dir, '-c', 'user.name=t', '-c', 'user.email=t@t', ...args], { stdio: 'pipe' })
      .toString()
      .trim();
  git('init', '-q');
  git('add', '-A');
  git('commit', '-qm', 'one', '--allow-empty');
  const head = git('rev-parse', 'HEAD');
  git('update-ref', 'refs/remotes/origin/main', head);
  return head;
}

function manifest() {
  const files: Record<string, string> = {
    'bin/thingedges-device-service': '#!/bin/sh\n',
    'lib/service.jar': 'jar',
  };
  for (const [name, content] of Object.entries(files)) write(res('device-service', name), content, 0o755);
  mkdirSync(res('device-service/runtime/bin'), { recursive: true });
  copyFileSync(join(made, 'tool'), res('device-service/runtime/bin/java'));
  const lines = Object.entries(files).map(([name, content]) => `${sha(content)}  ${name}`);
  const java = execFileSync('shasum', ['-a', '256', res('device-service/runtime/bin/java')]).toString().slice(0, 64);
  lines.push(`${java}  runtime/bin/java`);
  write(res('device-service/MANIFEST.sha256'), `# profile: release\n# source-commit: abc1234\n${lines.join('\n')}\n`);
}

function check(...args: string[]) {
  const run = spawnSync('bash', [repo('scripts/check-bundle.sh'), ...args], {
    encoding: 'utf8',
    env: { ...process.env, CHECK_BUNDLE_MIN_MB: '0' },
  });
  return { status: run.status, out: run.stdout + run.stderr };
}

const failedItems = (out: string) => [...out.matchAll(/^FAIL (\d+) /gm)].map((m) => Number(m[1]));

describe.skipIf(process.platform !== 'darwin')('checking the finished app', { timeout: 60_000 }, () => {
  beforeAll(() => {
    made = mkdtempSync(join(tmpdir(), 'bundle-made-'));
    compile('main', IN_PROGRAM);
    compile('main-with-test-host', [...IN_PROGRAM, 'https://tn-test.example']);
    compile('tool', ['ok']);
    compile('other-tool', ['another build']);
    // Big enough for the linker's signature and codesign's to differ by several memory pages, as they
    // do on the real link binary.
    compile('big-tool', ['x'.repeat(8 * 1024 * 1024)]);
  });

  afterAll(() => rmSync(made, { recursive: true, force: true }));

  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), 'bundle-'));
    mkdirSync(repo('scripts'), { recursive: true });
    for (const name of ['check-bundle.sh', 'check-bundle-keys.sh', 'check-components.sh']) {
      copyFileSync(join(DESKTOP, 'scripts', name), repo('scripts', name));
      chmodSync(repo('scripts', name), 0o755);
    }

    // The two sibling checkouts, then what this checkout built from them.
    let fetch = '';
    for (const model of MODELS) fetch += `  {\n    file: '${model}',\n    sha: '${sha(model)}',\n  },\n`;
    write(join(root, 'thingblock-editor/apps/thingblock/scripts/fetch-ai-models.mjs'), fetch);
    write(join(root, 'thingblock-link/source.txt'), 'link');
    const editorHead = commitAndPublish(join(root, 'thingblock-editor'));
    const linkHead = commitAndPublish(join(root, 'thingblock-link'));

    write(repo('src-tauri/tauri.conf.json'), JSON.stringify({ version: VERSION }));
    write(
      repo('components.lock.json'),
      JSON.stringify({
        editor: { sibling: 'thingblock-editor', commit: editorHead },
        link: { sibling: 'thingblock-link', commit: linkHead },
        deviceService: { sourceCommit: 'abc1234' },
      }),
    );
    write(repo('.gitignore'), 'frontend\nshell-ui\nsrc-tauri/binaries\n');
    commitAndPublish(repo());

    write(
      repo('frontend/editor/index.html'),
      '<script src="/editor/assets/index-AAAAAAAA.js"></script><link href="/editor/assets/index-BBBBBBBB.css">',
    );
    for (const model of MODELS) write(repo('frontend/editor/static/ai-models', model), model);
    write(
      repo('shell-ui/dist/index.html'),
      '<script src="./assets/index-CCCCCCCC.js"></script><link href="./assets/index-DDDDDDDD.css">',
    );
    mkdirSync(repo('src-tauri/binaries'), { recursive: true });
    copyFileSync(join(made, 'tool'), repo('src-tauri/binaries/thingblock-link-aarch64-apple-darwin'));

    const usage = ['NSCamera', 'NSLocalNetwork', 'NSBluetoothAlways']
      .map((k) => `<key>${k}UsageDescription</key><string>ThingEdu</string>`)
      .join('');
    write(
      app('Contents/Info.plist'),
      `<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
<key>CFBundleName</key><string>ThingEdu</string><key>CFBundleExecutable</key><string>ThingEdu</string>
<key>CFBundleIdentifier</key><string>com.example.stand-in</string><key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>${VERSION}</string><key>CFBundleVersion</key><string>${VERSION}</string>
${usage}</dict></plist>`,
    );
    mkdirSync(app('Contents/MacOS'), { recursive: true });
    mkdirSync(res('bin'), { recursive: true });
    copyFileSync(join(made, 'main'), app('Contents/MacOS/ThingEdu'));
    copyFileSync(join(made, 'tool'), app('Contents/MacOS/thingblock-link'));
    copyFileSync(join(made, 'tool'), res('bin/arduino-cli'));
    write(res('thingblock-resource/extensions/a.json'), '{}');
    write(res('thingblock-resource/shared/a.json'), '{}');
    write(res('arduino/data/packages/arduino/a.txt'), 'avr');
    write(res('arduino/arduino-cli.yaml'), '');
    write(res('THIRD-PARTY-NOTICES.md'), 'MediaPipe');
    manifest();
    sign();
  });

  afterEach(() => rmSync(root, { recursive: true, force: true }));

  it('passes a complete app, and says the dmg was not checked', () => {
    const { status, out } = check(app());
    expect(failedItems(out), out).toEqual([]);
    expect(out).toContain('11 passed, 0 failed, 1 skipped');
    expect(status).toBe(0);
  });

  it('knows the link it built after the bundler has signed it again (item 6)', () => {
    copyFileSync(join(made, 'big-tool'), repo('src-tauri/binaries/thingblock-link-aarch64-apple-darwin'));
    copyFileSync(join(made, 'big-tool'), app('Contents/MacOS/thingblock-link'));
    execFileSync('codesign', ['--force', '-s', '-', app('Contents/MacOS/thingblock-link')], { stdio: 'pipe' });
    sign();
    const { status, out } = check(app());
    expect(failedItems(out), out).toEqual([]);
    expect(status).toBe(0);
  });

  it('passes all twelve with a dmg of the same app, and fails a dmg of another', () => {
    const dmg = join(root, 'out', 'ThingEdu.dmg');
    const stage = join(root, 'stage');
    cpSync(app(), join(stage, 'ThingEdu.app'), { recursive: true, verbatimSymlinks: true });
    execFileSync('hdiutil', ['create', '-quiet', '-fs', 'HFS+', '-srcfolder', stage, dmg], { stdio: 'pipe' });
    const same = check(app(), dmg);
    expect(same.out).toContain('12 passed, 0 failed, 0 skipped');
    expect(check(dmg).out).toContain('12 passed, 0 failed, 0 skipped');

    write(res('thingblock-resource/shared/b.json'), '{}');
    sign();
    const other = check(app(), dmg);
    expect(failedItems(other.out), other.out).toEqual([12]);
    expect(other.status).toBe(1);
  });

  it.each([
    ['another version', 1, () => write(repo('src-tauri/tauri.conf.json'), JSON.stringify({ version: '9.9.9' }))],
    ['an editor build that is not inside', 2, () => write(repo('frontend/editor/index.html'), '<script src="/editor/assets/index-EEEEEEEE.js"></script><link href="/editor/assets/index-BBBBBBBB.css">')],
    ['a home window that is not inside', 3, () => write(repo('shell-ui/dist/index.html'), '<script src="./assets/index-EEEEEEEE.js"></script><link href="./assets/index-DDDDDDDD.css">')],
    ['another Camera AI model', 4, () => write(repo('frontend/editor/static/ai-models', MODELS[0]), 'changed')],
    ['a test host name', 5, () => copyFileSync(join(made, 'main-with-test-host'), app('Contents/MacOS/ThingEdu'))],
    ['an older link', 6, () => copyFileSync(join(made, 'other-tool'), repo('src-tauri/binaries/thingblock-link-aarch64-apple-darwin'))],
    ['a changed device-service file', 7, () => write(res('device-service/lib/service.jar'), 'other')],
    ['a key set in a build not named -keyed', 8, () => write(res('device-service/lib/x.env'), 'THINGEDGES_APP_SECRET=not-a-real-one')],
    ['a link out of the app', 10, () => symlinkSync('/etc/hosts', res('thingblock-resource/shared/hosts'))],
  ])('fails on %s (item %i)', (_, item, breakIt) => {
    breakIt();
    sign();
    const { status, out } = check(app());
    expect(failedItems(out), out).toContain(item);
    expect(status).toBe(1);
    expect(out).not.toContain('not-a-real-one');
  });

  it('fails when a sealed file changed after signing (item 9)', () => {
    write(res('thingblock-resource/shared/a.json'), 'changed');
    expect(failedItems(check(app()).out)).toEqual([9]);
  });

  it('fails when a source commit was never pushed (item 11)', () => {
    execFileSync('git', ['-C', join(root, 'thingblock-link'), 'update-ref', '-d', 'refs/remotes/origin/main']);
    const { out } = check(app());
    expect(failedItems(out), out).toEqual([11]);
    expect(out).toContain('link commit');
  });

  it('reports what an older app had and this one has not, without failing for it', () => {
    const old = join(root, 'old', 'ThingEdu.app');
    cpSync(app(), old, { recursive: true });
    write(join(old, 'Contents/Resources/thingblock-resource/tutorials/first.json'), '{}');
    const { status, out } = check(app(), '--baseline', old);
    expect(out).toContain('Contents/Resources/thingblock-resource/tutorials/first.json');
    expect(status).toBe(0);
  });
});
