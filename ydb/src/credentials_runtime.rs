use crate::errors::{YdbError, YdbResult};
use crate::pub_traits::TokenInfo;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use serde::Deserialize;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(crate) const TOKEN_REFRESH_DIVISOR: u64 = 10;
pub(crate) const DEFAULT_HTTP_TOKEN_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const DEFAULT_LOGIN_TIMEOUT: Duration = Duration::from_secs(10);

/// Run an async credential fetch from [`Credentials::create_token`] (typically on a blocking thread).
pub(crate) fn block_on_async<F, T>(fut: F) -> YdbResult<T>
where
    F: std::future::Future<Output = YdbResult<T>>,
{
    match tokio::runtime::Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(|| handle.block_on(fut))
        }
        Ok(handle) => handle.block_on(fut),
        Err(_) => {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .map_err(|e| YdbError::InternalError(format!("tokio runtime: {e}")))?;
            rt.block_on(fut)
        }
    }
}

#[derive(Debug, Deserialize)]
struct JwtClaims {
    exp: Option<u64>,
}

/// Renew instant for cached tokens: refresh at ~1/10 of JWT lifetime (see Go `TokenRefreshDivisor`).
pub(crate) fn token_info_with_jwt_renew(token: String) -> TokenInfo {
    let next_renew = renew_instant_from_jwt(&token).unwrap_or_else(|| {
        Instant::now() + crate::pub_traits::DEFAULT_TOKEN_RENEW_INTERVAL
    });
    TokenInfo::token(token).with_renew(next_renew)
}

pub(crate) fn renew_instant_from_jwt(token: &str) -> Option<Instant> {
    let jwt = token.trim().strip_prefix("Bearer ").unwrap_or(token.trim());
    if jwt.is_empty() {
        return None;
    }
    let mut validation = Validation::new(Algorithm::HS256);
    validation.insecure_disable_signature_validation();
    validation.validate_exp = false;
    validation.validate_aud = false;
    let token_data = decode::<JwtClaims>(jwt, &DecodingKey::from_secret(&[]), &validation).ok()?;
    let exp = token_data.claims.exp?;
    let expires_at = UNIX_EPOCH + Duration::from_secs(exp);
    let now = SystemTime::now();
    let ttl = expires_at.duration_since(now).ok()?;
    let refresh_after = ttl / TOKEN_REFRESH_DIVISOR as u32;
    Some(Instant::now() + refresh_after)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{EncodingKey, Header, encode};
    use serde::Serialize;

    #[derive(Serialize)]
    struct ExpClaims {
        exp: u64,
    }

    #[test]
    fn renew_uses_jwt_expiry() {
        let exp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 3600;
        let token = encode(
            &Header::default(),
            &ExpClaims { exp },
            &EncodingKey::from_secret(b"test"),
        )
        .unwrap();
        assert!(renew_instant_from_jwt(&token).is_some());
    }
}