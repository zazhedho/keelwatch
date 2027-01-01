#[derive(Debug)]
pub(crate) struct VaultError;

pub(crate) trait Vault: Send + Sync {
    fn load(&self) -> Result<Option<String>, VaultError>;
    fn save(&self, token: &str) -> Result<(), VaultError>;
    fn clear(&self) -> Result<(), VaultError>;
}

pub(crate) struct KeyringVault(pub(crate) String);

impl KeyringVault {
    fn entry(&self) -> Result<keyring::Entry, VaultError> {
        keyring::Entry::new("com.imyourz.keelwatch", &self.0).map_err(|_| VaultError)
    }
}

impl Vault for KeyringVault {
    fn load(&self) -> Result<Option<String>, VaultError> {
        match self.entry()?.get_password() {
            Ok(token) => Ok(Some(token)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(VaultError),
        }
    }

    fn save(&self, token: &str) -> Result<(), VaultError> {
        self.entry()?.set_password(token).map_err(|_| VaultError)
    }

    fn clear(&self) -> Result<(), VaultError> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(VaultError),
        }
    }
}
