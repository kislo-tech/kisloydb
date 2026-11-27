use crate::YdbResult;
use crate::grpc_connection_manager::GrpcConnectionManager;
use crate::grpc_wrapper::raw_discovery_client::GrpcDiscoveryClient;
use tracing::instrument;

/// Identity as reported by Discovery `WhoAmI` (auth debugging).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhoAmI {
    pub user: String,
    pub groups: Vec<String>,
}

/// Discovery helpers on top of the driver's connection manager.
#[derive(Clone)]
pub struct DiscoveryClient {
    connection_manager: GrpcConnectionManager,
}

impl DiscoveryClient {
    pub(crate) fn new(connection_manager: GrpcConnectionManager) -> Self {
        Self { connection_manager }
    }

    /// Returns the authenticated principal for the current credentials.
    #[instrument(name = "ydb.Discovery.WhoAmI", skip_all, fields(db.system.name = "ydb"), err)]
    pub async fn who_am_i(&self, include_groups: bool) -> YdbResult<WhoAmI> {
        let mut client = self
            .connection_manager
            .get_auth_service(GrpcDiscoveryClient::new)
            .await?;
        let result = client.who_am_i(include_groups).await?;
        Ok(WhoAmI {
            user: result.user,
            groups: result.groups,
        })
    }
}
