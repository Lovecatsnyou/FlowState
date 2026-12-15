// @vitest-environment node
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { expect, test } from 'vitest';

const script = fileURLToPath(new URL('./collect-bundles.mjs', import.meta.url));
const target = 'x86_64-unknown-linux-gnu';
const commit = '1'.repeat(40);

test.each(['offline', 'test', 'production'])('writes %s in BUILD_INFO.json', async (mode) => {
  const temp = await mkdtemp(join(tmpdir(), 'flowstate-bundle-test-'));
  try {
    const packages = { deb: 'FlowState.deb', appimage: 'FlowState.AppImage', rpm: 'FlowState.rpm' };
    for (const [kind, name] of Object.entries(packages)) {
      const dir = join(temp, target, 'release', 'bundle', kind);
      await mkdir(dir, { recursive: true });
      await writeFile(join(dir, name), name);
    }
    const output = join(temp, 'output.txt');
    execFileSync(process.execPath, [script], {
      env: {
        ...process.env,
        FLOWSTATE_PACKAGED_CLOUD_MODE: mode,
        TARGET: target,
        GITHUB_SHA: commit,
        RUNNER_TEMP: temp,
        GITHUB_OUTPUT: output,
        CARGO_TARGET_DIR: temp,
      },
    });
    const [artifact, path] = (await readFile(output, 'utf8')).trim().split('\n');
    expect(artifact.endsWith('-production')).toBe(mode === 'production');
    const info = JSON.parse(await readFile(join(path.slice('path='.length), 'BUILD_INFO.json'), 'utf8'));
    expect(info).toMatchObject({
      cloudMode: mode,
      commit,
      target,
      packages: Object.values(packages),
    });
    expect(info).not.toHaveProperty('supabaseUrl');
    expect(info).not.toHaveProperty('publicKey');
  } finally {
    await rm(temp, { recursive: true, force: true });
  }
});

test('rejects unknown packaging modes before staging files', () => {
  const result = spawnSync(process.execPath, [script], {
    encoding: 'utf8',
    env: { ...process.env, FLOWSTATE_PACKAGED_CLOUD_MODE: 'unknown' },
  });
  expect(result.status).not.toBe(0);
  expect(result.stderr).toContain('Unsupported cloud mode');
});
