#[path = "credentials_oauth2.rs"]
mod credentials_oauth2;
#[path = "credentials_runtime.rs"]
mod credentials_runtime;

pub use credentials_oauth2::Oauth2TokenExchangeCredentials;

use crate::client::TimeoutSettings;
use crate::errors::{YdbError, YdbResult};
use crate::grpc_connection_manager::GrpcConnectionManager;
use crate::grpc_wrapper::raw_auth_service::client::RawAuthClient;
use crate::grpc_wrapper::raw_auth_service::login::RawLoginRequest;
use crate::grpc_wrapper::runtime_interceptors::MultiInterceptor;
use crate::load_balancer::{SharedLoadBalancer, StaticLoadBalancer};
use crate::pub_traits::{Credentials, TokenInfo};
use crate::{GrpcOptions, HasGrpcOptions};
use credentials_runtime::{
    DEFAULT_HTTP_TOKEN_TIMEOUT, DEFAULT_LOGIN_TIMEOUT, block_on_async, token_info_with_jwt_renew,
};
use http::Uri;

use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use std::env;
use std::fmt::Debug;
use std::ops::Add;
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tracing::{debug, trace};

const YDB_ANONYMOUS_CREDENTIALS: &str = "YDB_ANONYMOUS_CREDENTIALS";
const YDB_SERVICE_ACCOUNT_KEY_FILE_CREDENTIALS: &str = "YDB_SERVICE_ACCOUNT_KEY_FILE_CREDENTIALS";
const YDB_METADATA_CREDENTIALS: &str = "YDB_METADATA_CREDENTIALS";
const YDB_ACCESS_TOKEN_CREDENTIALS: &str = "YDB_ACCESS_TOKEN_CREDENTIALS";

const YC_METADATA_URL: &str =
    "http://169.254.169.254/computeMetadata/v1/instance/service-accounts/default/token";
const GCE_METADATA_URL: &str =
    "http://metadata.google.internal/computeMetadata/v1/instance/service-accounts/default/token";

const EMPTY_TOKEN: &str = "";

#[deprecated(note = "use AccessTokenCredentials instead")]
pub type StaticToken = AccessTokenCredentials;
#[deprecated(note = "use CommandLineCredentials instead")]
pub type CommandLineYcToken = CommandLineCredentials;
#[deprecated(note = "use StaticCredentials instead")]
pub type StaticCredentialsAuth = StaticCredentials;
#[deprecated(note = "use MetadataUrlCredentials instead")]
pub type YandexMetadata = MetadataUrlCredentials;

pub(crate) type CredentialsRef = Arc<dyn Credentials>;

pub(crate) fn credentials_ref<T: 'static + Credentials>(cred: T) -> CredentialsRef {
    Arc::new(cred)
}

/// Get token of service account of instance
///
/// Yandex cloud support GCE token compatible. Use it.
/// Example:
/// ```
/// use kisloydb::MetadataUrlCredentials;
/// let cred = MetadataUrlCredentials::new();
/// ```
pub struct MetadataUrlCredentials {
    inner: GCEMetadata,
}

impl MetadataUrlCredentials {
    pub fn new() -> Self {
        Self {
            inner: GCEMetadata::from_static_url(YC_METADATA_URL),
        }
    }

    /// Create GCEMetadata with custom url (may need for debug or spec infrastructure with non standard metadata)
    ///
    /// Example:
    /// ```
    /// # use kisloydb::YdbResult;
    /// # fn main()->YdbResult<()>{
    /// use kisloydb::MetadataUrlCredentials;
    /// let cred = MetadataUrlCredentials::from_url("http://metadata.google.internal/computeMetadata/v1/instance/service-accounts/default/token")?;
    /// # return Ok(());
    /// # }
    /// ```
    pub fn from_url<T: Into<String>>(url: T) -> YdbResult<Self> {
        Ok(Self {
            inner: GCEMetadata::from_url(url)?,
        })
    }
}

impl Default for MetadataUrlCredentials {
    fn default() -> Self {
        Self::new()
    }
}

impl Credentials for MetadataUrlCredentials {
    fn create_token(&self) -> YdbResult<TokenInfo> {
        self.inner.create_token()
    }
}

pub struct AnonymousCredentials {
    inner: AccessTokenCredentials,
}

impl AnonymousCredentials {
    pub fn new() -> Self {
        Self {
            inner: AccessTokenCredentials::from(EMPTY_TOKEN),
        }
    }
}

