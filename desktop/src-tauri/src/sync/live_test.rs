use std::{
    cell::Cell,
    env, fs,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use serde::Deserialize;

use crate::auth::Auth;

use super::*;

struct Settings {
    origin: String,
    key: String,
    ca: reqwest::Certificate,
}

#[derive(Deserialize)]
struct Credentials {
    email: String,
    password: String,
}

struct Device {
    data: TempDir,
    worker: Worker,
    auth: Mutex<Auth>,
}

impl Device {
    fn new(settings: &Settings) -> Self {
        let data = tempdir().unwrap();
        database::initialize(data.path()).unwrap();
        let auth = Auth::isolated_sync_test(
            data.path().into(),
            &settings.origin,
            &settings.key,
            settings.ca.clone(),
        )
        .unwrap();
        Self {
            data,
            worker: Worker::default(),
            auth: Mutex::new(auth),
        }
    }

    fn revision(&self) -> i64 {
        store::active(self.data.path(), None)
            .unwrap()
            .profile
            .revision
    }

    fn account(&self, user: &Credentials, link_guest: bool) {
        let mut auth = self.auth.lock().unwrap();
        auth.sign_in_for_sync_test(user.email.clone(), user.password.clone())
            .unwrap();
        if store::active(self.data.path(), None)
            .unwrap()
            .profile
            .user
            .is_none()
        {
            auth.choose_profile(link_guest).unwrap();
        }
        let revision = self.revision();
        self.worker
            .set_enabled(self.data.path(), revision, true)
            .unwrap();
    }

    fn sync(&self) -> Result<(), SyncError> {
        self.sync_counted().0
    }

    fn sync_counted(&self) -> (Result<(), SyncError>, usize) {
        let refreshes = Cell::new(0);
        let scope = store::active(self.data.path(), None)
            .unwrap()
            .scope()
            .unwrap();
        let result = self
            .worker
            .exchange_once(self.data.path(), &scope, |profile, force| {
                if force {
                    refreshes.set(refreshes.get() + 1);
                }
                self.auth.lock().unwrap().authorize_sync(profile, force)
            })
            .map(|_| ())
            .map_err(|error| error.code);
        (result, refreshes.get())
    }

    fn records(&self) -> Vec<Task> {
        tasks(self.data.path(), self.revision())
    }

    fn set_title(&self, task: &str, title: &str) {
        edit(self.data.path(), self.revision(), task, title);
    }

    fn title(&self, task: &str) -> Option<String> {
        self.records()
            .into_iter()
            .find(|row| row.id == task)
            .map(|row| row.title)
    }
}

fn read(env_key: &str) -> Vec<u8> {
    fs::read(env::var_os(env_key).expect("missing isolated fixture setting")).unwrap()
}

#[test]
#[ignore = "requires isolated Supabase Auth and PostgREST over verified TLS"]
fn exchanges_between_devices_with_a_real_supabase_gateway() {
    let origin = env::var("FLOWSTATE_SYNC_LIVE_URL").expect("missing isolated URL");
    let url = reqwest::Url::parse(&origin).unwrap();
    assert!(matches!(url.host_str(), Some("localhost" | "127.0.0.1")));
    let settings = Settings {
        origin,
        key: String::from_utf8(read("FLOWSTATE_SYNC_LIVE_KEY_FILE")).unwrap(),
        ca: reqwest::Certificate::from_pem(&read("FLOWSTATE_SYNC_LIVE_CA")).unwrap(),
    };
    let account_a =
        serde_json::from_slice::<Credentials>(&read("FLOWSTATE_SYNC_LIVE_ACCOUNT_A")).unwrap();
    let account_b =
        serde_json::from_slice::<Credentials>(&read("FLOWSTATE_SYNC_LIVE_ACCOUNT_B")).unwrap();

    let a = Device::new(&settings);
    let b = Device::new(&settings);
    let isolated = Device::new(&settings);
    let local = create(a.data.path(), 0, "Офлайн до входа");
    a.account(&account_a, true);
    b.account(&account_a, false);
    isolated.account(&account_b, false);

    let scope = store::active(a.data.path(), None).unwrap().scope().unwrap();
    let mut standby = Auth::isolated_sync_test(
        a.data.path().into(),
        &settings.origin,
        &settings.key,
        settings.ca.clone(),
    )
    .unwrap();
    assert_eq!(
        standby.authorize_sync(&scope.profile, false).err(),
        Some(SyncError::Busy)
    );
    a.auth
        .lock()
        .unwrap()
        .authorize_sync(&scope.profile, true)
        .unwrap();

    // When the fixture drops an accepted response, prove that the local retry
    // uses the same durable envelope and converges through the cached receipt.
    if let Some(raw) = env::var_os("FLOWSTATE_SYNC_LIVE_FAULT_DIR") {
        let faults = std::path::PathBuf::from(raw);
        for (marker, error) in [
            ("throttle-next-push", SyncError::RateLimited),
            ("timeout-next-pull", SyncError::Timeout),
            ("bad-next-pull", SyncError::Protocol),
        ] {
            fs::write(faults.join(marker), "").unwrap();
            assert_eq!(a.sync(), Err(error));
            assert_eq!(
                store::active(a.data.path(), None).unwrap().status.pending,
                1
            );
        }
        let frozen = store::freeze_next(a.data.path(), &scope).unwrap().unwrap();
        fs::write(faults.join("deny-next-push"), "").unwrap();
        assert_eq!(a.sync_counted(), (Err(SyncError::AccessDenied), 0));
        let retained = store::freeze_next(a.data.path(), &scope).unwrap().unwrap();
        assert_eq!(retained.operation_id, frozen.operation_id);

        let marker = faults.join("drop-next-push");
        fs::write(&marker, "").unwrap();
        fs::write(faults.join("unauthorized-next-pull"), "").unwrap();
        assert_eq!(a.sync_counted(), (Err(SyncError::Network), 1));
        assert!(!marker.exists());
        let lost = store::freeze_next(a.data.path(), &scope).unwrap().unwrap();
        assert_eq!(lost.entity_id, local.id);
        let reopened = store::freeze_next(a.data.path(), &scope).unwrap().unwrap();
        assert_eq!(lost.operation_id, reopened.operation_id);
    }
    a.sync().unwrap();
    b.sync().unwrap();
    isolated.sync().unwrap();
    assert_eq!(b.title(&local.id).as_deref(), Some("Офлайн до входа"));
    assert!(isolated.title(&local.id).is_none());
    // The local Web smoke test can create its fixture through Next.js before syncing.
    if let Ok(web_title) = env::var("FLOWSTATE_SYNC_LIVE_WEB_TASK_TITLE") {
        assert!(
            a.records().iter().any(|row| row.title == web_title),
            "the task created in local Web must reach Desktop SQLite"
        );
        assert!(
            isolated.records().iter().all(|row| row.title != web_title),
            "the other account must not receive the Web task"
        );
    }
    assert_eq!(
        store::active(b.data.path(), None).unwrap().status.pending,
        0,
        "an incoming task must not be sent back"
    );

    a.set_title(&local.id, "Независимая правка названия");
    with_active_repository(
        b.data.path(),
        TransactionBehavior::Immediate,
        b.revision(),
        |repository| {
            repository.update(
                Uuid::parse_str(&local.id).unwrap(),
                serde_json::from_value(json!({"subject": "Independent edit"})).unwrap(),
            )
        },
    )
    .unwrap();
    b.sync().unwrap();
    a.sync().unwrap();
    b.sync().unwrap();
    for device in [&a, &b] {
        let merged = device
            .records()
            .into_iter()
            .find(|row| row.id == local.id)
            .unwrap();
        assert_eq!(merged.title, "Независимая правка названия");
        assert_eq!(merged.subject, "Independent edit");
    }

    b.set_title(&local.id, "Правка устройства B");
    b.sync().unwrap();
    a.sync().unwrap();
    assert_eq!(a.title(&local.id).as_deref(), Some("Правка устройства B"));

    a.set_title(&local.id, "Правка A без сети");
    b.set_title(&local.id, "Правка B без сети");
    b.sync().unwrap();
    a.sync().unwrap();
    let conflicts =
        serde_json::to_value(store::conflicts(a.data.path(), a.revision()).unwrap()).unwrap();
    let conflict = conflicts
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["entityId"] == local.id)
        .unwrap();
    assert_eq!(conflict["cloud"]["title"], "Правка B без сети");
    a.worker
        .resolve(
            a.data.path(),
            a.revision(),
            Uuid::parse_str(conflict["id"].as_str().unwrap()).unwrap(),
            Decision::Local,
        )
        .unwrap();
    a.sync().unwrap();
    b.sync().unwrap();
    assert_eq!(b.title(&local.id).as_deref(), Some("Правка A без сети"));

    let mut week = json!(study_preferences::load(a.data.path(), a.revision()).unwrap());
    let updated = (week["thursday"].as_i64().unwrap() + 1) % 721;
    week["thursday"] = json!(updated);
    study_preferences::save(
        a.data.path(),
        a.revision(),
        serde_json::from_value(week).unwrap(),
    )
    .unwrap();
    a.sync().unwrap();
    b.sync().unwrap();
    assert_eq!(
        json!(study_preferences::load(b.data.path(), b.revision()).unwrap())["thursday"],
        updated
    );

    with_active_repository(
        a.data.path(),
        TransactionBehavior::Immediate,
        a.revision(),
        |repository| repository.delete(Uuid::parse_str(&local.id).unwrap()),
    )
    .unwrap();
    a.sync().unwrap();
    b.sync().unwrap();
    assert!(b.title(&local.id).is_none());

    if let Some(raw) = env::var_os("FLOWSTATE_SYNC_LIVE_FAULT_DIR") {
        let marker = std::path::PathBuf::from(raw).join("drop-next-logout");
        fs::write(&marker, "").unwrap();
        let logout = b.auth.lock().unwrap().sign_out().unwrap();
        assert!(!marker.exists());
        let status = serde_json::to_value(logout).unwrap();
        assert_eq!(status["remoteRevoked"], false);
        assert!(profiles::context(b.data.path()).unwrap().saved.is_none());
        assert!(b.records().is_empty());
        b.account(&account_a, false);
        b.sync().unwrap();
    }
    let awaiting = create(a.data.path(), a.revision(), "Очередь во время выхода");
    if let Some(raw) = env::var_os("FLOWSTATE_SYNC_LIVE_FAULT_DIR") {
        let faults = std::path::PathBuf::from(raw);
        let paused = faults.join("push-paused");
        fs::write(faults.join("pause-next-push"), "").unwrap();
        thread::scope(|threads| {
            let in_flight = threads.spawn(|| a.sync());
            let deadline = Instant::now() + Duration::from_secs(8);
            while !paused.exists() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(25));
            }
            assert!(paused.exists(), "fixture did not pause response");
            a.auth.lock().unwrap().sign_out().unwrap();
            fs::write(faults.join("release-push"), "").unwrap();
            assert_eq!(in_flight.join().unwrap(), Err(SyncError::ProfileChanged));
        });
    } else {
        a.auth.lock().unwrap().sign_out().unwrap();
    }
    assert!(a.title(&awaiting.id).is_none());
    a.account(&account_a, false);
    assert_eq!(
        store::active(a.data.path(), None).unwrap().status.pending,
        1
    );
    a.sync().unwrap();
    b.sync().unwrap();
    assert_eq!(
        b.title(&awaiting.id).as_deref(),
        Some("Очередь во время выхода")
    );

    if env::var_os("FLOWSTATE_SYNC_REQUIRE_VAULT").is_some() {
        assert!(profiles::context(a.data.path()).unwrap().saved.is_some());
        // A second process-equivalent Auth instance reads the real lease and
        // keyring after the first one releases it. The SQLite profile remains.
        drop(std::mem::replace(
            &mut *a.auth.lock().unwrap(),
            Auth::isolated_sync_test(
                a.data.path().into(),
                &settings.origin,
                &settings.key,
                settings.ca.clone(),
            )
            .unwrap(),
        ));
        let current = store::active(a.data.path(), None).unwrap().scope().unwrap();
        standby.authorize_sync(&current.profile, false).unwrap();
        standby.sign_out().unwrap();
    } else {
        a.auth.lock().unwrap().sign_out().unwrap();
    }
    for device in [&a, &b, &isolated] {
        let connection = database::open_existing(device.data.path()).unwrap();
        assert_eq!(
            connection
                .query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))
                .unwrap(),
            "ok"
        );
        assert_eq!(
            connection
                .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| {
                    row.get::<_, i64>(0)
                })
                .unwrap(),
            0
        );
    }
    b.auth.lock().unwrap().sign_out().unwrap();
    isolated.auth.lock().unwrap().sign_out().unwrap();
}
