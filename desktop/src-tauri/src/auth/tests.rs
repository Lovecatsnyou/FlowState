use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use rusqlite::TransactionBehavior;
use tempfile::tempdir;

use super::{api::User, *};
use crate::{database, repositories::tasks::RepositoryError};

const ORIGIN: &str = "https://auth.example.test";
const A: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const B: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";

#[derive(Default)]
struct FakeApi {
    subject: Mutex<Option<Uuid>>,
    fault: Mutex<Option<AuthError>>,
    verify_fault: Mutex<Option<AuthError>>,
    rotate_count: Mutex<u32>,
    logout_count: Mutex<u32>,
    recovery_count: Mutex<u32>,
}
fn issued(refresh: &str) -> Tokens {
    Tokens {
        access: "access-in-memory".into(),
        refresh: refresh.into(),
        expires: Instant::now() + Duration::from_secs(600),
    }
}
impl AuthApi for Arc<FakeApi> {
    fn authenticate(
        &self,
        _credentials: Credentials,
        register: bool,
    ) -> Result<Option<Tokens>, AuthError> {
        if let Some(error) = *self.fault.lock().unwrap() {
            return Err(error);
        }
        Ok((!register).then(|| issued("initial")))
    }
    fn rotate(&self, token: &str) -> Result<Tokens, AuthError> {
        if let Some(error) = *self.fault.lock().unwrap() {
            return Err(error);
        }
        *self.rotate_count.lock().unwrap() += 1;
        Ok(issued(&format!("{token}-next")))
    }
    fn user(&self, _token: &str) -> Result<User, AuthError> {
        if let Some(error) = *self.verify_fault.lock().unwrap() {
            return Err(error);
        }
        let subject = self
            .subject
            .lock()
            .unwrap()
            .unwrap_or_else(|| Uuid::parse_str(A).unwrap());
        Ok(User {
            id: subject,
            email: "student@example.test".into(),
        })
    }
    fn logout(&self, _token: &str) -> Result<(), AuthError> {
        if let Some(error) = *self.fault.lock().unwrap() {
            return Err(error);
        }
        *self.logout_count.lock().unwrap() += 1;
        Ok(())
    }
    fn request_recovery(&self, email: &str) -> Result<(), AuthError> {
        assert_eq!(email, "student@example.test");
        *self.recovery_count.lock().unwrap() += 1;
        Ok(())
    }
    fn reset_password(&self, credentials: Credentials, code: &str) -> Result<(), AuthError> {
        assert_eq!(credentials.email, "student@example.test");
        assert_eq!(code, "123456");
        *self.recovery_count.lock().unwrap() += 1;
        Ok(())
    }
}

#[derive(Default)]
struct FakeVault {
    record: Mutex<Option<SavedSession>>,
    fail: Mutex<bool>,
}
impl Vault for Arc<FakeVault> {
    fn load(&self) -> Result<Option<SavedSession>, ()> {
        if *self.fail.lock().unwrap() {
            return Err(());
        }
        Ok(self.record.lock().unwrap().as_ref().map(|s| SavedSession {
            ticket: s.ticket.clone(),
            refresh: s.refresh.clone(),
        }))
    }
    fn save(&self, record: &SavedSession) -> Result<(), ()> {
        if *self.fail.lock().unwrap() {
            return Err(());
        }
        *self.record.lock().unwrap() = Some(SavedSession {
            ticket: record.ticket.clone(),
            refresh: record.refresh.clone(),
        });
        Ok(())
    }
    fn remove(&self) -> Result<(), ()> {
        if *self.fail.lock().unwrap() {
            return Err(());
        }
        *self.record.lock().unwrap() = None;
        Ok(())
    }
}

fn service(path: &Path, api: &Arc<FakeApi>, vault: &Arc<FakeVault>) -> Auth {
    database::initialize(path).unwrap();
    Auth {
        path: path.into(),
        origin: Some(ORIGIN.into()),
        api: Some(Box::new(Arc::clone(api))),
        configuration: Phase::ConfigurationMissing,
        phase: None,
        vault: Some(Box::new(Arc::clone(vault))),
        lease: None,
        sync_cancel: watch::channel(false).0,
        session: None,
        storage_warning: false,
        remote_revoked: None,
    }
}

