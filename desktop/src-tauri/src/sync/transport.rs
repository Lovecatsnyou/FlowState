use std::time::{Duration, SystemTime};

use reqwest::{Certificate, Client, Url, header, redirect::Policy};
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::sync::watch;

use super::SyncError;

const MAX_REQUEST: usize = 32 * 1024;
const MAX_RESPONSE: usize = 768 * 1024;

#[derive(Clone)]
pub(crate) struct Endpoint {
    client: Client,
    origin: Url,
    key: header::HeaderValue,
}

impl Endpoint {
    pub(crate) fn new(
        origin: Url,
        key: header::HeaderValue,
        root: Option<Certificate>,
    ) -> Result<Self, reqwest::Error> {
        let mut builder = Client::builder()
            .https_only(true)
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(12));
        if let Some(root) = root {
            builder = builder.add_root_certificate(root);
        }
        Ok(Self {
            client: builder.build()?,
            origin,
            key,
        })
    }

    pub(super) async fn request<T: DeserializeOwned>(
        &self,
        rpc: Rpc,
        access: &str,
        request: Value,
        mut session: watch::Receiver<bool>,
        mut trigger: watch::Receiver<u64>,
    ) -> Result<T, Failure> {
        let body = serde_json::to_vec(&request).map_err(|_| SyncError::Protocol)?;
        if body.len() > MAX_REQUEST {
            return Err(SyncError::Protocol.into());
        }
        let url = self
            .origin
            .join(rpc.path())
            .map_err(|_| SyncError::Configuration)?;
        let send = async {
            let mut response = self
                .client
                .post(url)
                .header("apikey", &self.key)
                .header(header::CONTENT_TYPE, "application/json")
                .bearer_auth(access)
                .body(body)
                .send()
                .await
                .map_err(network_error)?;
            let delay = retry_after(response.headers());
            if !response.status().is_success() {
                let code = status_error(response.status().as_u16());
                return Err(Failure { code, delay });
            }
            if response
                .content_length()
                .is_some_and(|size| size > MAX_RESPONSE as u64)
            {
                return Err(SyncError::Protocol.into());
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(network_error)? {
                if bytes.len() + chunk.len() > MAX_RESPONSE {
                    return Err(SyncError::Protocol.into());
                }
                bytes.extend_from_slice(&chunk);
            }
            serde_json::from_slice(&bytes).map_err(|_| SyncError::Protocol.into())
        };
        if *session.borrow() || trigger.has_changed().unwrap_or(true) {
            return Err(SyncError::ProfileChanged.into());
        }
        tokio::select! {
            biased;
            _ = session.changed() => Err(SyncError::ProfileChanged.into()),
            _ = trigger.changed() => Err(SyncError::ProfileChanged.into()),
            response = send => response,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Rpc {
    Pull,
    Push,
}

impl Rpc {
    fn path(self) -> &'static str {
        match self {
            Self::Pull => "/rest/v1/rpc/flowstate_sync_pull_v1",
            Self::Push => "/rest/v1/rpc/flowstate_sync_push_v1",
        }
    }
}

#[derive(Debug)]
pub(super) struct Failure {
    pub(super) code: SyncError,
    pub(super) delay: Option<Duration>,
}

impl From<SyncError> for Failure {
    fn from(code: SyncError) -> Self {
        Self { code, delay: None }
    }
}

fn status_error(status: u16) -> SyncError {
    match status {
        401 => SyncError::Authentication,
        403 => SyncError::AccessDenied,
        404 => SyncError::Incompatible,
        408 => SyncError::Timeout,
        429 => SyncError::RateLimited,
        500..=599 => SyncError::Server,
        _ => SyncError::Protocol,
    }
}

fn network_error(error: reqwest::Error) -> Failure {
    if error.is_timeout() {
        SyncError::Timeout
    } else {
        SyncError::Network
    }
    .into()
}

fn retry_after(headers: &header::HeaderMap) -> Option<Duration> {
    let value = headers.get(header::RETRY_AFTER)?.to_str().ok()?;
    let duration = if let Ok(seconds) = value.parse::<u64>() {
        Duration::from_secs(seconds)
    } else {
        httpdate::parse_http_date(value)
            .ok()?
            .duration_since(SystemTime::now())
            .unwrap_or_default()
    };
    Some(duration.min(Duration::from_secs(24 * 60 * 60)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_expired_sessions_from_server_access_denials() {
        assert_eq!(status_error(401), SyncError::Authentication);
        assert_eq!(status_error(403), SyncError::AccessDenied);
        assert_eq!(status_error(404), SyncError::Incompatible);
    }

    #[test]
    fn retry_after_handles_delta_seconds_and_http_dates() {
        let mut headers = header::HeaderMap::new();
        headers.insert(header::RETRY_AFTER, header::HeaderValue::from_static("30"));
        assert_eq!(retry_after(&headers), Some(Duration::from_secs(30)));
        let far = httpdate::fmt_http_date(SystemTime::now() + Duration::from_secs(90_000));
        headers.insert(
            header::RETRY_AFTER,
            header::HeaderValue::from_str(&far).unwrap(),
        );
        assert_eq!(retry_after(&headers), Some(Duration::from_secs(86_400)));
        headers.insert(
            header::RETRY_AFTER,
            header::HeaderValue::from_static("invalid"),
        );
        assert_eq!(retry_after(&headers), None);
    }
}
