use common_types::flow::FlowConfigData;
use common_utils::{date_time, id_generation::generate_id_with_default_len};
use diesel::{AsChangeset, Insertable, Queryable};
use time::PrimitiveDateTime;

use crate::schema::flow_config;

#[derive(Clone, Debug, Queryable)]
#[diesel(table_name = flow_config)]
pub struct FlowConfig {
    pub id: String,
    pub profile_id: String,
    pub name: String,
    pub description: String,
    pub anchor_rule_id: String,
    pub config_data: FlowConfigData,
    pub is_active: bool,
    pub created_at: PrimitiveDateTime,
    pub last_modified_at: PrimitiveDateTime,
}

#[derive(Clone, Debug, Insertable)]
#[diesel(table_name = flow_config)]
pub struct FlowConfigNew {
    pub id: String,
    pub profile_id: String,
    pub name: String,
    pub description: String,
    pub anchor_rule_id: String,
    pub config_data: FlowConfigData,
    pub is_active: bool,
    pub created_at: PrimitiveDateTime,
    pub last_modified_at: PrimitiveDateTime,
}

impl FlowConfigNew {
    pub fn new(
        name: String,
        description: String,
        profile_id: String,
        anchor_rule_id: String,
        config_data: FlowConfigData,
    ) -> Self {
        let now = date_time::now();

        Self {
            id: generate_id_with_default_len("flow_cfg"),
            profile_id,
            name,
            description,
            anchor_rule_id,
            config_data,
            is_active: true,
            created_at: now,
            last_modified_at: now,
        }
    }
}

#[derive(Debug, AsChangeset)]
#[diesel(table_name = flow_config)]
pub struct FlowConfigUpdateInternal {
    pub name: Option<String>,
    pub description: Option<String>,
    pub is_active: Option<bool>,
    pub last_modified_at: PrimitiveDateTime,
}

#[derive(Debug, Clone)]
pub enum FlowConfigUpdate {
    DetailsUpdate {
        name: Option<String>,
        description: Option<String>,
    },
    ActiveUpdate {
        is_active: bool,
    },
}

impl From<FlowConfigUpdate> for FlowConfigUpdateInternal {
    fn from(update: FlowConfigUpdate) -> Self {
        let last_modified_at = date_time::now();

        match update {
            FlowConfigUpdate::DetailsUpdate { name, description } => Self {
                name,
                description,
                is_active: None,
                last_modified_at,
            },
            FlowConfigUpdate::ActiveUpdate { is_active } => Self {
                name: None,
                description: None,
                is_active: Some(is_active),
                last_modified_at,
            },
        }
    }
}
