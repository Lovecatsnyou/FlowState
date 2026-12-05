# FlowState Desktop Edition

FlowState открывает список локальных учебных задач. В системном окне можно создавать, редактировать, удалять, искать и сортировать задачи. React получает данные через Tauri IPC, Rust сохраняет их в SQLite. Проект в `desktop/` использует собственные зависимости npm и Cargo. [Интерфейс задач и офлайн-проверка](docs/TASK_INTERFACE.md).

## Требования

- Node.js 22.12+ или 24 LTS с npm. Vite также поддерживает Node.js 20.19+.
- Стабильный Rust 1.92+ с Cargo, rustfmt и Clippy. Встроенная SQLite компилируется C-компилятором для целевой ОС. В окружении с rustup установите компоненты командой `rustup component add rustfmt clippy`.
- На Linux нужны библиотеки WebKitGTK 4.1 и GTK 3, C-компилятор, `pkg-config` и графический сеанс для ручной проверки.
- На Windows нужны [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) с компонентом «Разработка классических приложений на C++», MSVC-версия Rust и [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).

### Fedora

```bash
sudo dnf install webkit2gtk4.1-devel gtk3-devel openssl-devel curl wget file \
  libappindicator-gtk3-devel librsvg2-devel libxdo-devel gcc gcc-c++ make pkgconf-pkg-config
```

Команды для других дистрибутивов, детали подготовки Windows и инструкции по установке Rust приведены в [требованиях Tauri](https://v2.tauri.app/start/prerequisites/).

## Установка и запуск

Из корня репозитория выполните:

```bash
cd desktop
npm ci
npm run tauri dev
```

Tauri запускает Vite на `127.0.0.1:1420` и открывает раздел «Задачи». На главной странице видны версия `0.1.0`, ОС, архитектура сборки, подключение Rust и состояние SQLite. При готовой базе отображается версия схемы `1`. Чтобы проверить реакцию интерфейса на недоступный IPC, запустите `npm run dev` и откройте адрес Vite в обычном браузере.

## Локальные данные

При первом запуске Rust создаёт `storage/flowstate.sqlite3` внутри каталога данных приложения. Начальная миграция создаёт гостевой профиль и его недельную доступность. Приложение сохраняет этот профиль между запусками. Создание, чтение, изменение и удаление задач доступны через типизированный API. [Контракт репозитория задач](docs/TASK_REPOSITORY.md). [Схема, миграции и пути к файлу на разных ОС](docs/DATABASE.md).

Если SQLite сообщает об ошибке, закройте приложение, проверьте доступ к каталогу данных и сохраните копию исходного файла перед восстановлением. Если схема новее той, которую поддерживает установленное приложение, откройте файл совместимой версией FlowState. При перезапуске приложение снова проверит готовность SQLite.

## Сборка

Из `desktop/`:

```bash
npm run build
npm run tauri build
```

Первая команда проверяет TypeScript и создаёт `dist/`. Вторая компилирует Rust со встроенным интерфейсом и формирует пакеты для текущей ОС в `src-tauri/target/release/bundle/`. Для проверки одного формата используйте, например, `npm run tauri build -- --bundles deb` на Linux или `npm run tauri build -- --bundles nsis` на Windows.

## Проверки

Из `desktop/`:

```bash
npm run test
cd src-tauri
cargo fmt --check
cargo check --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Vitest проверяет интерфейс и правила работы с данными, подменяя Tauri IPC в компонентных тестах. Тесты SQLite используют временные файлы и проверяют ограничения, повторное открытие и откат миграций. IPC-тесты вызывают зарегистрированные обработчики через Tauri MockRuntime. Тесты состояния базы используют тот же модуль Rust и реальную SQLite. Проверка системного окна выполняется через `npm run tauri dev`.

## Ограничения

Пользовательские задачи хранятся в единственном локальном профиле. Календарь, планировщик, настройки и облачная синхронизация запланированы отдельно. Linux, Windows и macOS входят в целевые платформы. Проверка Windows и macOS, подпись, публикация релизов и автоматизация GitHub Actions запланированы в [дорожной карте](docs/ROADMAP.md).
