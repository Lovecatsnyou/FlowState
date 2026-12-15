use std::{
    io::Read,
    time::{Duration, Instant},
};

use reqwest::{
    Url,
    blocking::{Client, RequestBuilder},
    header::HeaderValue,
    redirect::Policy,
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::AuthError;
use crate::{cloud_config::public_project, sync::Endpoint};

pub(super) struct Credentials {
    pub(super) email: String,
    pub(super) password: String,
}

pub(super) struct Tokens {
    pub(super) access: String,
    pub(super) refresh: String,
    pub(super) expires: Instant,
}

pub(super) struct User {
    pub(super) id: Uuid,
    pub(super) email: String,
}

pub(super) trait AuthApi: Send {
    fn authenticate(
        &self,
        credentials: Credentials,
        register: bool,
    ) -> Result<Option<Tokens>, AuthError>;
    fn rotate(&self, token: &str) -> Result<Tokens, AuthError>;
    fn user(&self, token: &str) -> Result<User, AuthError>;
    fn logout(&self, token: &str) -> Result<(), AuthError>;
    fn request_recovery(&self, email: &str) -> Result<(), AuthError>;
    fn reset_password(&self, credentials: Credentials, code: &str) -> Result<(), AuthError>;
    fn sync_endpoint(&self) -> Option<Endpoint> {
        None
    }
}

pub(super) struct Supabase {
    client: Client,
    origin: Url,
    key: HeaderValue,
    sync: Endpoint,
}

impl Supabase {
    pub(super) fn configure(url: &str, key: &str) -> Result<Self, AuthError> {
        Self::configure_with_root(url, key, None)
    }

    pub(super) fn configure_with_root(
        url: &str,
        key: &str,
        root: Option<reqwest::Certificate>,
    ) -> Result<Self, AuthError> {
        let origin = public_project(url, key).ok_or(AuthError::Configuration)?;
        let key = key.trim();
        let mut key = HeaderValue::from_str(key).map_err(|_| AuthError::Configuration)?;
        key.set_sensitive(true);
        let mut builder = Client::builder()
            .https_only(true)
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(12));
        if let Some(root) = &root {
            builder = builder.add_root_certificate(root.clone());
        }
        let client = builder.build().map_err(|_| AuthError::Configuration)?;
        let sync = Endpoint::new(origin.clone(), key.clone(), root)
            .map_err(|_| AuthError::Configuration)?;
        Ok(Self {
            client,
            origin,
            key,
            sync,
        })
    }

    pub(super) fn origin(&self) -> String {
        self.origin.origin().ascii_serialization()
    }

    fn send(&self, request: RequestBuilder) -> Result<Value, AuthError> {
        let response = request
            .header("apikey", &self.key)
            .send()
            .map_err(|_| AuthError::Network)?;
        let status = response.status();
        if status.as_u16() == 429 {
            return Err(AuthError::RateLimited);
        }
        if status.is_server_error() {
            return Err(AuthError::Network);
        }
        if status.as_u16() == 204 || (status.is_success() && response.content_length() == Some(0)) {
            return Ok(Value::Null);
        }
        let mut body = Vec::new();
        response
            .take(131_073)
            .read_to_end(&mut body)
            .map_err(|_| AuthError::Network)?;
        if body.len() > 131_072 {
            return Err(AuthError::Protocol);
        }
        let decoded: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(decoded);
        }
        Err(
            match decoded
                .get("error_code")
                .or_else(|| decoded.get("code"))
                .and_then(Value::as_str)
            {
                Some("invalid_credentials") => AuthError::InvalidCredentials,
                Some("otp_expired" | "otp_disabled") => AuthError::InvalidRecoveryCode,
                Some("email_not_confirmed") => AuthError::EmailUnconfirmed,
                Some("email_exists" | "user_already_exists") => AuthError::AccountExists,
                Some("validation_failed" | "weak_password" | "email_address_invalid") => {
                    AuthError::InvalidInput
                }
                Some(
                    "refresh_token_not_found"
                    | "refresh_token_already_used"
                    | "session_not_found"
                    | "session_expired"
                    | "bad_jwt"
                    | "user_not_found",
                ) => AuthError::InvalidSession,
                _ if matches!(status.as_u16(), 401 | 403) => AuthError::InvalidSession,
                _ => AuthError::Protocol,
            },
        )
    }

    fn url(&self, path: &str) -> Url {
        self.origin.join(path).expect("fixed Auth API path")
    }
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: String,
    expires_in: u64,
}

