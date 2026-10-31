use argon2::{
    Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version,
    password_hash::{SaltString, rand_core::OsRng},
};
use std::time::{Duration, Instant};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("Use a password between 12 and 256 bytes.")]
    PasswordLength,
    #[error("The username or password is incorrect.")]
    Incorrect,
    #[error("Too many attempts. Wait before trying again.")]
    RateLimited,
    #[error("Hosting is disabled in this viewer-only installation.")]
    ViewerOnly,
    #[error("Log in as a local administrator first.")]
    Unauthorized,
    #[error("Password storage could not be processed.")]
    Hash,
}
fn algorithm() -> Result<Argon2<'static>, AuthError> {
    let p = Params::new(65536, 3, 1, Some(32)).map_err(|_| AuthError::Hash)?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, p))
}
pub fn hash_password(password: &str) -> Result<String, AuthError> {
    if !(12..=256).contains(&password.len()) {
        return Err(AuthError::PasswordLength);
    }
    algorithm()?
        .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
        .map(|h| h.to_string())
        .map_err(|_| AuthError::Hash)
}
pub fn verify(password: &str, hash: &str) -> Result<(), AuthError> {
    if password.len() > 256 {
        return Err(AuthError::Incorrect);
    }
    let parsed = PasswordHash::new(hash).map_err(|_| AuthError::Hash)?;
    algorithm()?
        .verify_password(password.as_bytes(), &parsed)
        .map_err(|_| AuthError::Incorrect)
}
/// This type is never serialized or accepted from the network.
#[derive(Debug)]
pub struct AdminPermit {
    _private: (),
}
#[derive(Debug)]
pub struct AuthGate {
    hosting: bool,
    failures: u8,
    retry_at: Instant,
    authenticated: bool,
}
impl AuthGate {
    pub fn new(hosting: bool) -> Self {
        Self {
            hosting,
            failures: 0,
            retry_at: Instant::now(),
            authenticated: false,
        }
    }
    pub fn login(
        &mut self,
        username: &str,
        password: &str,
        stored_name: &str,
        hash: &str,
    ) -> Result<(), AuthError> {
        if !self.hosting {
            return Err(AuthError::ViewerOnly);
        }
        if Instant::now() < self.retry_at {
            return Err(AuthError::RateLimited);
        }
        // Always verify the hash to avoid username-dependent hashing costs.
        let valid = verify(password, hash).is_ok() && username == stored_name;
        if !valid {
            self.failures = self.failures.saturating_add(1);
            if self.failures >= 5 {
                self.retry_at = Instant::now() + Duration::from_secs(30);
            }
            return Err(AuthError::Incorrect);
        }
        self.failures = 0;
        self.authenticated = true;
        Ok(())
    }
    pub fn permit(&self) -> Result<AdminPermit, AuthError> {
        if !self.hosting {
            Err(AuthError::ViewerOnly)
        } else if self.authenticated {
            Ok(AdminPermit { _private: () })
        } else {
            Err(AuthError::Unauthorized)
        }
    }
    pub fn logout(&mut self) {
        self.authenticated = false;
    }
    pub fn hosting_enabled(&self) -> bool {
        self.hosting
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auth_and_rate_limit_and_viewer_boundary() {
        let hash = hash_password("an offline password").unwrap();
        assert!(hash.starts_with("$argon2id$v=19$m=65536,t=3,p=1$"));
        assert!(verify("wrong", &hash).is_err());
        let mut gate = AuthGate::new(true);
        assert!(gate.permit().is_err());
        gate.login("teacher", "an offline password", "teacher", &hash)
            .unwrap();
        assert!(gate.permit().is_ok());
        gate.logout();
        assert!(gate.permit().is_err());
        for _ in 0..5 {
            let _ = gate.login("teacher", "wrong", "teacher", &hash);
        }
        assert!(matches!(
            gate.login("teacher", "an offline password", "teacher", &hash),
            Err(AuthError::RateLimited)
        ));
        assert!(matches!(
            AuthGate::new(false).permit(),
            Err(AuthError::ViewerOnly)
        ));
    }
}
