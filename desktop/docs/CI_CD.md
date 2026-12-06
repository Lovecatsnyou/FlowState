# CI и сборка FlowState Desktop

`desktop-ci.yml` устанавливает зависимости из `desktop/package-lock.json`, собирает фронтенд и запускает Vitest. Затем в `desktop/src-tauri` выполняет `cargo fmt --check`, `cargo check --locked`, `cargo clippy --locked --all-targets -- -D warnings` и `cargo test --locked`.

`desktop-build.yml` вызывает `npm run tauri build -- --ci --no-bundle --target <target> -- --locked` для сборки release-бинарника и `npm run tauri bundle -- --ci --target <target> --bundles <formats>` для упаковки. Пакеты собираются на ОС и архитектуре назначения. В workflow отдельные шаги для компиляции, упаковки, расчёта сумм и загрузки. Установка и запуск приложения входят в ручную приёмку.

## Запуск

Оба workflow запускаются при PR в `develop/desktop` и при push в эту ветку. Пока цепочка проходит ревью, матрицу также запускают PR в `feature/FLOW-32-dashboard-calendar-planner` и `feature/FLOW-33-desktop-ci`. Фильтры отслеживают изменения в `desktop/`, `lib/` (включая веб-модули, которые импортируют тесты расчётного ядра), общей настройке runner и соответствующем workflow. Более новый запуск на том же ref отменяет предыдущий.

`workflow_dispatch` позволяет выбрать ветку и выключить кэш через `use_cache = false`. GitHub принимает такой запуск после появления файла workflow на ветке по умолчанию. До этого для проверки используйте событие PR. [Синтаксис GitHub Actions](https://docs.github.com/en/actions/writing-workflows/workflow-syntax-for-github-actions#onworkflow_dispatch).

## Матрица и зависимости

| Runner | Архитектура | Rust target | Пакеты |
| --- | --- | --- | --- |
| `ubuntu-22.04` | x86_64 | `x86_64-unknown-linux-gnu` | DEB, AppImage, RPM |
| `windows-2022` | x86_64 | `x86_64-pc-windows-msvc` | WiX MSI, NSIS setup.exe |
| `macos-15-intel` | x86_64 | `x86_64-apple-darwin` | APP (ZIP), DMG |
| `macos-15` | aarch64 | `aarch64-apple-darwin` | APP (ZIP), DMG |

Общий action `.github/actions/desktop-setup` устанавливает Node.js 24.22.3 с поставляемым npm 11.19.1 и Rust 1.100.1 с rustfmt и Clippy. Он сверяет `process.arch` и `rustc --version --verbose` с матрицей. Lock-файлы фиксируют Tauri CLI 2.13.0, Vite 8.4.1 и rusqlite 0.43 со встроенной SQLite. [Образы GitHub-hosted runners](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).

- Ubuntu использует WebKitGTK 4.1, GTK 3, Ayatana AppIndicator, librsvg, libxdo, OpenSSL, C/C++ toolchain и pkg-config. Для упаковки установлены curl, wget, file, patchelf и rpm. Сборка AppImage использует режим распаковки linuxdeploy для окружений без FUSE. [Требования Tauri](https://v2.tauri.app/start/prerequisites/), [Tauri в GitHub Actions](https://v2.tauri.app/distribute/pipelines/github/).
- Windows использует MSVC C++ x64. Проверка выводит найденную версию WebView2 Runtime или предупреждение. Для сборки MSI дополнительный шаг проверяет VBScript. [Требования установщика Windows](https://v2.tauri.app/distribute/windows-installer/).
- На macOS используется Xcode runner через `xcode-select` и `xcrun`. Для каждой архитектуры собирается отдельный пакет. [Требования Tauri](https://v2.tauri.app/start/prerequisites/).

## Права и кэш

Каждый workflow использует `contents: read`, отключает сохранение checkout credentials и запускает PR через `pull_request`. Jobs обходятся без пользовательских секретов и без публикации Release. Внешние actions закреплены полными SHA.

| Action | Версия | SHA |
| --- | --- | --- |
| `actions/checkout` | v6.1.0 | `d23441a48e516b6c34aea4fa41551a30e30af803` |
| `actions/setup-node` | v6.5.0 | `249970729cb0ef3589644e2896645e5dc5ba9c38` |
| `actions/cache` | v5.1.0 | `caa296126883cff596d87d8935842f9db880ef25` |
| `actions/upload-artifact` | v7.0.2 | `cf430e030ddbb5b0abf93d22962f4752f3646cd9` |

Кэш npm хранит скачанные зависимости и учитывает ОС, архитектуру, версию Node.js и хеш npm lock-файла. Кэш Cargo хранит индекс и скачанные архивы реестра, его ключ включает Rust target, версию Rust и хеш Cargo.lock. Установка всегда выполняется по lock-файлам. Готовые бинарники, `node_modules`, `target` и пользовательская SQLite исключены из кэша.

## Установочные пакеты

На странице запуска **Desktop Build** скачайте `FlowState-<версия>-<os>-<arch>-<SHA>` в разделе **Artifacts**. Внутри находятся пакеты, `SHA256SUMS` и `BUILD_INFO.json`. SHA в имени соответствует исходникам, которые checkout использовал в задании. Для события PR это может быть сгенерированный merge-коммит. Срок хранения — 14 дней. Сборка `0.1.0` прошла на всех четырёх runner. ZIP с macOS APP создаётся через `ditto`, чтобы сохранить права и структуру bundle. [Артефакты проверенного прогона](https://github.com/Lovecatsnyou/FlowState/actions/runs/47635547826), [установка и проверка SHA-256](INSTALLATION.md), [проверки по платформам](CROSS_PLATFORM_TESTING.md).

## Подготовка v0.2.0-alpha

Текущая версия `0.1.0` согласована в `package.json`, обеих записях npm lock-файла, `Cargo.toml` и записи `flowstate-desktop` в Cargo.lock. Tauri читает версию из `../package.json`. Для alpha обновите эти записи одной операцией и перепроверьте установленную версию, метаданные пакетов и `BUILD_INFO.json` на каждой платформе. MSI использует числовую версию Windows Installer, поэтому отдельно проверьте отображение prerelease и порядок обновлений после упаковки. Идентификатор `io.github.lovecatsnyou.flowstate` оставьте прежним, чтобы сохранялся путь к локальным данным. До публичной публикации проведите приёмку установки и обновления, подготовьте подпись Windows, Developer ID и нотариализацию macOS. [Документация установщика Windows](https://v2.tauri.app/distribute/windows-installer/), [подпись macOS](https://v2.tauri.app/distribute/sign/macos/).
