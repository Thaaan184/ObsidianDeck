use rand::RngCore;
use totp_rs::{Algorithm, Secret, TOTP};

use crate::auth::password::{hash_password, verify_password};
use crate::error::{AppError, AppResult};

const ISSUER: &str = "ObsidianDeck";

pub struct TotpEnrollment {
    pub secret_base32: String,
    pub otpauth_url: String,
    pub qr_base64: String,
}

pub fn generate_enrollment(username: &str) -> AppResult<TotpEnrollment> {
    let secret = Secret::generate_secret();
    let secret_bytes = secret
        .to_bytes()
        .map_err(|err| AppError::Internal(format!("totp secret bytes: {err}")))?;
    let totp = TOTP::new(
        Algorithm::SHA1,
        6,
        1,
        30,
        secret_bytes,
        Some(ISSUER.to_string()),
        username.to_string(),
    )
    .map_err(|err| AppError::Internal(format!("totp init: {err}")))?;

    let otpauth_url = totp.get_url();
    let qr_base64 = totp
        .get_qr_base64()
        .map_err(|err| AppError::Internal(format!("totp qr: {err}")))?;

    Ok(TotpEnrollment {
        secret_base32: secret.to_encoded().to_string(),
        otpauth_url,
        qr_base64,
    })
}

pub fn verify_totp_code(secret_base32: &str, username: &str, code: &str) -> bool {
    let trimmed = code.trim();
    if trimmed.len() != 6 || !trimmed.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }

    let Ok(secret_bytes) = Secret::Encoded(secret_base32.to_string()).to_bytes() else {
        return false;
    };
    let Ok(totp) = TOTP::new(
        Algorithm::SHA1,
        6,
        1,
        30,
        secret_bytes,
        Some(ISSUER.to_string()),
        username.to_string(),
    ) else {
        return false;
    };

    totp.check_current(trimmed).unwrap_or(false)
}

pub fn generate_recovery_codes() -> AppResult<(Vec<String>, Vec<String>)> {
    let mut plain_codes = Vec::with_capacity(8);
    let mut hashed_codes = Vec::with_capacity(8);

    for _ in 0..8 {
        let mut raw = [0u8; 5];
        rand::rngs::OsRng.fill_bytes(&mut raw);
        let encoded = base32::encode(base32::Alphabet::Rfc4648 { padding: false }, &raw);
        let formatted = format!("{}-{}", &encoded[..4], &encoded[4..8]);
        let hashed = hash_password(&formatted)?;
        plain_codes.push(formatted);
        hashed_codes.push(hashed);
    }

    Ok((plain_codes, hashed_codes))
}

pub fn consume_recovery_code(candidate: &str, stored_hashes: &[String]) -> Option<Vec<String>> {
    let normalized = candidate.trim().to_ascii_uppercase();
    for (idx, hash) in stored_hashes.iter().enumerate() {
        if verify_password(&normalized, hash) {
            let mut remaining = stored_hashes.to_vec();
            remaining.remove(idx);
            return Some(remaining);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_and_verifies_totp_and_single_use_recovery_codes() {
        let enrollment = generate_enrollment("admin").expect("enroll");
        assert!(enrollment.otpauth_url.contains("ObsidianDeck"));
        assert!(!enrollment.qr_base64.is_empty());

        let secret_bytes = Secret::Encoded(enrollment.secret_base32.clone())
            .to_bytes()
            .expect("secret bytes");
        let totp = TOTP::new(
            Algorithm::SHA1,
            6,
            1,
            30,
            secret_bytes,
            Some(ISSUER.to_string()),
            "admin".to_string(),
        )
        .expect("totp");
        let current = totp.generate_current().expect("current code");
        assert!(verify_totp_code(&enrollment.secret_base32, "admin", &current));
        assert!(!verify_totp_code(&enrollment.secret_base32, "admin", "000000"));

        let (plain, hashes) = generate_recovery_codes().expect("recovery codes");
        assert_eq!(plain.len(), 8);
        let after_first = consume_recovery_code(&plain[0], &hashes).expect("consume first");
        assert_eq!(after_first.len(), 7);
        assert!(consume_recovery_code(&plain[0], &after_first).is_none());
    }
}
