//! Definition of transaction filters and the according handler trait
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use finql::datatypes::DataError;

use crate::accounts::AccountHandler;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Filter {
    pub name: String,
    pub account_id: i32,
    pub search_string: String,
}

/// Handler for transaction filters
#[async_trait]
pub trait FilterHandler: AccountHandler {
    /// Clean database by dropping filter table and than run init
    async fn clean_filters(&self) -> Result<(), sqlx::Error>;

    /// Set up new table for filter management
    async fn init_filters(&self) -> Result<(), sqlx::Error>;

    /// Insert new filter in database, if it not yet exist
    async fn insert_filter(&self, filter: &Filter) -> Result<(), DataError>;

    /// Update an existing filter name and/or broker
    async fn update_filter(&self, filter: &Filter) -> Result<(), DataError>;

    /// Remove filter from database
    /// Fails if it does not exist or is referenced by other tables.
    async fn delete_filter(&self, name: &str, account_id: i32) -> Result<(), DataError>;

    /// Get list of filters for a given account Id
    async fn get_filters_by_account(&self, account_id: i32) -> Result<Vec<Filter>, DataError>;
}
