use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Serialize, Deserialize)]
pub(super) struct SavedSession {
    pub(super) ticket: String,
    pub(super) refresh: String,
}

pub(super) trait Vault: Send {
    fn load(&self) -> Result<Option<SavedSession>, ()>;
    fn save(&self, session: &SavedSession) -> Result<(), ()>;
    fn remove(&self) -> Result<(), ()>;
}

pub(super) struct SystemVault(keyring::Entry);

impl SystemVault {
    pub(super) fn open(data_dir: &Path) -> Result<Self, ()> {
        let path = data_dir.canonicalize().map_err(|_| ())?;
        let scope = format!("{:x}", Sha256::digest(path.as_os_str().as_encoded_bytes()));
        keyring::Entry::new("io.github.lovecatsnyou.flowstate.auth", &scope)
            .map(Self)
            .map_err(|_| ())
    }
}

impl Vault for SystemVault {
    fn load(&self) -> Result<Option<SavedSession>, ()> {
        match self.0.get_password() {
            Ok(value) => serde_json::from_str(&value).map(Some).map_err(|_| ()),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(()),
        }
    }
    fn save(&self, session: &SavedSession) -> Result<(), ()> {
        let value = serde_json::to_string(session).map_err(|_| ())?;
        self.0.set_password(&value).map_err(|_| ())
    }
    fn remove(&self) -> Result<(), ()> {
        match self.0.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(()),
        }
    }
}
