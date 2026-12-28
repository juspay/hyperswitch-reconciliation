use crate::id_type::MerchantId;

#[derive(Debug, Clone)]
pub enum Principal {
    User { user_id: String },
    ApiKey,
}

#[derive(Debug, Clone)]
pub struct AuthContext {
    pub merchant_id: MerchantId,
    pub profile_id: String,
    pub principal: Principal,
}

impl AuthContext {
    pub fn user_id(&self) -> Option<String> {
        match &self.principal {
            Principal::User { user_id } => Some(user_id.clone()),
            Principal::ApiKey => None,
        }
    }
}
