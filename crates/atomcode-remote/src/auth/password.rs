use anyhow::Result;
use bcrypt::{hash, verify, DEFAULT_COST};

pub fn hash_password(password: &str) -> Result<String> {
    let hash = hash(password, DEFAULT_COST)?;
    Ok(hash)
}

pub fn verify_password(password: &str, hash: &str) -> Result<bool> {
    let valid = verify(password, hash)?;
    Ok(valid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hash_and_verify_password() -> Result<()> {
        let password = "SecurePass123!";
        let hash = hash_password(password)?;

        assert!(verify_password(password, &hash)?);
        assert!(!verify_password("WrongPass", &hash)?);

        Ok(())
    }
}
