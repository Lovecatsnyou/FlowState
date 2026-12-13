import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { appendFile, copyFile, mkdtemp, readdir, readFile, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const workspace = new URL('../', import.meta.url);
const { version } = JSON.parse(
  await readFile(new URL('package.json', workspace), 'utf8'),
);
const { identifier } = JSON.parse(
  await readFile(new URL('src-tauri/tauri.conf.json', workspace), 'utf8'),
);
const { TARGET, GITHUB_SHA, RUNNER_TEMP, GITHUB_OUTPUT, CARGO_TARGET_DIR } = process.env;
const cloudMode = process.env.FLOWSTATE_PACKAGED_CLOUD_MODE ?? 'developer';
if (!['offline', 'test', 'production', 'developer'].includes(cloudMode)) throw new Error('Unsupported cloud mode');
const platforms = {
  'x86_64-unknown-linux-gnu': {
    os: 'linux',
    arch: 'x86_64',
    bundles: { deb: '.deb', appimage: '.AppImage', rpm: '.rpm' },
  },
  'x86_64-pc-windows-msvc': {
    os: 'windows',
    arch: 'x86_64',
    bundles: { msi: '.msi', nsis: '-setup.exe' },
  },
  'x86_64-apple-darwin': {
    os: 'macos',
    arch: 'x86_64',
    bundles: { macos: '.app', dmg: '.dmg' },
  },
  'aarch64-apple-darwin': {
    os: 'macos',
    arch: 'aarch64',
    bundles: { macos: '.app', dmg: '.dmg' },
  },
};
if (!Object.hasOwn(platforms, TARGET)) throw new Error(`Unsupported Rust target: ${TARGET}`);
if (!/^[\da-f]{40}$/.test(GITHUB_SHA) || !RUNNER_TEMP || !GITHUB_OUTPUT) {
  throw new Error('Artifact staging requires GITHUB_SHA, RUNNER_TEMP and GITHUB_OUTPUT');
}
if (!/^\d+\.\d+\.\d+(?:-[\da-z.-]+)?$/i.test(version)) {
  throw new Error(`Unsupported package version: ${version}`);
}

const { os, arch, bundles } = platforms[TARGET];
const productionSuffix = cloudMode === 'production' ? '-production' : '';
const name = `FlowState-${version}-${os}-${arch}-${GITHUB_SHA}${productionSuffix}`;
const output = await mkdtemp(resolve(RUNNER_TEMP, `${name}-`));
// fileURLToPath keeps the drive letter and decodes checkout paths on Windows.
const bundleRoot = resolve(
  CARGO_TARGET_DIR ?? fileURLToPath(new URL('src-tauri/target/', workspace)),
  TARGET,
  'release',
  'bundle',
);
const packages = [];
for (const [kind, suffix] of Object.entries(bundles)) {
  const directory = resolve(bundleRoot, kind);
  const entries = await readdir(directory, { withFileTypes: true });
  const app = suffix === '.app';
  const matches = entries.filter((entry) =>
    entry.name.endsWith(suffix) && (app ? entry.isDirectory() : entry.isFile()),
  );
  if (matches.length !== 1) {
    throw new Error(`Expected one ${suffix} package in ${directory}, found ${matches.length}`);
  }
  const input = resolve(directory, matches[0].name);
  const filename = app ? `${matches[0].name}.zip` : matches[0].name;
  const destination = resolve(output, filename);
  if (app) {
    // Preserve bundle permissions, symlinks and resources inside the artifact ZIP.
    execFileSync('ditto', ['-c', '-k', '--sequesterRsrc', '--keepParent', input, destination]);
  } else {
    await copyFile(input, destination);
  }
  packages.push(filename);
}

const checksums = [];
for (const filename of packages) {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(resolve(output, filename))) hash.update(chunk);
  checksums.push(`${hash.digest('hex')}  ${filename}`);
}
await writeFile(resolve(output, 'SHA256SUMS'), `${checksums.join('\n')}\n`);
await writeFile(resolve(output, 'BUILD_INFO.json'), `${JSON.stringify({
  product: 'FlowState',
  version,
  identifier,
  os,
  arch,
  target: TARGET,
  commit: GITHUB_SHA,
  cloudMode,
  packages,
}, null, 2)}\n`);
await appendFile(GITHUB_OUTPUT, `name=${name}\npath=${output}\n`);
console.log(`${name}\n${checksums.join('\n')}`);
