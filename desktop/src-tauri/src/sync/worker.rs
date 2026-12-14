use std::{
    path::Path,
    sync::{Condvar, Mutex},
    time::{Duration, Instant},
};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::sync::watch;
use uuid::Uuid;

use crate::auth::SyncAuthorization;

use super::{
    SyncError,
    protocol::{PAGE_SIZE, Page, PushResult, VERSION},
    store::{self, Conflict, Decision, Profile, Scope, Status},
    transport::{Failure, Rpc},
};

const POLL: Duration = Duration::from_secs(2);
const HEARTBEAT: Duration = Duration::from_secs(20);
const MAX_PAGES: usize = 4;
const MAX_PUSHES: usize = 16;

struct RuntimeStatus {
    scope: Scope,
    running: bool,
    error: Option<SyncError>,
}

pub(crate) struct Worker {
    signal: Mutex<bool>,
    awake: Condvar,
    cancellation: watch::Sender<u64>,
    status: Mutex<Option<RuntimeStatus>>,
}

impl Default for Worker {
    fn default() -> Self {
        Self {
            signal: Mutex::new(false),
            awake: Condvar::new(),
            cancellation: watch::channel(0).0,
            status: Mutex::new(None),
        }
    }
}

impl Worker {
    pub(crate) fn status(&self, path: &Path, revision: i64) -> Result<Status, SyncError> {
        let active = store::active(path, Some(revision))?;
        let scope = active.scope();
        let mut status = active.status;
        if let Some(scope) = scope {
            let runtime = self.status.lock().map_err(|_| SyncError::LocalStorage)?;
            let info = runtime.as_ref().filter(|info| info.scope == scope);
            status.error = info.and_then(|info| info.error);
            status.phase = match status.error {
                Some(SyncError::Network | SyncError::Timeout) => "offline",
                Some(SyncError::Authentication) => "reauthenticate",
                Some(SyncError::AccessDenied) => "access_denied",
                Some(SyncError::Busy | SyncError::ProfileChanged) => "pending",
                Some(_) => "error",
                None if info.is_some_and(|info| info.running) => "syncing",
                None if status.conflicts > 0 => "conflict",
                None if status.pending > 0
                    || status.pull_pending
                    || status.last_success.is_none() =>
                {
                    "pending"
                }
                None => "synced",
            };
        }
        Ok(status)
    }

    pub(crate) fn set_enabled(
        &self,
        path: &Path,
        revision: i64,
        enabled: bool,
    ) -> Result<Status, SyncError> {
        store::set_enabled(path, revision, enabled)?;
        if !enabled {
            self.cancellation
                .send_modify(|generation| *generation = generation.wrapping_add(1));
        }
        self.wake();
        self.status(path, revision)
    }

    pub(crate) fn request(&self, path: &Path, revision: i64) -> Result<Status, SyncError> {
        let status = self.status(path, revision)?;
        if status.enabled {
            self.wake();
        }
        Ok(status)
    }

    pub(crate) fn conflicts(&self, path: &Path, revision: i64) -> Result<Vec<Conflict>, SyncError> {
        store::conflicts(path, revision)
    }

    pub(crate) fn resolve(
        &self,
        path: &Path,
        revision: i64,
        id: Uuid,
        decision: Decision,
    ) -> Result<Status, SyncError> {
        store::resolve(path, revision, id, decision)?;
        self.wake();
        self.status(path, revision)
    }

    fn wake(&self) {
        if let Ok(mut signal) = self.signal.lock() {
            *signal = true;
            self.awake.notify_one();
        }
    }

    fn wait(&self) -> bool {
        let Ok(signal) = self.signal.lock() else {
            return false;
        };
        let Ok((mut signal, _)) = self
            .awake
            .wait_timeout_while(signal, POLL, |pending| !*pending)
        else {
            return false;
        };
        std::mem::take(&mut *signal)
    }

    fn report(&self, scope: &Scope, running: bool, error: Option<SyncError>) {
        if let Ok(mut info) = self.status.lock() {
            *info = Some(RuntimeStatus {
                scope: scope.clone(),
                running,
                error,
            });
        }
    }

    #[cfg(test)]
    pub(super) fn exchange_once(
        &self,
        path: &Path,
        scope: &Scope,
        authorize: impl Fn(&Profile, bool) -> Result<SyncAuthorization, SyncError>,
    ) -> Result<bool, Failure> {
        Exchange {
            path,
            scope,
            authorize: &authorize,
            cancel: self.cancellation.subscribe(),
        }
        .cycle()
    }

    pub(crate) fn run(
        &self,
        path: &Path,
        authorize: impl Fn(&Profile, bool) -> Result<SyncAuthorization, SyncError>,
    ) {
        let mut last_scope = None;
        let mut last_pending = 0;
        let mut next = Instant::now();
        let mut retry = Retry::default();
        loop {
            let manual = self.wait();
            let Ok(active) = store::active(path, None) else {
                continue;
            };
            let Some(scope) = active.scope() else {
                last_scope = None;
                continue;
            };
            let now = Instant::now();
            let pending = active.status.pending;
            if last_scope.as_ref() != Some(&scope) {
                last_scope = Some(scope.clone());
                next = now;
                retry = Retry::default();
            }
            let new_work = pending > last_pending;
            last_pending = pending;
            if !retry.allows(now, manual) || (!manual && !new_work && now < next) {
                continue;
            }
            self.report(&scope, true, None);
            let session = Exchange {
                path,
                scope: &scope,
                authorize: &authorize,
                cancel: self.cancellation.subscribe(),
            };
            match session.cycle() {
                Ok(more) => {
                    self.report(&scope, false, None);
                    retry = Retry::default();
                    next = Instant::now() + if more { POLL } else { HEARTBEAT };
                }
                Err(failure) => {
                    self.report(&scope, false, Some(failure.code));
                    retry.failed(&failure);
                }
            }
        }
    }
}