impl Default for AnonymousCredentials {
    fn default() -> Self {
        Self::new()
    }
}

impl Credentials for AnonymousCredentials {
    fn create_token(&self) -> YdbResult<TokenInfo> {
        self.inner.create_token()
    }
}

pub struct FromEnvCredentials {
    inner: Box<dyn Credentials>,
}

/// Select credentials from environment
/// reference: https://ydb.tech/docs/en/reference/ydb-sdk/auth
impl FromEnvCredentials {
    pub fn new() -> YdbResult<Self> {
        Ok(Self {
            inner: get_credentials_from_env()?,
        })
    }
}

impl Credentials for FromEnvCredentials {
    fn create_token(&self) -> YdbResult<TokenInfo> {
        self.inner.create_token()
    }
}

fn get_credentials_from_env() -> YdbResult<Box<dyn Credentials>> {
    if let Ok(file_creds) = env::var(YDB_SERVICE_ACCOUNT_KEY_FILE_CREDENTIALS) {
        return Ok(Box::new(ServiceAccountCredentials::from_file(file_creds)?));
    }

    if let Ok(v) = env::var(YDB_ANONYMOUS_CREDENTIALS)
        && v == "1"
    {
        return Ok(Box::new(
            // anonymous credentials is empty token
            AnonymousCredentials::new(),
        ));
    }

    if let Ok(v) = env::var(YDB_METADATA_CREDENTIALS)
        && v == "1"
    {
        return Ok(Box::new(MetadataUrlCredentials::new()));
    }

    if let Ok(token) = env::var(YDB_ACCESS_TOKEN_CREDENTIALS) {
        return Ok(Box::new(AccessTokenCredentials::from(token)));
    }

    Ok(Box::new(MetadataUrlCredentials::new()))
}

/// Credentials with static token without renewing
///
/// Example:
/// ```no_run
/// # use kisloydb::{ClientBuilder, AccessTokenCredentials, YdbResult};
/// # #[tokio::main]
/// # async fn main() -> YdbResult<()> {
/// let builder = ClientBuilder::new_from_connection_string("grpc://localhost:2136/local")?;
/// let client = builder
///     .with_credentials(AccessTokenCredentials::from("asd"))
///     .build()
///     .await?;
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct AccessTokenCredentials {
    pub(crate) token: String,
}

impl AccessTokenCredentials {
    /// Create static token from string
    ///
    /// Example:
    /// ```
    /// # use kisloydb::AccessTokenCredentials;
    /// AccessTokenCredentials::from("asd");
    /// ```
    pub fn from<T: Into<String>>(token: T) -> Self {
        AccessTokenCredentials {
            token: token.into(),
        }
    }
}

impl Credentials for AccessTokenCredentials {
    fn create_token(&self) -> YdbResult<TokenInfo> {
        Ok(TokenInfo::token(self.token.clone()))
    }

    fn debug_string(&self) -> String {
        let (begin, end) = token_edges(self.token.as_str())
            .unwrap_or_else(|| ("xxx".to_string(), "xxx".to_string()));

        format!("static token: {begin}...{end}")
    }
}

/// Seconds elapsed from the UNIX epoch to `time`.
///
/// Fails instead of panicking when the system clock is set before the epoch,
/// which `SystemTime::duration_since` reports as an error.
pub(crate) fn unix_timestamp(time: SystemTime) -> YdbResult<u64> {
    let elapsed = time.duration_since(UNIX_EPOCH).map_err(|err| {
        YdbError::custom(format!("system clock is set before the UNIX epoch: {err}"))
    })?;

    Ok(elapsed.as_secs())
}

/// First and last characters of the token, for describing it in logs without
/// printing it.
///
/// Returns `None` when the token is short enough to be recognizable from its
/// edges, so the caller must decide what to show instead.
///
/// Length and slicing are counted in characters, not bytes: a token may come
/// from an arbitrary source, and byte indexing could split a multi-byte
/// character and panic.
fn token_edges(token: &str) -> Option<(String, String)> {
    const VISIBLE_CHARS: usize = 3;
    const SHORT_TOKEN_CHARS: usize = 20;

    let chars: Vec<char> = token.chars().collect();
    if chars.len() <= SHORT_TOKEN_CHARS {
        return None;
    }

    let head: String = chars[..VISIBLE_CHARS].iter().collect();
    let tail: String = chars[chars.len() - VISIBLE_CHARS..].iter().collect();

    Some((head, tail))
}

