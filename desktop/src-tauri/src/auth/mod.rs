mod api;
mod vault;

use std::{
    env,
    fs::{File, OpenOptions},
    path::PathBuf,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use uuid::Uuid;

use self::{
    api::{AuthApi, Credentials, Supabase, Tokens},
    vault::{SavedSession, SystemVault, Vault},
};
use crate::{
    repositories::{profiles, tasks::RepositoryError},
    sync::{Endpoint, Profile, SyncError},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub(crate) enum AuthError {
    Configuration,
    InvalidInput,
    InvalidCredentials,
    InvalidRecoveryCode,
    EmailUnconfirmed,
    AccountExists,
    RateLimited,
    Network,
    Protocol,
    InvalidSession,
    LocalProfile,
    ProfileConflict,
    Busy,
}

impl From<RepositoryError> for AuthError {
    fn from(error: RepositoryError) -> Self {
        match error {
            RepositoryError::ProfileConflict => Self::ProfileConflict,
            RepositoryError::AuthOriginMismatch => Self::Configuration,
            _ => Self::LocalProfile,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AuthInput {
    email: String,
    password: String,
}

impl AuthInput {
    fn credentials(self) -> Result<Credentials, AuthError> {
        if self.password.is_empty() || self.password.len() > 1024 {
            return Err(AuthError::InvalidInput);
        }
        Ok(Credentials {
            email: checked_email(&self.email)?.to_owned(),
            password: self.password,
        })
    }
}

fn checked_email(value: &str) -> Result<&str, AuthError> {
    let email = value.trim();
    if email.len() <= 254
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && !domain.is_empty() && !domain.contains('@')
        })
        && !email.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Ok(email);
    }
    Err(AuthError::InvalidInput)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecoveryRequest {
    email: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecoveryInput {
    email: String,
    code: String,
    password: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Guest,
    Checking,
    Authenticated,
    OfflineLocal,
    Reauthenticate,
    EmailConfirmation,
    ConfigurationMissing,
    ConfigurationError,
    StorageUnavailable,
    Busy,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuthStatus {
    phase: Phase,
    profile_revision: i64,
    local_profile: &'static str,
    email: Option<String>,
    needs_profile_choice: bool,
    storage_warning: bool,
    remote_revoked: Option<bool>,
}

struct Session {
    subject: Uuid,
    email: Option<String>,
    ticket: String,
    tokens: Tokens,
}

impl Session {
    fn saved(&self) -> SavedSession {
        SavedSession {
            ticket: self.ticket.clone(),
            refresh: self.tokens.refresh.clone(),
        }
    }
}

pub(crate) struct SyncAuthorization {
    pub(crate) endpoint: Endpoint,
    pub(crate) access: String,
    pub(crate) cancelled: watch::Receiver<bool>,
}

pub(crate) struct Auth {
    path: PathBuf,
    origin: Option<String>,
    api: Option<Box<dyn AuthApi>>,
    configuration: Phase,
    phase: Option<Phase>,
    vault: Option<Box<dyn Vault>>,
    lease: Option<File>,
    sync_cancel: watch::Sender<bool>,
    session: Option<Session>,
    storage_warning: bool,
    remote_revoked: Option<bool>,
}

impl Drop for Auth {
    fn drop(&mut self) {
        self.sync_cancel.send_replace(true);
        if let Some(lease) = &self.lease {
            // A duplicated or inherited descriptor can outlive the auth owner.
            let _ = lease.unlock();
        }
    }
}

enum PackagedCloud {
    Offline,
    Embedded {
        url: &'static str,
        key: &'static str,
    },
    Developer,
}

fn packaged_configuration() -> PackagedCloud {
    match env!("FLOWSTATE_COMPILED_CLOUD_MODE") {
        "offline" => PackagedCloud::Offline,
        "test" | "production" => PackagedCloud::Embedded {
            url: env!("FLOWSTATE_COMPILED_SUPABASE_URL"),
            key: env!("FLOWSTATE_COMPILED_SUPABASE_KEY"),
        },
        "developer" => PackagedCloud::Developer,
        _ => PackagedCloud::Offline,
    }
}

impl Auth {
    fn local(path: PathBuf) -> Self {
        Self {
            origin: None,
            api: None,
            configuration: Phase::ConfigurationMissing,
            phase: None,
            vault: SystemVault::open(&path)
                .ok()
                .map(|store| Box::new(store) as Box<dyn Vault>),
            path,
            lease: None,
            sync_cancel: watch::channel(false).0,
            session: None,
            storage_warning: false,
            remote_revoked: None,
        }
    }

    pub(crate) fn new(path: PathBuf) -> Self {
        let (url, key) = match packaged_configuration() {
            PackagedCloud::Offline => (None, None),
            PackagedCloud::Embedded { url, key } => (Some(url.into()), Some(key.into())),
            PackagedCloud::Developer => (
                env::var("FLOWSTATE_SUPABASE_URL").ok(),
                env::var("FLOWSTATE_SUPABASE_PUBLIC_KEY").ok(),
            ),
        };
        let mut auth = Self::local(path);
        match (url, key) {
            (None, None) => {}
            (Some(url), Some(key)) => match Supabase::configure(&url, &key) {
                Ok(client) => {
                    auth.origin = Some(client.origin());
                    auth.api = Some(Box::new(client));
                }
                Err(_) => auth.configuration = Phase::ConfigurationError,
            },
            _ => auth.configuration = Phase::ConfigurationError,
        }
        auth
    }

    #[cfg(test)]
    pub(crate) fn isolated_sync_test(
        path: PathBuf,
        origin: &str,
        key: &str,
        root: reqwest::Certificate,
    ) -> Result<Self, AuthError> {
        let api = Supabase::configure_with_root(origin, key, Some(root))?;
        let mut auth = Self::local(path);
        auth.origin = Some(api.origin());
        auth.api = Some(Box::new(api));
        Ok(auth)
    }

    #[cfg(test)]
    pub(crate) fn sign_in_for_sync_test(
        &mut self,
        email: String,
        password: String,
    ) -> Result<(), AuthError> {
        self.authenticate(AuthInput { email, password }, false)
            .map(|_| ())
    }

    pub(crate) fn status(&mut self) -> Result<AuthStatus, AuthError> {
        let has_lease = self.try_acquire_lease();
        let context = profiles::context(&self.path)?;
        let guest = context.profile.active_id == context.profile.guest_id;
        let mut phase = if !has_lease {
            Phase::Busy
        } else if self.api.is_none() {
            self.configuration
        } else if context.origin.is_some() && self.origin != context.origin {
            Phase::ConfigurationError
        } else {
            self.phase.unwrap_or_else(|| {
                if context.saved.is_some() {
                    Phase::Checking
                } else if guest {
                    Phase::Guest
                } else {
                    Phase::Reauthenticate
                }
            })
        };
        if phase == Phase::Authenticated && !self.verified() {
            phase = Phase::OfflineLocal;
        }
        Ok(AuthStatus {
            phase,
            profile_revision: context.profile.revision,
            local_profile: if guest { "guest" } else { "account" },
            email: self
                .session
                .as_ref()
                .and_then(|session| session.email.clone()),
            needs_profile_choice: phase == Phase::Authenticated && guest,
            storage_warning: self.storage_warning,
            remote_revoked: self.remote_revoked,
        })
    }

    fn try_acquire_lease(&mut self) -> bool {
        if self.lease.is_some() {
            return true;
        }

        let Ok(file) = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.path.join("storage/auth.lock"))
        else {
            return false;
        };
        if file.try_lock().is_err() {
            return false;
        }

        // A previous owner may have rotated or removed the saved session.
        // Status and refresh must start from the current SQLite marker.
        self.cancel_sync();
        self.lease = Some(file);
        self.session = None;
        self.phase = None;
        self.storage_warning = false;
        self.remote_revoked = None;
        true
    }

    fn require_lease(&mut self) -> Result<(), AuthError> {
        self.try_acquire_lease()
            .then_some(())
            .ok_or(AuthError::Busy)
    }

    fn online_context(&mut self) -> Result<profiles::AuthContext, AuthError> {
        self.require_lease()?;
        let context = profiles::context(&self.path)?;
        if self.api.is_none() || (context.origin.is_some() && self.origin != context.origin) {
            return Err(AuthError::Configuration);
        }
        Ok(context)
    }

    fn endpoint(&self) -> Result<(&dyn AuthApi, &str), AuthError> {
        self.api
            .as_deref()
            .zip(self.origin.as_deref())
            .ok_or(AuthError::Configuration)
    }

    fn cancel_sync(&mut self) {
        self.sync_cancel.send_replace(true);
        self.sync_cancel = watch::channel(false).0;
    }

    pub(crate) fn authorize_sync(
        &mut self,
        profile: &Profile,
        force_refresh: bool,
    ) -> Result<SyncAuthorization, SyncError> {
        let context = self.online_context().map_err(sync_error)?;
        if context.profile.revision != profile.revision || context.profile.active_id != profile.id {
            return Err(SyncError::ProfileChanged);
        }
        if profile.user.is_none() || profile.origin.is_none() || profile.origin != self.origin {
            return Err(SyncError::Authentication);
        }
        let known_subject = self
            .session
            .as_ref()
            .map(|session| session.subject.to_string())
            .or_else(|| context.saved.as_ref().map(|(_, subject)| subject.clone()));
        if known_subject != profile.user {
            return Err(SyncError::Authentication);
        }
        if force_refresh && self.session.is_some() {
            self.phase = Some(Phase::OfflineLocal);
        }
        self.refresh().map_err(sync_error)?;
        let session = self
            .session
            .as_ref()
            .filter(|session| {
                self.verified()
                    && profile.user.as_deref() == Some(session.subject.to_string().as_str())
            })
            .ok_or(SyncError::Authentication)?;
        let endpoint = self
            .api
            .as_ref()
            .and_then(|api| api.sync_endpoint())
            .ok_or(SyncError::Configuration)?;
        Ok(SyncAuthorization {
            endpoint,
            access: session.tokens.access.clone(),
            cancelled: self.sync_cancel.subscribe(),
        })
    }

    fn verified(&self) -> bool {
        self.phase == Some(Phase::Authenticated)
            && self
                .session
                .as_ref()
                .is_some_and(|s| s.tokens.expires > Instant::now())
    }

    fn save(&mut self, session: &Session) -> bool {
        let saved = self
            .vault
            .as_ref()
            .is_some_and(|vault| vault.save(&session.saved()).is_ok());
        self.storage_warning = !saved;
        saved
    }

    fn forget(&mut self) {
        if let Some(vault) = &self.vault {
            self.storage_warning = vault.remove().is_err();
        } else {
            self.storage_warning = true;
        }
    }

    pub(crate) fn request_recovery(&mut self, input: RecoveryRequest) -> Result<(), AuthError> {
        let email = checked_email(&input.email)?;
        self.online_context()?;
        if self.session.is_some() {
            return Err(AuthError::Busy);
        }
        self.endpoint()?.0.request_recovery(email)
    }

    pub(crate) fn reset_password(&mut self, input: RecoveryInput) -> Result<(), AuthError> {
        let code = input.code.trim();
        if !(6..=10).contains(&code.len()) || !code.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(AuthError::InvalidRecoveryCode);
        }
        let credentials = AuthInput {
            email: input.email,
            password: input.password,
        }
        .credentials()?;
        self.online_context()?;
        if self.session.is_some() {
            return Err(AuthError::Busy);
        }
        self.endpoint()?.0.reset_password(credentials, code)
    }

    pub(crate) fn authenticate(
        &mut self,
        input: AuthInput,
        register: bool,
    ) -> Result<AuthStatus, AuthError> {
        self.online_context()?;
        if self.session.is_some() {
            return Err(AuthError::Busy);
        }
        let credentials = input.credentials()?;
        self.remote_revoked = None;
        let (api, origin) = self.endpoint()?;
        let Some(tokens) = api.authenticate(credentials, register)? else {
            self.phase = Some(Phase::EmailConfirmation);
            return self.status();
        };
        let user = api.user(&tokens.access)?;
        let origin = origin.to_owned();
        let session = Session {
            subject: user.id,
            email: Some(user.email),
            ticket: Uuid::new_v4().to_string(),
            tokens,
        };
        let saved = self.save(&session);
        profiles::activate_login(
            &self.path,
            &origin,
            &session.subject.to_string(),
            saved.then_some(session.ticket.as_str()),
        )?;
        self.session = Some(session);
        self.phase = Some(Phase::Authenticated);
        self.status()
    }

    pub(crate) fn refresh(&mut self) -> Result<AuthStatus, AuthError> {
        let context = self.online_context()?;
        if self.verified()
            && self.session.as_ref().is_some_and(|session| {
                session
                    .tokens
                    .expires
                    .saturating_duration_since(Instant::now())
                    > Duration::from_secs(60)
            })
        {
            return self.status();
        }
        let saved = match (&self.session, context.saved) {
            (Some(session), _) => (session.saved(), session.subject.to_string()),
            (None, Some((ticket, user))) => match self.vault.as_ref().map(|vault| vault.load()) {
                Some(Ok(Some(entry))) if ticket == entry.ticket => (entry, user),
                Some(Ok(_)) => {
                    self.invalidate()?;
                    return self.status();
                }
                _ => {
                    self.storage_warning = true;
                    self.phase = Some(Phase::StorageUnavailable);
                    return self.status();
                }
            },
            (None, None) => return self.status(),
        };
        let (api, origin) = self.endpoint()?;
        let tokens = match api.rotate(&saved.0.refresh) {
            Ok(tokens) => tokens,
            Err(error) => return self.refresh_error(error),
        };
        let user = api.user(&tokens.access);
        let origin = origin.to_owned();
        let subject = Uuid::parse_str(&saved.1).map_err(|_| AuthError::LocalProfile)?;
        let email = match &user {
            Ok(user) if user.id == subject => Some(user.email.clone()),
            Ok(_) => return self.refresh_error(AuthError::InvalidSession),
            Err(error @ (AuthError::InvalidSession | AuthError::EmailUnconfirmed)) => {
                return self.refresh_error(*error);
            }
            Err(_) => self
                .session
                .as_ref()
                .and_then(|session| session.email.clone()),
        };
        // Store the rotated token even if the follow-up identity request is temporarily unavailable.
        let session = Session {
            subject,
            email,
            ticket: saved.0.ticket,
            tokens,
        };
        let persisted = self.save(&session);
        let result = profiles::remember(
            &self.path,
            &origin,
            &saved.1,
            persisted.then_some(session.ticket.as_str()),
        );
        self.session = Some(session);
        self.phase = Some(if user.is_ok() {
            Phase::Authenticated
        } else {
            Phase::OfflineLocal
        });
        result?;
        user?;
        self.status()
    }

    fn invalidate(&mut self) -> Result<(), AuthError> {
        let context = profiles::context(&self.path)?;
        let subject = self
            .session
            .as_ref()
            .map(|s| s.subject.to_string())
            .or_else(|| context.saved.map(|(_, subject)| subject));
        self.cancel_sync();
        self.session = None;
        self.phase = Some(Phase::Reauthenticate);
        if let Some(subject) = subject {
            let origin = self.origin.as_deref().ok_or(AuthError::Configuration)?;
            profiles::remember(&self.path, origin, &subject, None)?;
        }
        self.forget();
        Ok(())
    }

    fn refresh_error(&mut self, error: AuthError) -> Result<AuthStatus, AuthError> {
        if matches!(
            error,
            AuthError::InvalidSession | AuthError::EmailUnconfirmed
        ) {
            self.invalidate()?;
        } else {
            self.phase = Some(Phase::OfflineLocal);
        }
        Err(error)
    }

    pub(crate) fn choose_profile(&mut self, link_guest: bool) -> Result<AuthStatus, AuthError> {
        self.online_context()?;
        if !self.verified() {
            return Err(AuthError::InvalidSession);
        }
        let session = self.session.as_ref().ok_or(AuthError::InvalidSession)?;
        let (_, origin) = self.endpoint()?;
        profiles::choose_account(&self.path, origin, &session.subject.to_string(), link_guest)?;
        self.cancel_sync();
        self.status()
    }

    pub(crate) fn sign_out(&mut self) -> Result<AuthStatus, AuthError> {
        self.require_lease()?;
        let context = profiles::context(&self.path)?;
        let remote_allowed = self.origin.is_some() && self.origin == context.origin;
        let had_saved_session = context.saved.is_some();
        let saved = if self.session.is_none() && remote_allowed {
            context.saved.and_then(|(ticket, _)| {
                let entry = self.vault.as_ref()?.load().ok()??;
                (entry.ticket == ticket).then_some(entry.refresh)
            })
        } else {
            None
        };
        // Revoke the local restoration marker before touching external systems.
        profiles::sign_out(&self.path)?;
        self.cancel_sync();
        let session = self.session.take();
        self.phase = None;
        self.forget();
        let potentially_remote = session.is_some()
            || had_saved_session
            || context.profile.active_id != context.profile.guest_id;
        self.remote_revoked = potentially_remote.then(|| {
            remote_allowed
                && self.api.as_ref().is_some_and(|api| {
                    if let Some(session) = session {
                        if session.tokens.expires > Instant::now() {
                            return api.logout(&session.tokens.access).is_ok();
                        }
                        return api
                            .rotate(&session.tokens.refresh)
                            .and_then(|tokens| api.logout(&tokens.access))
                            .is_ok();
                    }
                    saved.is_some_and(|refresh| {
                        api.rotate(&refresh)
                            .and_then(|tokens| api.logout(&tokens.access))
                            .is_ok()
                    })
                })
        });
        self.status()
    }
}

fn sync_error(error: AuthError) -> SyncError {
    match error {
        AuthError::Busy => SyncError::Busy,
        AuthError::Configuration => SyncError::Configuration,
        AuthError::RateLimited => SyncError::RateLimited,
        AuthError::Network => SyncError::Network,
        AuthError::Protocol => SyncError::Protocol,
        AuthError::LocalProfile => SyncError::LocalStorage,
        _ => SyncError::Authentication,
    }
}

#[cfg(test)]
mod tests;