#[derive(Default)]
struct Retry {
    attempts: u32,
    after: Option<Instant>,
    paused: bool,
}

impl Retry {
    fn allows(&self, now: Instant, manual: bool) -> bool {
        (!self.paused || manual) && self.after.is_none_or(|after| now >= after)
    }

    fn failed(&mut self, failure: &Failure) {
        self.paused = matches!(
            failure.code,
            SyncError::Protocol
                | SyncError::Incompatible
                | SyncError::Configuration
                | SyncError::AccessDenied
        );
        if self.paused {
            self.after = None;
            return;
        }
        self.attempts = self.attempts.saturating_add(1).min(8);
        let backoff = match failure.code {
            SyncError::Busy | SyncError::ProfileChanged => POLL,
            SyncError::Authentication => HEARTBEAT,
            _ => Duration::from_secs(2_u64.pow(self.attempts).min(300)),
        };
        let jitter = Duration::from_millis(u64::from(Uuid::new_v4().as_bytes()[0]) * 4);
        self.after =
            Some(Instant::now() + (backoff + jitter).max(failure.delay.unwrap_or_default()));
    }
}

struct Exchange<'a, A> {
    path: &'a Path,
    scope: &'a Scope,
    authorize: &'a A,
    cancel: watch::Receiver<u64>,
}

impl<A> Exchange<'_, A>
where
    A: Fn(&Profile, bool) -> Result<SyncAuthorization, SyncError>,
{
    fn fetch<T: DeserializeOwned>(&self, rpc: Rpc, body: Value) -> Result<Receipt<T>, Failure> {
        for force in [false, true] {
            store::verify(self.path, self.scope)?;
            let auth = (self.authorize)(&self.scope.profile, force)?;
            store::verify(self.path, self.scope)?;
            let response = tauri::async_runtime::block_on(auth.endpoint.request(
                rpc,
                &auth.access,
                body.clone(),
                auth.cancelled.clone(),
                self.cancel.clone(),
            ));
            if *auth.cancelled.borrow() || self.cancel.has_changed().unwrap_or(true) {
                return Err(SyncError::ProfileChanged.into());
            }
            match response {
                Err(error) if error.code == SyncError::Authentication && !force => continue,
                other => {
                    return other.map(|value| Receipt {
                        value,
                        session: auth.cancelled,
                    });
                }
            }
        }
        Err(SyncError::Authentication.into())
    }

    fn pull(&self) -> Result<bool, Failure> {
        let mut cursor = store::begin_pull(self.path, self.scope)?;
        for _ in 0..MAX_PAGES {
            let reply: Receipt<Page> = self.fetch(
                Rpc::Pull,
                json!({"protocol":VERSION,"cursor":cursor,"page_size":PAGE_SIZE}),
            )?;
            let (next, complete) =
                reply.commit(|page| store::save_page(self.path, self.scope, cursor, page))?;
            if complete {
                return Ok(true);
            }
            cursor = next;
        }
        Ok(false)
    }

    fn cycle(&self) -> Result<bool, Failure> {
        // Acquire the Auth lease before marking pulls or freezing durable operations.
        (self.authorize)(&self.scope.profile, false)?;
        if !self.pull()? {
            return Ok(true);
        }
        for index in 0..MAX_PUSHES {
            let Some(operation) = store::freeze_next(self.path, self.scope)? else {
                return if index == 0 {
                    Ok(false)
                } else {
                    self.pull().map(|complete| !complete)
                };
            };
            if !operation.data.is_null() && operation.data.to_string().len() > 16_384 {
                store::reject_local(self.path, self.scope, &operation)?;
                continue;
            }
            let reply: Receipt<PushResult> =
                self.fetch(Rpc::Push, json!({"request": &operation}))?;
            reply.commit(|result| store::finish_push(self.path, self.scope, &operation, result))?;
        }
        self.pull()?;
        Ok(true)
    }
}

struct Receipt<T> {
    value: T,
    session: watch::Receiver<bool>,
}

impl<T> Receipt<T> {
    fn commit<U>(self, save: impl FnOnce(T) -> Result<U, SyncError>) -> Result<U, SyncError> {
        // Revocation and application have a defined order without holding an Auth
        // mutex across a request. The SQLite scope additionally guards sign-out.
        let valid = self.session.borrow();
        if *valid {
            return Err(SyncError::ProfileChanged);
        }
        save(self.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_denial_pauses_background_sync_but_allows_a_manual_retry() {
        let mut retry = Retry::default();
        retry.failed(&SyncError::AccessDenied.into());
        let later = Instant::now() + HEARTBEAT;
        assert!(!retry.allows(later, false));
        assert!(retry.allows(later, true));
    }

    #[test]
    fn backoff_respects_retry_after_even_for_manual_requests() {
        let start = Instant::now();
        let mut retry = Retry::default();
        retry.failed(&Failure {
            code: SyncError::RateLimited,
            delay: Some(Duration::from_secs(90)),
        });
        assert!(!retry.allows(start + Duration::from_secs(89), true));
        assert!(retry.allows(start + Duration::from_secs(91), false));
        retry.failed(&SyncError::Incompatible.into());
        assert!(!retry.allows(start + Duration::from_secs(900), false));
        assert!(retry.allows(start + Duration::from_secs(900), true));
    }
}