#[test]
fn password_recovery_does_not_activate_a_session_or_change_the_local_profile() {
    let path = tempdir().unwrap();
    let api = Arc::default();
    let vault = Arc::default();
    let mut auth = service(path.path(), &api, &vault);
    auth.request_recovery(RecoveryRequest {
        email: " student@example.test ".into(),
    })
    .unwrap();
    let input = |code: &str| RecoveryInput {
        email: "student@example.test".into(),
        code: code.into(),
        password: "replacement fixture password".into(),
    };
    assert_eq!(
        auth.reset_password(input("abcdef")),
        Err(AuthError::InvalidRecoveryCode)
    );
    auth.reset_password(input("123456")).unwrap();
    assert_eq!(*api.recovery_count.lock().unwrap(), 2);
    assert!(auth.session.is_none());
    assert!(vault.load().unwrap().is_none());
    let status = auth.status().unwrap();
    assert_eq!(status.profile_revision, 0);
    assert_eq!(status.local_profile, "guest");
}
fn credentials() -> AuthInput {
    AuthInput {
        email: "student@example.test".into(),
        password: "example".into(),
    }
}

#[test]
fn verified_login_requires_choice_and_returns_no_tokens() {
    let dir = tempdir().unwrap();
    let mut auth = service(dir.path(), &Arc::default(), &Arc::default());
    let status = auth.authenticate(credentials(), false).unwrap();
    assert!(status.needs_profile_choice);
    assert_eq!(status.phase, Phase::Authenticated);
    let status = serde_json::to_string(&status).unwrap();
    for secret in ["initial", "refresh", "access", "ticket", "example\""] {
        assert!(!status.contains(secret), "{status}");
    }
}

#[test]
fn provider_errors_and_unverified_signup_do_not_select_an_account() {
    let dir = tempdir().unwrap();
    let api = Arc::new(FakeApi::default());
    let mut auth = service(dir.path(), &api, &Arc::default());
    for error in [
        AuthError::InvalidCredentials,
        AuthError::EmailUnconfirmed,
        AuthError::RateLimited,
        AuthError::Network,
    ] {
        *api.fault.lock().unwrap() = Some(error);
        assert!(matches!(auth.authenticate(credentials(), false), Err(actual) if actual == error));
        assert_eq!(auth.status().unwrap().local_profile, "guest");
        assert!(profiles::context(dir.path()).unwrap().saved.is_none());
    }
    *api.fault.lock().unwrap() = None;
    assert_eq!(
        auth.authenticate(credentials(), true).unwrap().phase,
        Phase::EmailConfirmation
    );
    *api.verify_fault.lock().unwrap() = Some(AuthError::EmailUnconfirmed);
    assert!(matches!(
        auth.authenticate(credentials(), false),
        Err(AuthError::EmailUnconfirmed)
    ));
    assert!(auth.session.is_none());
}

#[test]
fn restored_session_rotates_once_and_keeps_profile_on_network_failure() {
    let dir = tempdir().unwrap();
    let api = Arc::new(FakeApi::default());
    let vault = Arc::new(FakeVault::default());
    {
        let mut auth = service(dir.path(), &api, &vault);
        auth.authenticate(credentials(), false).unwrap();
        auth.choose_profile(false).unwrap();
    }
    let mut auth = service(dir.path(), &api, &vault);
    assert_eq!(auth.status().unwrap().phase, Phase::Checking);
    *api.verify_fault.lock().unwrap() = Some(AuthError::Network);
    assert!(matches!(auth.refresh(), Err(AuthError::Network)));
    assert_eq!(auth.status().unwrap().phase, Phase::OfflineLocal);
    assert_eq!(auth.status().unwrap().local_profile, "account");
    assert_eq!(vault.load().unwrap().unwrap().refresh, "initial-next");
    *api.verify_fault.lock().unwrap() = None;
    assert_eq!(auth.refresh().unwrap().phase, Phase::Authenticated);
    assert_eq!(auth.refresh().unwrap().phase, Phase::Authenticated);
    assert_eq!(*api.rotate_count.lock().unwrap(), 2);
    assert_eq!(vault.load().unwrap().unwrap().refresh, "initial-next-next");
}