/// Get from stdout of command
///
/// Example create token from yandex cloud command line utility:
/// ```rust
/// use kisloydb::CommandLineCredentials;
///
/// let cred = CommandLineCredentials::from_cmd("yc iam create-token").unwrap();
/// ```
#[derive(Debug)]
pub struct CommandLineCredentials {
    command: Arc<Mutex<Command>>,
}

impl CommandLineCredentials {
    /// Command line for create token
    ///
    /// The command will be called every time when token needed (token cache by default and will call rare).
    #[allow(dead_code)]
    pub fn from_cmd<T: Into<String>>(cmd: T) -> YdbResult<Self> {
        let cmd = cmd.into();
        let cmd_parts: Vec<&str> = cmd.split_whitespace().collect();

        if cmd_parts.is_empty() {
            return Err(YdbError::Custom(format!(
                "can't split get token command: '{cmd}'"
            )));
        }

        let mut command = Command::new(cmd_parts[0]);
        command.args(&cmd_parts.as_slice()[1..]);

        Ok(CommandLineCredentials {
            command: Arc::new(Mutex::new(command)),
        })
    }

    /// Convert the finished command into a token.
    ///
    /// Split out of [`Credentials::create_token`] so the failure paths can be
    /// checked without spawning a child process.
    pub(crate) fn token_from_output(output: Output) -> YdbResult<TokenInfo> {
        if !output.status.success() {
            let err = String::from_utf8(output.stderr)?;
            // `status` is used instead of `status.code()`: the code is `None`
            // when the child was terminated by a signal.
            return Err(YdbError::Custom(format!(
                "can't execute command ({}): {}",
                output.status, err
            )));
        }
        let token = String::from_utf8(output.stdout)?.trim().to_string();
        Ok(TokenInfo::token(token))
    }

    /// Describe the token for logs without printing it.
    pub(crate) fn describe_token(token: &str) -> String {
        match token_edges(token) {
            Some((begin, end)) => format!("{begin}..{end}"),
            None => "short_token".to_string(),
        }
    }
}

impl Credentials for CommandLineCredentials {
    fn create_token(&self) -> YdbResult<TokenInfo> {
        let output = self.command.lock()?.output()?;

        Self::token_from_output(output)
    }

    fn debug_string(&self) -> String {
        "CommandLineCredentials".to_string()
    }
}

/// Get service account credentials instance
/// service account key should be:
/// - in the local file and YDB_SERVICE_ACCOUNT_KEY_FILE_CREDENTIALS environment variable should point to it
/// - in the local file and it's path is specified
/// - in the json format string
///
/// Example:
/// ```
/// use kisloydb::ServiceAccountCredentials;
/// let cred = ServiceAccountCredentials::from_env();
/// ```
/// or
/// ```
/// use kisloydb::ServiceAccountCredentials;
/// let json = "....";
/// let cred = ServiceAccountCredentials::from_json(json);
/// ```
/// or
/// ```
/// use kisloydb::ServiceAccountCredentials;
/// let cred = ServiceAccountCredentials::new("service_account_id", "key_id", "private_key");
/// ```
/// or
/// ```
/// use kisloydb::ServiceAccountCredentials;
/// let cred = ServiceAccountCredentials::from_file("/path/to/file");
/// ```
pub struct ServiceAccountCredentials {
    audience_url: String,
    private_key: SecretString,
    service_account_id: String,
    key_id: String,
}

impl ServiceAccountCredentials {
    pub fn new(
        service_account_id: impl Into<String>,
        key_id: impl Into<String>,
        private_key: impl Into<String>,
    ) -> Self {
        Self {
            audience_url: Self::IAM_TOKEN_DEFAULT.to_string(),
            private_key: SecretString::new(private_key.into()),
            service_account_id: service_account_id.into(),
            key_id: key_id.into(),
        }
    }

    pub fn with_url(mut self, url: impl Into<String>) -> Self {
        self.audience_url = url.into();
        self
    }

    pub fn from_env() -> YdbResult<Self> {
        let path = std::env::var(YDB_SERVICE_ACCOUNT_KEY_FILE_CREDENTIALS)?;

        ServiceAccountCredentials::from_file(path)
    }

    pub fn from_file(path: impl AsRef<std::path::Path>) -> YdbResult<Self> {
        let json_key = std::fs::read_to_string(path)?;
        ServiceAccountCredentials::from_json(&json_key)
    }

