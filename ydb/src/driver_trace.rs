use crate::errors::YdbError;
use std::sync::Arc;

/// Optional hooks for driver lifecycle events (Go SDK `trace` package analogue).
pub trait DriverTrace: Send + Sync + 'static {
    fn on_get_credentials_start(&self) {}
    fn on_get_credentials_done(&self, _token_len: usize, _err: Option<&YdbError>) {}
    fn on_query_execute_start(&self, _yql_len: usize) {}
    fn on_query_execute_done(&self, _err: Option<&YdbError>) {}
}

pub(crate) type SharedDriverTrace = Arc<dyn DriverTrace>;

pub(crate) struct NoopDriverTrace;

impl DriverTrace for NoopDriverTrace {}

/// Default no-op trace hooks.
pub fn noop_driver_trace() -> SharedDriverTrace {
    Arc::new(NoopDriverTrace)
}