fn tokens(value: Value) -> Result<Tokens, AuthError> {
    let value: TokenResponse = serde_json::from_value(value).map_err(|_| AuthError::Protocol)?;
    if value.access_token.is_empty() || value.refresh_token.is_empty() || value.expires_in == 0 {
        return Err(AuthError::Protocol);
    }
    let expires = Instant::now()
        .checked_add(Duration::from_secs(value.expires_in))
        .ok_or(AuthError::Protocol)?;
    Ok(Tokens {
        access: value.access_token,
        refresh: value.refresh_token,
        expires,
    })
}

impl AuthApi for Supabase {
    fn sync_endpoint(&self) -> Option<Endpoint> {
        Some(self.sync.clone())
    }
    fn authenticate(
        &self,
        credentials: Credentials,
        register: bool,
    ) -> Result<Option<Tokens>, AuthError> {
        let path = if register {
            "/auth/v1/signup"
        } else {
            "/auth/v1/token?grant_type=password"
        };
        let response = self.send(self.client.post(self.url(path)).json(&json!({
            "email": credentials.email,
            "password": credentials.password,
        })))?;
        if register && response.get("access_token").is_none_or(Value::is_null) {
            let record = response.get("user").unwrap_or(&response);
            if record
                .get("id")
                .and_then(Value::as_str)
                .and_then(|id| Uuid::parse_str(id).ok())
                .is_some()
            {
                return Ok(None);
            }
            return Err(AuthError::Protocol);
        }
        tokens(response).map(Some)
    }

    fn rotate(&self, token: &str) -> Result<Tokens, AuthError> {
        let response = self.send(
            self.client
                .post(self.url("/auth/v1/token?grant_type=refresh_token"))
                .json(&json!({
                    "refresh_token": token,
                })),
        )?;
        tokens(response)
    }

    fn user(&self, token: &str) -> Result<User, AuthError> {
        #[derive(Deserialize)]
        struct UserResponse {
            id: String,
            email: String,
            email_confirmed_at: Option<String>,
        }
        let response = self.send(
            self.client
                .get(self.url("/auth/v1/user"))
                .bearer_auth(token),
        )?;
        let user: UserResponse =
            serde_json::from_value(response).map_err(|_| AuthError::Protocol)?;
        if user.email_confirmed_at.as_deref().is_none_or(str::is_empty) {
            return Err(AuthError::EmailUnconfirmed);
        }
        let id = Uuid::parse_str(&user.id).map_err(|_| AuthError::Protocol)?;
        if id.is_nil() || user.email.is_empty() {
            return Err(AuthError::Protocol);
        }
        Ok(User {
            id,
            email: user.email,
        })
    }

    fn logout(&self, token: &str) -> Result<(), AuthError> {
        self.send(
            self.client
                .post(self.url("/auth/v1/logout?scope=local"))
                .bearer_auth(token),
        )?;
        Ok(())
    }

    fn request_recovery(&self, email: &str) -> Result<(), AuthError> {
        self.send(self.client.post(self.url("/auth/v1/recover")).json(&json!({
            "email": email,
        })))?;
        Ok(())
    }

    fn reset_password(&self, credentials: Credentials, code: &str) -> Result<(), AuthError> {
        let response = self.send(self.client.post(self.url("/auth/v1/verify")).json(&json!({
            "type": "recovery",
            "email": credentials.email,
            "token": code,
        })))?;
        let tokens = tokens(response)?;
        let result = self.send(
            self.client
                .put(self.url("/auth/v1/user"))
                .bearer_auth(&tokens.access)
                .json(&json!({ "password": credentials.password })),
        );
        // The verification session only authorizes this password change.
        // Discard both tokens even if the request or best-effort revoke failed.
        let _ = self.logout(&tokens.access);
        result.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_accepts_public_key_formats() {
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

        let url = "https://example.test";
        let anon = URL_SAFE_NO_PAD.encode(br#"{"role":"anon"}"#);
        let service = URL_SAFE_NO_PAD.encode(br#"{"role":"service_role"}"#);
        assert!(Supabase::configure(url, &format!("header.{anon}.signature")).is_ok());
        assert!(Supabase::configure(url, "sb_publishable_example").is_ok());
        assert!(Supabase::configure(url, &format!("header.{service}.signature")).is_err());
        assert!(Supabase::configure(url, "sb_secret_example").is_err());
    }
    #[test]
    fn rejects_http_credentials_query_and_non_root_url() {
        for url in [
            "http://example.test",
            "https://user:pass@example.test",
            "https://example.test/path",
            "https://example.test/?other=1",
            "https://example.test/#other",
        ] {
            assert!(matches!(
                Supabase::configure(url, "sb_publishable_example"),
                Err(AuthError::Configuration)
            ));
        }
    }
}