#[test]
fn expired_or_invalid_session_does_not_authorize_linking() {
    let dir = tempdir().unwrap();
    let api = Arc::new(FakeApi::default());
    let vault = Arc::new(FakeVault::default());
    let mut auth = service(dir.path(), &api, &vault);
    auth.authenticate(credentials(), false).unwrap();
    auth.session.as_mut().unwrap().tokens.expires = Instant::now();
    assert_eq!(auth.status().unwrap().phase, Phase::OfflineLocal);
    assert!(matches!(
        auth.choose_profile(true),
        Err(AuthError::InvalidSession)
    ));
    *api.fault.lock().unwrap() = Some(AuthError::InvalidSession);
    assert!(matches!(auth.refresh(), Err(AuthError::InvalidSession)));
    assert_eq!(auth.status().unwrap().phase, Phase::Reauthenticate);
    assert!(vault.load().unwrap().is_none());
}

#[test]
fn signout_online_revokes_current_session() {
    let dir = tempdir().unwrap();
    let api = Arc::new(FakeApi::default());
    let vault = Arc::new(FakeVault::default());
    let mut auth = service(dir.path(), &api, &vault);
    auth.authenticate(credentials(), false).unwrap();
    auth.choose_profile(false).unwrap();
    let result = auth.sign_out().unwrap();
    assert_eq!(result.remote_revoked, Some(true));
    assert_eq!(result.local_profile, "guest");
    assert_eq!(*api.logout_count.lock().unwrap(), 1);
    assert!(vault.load().unwrap().is_none());
}

#[test]
fn signout_offline_cannot_restore_even_if_vault_remove_fails() {
    let dir = tempdir().unwrap();
    let api = Arc::new(FakeApi::default());
    let vault = Arc::new(FakeVault::default());
    let mut auth = service(dir.path(), &api, &vault);
    auth.authenticate(credentials(), false).unwrap();
    auth.choose_profile(true).unwrap();
    *vault.fail.lock().unwrap() = true;
    *api.fault.lock().unwrap() = Some(AuthError::Network);
    let status = auth.sign_out().unwrap();
    assert_eq!(status.remote_revoked, Some(false));
    assert_eq!(status.local_profile, "guest");
    assert!(status.storage_warning);
    *vault.fail.lock().unwrap() = false;
    assert!(vault.load().unwrap().is_some());
    drop(auth);
    let mut restarted = service(dir.path(), &api, &vault);
    assert_eq!(restarted.refresh().unwrap().phase, Phase::Guest);
}

#[test]
fn missing_vault_keeps_session_only_in_memory() {
    let dir = tempdir().unwrap();
    let api = Arc::new(FakeApi::default());
    let vault = Arc::new(FakeVault::default());
    *vault.fail.lock().unwrap() = true;
    let mut auth = service(dir.path(), &api, &vault);
    let status = auth.authenticate(credentials(), false).unwrap();
    assert!(status.storage_warning);
    auth.choose_profile(false).unwrap();
    drop(auth);
    let mut restarted = service(dir.path(), &api, &vault);
    assert_eq!(restarted.status().unwrap().phase, Phase::Reauthenticate);
    assert_eq!(restarted.status().unwrap().local_profile, "account");
}

