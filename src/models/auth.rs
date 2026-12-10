#[cfg(feature = "schema")]
use rocket_okapi::okapi::{schemars, schemars::JsonSchema};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct UserInfo {
    pub uid: Uuid,
    /// used to store the unique subject identifier for the user, typically provided by an external authentication provider.
    pub subject: Option<String>,
    pub fname: String,
    pub lname: String,
    pub email: String,
    pub profile_image: Option<Uuid>,
    pub profile_url: Option<String>,
    pub created_at: i64,
    pub last_login: i64,
    pub activated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct LoginInfo {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct ApiKeyInfo {
    pub uid: Uuid,
    pub keyid: String,
    pub owner: Uuid,
    pub account: Uuid,
    pub access_key: String,
    // expiration as unix epoch
    pub expires_at: i64,
    pub created_at: i64,
}

impl ApiKeyInfo {
    pub fn get_bearer(&self) -> String {
        format!("{}:{}", self.keyid, self.access_key)
    }
}
