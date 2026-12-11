#!/usr/bin/env bash
# Build the private Linux pilot executable and RPM from one reviewed Git commit.
set -euo pipefail
umask 077

if [[ $# != 2 || ! "$1" =~ ^[0-9a-f]{40}$ || "$(uname -sm)" != 'Linux x86_64' ]]; then
  printf '%s\n' 'Usage on Linux x86_64: bash desktop/scripts/build-linux-pilot.sh <full SHA> <new output directory>' >&2
  exit 2
fi
: "${FLOWSTATE_PRODUCTION_SUPABASE_PUBLIC_KEY:?Set the project publishable or legacy anon key}"
commit="$1"
output="$(realpath -m -- "$2")"
repository="$(git -C "$(dirname -- "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)"
if [[ $(git -C "$repository" cat-file -t "$commit") != commit ]]; then
  printf '%s\n' 'The approved SHA must identify a Git commit.' >&2
  exit 2
fi
if [[ -e "$output" ]]; then
  printf '%s\n' 'The output directory must be new.' >&2
  exit 2
fi

work="$(mktemp -d -- "$(dirname -- "$output")/.flowstate-pilot.XXXXXXXX")"
finish() {
  if [[ "$1" == 0 ]]; then
    rm -rf -- "$work"
  else
    printf 'Private build work directory: %s\n' "$work" >&2
  fi
}
trap 'finish "$?"' EXIT
source_dir="$work/source"
target_dir="$work/target"
target='x86_64-unknown-linux-gnu'
project='https://vmrraxukhbhqbhffjazz.supabase.co'
mkdir -- "$source_dir"
git -C "$repository" archive "$commit" | tar -xf - -C "$source_dir"

# Inherit the toolchain and cache paths. Keep unrelated credentials and Vite settings out.
build_env=(env -i "PATH=$PATH" "HOME=$HOME" "CARGO_TARGET_DIR=$target_dir")
for var in CARGO_HOME RUSTUP_HOME RUSTUP_TOOLCHAIN CARGO_BUILD_JOBS npm_config_cache PKG_CONFIG_PATH PKG_CONFIG_SYSROOT_DIR LD_LIBRARY_PATH; do
  if [[ -v "$var" ]]; then
    build_env+=("$var=${!var}")
  fi
done

if [[ $("${build_env[@]}" rustc --version) != 'rustc 1.100.1 '* ]]; then
  printf '%s\n' 'Select the CI toolchain Rust 1.100.1 before building.' >&2
  exit 2
fi

cd -- "$source_dir/desktop"
"${build_env[@]}" npm ci --no-audit --fund=false
"${build_env[@]}" FLOWSTATE_PACKAGED_CLOUD_MODE=production \
  "FLOWSTATE_PRODUCTION_SUPABASE_URL=$project" \
  "FLOWSTATE_PRODUCTION_SUPABASE_PUBLIC_KEY=$FLOWSTATE_PRODUCTION_SUPABASE_PUBLIC_KEY" \
  npm run tauri build -- --ci --no-bundle --target "$target" -- --locked

"${build_env[@]}" npm run tauri bundle -- --ci --target "$target" --bundles rpm

release="$target_dir/$target/release"
shopt -s nullglob
mode_logs=("$release"/build/flowstate-desktop/*/run/stdout "$release"/build/flowstate-desktop-*/output)
if (( ${#mode_logs[@]} == 0 )) || ! grep -qFx 'cargo:rustc-env=FLOWSTATE_COMPILED_CLOUD_MODE=production' "${mode_logs[@]}"; then
  printf '%s\n' 'Cannot confirm production mode in Cargo build output.' >&2
  exit 1
fi
grep -aqF "$project/" "$release/flowstate-desktop"

artifact='flowstate-desktop'
rpms=("$release"/bundle/rpm/*.rpm)
if (( ${#rpms[@]} != 1 )); then
  printf '%s\n' 'Expected exactly one pilot RPM.' >&2
  exit 1
fi
rpm_name=$(basename -- "${rpms[0]}")
mkdir -- "$output"
install -m 700 -- "$release/$artifact" "$output/$artifact"
install -m 600 -- "${rpms[0]}" "$output/$rpm_name"
"${build_env[@]}" node --input-type=module - "$commit" "$target" "$artifact" "$rpm_name" > "$output/BUILD_INFO.json" <<'JS'
import { readFileSync } from 'node:fs';

const [commit, target, ...packages] = process.argv.slice(2);
const { version } = JSON.parse(readFileSync('package.json', 'utf8'));
const { identifier } = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8'));
console.log(JSON.stringify({
  product: 'FlowState',
  version,
  identifier,
  os: 'linux',
  arch: 'x86_64',
  target,
  commit,
  cloudMode: 'production',
  packages,
}, null, 2));
JS
(
  cd -- "$output"
  sha256sum -- "$artifact" "$rpm_name" BUILD_INFO.json > SHA256SUMS
  sha256sum --check SHA256SUMS
)
printf 'Private pilot build: %s\n' "$output"
