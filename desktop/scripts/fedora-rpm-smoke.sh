#!/usr/bin/env bash
# Run as root inside a disposable Fedora container.
set -euo pipefail

if [[ $# != 3 || $EUID != 0 || ! -f /.dockerenv ]]; then
  printf '%s\n' 'Usage in Fedora: fedora-rpm-smoke.sh <rc1.rpm> <candidate.rpm> <app version>' >&2
  exit 2
fi
source /etc/os-release
[[ $ID == fedora && $(uname -m) == x86_64 ]]

previous=$(realpath -- "$1")
candidate=$(realpath -- "$2")
app_version=$3
package=$(rpm -qp --qf '%{NAME}' "$candidate")
[[ $package == flow-state && $(rpm -qp --qf '%{NAME}' "$previous") == "$package" ]]
[[ $(rpm -qp --qf '%{ARCH}' "$candidate") == x86_64 ]]

# GitHub Actions starts a fresh container for each package.
dnf=(dnf --setopt=install_weak_deps=False --setopt='*.countme=0' -y)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
expected_rpm_version=${app_version/-/'~'}

check_installation() {
  test -x "/usr/bin/flowstate-desktop"
  local libraries
  libraries=$(ldd /usr/bin/flowstate-desktop)
  if [[ $libraries == *'not found'* ]]; then
    printf '%s\n' "$libraries" >&2
    return 1
  fi
  desktop-file-validate "/usr/share/applications/FlowState.desktop"
  grep -Fx 'Exec=flowstate-desktop' "/usr/share/applications/FlowState.desktop"
  grep -Fx 'Icon=flowstate-desktop' "/usr/share/applications/FlowState.desktop"
  grep -E '^Categories=.*Education;' "/usr/share/applications/FlowState.desktop"
  test -s "/usr/share/icons/hicolor/128x128/apps/flowstate-desktop.png"
}

"${dnf[@]}" install "$candidate"
check_installation
[[ $(rpm -q --qf '%{VERSION}' "$package") == "$expected_rpm_version" ]]
"${dnf[@]}" remove --no-autoremove "$package"
test ! -e "/usr/bin/flowstate-desktop"

"${dnf[@]}" install "$previous"
profile="/home/flowstate-test/.local/share/io.github.lovecatsnyou.flowstate/storage"
mkdir -p "$profile"
database="$profile/flowstate.sqlite3"
migration=$(dirname -- "$0")/../src-tauri/migrations/0001_initial.sql
sqlite3 -bail "$database" < "$migration"
sqlite3 -bail "$database" "INSERT INTO tasks(profile_id,id,title,subject,deadline,estimated_minutes)
  SELECT id,'12345678-1234-4234-8234-123456789abc','Keep this task','Test','2099-12-01',30 FROM profiles;"
sha256sum "$database" > "$work/profile.sha256"

"${dnf[@]}" upgrade "$candidate"
[[ $(rpm -q --qf '%{VERSION}' "$package") == "$expected_rpm_version" ]]
check_installation
sha256sum -c "$work/profile.sha256"
[[ $(sqlite3 "$database" 'PRAGMA integrity_check') == ok ]]
"${dnf[@]}" remove --no-autoremove "$package"
test ! -e "/usr/bin/flowstate-desktop"
test ! -e "/usr/share/applications/FlowState.desktop"
test ! -e "/usr/share/icons/hicolor/128x128/apps/flowstate-desktop.png"
sha256sum -c "$work/profile.sha256"
printf '%s\n' "Fedora $VERSION_ID RPM smoke passed. GUI is covered separately."
