# Проверка облачной синхронизации

## Обычный CI

Node.js и Rust берутся из `.github/actions/desktop-setup/action.yml`. В `desktop/` выполняются `npm ci`, `npm run build` и `npm run test`. В `desktop/src-tauri/` выполняются `cargo fmt --check`, `cargo check --locked`, `cargo clippy --locked --all-targets -- -D warnings` и `cargo test --locked`. Облачное окружение не требуется.

Локально прошли 74 обычных теста Rust и 76 тестов TypeScript/React. Отдельный сетевой тест Rust прошёл с реальными Auth и PostgreSQL. Также прошли установка зависимостей, сборка фронтенда, форматирование, компиляция и Clippy.

Компонентные тесты используют моки IPC. Rust-тесты миграции, отката и конфликтов создают настоящие временные SQLite. Тест IPC проверяет фактические правила локального окна и устаревшей ревизии.

## Изолированный Supabase

Используйте одноразовый проект или локальные Supabase Auth и PostgREST рядом с PostgreSQL. Для локального запуска действуют [инструкция Supabase](https://supabase.com/docs/guides/self-hosting/docker) и [настройка TLS-прокси](https://supabase.com/docs/guides/self-hosting/self-hosted-proxy-https). Подготовьте тестовую схему `public.tasks` по [описанию полей](SYNC_PROTOCOL.md) и `public.study_preferences` по миграции FLOW-19. В обоих случаях включите RLS владельца по `auth.uid()`. Создайте два тестовых аккаунта. Для подписки на REST schema cache нужен доступ PostgREST к тестовой базе.

Примените `desktop/supabase/0001_sync_protocol_v1.sql` от имени владельца тестовой схемы командой `psql -X -v ON_ERROR_STOP=1 -f` к одноразовой базе. Обычная установка Desktop эту миграцию не выполняет.

Для тестов создайте приватные файлы с публичным ключом, CA локального HTTPS-прокси и двумя парами email и пароля в JSON с полями `email` и `password`. Укажите пути в окружении тестового процесса.

| Переменная | Значение |
| --- | --- |
| `FLOWSTATE_SYNC_LIVE_URL` | HTTPS-адрес петли `https://localhost:порт` |
| `FLOWSTATE_SYNC_LIVE_CA` | PEM доверенного тестового CA |
| `FLOWSTATE_SYNC_LIVE_KEY_FILE` | Путь к файлу anon или publishable key |
| `FLOWSTATE_SYNC_LIVE_ACCOUNT_A`, `FLOWSTATE_SYNC_LIVE_ACCOUNT_B` | Пути к файлам двух тестовых аккаунтов |
| `FLOWSTATE_SYNC_LIVE_PG_SOCKET`, `FLOWSTATE_SYNC_LIVE_PG_DATABASE` | Необязательные параметры подключения к одноразовому PostgreSQL для теста конкурентных коммитов |
| `FLOWSTATE_SYNC_REQUIRE_VAULT` | При наличии переменной проверяется фактическое восстановление сессии через хранилище ОС |
| `FLOWSTATE_SYNC_LIVE_FAULT_DIR` | Приватный каталог локального прокси с маркерами сбоев для расширенного теста |

Оба теста проверяют, что адрес находится на loopback и сертификат проверяется. Для теста сбоев можно запустить `desktop/supabase/tests/fault_gateway.py` с `FLOW35_AUTH_PORT`, `FLOW35_REST_PORT`, `FLOW35_TLS_PORT` и каталогом `FLOWSTATE_SYNC_LIVE_FAULT_DIR`. Ожидаемые файлы в каталоге описаны в скрипте. Прокси умеет вернуть 429 или 408, дать неполную страницу, потерять уже подготовленный ответ Push и задержать подтверждение до выхода пользователя. Используйте изолированный сеанс D-Bus с разблокированным Secret Service для проверки токенов на Linux.

Запуск из корня:

```bash
python3 desktop/supabase/tests/protocol.py
cargo test --manifest-path desktop/src-tauri/Cargo.toml --locked \
  exchanges_between_devices_with_a_real_supabase_gateway -- --ignored
```

Первый сценарий проверяет веб-операции через PostgREST, RLS двух аккаунтов, недоступность внутреннего журнала, точный повтор RPC, устаревшие поля, порядок конкурентных фиксаций и tombstones. Второй использует код Auth и Sync Engine, фактическое HTTPS и SQLite временных устройств. Он проверяет Push/Pull, повтор после потери подтверждения, конкурентные изменения, пользовательский выбор, удаление, доступность, выход и восстановление очереди.

## Проверенные окружения

- Debian 13. Отдельный PostgreSQL 18.7, Supabase Auth 2.199.0, PostgREST 14.18 и проверяемый HTTPS на loopback. Успешны проверка двух настоящих аккаунтов, изоляция RLS, восстановление из Secret Service, обработка потерянного подтверждения, изменения из веб-таблиц и порядок коммитов. Контракт production и подтверждение email через реальную почту в этот прогон не входят.
- Нативное приложение Linux. Release-бинарник запущен через Xvfb в изолированном сетевом пространстве. Через штатный интерфейс сохранены задача и 75 минут доступности на понедельник. После перезапуска обе записи и две операции ожидающей очереди сохранились. Dashboard, календарь, планировщик, настройки и статус локального режима открылись. `PRAGMA integrity_check` вернула `ok`, `PRAGMA foreign_key_check` не вернула строк.
- Через два нативных окна проверены вход, осознанное включение обмена, отправка сохранённой офлайн-задачи, получение её вторым устройством и выбор версии доступности. Временная тестовая сборка обращалась к localhost и проверяла сертификат с добавленным CA локального прокси. Она использовалась для проверки интерфейса. В этом GUI-сеансе Auth держал сессию в памяти. Фактическое сохранение и восстановление через Secret Service проверены отдельно сетевым тестом Rust.
- Результаты CI и Build на Linux x64, Windows x64, macOS Intel и macOS Apple Silicon доступны в Checks соответствующего PR. Ручная приёмка установки и системных хранилищ на Windows и macOS проводится отдельно.