    pub fn from_json(json_key: &str) -> YdbResult<Self> {
        #[derive(Debug, Serialize, Deserialize)]
        struct JsonKey {
            public_key: String,
            private_key: String,
            service_account_id: String,
            id: String,
        }

        let key: JsonKey = serde_json::from_str(json_key)?;

        Ok(Self {
            audience_url: Self::IAM_TOKEN_DEFAULT.to_string(),
            key_id: key.id,
            service_account_id: key.service_account_id,
            private_key: SecretString::new(key.private_key),
        })
    }

    const IAM_TOKEN_DEFAULT: &'static str = "https://iam.api.cloud.yandex.net/iam/v1/tokens";
    const JWT_TOKEN_LIFE_TIME: u64 = 720; // max 3600

    fn build_jwt(&self) -> YdbResult<String> {
        let private_key = self.private_key.expose_secret().as_bytes();

        #[derive(Debug, Serialize, Deserialize)]
        struct Claims {
            aud: String, // Optional. Audience
            exp: u64, // Required (validate_exp defaults to true in validation). Expiration time (as UTC timestamp)
            iat: u64, // Optional. Issued at (as UTC timestamp)
            iss: String, // Optional. Issuer
        }

        let iat = unix_timestamp(SystemTime::now())?;

        let mut header = Header::new(Algorithm::PS256);
        header.kid = Some(self.key_id.clone());
        header.alg = Algorithm::PS256;
        header.typ = Some("JWT".to_string());

        let claims = Claims {
            exp: iat + Self::JWT_TOKEN_LIFE_TIME,
            aud: self.audience_url.clone(),
            iat,
            iss: self.service_account_id.clone(),
        };
        let token = encode(
            &header,
            &claims,
            &EncodingKey::from_rsa_pem(private_key).map_err(|e| YdbError::custom(e.to_string()))?,
        )
        .map_err(|e| YdbError::custom(format!("can't build jwt: {e}")))?;

        debug!("Token was built");
        Ok(token)
    }

    fn get_renew_time_for_lifetime(expires_at: time::OffsetDateTime) -> Instant {
        let now = time::OffsetDateTime::now_utc();
        let seconds = (0.1 * (expires_at - now).whole_seconds().max(0) as f64) as u64;
        trace!("renew in: {}", seconds);

        Instant::now() + Duration::from_secs(seconds)
    }

    fn parse_expires_at(raw: &str) -> YdbResult<time::OffsetDateTime> {
        time::OffsetDateTime::parse(raw, &time::format_description::well_known::Rfc3339)
            .map_err(|e| YdbError::custom(format!("iam expiresAt parse error: {e}")))
    }
}

impl Credentials for ServiceAccountCredentials {
    fn create_token(&self) -> YdbResult<TokenInfo> {
        #[derive(Deserialize)]
        struct TokenResponse {
            #[serde(rename = "iamToken")]
            iam_token: String,
            #[serde(rename = "expiresAt")]
            expires_at: String,
        }

        #[derive(Serialize)]
        struct TokenRequest {
            jwt: String,
        }

        let jwt = self.build_jwt()?;
        block_on_async(async {
            let req = TokenRequest { jwt };
            let client = reqwest::Client::builder()
                .timeout(DEFAULT_HTTP_TOKEN_TIMEOUT)
                .build()
                .map_err(|e| YdbError::custom(format!("iam http client: {e}")))?;
            let res: TokenResponse = client
                .request(reqwest::Method::POST, self.audience_url.clone())
                .json(&req)
                .send()
                .await
                .map_err(|e| YdbError::custom(format!("iam token request: {e}")))?
                .json()
                .await
                .map_err(|e| YdbError::custom(format!("iam token response: {e}")))?;

            let expires_at = Self::parse_expires_at(&res.expires_at)?;
            Ok(TokenInfo::token(format!("Bearer {}", res.iam_token))
                .with_renew(Self::get_renew_time_for_lifetime(expires_at)))
        })
    }
}

/// Get instance service account token from GCE instance
///
/// Get token from google cloud engine instance metadata.
/// By default from url: http://metadata.google.internal/computeMetadata/v1/instance/service-accounts/default/token"
///
/// Example:
/// ```
/// use kisloydb::GCEMetadata;
///
/// let cred = GCEMetadata::new();
/// ```
pub struct GCEMetadata {
    uri: String,
}