#[test]
fn link_preserves_rows_and_blocks_cross_profile_requests() {
    let dir = tempdir().unwrap();
    let path = dir.path();
    let api = Arc::new(FakeApi::default());
    let mut auth = service(path, &api, &Arc::default());
    let connection = database::open_existing(path).unwrap();
    let guest = profiles::read(&connection).unwrap().guest_id;
    let task = "12345678-1234-4234-8234-123456789abc";
    connection.execute(
        "INSERT INTO tasks (profile_id,id,title,subject,deadline,estimated_minutes) VALUES (?1,?2,'Lab','Math','2026-12-10',60)", rusqlite::params![guest,task],
    ).unwrap();
    connection
        .execute("UPDATE study_preferences SET monday_minutes=27", [])
        .unwrap();
    auth.authenticate(credentials(), false).unwrap();
    let linked = auth.choose_profile(true).unwrap();
    assert!(matches!(
        auth.choose_profile(true),
        Err(AuthError::ProfileConflict)
    ));
    let linked_id = profiles::read(&connection).unwrap().active_id;
    assert_eq!(guest, linked_id);
    assert_eq!(linked.profile_revision, 1);
    assert!(matches!(
        profiles::with_active(path, TransactionBehavior::Deferred, 0, |_, _| Ok(())),
        Err(RepositoryError::ProfileChanged)
    ));
    auth.sign_out().unwrap();
    *api.subject.lock().unwrap() = Some(Uuid::parse_str(B).unwrap());
    auth.authenticate(credentials(), false).unwrap();
    let second = auth.choose_profile(false).unwrap();
    let stats = |revision| {
        profiles::with_active(path, TransactionBehavior::Deferred, revision, |db, profile| {
        Ok(db.query_row("SELECT (SELECT group_concat(id) FROM tasks WHERE profile_id=?1), monday_minutes FROM study_preferences WHERE profile_id=?1", [profile], |row| Ok((row.get::<_, Option<String>>(0)?,row.get::<_, i64>(1)?)))?)
    }).unwrap()
    };
    assert_eq!(stats(second.profile_revision), (None, 180));
    auth.sign_out().unwrap();
    *api.subject.lock().unwrap() = Some(Uuid::parse_str(A).unwrap());
    let first = auth.authenticate(credentials(), false).unwrap();
    assert_eq!(stats(first.profile_revision), (Some(task.into()), 27));
}

#[test]
fn rolls_back_failed_link_and_keeps_guest_profile() {
    let dir = tempdir().unwrap();
    let mut auth = service(dir.path(), &Arc::default(), &Arc::default());
    auth.authenticate(credentials(), false).unwrap();
    let connection = database::open_existing(dir.path()).unwrap();
    connection.execute_batch("CREATE TRIGGER forbid_new_profile BEFORE INSERT ON profiles BEGIN SELECT RAISE(ABORT, 'fixture'); END;").unwrap();
    assert!(matches!(
        auth.choose_profile(true),
        Err(AuthError::LocalProfile)
    ));
    let context = profiles::read(&connection).unwrap();
    assert_eq!(context.active_id, context.guest_id);
    assert_eq!(context.revision, 0);
}

#[test]
fn rejects_restoration_when_provider_returns_a_different_identity() {
    let dir = tempdir().unwrap();
    let api = Arc::new(FakeApi::default());
    let vault = Arc::new(FakeVault::default());
    {
        let mut auth = service(dir.path(), &api, &vault);
        auth.authenticate(credentials(), false).unwrap();
        auth.choose_profile(false).unwrap();
    }
    *api.subject.lock().unwrap() = Some(Uuid::parse_str(B).unwrap());
    let mut restored = service(dir.path(), &api, &vault);
    assert!(matches!(restored.refresh(), Err(AuthError::InvalidSession)));
    assert_eq!(restored.status().unwrap().local_profile, "account");
    assert!(restored.session.is_none());
}

