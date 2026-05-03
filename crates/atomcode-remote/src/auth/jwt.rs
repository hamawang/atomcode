use anyhow::Result;
use chrono::{Duration, Utc};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub role: String,
    pub exp: usize,
    pub iat: usize,
}

pub fn generate_token(user_id: &str, role: &str, secret: &str) -> Result<String> {
    let now = Utc::now();
    let expires = now + Duration::hours(24);

    let claims = Claims {
        sub: user_id.to_string(),
        role: role.to_string(),
        exp: expires.timestamp() as usize,
        iat: now.timestamp() as usize,
    };

    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )?;

    Ok(token)
}

pub fn validate_token(token: &str, secret: &str) -> Result<Claims> {
    let token_data = decode::<Claims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &Validation::default(),
    )?;

    Ok(token_data.claims)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_jwt_generation_and_validation() -> Result<()> {
        let secret = "test-secret-key";
        let user_id = "user-123";
        let role = "user";

        let token = generate_token(user_id, role, secret)?;
        let claims = validate_token(&token, secret)?;

        assert_eq!(claims.sub, user_id);
        assert_eq!(claims.role, role);

        Ok(())
    }
}
