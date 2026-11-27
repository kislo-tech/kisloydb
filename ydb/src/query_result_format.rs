use ydb_grpc::ydb_proto::formats::ArrowFormatSettings;
use ydb_grpc::ydb_proto::result_set::Format;

/// Query result encoding (Go: `query.WithYdbValue` / `query.WithResultFormatArrow`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum QueryResultFormat {
    /// Default YDB values in result sets.
    #[default]
    YdbValue,
    /// Arrow IPC batches (`FORMAT_ARROW`).
    Arrow,
}

impl QueryResultFormat {
    pub(crate) fn apply_to_request(
        self,
    ) -> (
        i32,
        Option<ArrowFormatSettings>,
    ) {
        match self {
            Self::YdbValue => (Format::Unspecified as i32, None),
            Self::Arrow => (
                Format::Arrow as i32,
                Some(ArrowFormatSettings::default()),
            ),
        }
    }
}