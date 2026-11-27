//! Bridges [`ydb::DriverTrace`] (`kisloydb`) to OpenTelemetry counters.

use opentelemetry::metrics::{Counter, Meter};
use std::sync::Arc;
use ydb::DriverTrace;
use ydb::YdbError;

/// Records credential fetch outcomes via OpenTelemetry metrics.
pub struct OtelDriverTrace {
    attempts: Counter<u64>,
    failures: Counter<u64>,
    query_executions: Counter<u64>,
    query_failures: Counter<u64>,
}

impl OtelDriverTrace {
    pub fn new(meter: Meter) -> Self {
        Self {
            attempts: meter
                .u64_counter("ydb.credentials.attempts")
                .with_description("Credential token acquisitions")
                .build(),
            failures: meter
                .u64_counter("ydb.credentials.failures")
                .with_description("Failed credential token acquisitions")
                .build(),
            query_executions: meter
                .u64_counter("ydb.query.executions")
                .with_description("Query execute attempts")
                .build(),
            query_failures: meter
                .u64_counter("ydb.query.failures")
                .with_description("Failed query executions")
                .build(),
        }
    }

    pub fn into_shared(self) -> Arc<dyn DriverTrace> {
        Arc::new(self)
    }
}

impl DriverTrace for OtelDriverTrace {
    fn on_get_credentials_start(&self) {
        self.attempts.add(1, &[]);
    }

    fn on_get_credentials_done(&self, _token_len: usize, err: Option<&YdbError>) {
        if err.is_some() {
            self.failures.add(1, &[]);
        }
    }

    fn on_query_execute_start(&self, _yql_len: usize) {
        self.query_executions.add(1, &[]);
    }

    fn on_query_execute_done(&self, err: Option<&YdbError>) {
        if err.is_some() {
            self.query_failures.add(1, &[]);
        }
    }
}