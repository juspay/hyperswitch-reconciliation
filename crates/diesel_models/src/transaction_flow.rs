use common_types::flow::FlowPayload;
use common_utils::{date_time, id_generation::generate_id_with_default_len};
use diesel::{AsChangeset, Insertable, Queryable};
use time::PrimitiveDateTime;

use crate::schema::transaction_flow;

#[derive(Clone, Debug, Queryable)]
#[diesel(table_name = transaction_flow)]
pub struct DieselTransactionFlow {
    pub id: String,
    pub profile_id: String,
    pub flow_config_id: String,
    pub anchor_transaction_id: String,
    pub payload: FlowPayload,
    pub created_at: PrimitiveDateTime,
    pub last_modified_at: PrimitiveDateTime,
}

#[derive(Clone, Debug, Insertable)]
#[diesel(table_name = transaction_flow)]
pub struct TransactionFlowNew {
    pub id: String,
    pub profile_id: String,
    pub flow_config_id: String,
    pub anchor_transaction_id: String,
    pub payload: FlowPayload,
    pub created_at: PrimitiveDateTime,
    pub last_modified_at: PrimitiveDateTime,
}

impl TransactionFlowNew {
    pub fn new(
        profile_id: String,
        flow_config_id: String,
        anchor_transaction_id: String,
        payload: FlowPayload,
    ) -> Self {
        let now = date_time::now();

        Self {
            id: generate_id_with_default_len("trx_flow"),
            profile_id,
            flow_config_id,
            anchor_transaction_id,
            payload,
            created_at: now,
            last_modified_at: now,
        }
    }
}

#[derive(Debug, AsChangeset)]
#[diesel(table_name = transaction_flow)]
pub struct TransactionFlowUpdateInternal {
    pub payload: Option<FlowPayload>,
    pub last_modified_at: PrimitiveDateTime,
}

#[derive(Debug, Clone)]
pub enum TransactionFlowUpdate {
    PayloadUpdate { payload: FlowPayload },
}

impl From<TransactionFlowUpdate> for TransactionFlowUpdateInternal {
    fn from(update: TransactionFlowUpdate) -> Self {
        match update {
            TransactionFlowUpdate::PayloadUpdate { payload } => Self {
                payload: Some(payload),
                last_modified_at: date_time::now(),
            },
        }
    }
}