#[test]
fn auth_file_lease_recovers_and_restores_the_latest_rotated_token() {
    let dir = tempdir().unwrap();
    let api = Arc::new(FakeApi::default());
    let vault = Arc::new(FakeVault::default());
    let mut first = service(dir.path(), &api, &vault);
    first.authenticate(credentials(), false).unwrap();
    let account = first.choose_profile(false).unwrap();

    let mut second = service(dir.path(), &api, &vault);
    assert_eq!(second.status().unwrap().phase, Phase::Busy);
    assert!(matches!(second.refresh(), Err(AuthError::Busy)));
    assert!(matches!(second.sign_out(), Err(AuthError::Busy)));
    assert_eq!(*api.rotate_count.lock().unwrap(), 0);

    first.session.as_mut().unwrap().tokens.expires = Instant::now();
    first.refresh().unwrap();
    drop(first);

    let checking = second.status().unwrap();
    assert_eq!(checking.phase, Phase::Checking);
    assert_eq!(checking.profile_revision, account.profile_revision);
    assert!(checking.email.is_none());
    assert_eq!(second.refresh().unwrap().phase, Phase::Authenticated);
    assert_eq!(*api.rotate_count.lock().unwrap(), 2);
    assert_eq!(vault.load().unwrap().unwrap().refresh, "initial-next-next");

    let mut third = service(dir.path(), &api, &vault);
    assert!(matches!(third.refresh(), Err(AuthError::Busy)));
}

