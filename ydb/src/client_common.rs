use crate::RetrySettings;
use crate::YdbError;
use crate::closure;
use crate::credentials::CredentialsRef;
use crate::driver_trace::SharedDriverTrace;
use crate::errors::Idempotency;
use crate::errors::YdbResult;
use crate::pub_traits::TokenInfo;
use crate::waiter::Waiter;
use secrecy::{ExposeSecret, SecretString};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::watch;
use tracing::trace;

#[derive(Clone)]
pub(crate) struct DBCredentials {
    pub(crate) database: String,
    pub(crate) token_cache: TokenCache,
    pub(crate) driver_trace: SharedDriverTrace,
}

#[derive(Clone)]
pub(crate) struct TokenCache {
    pub(crate) credentials: CredentialsRef,
    driver_trace: SharedDriverTrace,
    renewing_task: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    token_info_sender: watch::Sender<Option<YdbResult<TokenInfo>>>,
}

impl TokenCache {
    pub(crate) fn new(credentials: CredentialsRef, driver_trace: SharedDriverTrace) -> Self {
        let (token_info_sender, _receiver) = watch::channel(None);
        let initial_renew_task = {
            let credentials = credentials.clone();
            let sender = token_info_sender.clone();
            let driver_trace = driver_trace.clone();

            tokio::spawn(
                async move { Self::renew_token_async(credentials, sender, driver_trace).await },
            )
        };

        TokenCache {
            renewing_task: Arc::new(Mutex::new(Some(initial_renew_task))),
            token_info_sender,
            credentials,
            driver_trace,
        }
    }

    pub(crate) fn token(&self) -> YdbResult<SecretString> {
        let now = Instant::now();

        let token_info = self.token_info_sender.borrow().clone().unwrap_or_else(|| {
            Err(YdbError::InternalError(
                "token cache is not initialized yet".to_owned(),
            ))
        })?;
        if now > token_info.next_renew {
            // if need renew and no renew background in process
            let mut renewing_task = self.renewing_task.lock()?;
            if renewing_task.as_ref().is_none_or(|task| task.is_finished()) {
                *renewing_task = Some(self.renew_token_in_background());
            };
        }
        Ok(token_info.token)
    }

    fn renew_token_in_background(&self) -> tokio::task::JoinHandle<()> {
        tokio::spawn(Self::renew_token_async(
            self.credentials.clone(),
            self.token_info_sender.clone(),
            self.driver_trace.clone(),
        ))
    }

    async fn renew_token_async(
        credentials: CredentialsRef,
        sender: watch::Sender<Option<YdbResult<TokenInfo>>>,
        driver_trace: SharedDriverTrace,
    ) {
        driver_trace.on_get_credentials_start();
        let result = RetrySettings::with_default_backoff()
            .retry_on_retriable_errors(
                Idempotency::Idempotent,
                closure!([credentials], async |_| {
                    let creds = credentials.clone();
                    tokio::task::spawn_blocking(move || creds.create_token()).await?
                }),
            )
            .await;

        let token_len = result
            .as_ref()
            .map(|t| t.token.expose_secret().len())
            .unwrap_or(0);
        driver_trace.on_get_credentials_done(token_len, result.as_ref().err());

        sender.send_replace(Some(
            result
                .inspect(|_| trace!("token renewed"))
                .inspect_err(|err| {
                    trace!("renew token error: {}", err);
                }),
        ));
    }
}

#[async_trait::async_trait]
impl Waiter for TokenCache {
    async fn wait(&self) -> YdbResult<()> {
        self.token_info_sender
            .subscribe()
            .wait_for(Option::is_some)
            .await?
            .clone()
            .transpose()?;

        Ok(())
    }
}
