use super::credentials_runtime::{
    DEFAULT_HTTP_TOKEN_TIMEOUT, block_on_async, token_info_with_jwt_renew,
};
use crate::errors::{YdbError, YdbResult};
use crate::pub_traits::{Credentials, TokenInfo};
use serde::Deserialize;
use std::fs;
use std::sync::Mutex;
use std::time::Instant;

/// OAuth 2.0 token exchange (RFC 8693) credentials — subset aligned with ydb-go-sdk.
pub struct Oauth2TokenExchangeCredentials {
    token_endpoint: String,
    grant_type: String,
    requested_token_type: String,
    subject_token: String,
    subject_token_type: String,
    audience: Vec<String>,
    resource: Vec<String>,
    scope: Vec<String>,
    cache: Mutex<Option<CachedToken>>,
}

#[derive(Clone)]
struct CachedToken {
    token: String,
    renew_at: Instant,
}

impl Oauth2TokenExchangeCredentials {
    pub fn new(
        token_endpoint: impl Into<String>,
        subject_token: impl Into<String>,
        subject_token_type: impl Into<String>,
    ) -> Self {
        Self {
            token_endpoint: token_endpoint.into(),
            grant_type: "urn:ietf:params:oauth:grant-type:token-exchange".to_string(),
            requested_token_type: "urn:ietf:params:oauth:token-type:access_token".to_string(),
            subject_token: subject_token.into(),
            subject_token_type: subject_token_type.into(),
            audience: Vec::new(),
            resource: Vec::new(),
            scope: Vec::new(),
            cache: Mutex::new(None),
        }
    }

    pub fn from_config_file(path: impl AsRef<std::path::Path>) -> YdbResult<Self> {
        let bytes = fs::read_to_string(path)
            .map_err(|e| YdbError::custom(format!("read oauth2 config: {e}")))?;
        let cfg: OAuth2ConfigFile = serde_json::from_str(&bytes)
            .map_err(|e| YdbError::custom(format!("parse oauth2 config json: {e}")))?;
        let subject = cfg.subject_credentials.ok_or_else(|| {
            YdbError::custom("oauth2 config: subject-credentials required".to_string())
        })?;
        let (token, token_type) = subject.fixed_token()?;
        let mut creds = Self::new(cfg.token_endpoint, token, token_type);
        if let Some(gt) = cfg.grant_type {
            creds.grant_type = gt;
        }
        if let Some(rtt) = cfg.requested_token_type {
            creds.requested_token_type = rtt;
        }
        creds.audience = cfg.audience.unwrap_or_default();
        creds.resource = cfg.resource.unwrap_or_default();
        creds.scope = cfg.scope.unwrap_or_default();
        Ok(creds)
    }

    pub fn with_grant_type(mut self, grant_type: impl Into<String>) -> Self {
        self.grant_type = grant_type.into();
        self
    }

    async fn exchange_async(&self) -> YdbResult<String> {
        let client = reqwest::Client::builder()
            .timeout(DEFAULT_HTTP_TOKEN_TIMEOUT)
            .build()
            .map_err(|e| YdbError::custom(format!("oauth2 http client: {e}")))?;

        let mut form: Vec<(&str, String)> = vec![
            ("grant_type", self.grant_type.clone()),
            ("requested_token_type", self.requested_token_type.clone()),
            ("subject_token", self.subject_token.clone()),
            ("subject_token_type", self.subject_token_type.clone()),
        ];
        for aud in &self.audience {
            form.push(("audience", aud.clone()));
        }
        for res in &self.resource {
            form.push(("resource", res.clone()));
        }
        for scope in &self.scope {
            form.push(("scope", scope.clone()));
        }

        let response = client
            .post(&self.token_endpoint)
            .form(&form)
            .send()
            .await
            .map_err(|e| YdbError::custom(format!("oauth2 token exchange request failed: {e}")))?;

        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|e| YdbError::custom(format!("oauth2 token exchange read body: {e}")))?;
        if !status.is_success() {
            return Err(YdbError::custom(format!(
                "oauth2 token exchange failed with status {status}: {body}"
            )));
        }

        #[derive(Deserialize)]
        struct TokenResponse {
            access_token: String,
            #[serde(default)]
            expires_in: Option<u64>,
            #[serde(default)]
            token_type: Option<String>,
        }

        let parsed: TokenResponse = serde_json::from_str(&body)
            .map_err(|e| YdbError::custom(format!("oauth2 token exchange parse response: {e}")))?;
        if parsed.access_token.is_empty() {
            return Err(YdbError::custom(
                "oauth2 token exchange returned empty access_token".to_string(),
            ));
        }
        Ok(match parsed.token_type.as_deref() {
            Some(tt) if !tt.is_empty() => format!("{} {}", tt, parsed.access_token),
            _ => parsed.access_token,
        })
    }

    fn exchange_cached(&self) -> YdbResult<TokenInfo> {
        {
            let guard = self
                .cache
                .lock()
                .map_err(|_| YdbError::InternalError("oauth2 cache lock poisoned".into()))?;
            if let Some(cached) = guard.as_ref()
                && Instant::now() < cached.renew_at
            {
                return Ok(token_info_with_jwt_renew(cached.token.clone()));
            }
        }

        let token = block_on_async(self.exchange_async())?;
        let info = token_info_with_jwt_renew(token.clone());
        let cached = CachedToken {
            token,
            renew_at: info.next_renew,
        };
        let mut guard = self
            .cache
            .lock()
            .map_err(|_| YdbError::InternalError("oauth2 cache lock poisoned".into()))?;
        *guard = Some(cached);
        Ok(info)
    }
}

impl Credentials for Oauth2TokenExchangeCredentials {
    fn create_token(&self) -> YdbResult<TokenInfo> {
        self.exchange_cached()
    }

    fn debug_string(&self) -> String {
        format!(
            "Oauth2TokenExchange{{endpoint:{}, subject_token_type:{}}}",
            self.token_endpoint, self.subject_token_type
        )
    }
}

#[derive(Debug, Deserialize)]
struct OAuth2ConfigFile {
    #[serde(rename = "token-endpoint")]
    token_endpoint: String,
    #[serde(rename = "grant-type")]
    grant_type: Option<String>,
    #[serde(rename = "requested-token-type")]
    requested_token_type: Option<String>,
    #[serde(rename = "subject-credentials")]
    subject_credentials: Option<OAuth2SubjectConfig>,
    #[serde(default)]
    audience: Option<Vec<String>>,
    #[serde(default, rename = "res")]
    resource: Option<Vec<String>>,
    #[serde(default)]
    scope: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct OAuth2SubjectConfig {
    #[serde(rename = "type")]
    config_type: String,
    token: Option<String>,
    #[serde(rename = "token-type")]
    token_type: Option<String>,
}

impl OAuth2SubjectConfig {
    fn fixed_token(self) -> YdbResult<(String, String)> {
        if self.config_type.to_ascii_uppercase() != "FIXED" {
            return Err(YdbError::custom(format!(
                "oauth2 subject-credentials: only FIXED type is supported in Rust SDK (got {})",
                self.config_type
            )));
        }
        let token = self.token.filter(|t| !t.is_empty()).ok_or_else(|| {
            YdbError::custom("oauth2 subject-credentials: token required".to_string())
        })?;
        let token_type = self.token_type.filter(|t| !t.is_empty()).ok_or_else(|| {
            YdbError::custom("oauth2 subject-credentials: token-type required".to_string())
        })?;
        Ok((token, token_type))
    }
}
