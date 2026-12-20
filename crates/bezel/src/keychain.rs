//! Credential passwords in the system credential store (the Keychain on macOS) through
//! `rune::Credentials`. Headless runs (`--snap`) get Rune's in-memory store instead.

use bezel_core::library::CredentialId;
use bezel_core::secrets::{Secret, Secrets, SecretsError};
use rune::credentials::Credentials;

/// Rune keeps one item per service, so each Credential has a service of its own: this prefix,
/// a dot and the Credential ID, with the ID as the account too.
pub const SERVICE: &str = "tech.maxanderson.bezel";

/// The prefix of builds signed under the old bundle ID. Reading a Credential moves its item to
/// [`SERVICE`].
const LEGACY_SERVICE: &str = "io.github.maxanderson95.bezel";

pub struct Keychain(Credentials);

impl Keychain {
    pub fn system() -> Self {
        Self(Credentials::system())
    }
}

fn service(prefix: &str, credential: &CredentialId) -> String {
    format!("{prefix}.{credential}")
}

/// Names the Keychain item, so a failure can be found and fixed in Keychain Access.
fn error(service: &str, e: impl std::fmt::Display) -> SecretsError {
    SecretsError(format!("{service}: {e}"))
}

impl Keychain {
    fn read_bytes(&self, service: &str) -> Result<Option<Vec<u8>>, SecretsError> {
        self.0
            .read(service)
            .map(|found| found.map(|found| found.secret().to_vec()))
            .map_err(|e| error(service, e))
    }

    /// Moves a password left under [`LEGACY_SERVICE`] to [`SERVICE`]. macOS asks once for the
    /// old item, whose access list trusts the build that wrote it.
    fn migrate(&self, credential: &CredentialId) -> Result<Option<Vec<u8>>, SecretsError> {
        let legacy = service(LEGACY_SERVICE, credential);
        let Some(secret) = self.read_bytes(&legacy)? else {
            return Ok(None);
        };
        let current = service(SERVICE, credential);
        self.0
            .write(&current, credential.as_str(), &secret)
            .map_err(|e| error(&current, e))?;
        self.0.delete(&legacy).map_err(|e| error(&legacy, e))?;
        Ok(Some(secret))
    }
}

impl Secrets for Keychain {
    fn read(&self, credential: &CredentialId) -> Result<Option<Secret>, SecretsError> {
        let service = service(SERVICE, credential);
        let found = match self.read_bytes(&service)? {
            Some(secret) => Some(secret),
            None => self.migrate(credential)?,
        };
        let Some(found) = found else {
            return Ok(None);
        };
        String::from_utf8(found)
            .map(|password| Some(Secret::from(password)))
            .map_err(|_| error(&service, "the stored password is not text"))
    }

    fn write(&self, credential: &CredentialId, secret: &Secret) -> Result<(), SecretsError> {
        let service = service(SERVICE, credential);
        self.0
            .write(&service, credential.as_str(), secret.expose().as_bytes())
            .map_err(|e| error(&service, e))
    }

    fn delete(&self, credential: &CredentialId) -> Result<(), SecretsError> {
        for prefix in [SERVICE, LEGACY_SERVICE] {
            let service = service(prefix, credential);
            self.0.delete(&service).map_err(|e| error(&service, e))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_credential_keeps_its_own_password() {
        let keychain = Keychain(Credentials::memory());
        let (admin, local) = (CredentialId::from("c_admin"), CredentialId::from("c_local"));
        keychain.write(&admin, &Secret::from("one".to_owned())).unwrap();
        keychain.write(&local, &Secret::from("two".to_owned())).unwrap();
        assert_eq!(keychain.read(&admin).unwrap(), Some(Secret::from("one".to_owned())));
        assert_eq!(keychain.read(&local).unwrap(), Some(Secret::from("two".to_owned())));
        keychain.delete(&admin).unwrap();
        assert_eq!(keychain.read(&admin).unwrap(), None);
        assert_eq!(keychain.read(&local).unwrap(), Some(Secret::from("two".to_owned())));
    }

    #[test]
    fn reading_moves_a_legacy_item_to_the_current_service() {
        let store = Credentials::memory();
        let keychain = Keychain(store.clone());
        let admin = CredentialId::from("c_admin");
        store
            .write("io.github.maxanderson95.bezel.c_admin", "c_admin", b"one")
            .unwrap();

        assert_eq!(keychain.read(&admin).unwrap(), Some(Secret::from("one".to_owned())));
        let moved = store.read("tech.maxanderson.bezel.c_admin").unwrap().unwrap();
        assert_eq!((moved.account(), moved.secret()), ("c_admin", &b"one"[..]));
        assert!(store.read("io.github.maxanderson95.bezel.c_admin").unwrap().is_none());
    }

    #[test]
    fn the_current_item_wins_and_delete_removes_both() {
        let store = Credentials::memory();
        let keychain = Keychain(store.clone());
        let admin = CredentialId::from("c_admin");
        store
            .write("io.github.maxanderson95.bezel.c_admin", "c_admin", b"old")
            .unwrap();
        keychain.write(&admin, &Secret::from("new".to_owned())).unwrap();

        assert_eq!(keychain.read(&admin).unwrap(), Some(Secret::from("new".to_owned())));
        keychain.delete(&admin).unwrap();
        assert!(store.read("tech.maxanderson.bezel.c_admin").unwrap().is_none());
        assert!(store.read("io.github.maxanderson95.bezel.c_admin").unwrap().is_none());
    }
}
