use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;
use url::Url;

pub(crate) fn public_project(url: &str, key: &str) -> Option<Url> {
    let origin = Url::parse(url.trim()).ok()?;
    (origin.scheme() == "https"
        && origin.host_str().is_some()
        && origin.username().is_empty()
        && origin.password().is_none()
        && origin.path() == "/"
        && origin.query().is_none()
        && origin.fragment().is_none()
        && public_key(key.trim()))
    .then_some(origin)
}

fn public_key(value: &str) -> bool {
    if let Some(suffix) = value.strip_prefix("sb_publishable_") {
        return !suffix.is_empty() && base64url(suffix);
    }
    let mut parts = value.split('.');
    matches!(
        (parts.next(), parts.next(), parts.next(), parts.next()),
        (Some(header), Some(payload), Some(signature), None)
            if base64url(header)
                && base64url(payload)
                && base64url(signature)
                && URL_SAFE_NO_PAD.decode(payload).ok()
                    .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                    .is_some_and(|claims| claims.get("role").and_then(Value::as_str) == Some("anon"))
    )
}

fn base64url(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_https_origins_with_only_public_credentials() {
        for key in ["sb_publishable_fixture", "e30.eyJyb2xlIjoiYW5vbiJ9.Zg"] {
            let origin = public_project(" https://test.example:5443/ ", key).unwrap();
            assert_eq!(origin.as_str(), "https://test.example:5443/");
        }
        for key in [
            "",
            "sb_secret_fixture",
            "e30.eyJyb2xlIjoic2VydmljZV9yb2xlIn0.Zg",
            "e30.eyJyb2xlIjoiYW5vbiJ9.abc\ndef",
            "sb_publishable_x\nabc",
        ] {
            assert!(public_project("https://test.example", key).is_none());
        }
        for url in [
            "http://test.example",
            "https://name:password@test.example",
            "https://test.example/auth/v1",
            "https://test.example/?token=hidden",
            "https://test.example/#other",
        ] {
            assert!(public_project(url, "sb_publishable_fixture").is_none());
        }
    }
}
