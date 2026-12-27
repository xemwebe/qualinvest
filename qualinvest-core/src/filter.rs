//! Implementation of Accounts and an according PostgreSQL handler
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use finql::{datatypes::DataError, postgres::PostgresDB};

use crate::accounts::AccountHandler;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Filter {
    pub name: String,
    pub account_id: i32,
    pub search_string: String,
}

/// Handler for asset depot accounts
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

#[async_trait]
impl FilterHandler for PostgresDB {
    /// Clean database by dropping all tables and than run init
    async fn clean_filters(&self) -> Result<(), sqlx::Error> {
        sqlx::query!("DROP TABLE IF EXISTS filters")
            .execute(&self.pool)
            .await?;
        self.init_filters().await?;
        Ok(())
    }

    /// Set up new table for filter management
    async fn init_filters(&self) -> Result<(), sqlx::Error> {
        sqlx::query!(
            "CREATE TABLE IF NOT EXISTS filters (
                name TEXT NOT NULL,
                account_id INTEGER NOT NULL,
                search_string TEXT NOT NULL,
                FOREIGN KEY(account_id) REFERENCES accounts(id),
                PRIMARY KEY (name, account_id))"
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Insert new filter in database
    async fn insert_filter(&self, filter: &Filter) -> Result<(), DataError> {
        sqlx::query!(
            "INSERT INTO filters (name, account_id, search_string) VALUES ($1, $2, $3)",
            filter.name,
            filter.account_id,
            filter.search_string,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Update an existing filter name and/or broker
    async fn update_filter(&self, filter: &Filter) -> Result<(), DataError> {
        sqlx::query!(
            "UPDATE filters SET
                search_string=$1
            WHERE name=$2 AND account_id=$3",
            filter.search_string,
            filter.name,
            filter.account_id,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Remove filter from database
    async fn delete_filter(&self, name: &str, account_id: i32) -> Result<(), DataError> {
        sqlx::query!(
            "DELETE FROM filters WHERE name=$1 and account_id=$2",
            name,
            account_id
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Get ID of given filter
    async fn get_filters_by_account(&self, account_id: i32) -> Result<Vec<Filter>, DataError> {
        let mut filters = Vec::new();
        for row in sqlx::query!(
            "SELECT name, account_id, search_string FROM filters where account_id=$1",
            account_id,
        )
        .fetch_all(&self.pool)
        .await?
        {
            filters.push(Filter {
                name: row.name,
                account_id: row.account_id,
                search_string: row.search_string,
            });
        }
        Ok(filters)
    }
}