impl GCEMetadata {
    /// Create GCEMetadata with default url for receive token
    pub fn new() -> Self {
        Self::from_static_url(GCE_METADATA_URL)
    }

    fn from_static_url(url: &'static str) -> Self {
        Self {
            uri: url.to_string(),
        }
    }

    /// Create GCEMetadata with custom url (may need for debug or spec infrastructure with non standard metadata)
    ///
    /// Example:
    /// ```
    /// # use kisloydb::YdbResult;
    /// # fn main()->YdbResult<()>{
    /// use kisloydb::GCEMetadata;
    /// let cred = GCEMetadata::from_url("http://metadata.google.internal/computeMetadata/v1/instance/service-accounts/default/token")?;
    /// # return Ok(());
    /// # }
    /// ```
    pub fn from_url<T: Into<String>>(url: T) -> YdbResult<Self> {
        Ok(Self {
            uri: url.into().parse()?,
        })
    }
}

impl Default for GCEMetadata {
    fn default() -> Self {
        Self::new()
    }
}

impl Credentials for GCEMetadata {
    fn create_token(&self) -> YdbResult<TokenInfo> {
        #[derive(Deserialize)]
        struct TokenResponse {
            access_token: String,
            expires_in: u64,
            token_type: String,
        }

        block_on_async(async {
            let client = reqwest::Client::builder()
                .timeout(DEFAULT_HTTP_TOKEN_TIMEOUT)
                .build()
                .map_err(|e| YdbError::custom(format!("metadata http client: {e}")))?;
            let res: TokenResponse = client
                .request(reqwest::Method::GET, self.uri.as_str())
                .header("Metadata-Flavor", "Google")
                .send()
                .await
                .map_err(|e| YdbError::custom(format!("metadata token request: {e}")))?
                .json()
                .await
                .map_err(|e| YdbError::custom(format!("metadata token response: {e}")))?;
            Ok(
                TokenInfo::token(format!("{} {}", res.token_type, res.access_token))
                    .with_renew(Instant::now().add(Duration::from_secs(res.expires_in))),
            )
        })
    }

    fn debug_string(&self) -> String {
        format!("GoogleComputeEngineMetadata from {}", self.uri.as_str())
    }
}

pub struct StaticCredentials {
    username: String,
    password: SecretString,
    database: String,
    endpoint: Uri,
    grpc_opts: GrpcOptions,
    login_timeout: Duration,
}

impl StaticCredentials {
    pub async fn acquire_token(&self) -> YdbResult<String> {
        let static_balancer = StaticLoadBalancer::new(self.endpoint.clone());
        let empty_connection_manager = GrpcConnectionManager::new(
            SharedLoadBalancer::new_with_balancer(Box::new(static_balancer)),
            self.database.clone(),
            MultiInterceptor::new(),
            self.grpc_opts.clone(),
        );

        let login = async {
            let mut auth_client = empty_connection_manager
                .get_auth_service(RawAuthClient::new)
                .await?;
            let op_params = TimeoutSettings {
                operation_timeout: Some(self.login_timeout),
            }
            .operation_params();
            let raw_request = RawLoginRequest {
                operation_params: op_params,
                user: self.username.clone(),
                password: self.password.expose_secret().clone(),
            };
            let raw_response = auth_client.login(raw_request).await?;
            Ok(raw_response.token)
        };

        tokio::time::timeout(self.login_timeout, login)
            .await
            .map_err(|_| {
                YdbError::custom(format!(
                    "static credentials login timed out after {:?}",
                    self.login_timeout
                ))
            })?
    }

    pub fn new(username: String, password: String, endpoint: Uri, database: String) -> Self {
        Self {
            username,
            password: SecretString::new(password),
            database,
            endpoint,
            grpc_opts: GrpcOptions::default(),
            login_timeout: DEFAULT_LOGIN_TIMEOUT,
        }
    }

    pub fn with_login_timeout(mut self, timeout: Duration) -> Self {
        self.login_timeout = timeout;
        self
    }
}

impl Credentials for StaticCredentials {
    fn create_token(&self) -> YdbResult<TokenInfo> {
        let token = block_on_async(self.acquire_token())?;
        Ok(token_info_with_jwt_renew(token))
    }

    fn debug_string(&self) -> String {
        format!("Static{{user:{:?}}}", self.username)
    }
}

impl HasGrpcOptions for StaticCredentials {
    fn grpc_opts_mut(&mut self) -> &mut GrpcOptions {
        &mut self.grpc_opts
    }
}
