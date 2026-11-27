use crate::grpc_wrapper::raw_table_service::value::r#type::RawType;
use crate::grpc_wrapper::raw_ydb_operation::RawOperationParams;
use crate::table_service_types::StoreType;
use std::collections::HashMap;
use ydb_grpc::ydb_proto::table::StoreType as ProtoStoreType;
use ydb_grpc::ydb_proto::table::{ColumnMeta, CreateTableRequest};

pub(crate) struct RawCreateTableColumn {
    pub name: String,
    pub column_type: RawType,
    pub not_null: bool,
    pub family: String,
}

pub(crate) struct RawCreateTableRequest {
    pub session_id: String,
    pub path: String,
    pub columns: Vec<RawCreateTableColumn>,
    pub primary_key: Vec<String>,
    pub attributes: HashMap<String, String>,
    pub store_type: StoreType,
    pub operation_params: RawOperationParams,
}

fn proto_store_type(store_type: StoreType) -> i32 {
    match store_type {
        StoreType::Unspecified => ProtoStoreType::Unspecified as i32,
        StoreType::Row => ProtoStoreType::Row as i32,
        StoreType::Column => ProtoStoreType::Column as i32,
    }
}

impl From<RawCreateTableRequest> for CreateTableRequest {
    fn from(value: RawCreateTableRequest) -> Self {
        Self {
            session_id: value.session_id,
            path: value.path,
            columns: value
                .columns
                .into_iter()
                .map(|col| ColumnMeta {
                    name: col.name,
                    r#type: Some(col.column_type.into()),
                    family: col.family,
                    not_null: Some(col.not_null),
                    default_value: None,
                })
                .collect(),
            primary_key: value.primary_key,
            attributes: value.attributes,
            store_type: proto_store_type(value.store_type),
            operation_params: Some(value.operation_params.into()),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grpc_wrapper::raw_ydb_operation::RawOperationParams;
    use crate::table_service_types::StoreType;

    #[test]
    fn create_table_wire_includes_column_store_type() {
        let raw = RawCreateTableRequest {
            session_id: "s".into(),
            path: "/local/analytics".into(),
            columns: vec![],
            primary_key: vec![],
            attributes: HashMap::new(),
            store_type: StoreType::Column,
            operation_params: RawOperationParams::new_with_timeouts(
                std::time::Duration::from_secs(1),
                std::time::Duration::from_secs(1),
            ),
        };
        let proto: CreateTableRequest = raw.into();
        assert_eq!(proto.store_type, ProtoStoreType::Column as i32);
        assert_eq!(proto.path, "/local/analytics");
    }
}
