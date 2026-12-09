//! Operator authentication, browser sessions and the write protection.
//!
//! The rules live here so the HTTP adapter only has to read cookies and headers, and the
//! storage adapter only has to keep hashes. Nothing in this module knows about HTTP or
//! about a database.

use argon2::password_hash::{
    rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString,
};
use argon2::{Algorithm, Argon2, Params, Version};
use chrono::{DateTime, Duration, Utc};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::ports::StoredSession;

/// The shortest operator password the service accepts.
pub const MINIMUM_PASSWORD_LENGTH: usize = 12;

/// How long a session stays valid, in hours.
pub const SESSION_LIFETIME_HOURS: i64 = 8;

/// Why a credential could not be prepared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthError {
    PasswordTooShort { length: usize },
    HashingFailed,
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuthError::PasswordTooShort { length } => write!(
                formatter,
                "the operator password needs at least {MINIMUM_PASSWORD_LENGTH} characters, got {length}"
            ),
            AuthError::HashingFailed => {
                write!(formatter, "the operator password could not be hashed")
            }
        }
    }
}

impl std::error::Error for AuthError {}

/// Hashes an operator password with argon2id.
pub fn hash_password(password: &str) -> Result<String, AuthError> {
    let length = password.chars().count();
    if length < MINIMUM_PASSWORD_LENGTH {
        return Err(AuthError::PasswordTooShort { length });
    }
    let hasher = argon2id();
    let salt = SaltString::generate(&mut OsRng);
    hasher
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|_| AuthError::HashingFailed)
}

/// Reports whether the password matches the stored hash.
pub fn verify_password(hash: &str, password: &str) -> bool {
    let parsed = match PasswordHash::new(hash) {
        Ok(parsed) => parsed,
        Err(_) => return false,
    };
    argon2id()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// Generates a secret with 256 bits of entropy.
pub fn new_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

/// Hashes a secret for storage.
pub fn hash_token(token: &str) -> String {
    to_hex(&Sha256::digest(token.as_bytes()))
}

/// Derives the form token of a session.
///
/// An HTML form cannot carry a header, so the pages of the dashboard put a token into a
/// hidden field. The token is derived from the session token, so the server can compute
/// it while it renders a page and the database still keeps only hashes. The derivation
/// is one way, so the form token does not reveal the session token.
pub fn form_token(session_token: &str, session_id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(session_token.as_bytes());
    hasher.update(b"|");
    hasher.update(session_id.as_bytes());
    hasher.update(b"|form");
    to_hex(&hasher.finalize())
}

/// Reports whether the presented form token is the one of the session.
pub fn matches_form_token(expected: &str, presented: &str) -> bool {
    constant_time_eq(expected.as_bytes(), presented.as_bytes())
}

/// Writes bytes as the hexadecimal text the database keeps.
fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The moment a session created now expires.
pub fn expires_at(now: DateTime<Utc>) -> DateTime<Utc> {
    now + Duration::hours(SESSION_LIFETIME_HOURS)
}

/// Reports whether the session can still be used.
pub fn is_usable(session: &StoredSession, now: DateTime<Utc>) -> bool {
    session.revoked_at.is_none() && session.expires_at > now
}

/// Reports whether the presented secret belongs to the stored hash.
pub fn matches_secret(stored_hash: &str, presented: &str) -> bool {
    let presented_hash = hash_token(presented);
    constant_time_eq(stored_hash.as_bytes(), presented_hash.as_bytes())
}

/// Compares two hashes without leaking their difference through the time the comparison takes.
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (left, right) in left.iter().zip(right.iter()) {
        difference |= left ^ right;
    }
    difference == 0
}

/// The password hasher used for every operator credential.
fn argon2id() -> Argon2<'static> {
    Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::ports::StoredSession;

    fn session_with(hash: &str, expires_at: DateTime<Utc>) -> StoredSession {
        StoredSession {
            id: "session-1".to_string(),
            operator_id: "operator-1".to_string(),
            token_hash: hash.to_string(),
            csrf_token_hash: "csrf-hash".to_string(),
            created_at: Utc::now(),
            expires_at,
            revoked_at: None,
        }
    }

    #[test]
    fn refuses_a_short_password() {
        assert_eq!(
            hash_password("short"),
            Err(AuthError::PasswordTooShort { length: 5 })
        );
    }

    #[test]
    fn a_hashed_password_verifies() {
        let hash = hash_password("correct horse battery").expect("the password is long enough");
        assert!(verify_password(&hash, "correct horse battery"));
        assert!(!verify_password(&hash, "wrong horse battery"));
    }

    #[test]
    fn a_broken_hash_never_verifies() {
        assert!(!verify_password("not-a-hash", "correct horse battery"));
    }

    #[test]
    fn a_secret_matches_only_its_own_hash() {
        let token = new_token();
        let hash = hash_token(&token);
        assert!(matches_secret(&hash, &token));
        assert!(!matches_secret(&hash, "another secret"));
    }

    #[test]
    fn a_form_token_belongs_to_its_session_only() {
        let token = new_token();
        let form = form_token(&token, "session-1");

        assert!(matches_form_token(&form, &form));
        assert!(!matches_form_token(&form, &form_token(&token, "session-2")));
        assert!(!matches_form_token(&form, "another secret"));
    }

    #[test]
    fn two_secrets_never_match() {
        assert_ne!(new_token(), new_token());
    }

    #[test]
    fn a_session_stays_valid_until_it_expires() {
        let now = Utc::now();
        let session = session_with("hash", now + Duration::hours(1));
        assert!(is_usable(&session, now));

        let expired = session_with("hash", now - Duration::hours(1));
        assert!(!is_usable(&expired, now));
    }

    #[test]
    fn a_revoked_session_is_refused() {
        let now = Utc::now();
        let mut session = session_with("hash", now + Duration::hours(1));
        session.revoked_at = Some(now);
        assert!(!is_usable(&session, now));
    }

    #[test]
    fn a_session_expires_after_the_configured_hours() {
        let now = Utc::now();
        assert_eq!(
            expires_at(now),
            now + Duration::hours(SESSION_LIFETIME_HOURS)
        );
    }
}