#[test]
fn waiting_instance_observes_signout_and_never_restores_the_old_account() {
    let dir = tempdir().unwrap();
    let path = dir.path();
    let api = Arc::new(FakeApi::default());
    let vault = Arc::new(FakeVault::default());
    let mut first = service(path, &api, &vault);
    first.authenticate(credentials(), false).unwrap();
    let account = first.choose_profile(true).unwrap();
    // Model a descriptor duplicated while a child process is being launched.
    let inherited_descriptor = first.lease.as_ref().unwrap().try_clone().unwrap();
    let account_id = profiles::context(path).unwrap().profile.active_id;
    let connection = database::open_existing(path).unwrap();
    connection
        .execute(
            "INSERT INTO tasks (id,profile_id,title,subject,deadline,estimated_minutes)
         VALUES ('12345678-1234-4234-8234-123456789abc', ?1,'Private','Math','2026-12-10',60)",
            [&account_id],
        )
        .unwrap();
    connection
        .execute(
            "UPDATE study_preferences SET monday_minutes = 75 WHERE profile_id = ?1",
            [&account_id],
        )
        .unwrap();

    let mut second = service(path, &api, &vault);
    assert_eq!(
        second.status().unwrap().profile_revision,
        account.profile_revision
    );
    assert!(matches!(second.choose_profile(true), Err(AuthError::Busy)));
    *vault.fail.lock().unwrap() = true;
    let guest = first.sign_out().unwrap();
    assert_eq!(guest.remote_revoked, Some(true));

    let waiting = second.status().unwrap();
    assert_eq!(waiting.phase, Phase::Busy);
    assert_eq!(waiting.local_profile, "guest");
    assert_eq!(waiting.profile_revision, guest.profile_revision);
    assert!(matches!(
        profiles::with_active(
            path,
            TransactionBehavior::Deferred,
            account.profile_revision,
            |_, _| Ok(())
        ),
        Err(RepositoryError::ProfileChanged)
    ));

    drop(first);
    *vault.fail.lock().unwrap() = false;
    assert!(
        vault.load().unwrap().is_some(),
        "the previous vault entry survived"
    );
    let recovered = second.refresh().unwrap();
    drop(inherited_descriptor);
    assert_eq!(recovered.phase, Phase::Guest);
    assert_eq!(recovered.profile_revision, guest.profile_revision);
    assert_eq!(*api.rotate_count.lock().unwrap(), 0);
    assert!(second.session.is_none());
    let (tasks, monday): (i64, i64) = profiles::with_active(
        path,
        TransactionBehavior::Deferred,
        guest.profile_revision,
        |connection, profile| {
            Ok(connection.query_row(
                "SELECT (SELECT count(*) FROM tasks WHERE profile_id = ?1), monday_minutes
                 FROM study_preferences WHERE profile_id = ?1",
                [&profile],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        },
    )
    .unwrap();
    assert_eq!((tasks, monday), (0, 180));
    assert_eq!(
        second
            .authenticate(credentials(), false)
            .unwrap()
            .local_profile,
        "account"
    );
    assert_eq!(
        profiles::context(path).unwrap().profile.active_id,
        account_id
    );
}

#[test]
fn missing_configuration_keeps_guest_data_available() {
    let dir = tempdir().unwrap();
    let mut auth = service(dir.path(), &Arc::default(), &Arc::default());
    auth.origin = None;
    auth.api = None;
    assert_eq!(auth.status().unwrap().phase, Phase::ConfigurationMissing);
    assert!(matches!(
        auth.authenticate(credentials(), false),
        Err(AuthError::Configuration)
    ));
    let guest = profiles::with_active(
        dir.path(),
        TransactionBehavior::Deferred,
        0,
        |_, profile| Ok(profile),
    )
    .unwrap();
    assert_eq!(
        guest,
        profiles::context(dir.path()).unwrap().profile.guest_id
    );
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires a disposable GNOME Keyring and a private D-Bus session"]
fn unavailable_locked_keyring_keeps_local_profile_and_tasks() {
    use std::{process::Command, sync::mpsc, thread};

    use crate::{domain::task::CreateTaskInput, repositories::tasks::with_active_repository};

    let keyring_dir = std::env::var("FLOWSTATE_TEST_KEYRING_DIR")
        .expect("run with the isolated Keyring test setup in SYNC_TESTING.md");
    assert_eq!(std::env::var("XDG_DATA_HOME").unwrap(), keyring_dir);
    assert!(
        Path::new(&keyring_dir)
            .join(".flowstate-disposable-keyring")
            .is_file()
    );

    let call_secret_service = |path: &str, method: &str, parameters: &[&str]| {
        let reply = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--timeout",
                "5",
                "--dest",
                "org.freedesktop.secrets",
                "--object-path",
                path,
                "--method",
                method,
            ])
            .args(parameters)
            .output()
            .unwrap();
        assert!(reply.status.success(), "Secret Service {method} failed");
        String::from_utf8(reply.stdout).unwrap()
    };

    let dir = tempdir().unwrap();
    let path = dir.path();
    let api = Arc::new(FakeApi::default());
    let mut auth = service(path, &api, &Arc::default());
    auth.vault = Some(Box::new(SystemVault::open(path).unwrap()));
    assert!(
        !auth
            .authenticate(credentials(), false)
            .unwrap()
            .storage_warning
    );
    let status = auth.choose_profile(false).unwrap();
    let revision = status.profile_revision;
    let task = with_active_repository(path, TransactionBehavior::Immediate, revision, |repo| {
        repo.create(CreateTaskInput {
            title: "Задача при заблокированном хранилище".into(),
            subject: "Проверка".into(),
            deadline: "2026-12-10".into(),
            estimated_minutes: 60,
            priority: Default::default(),
            status: Default::default(),
        })
    })
    .unwrap();

    drop(auth);
    let collection = "/org/freedesktop/secrets/collection/login";
    call_secret_service(
        "/org/freedesktop/secrets",
        "org.freedesktop.Secret.Service.Lock",
        &["[objectpath '/org/freedesktop/secrets/collection/login']"],
    );
    let locked = call_secret_service(
        collection,
        "org.freedesktop.DBus.Properties.Get",
        &["org.freedesktop.Secret.Collection", "Locked"],
    );
    assert!(locked.contains("true"));

    let mut restarted = service(path, &api, &Arc::default());
    restarted.vault = Some(Box::new(SystemVault::open(path).unwrap()));
    let (respond, receive) = mpsc::channel();
    let worker = thread::spawn(move || respond.send(restarted.refresh()).unwrap());
    let tasks = with_active_repository(path, TransactionBehavior::Deferred, revision, |repo| {
        repo.list()
    })
    .unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, task.id);
    let status = receive
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .unwrap();
    assert_eq!(status.phase, Phase::StorageUnavailable);
    assert!(status.storage_warning);
    assert_eq!(status.profile_revision, revision);
    assert_eq!(status.local_profile, "account");
    assert_eq!(*api.rotate_count.lock().unwrap(), 0);
    worker.join().unwrap();
}
