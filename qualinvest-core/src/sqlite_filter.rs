//! Implementation of transaction filters and an according SQLite handler
use async_trait::async_trait;
use sqlx::Row;

use finql::datatypes::DataError;
use finql::sqlite::SqliteDB;

use crate::filter::{Filter, FilterHandler};

#[async_trait]
impl FilterHandler for SqliteDB {
    /// Clean database by dropping all tables and than run init
    async fn clean_filters(&self) -> Result<(), sqlx::Error> {
        sqlx::query("DROP TABLE IF EXISTS filters")
            .execute(&self.pool)
            .await?;
        self.init_filters().await?;
        Ok(())
    }

    /// Set up new table for filter management
    async fn init_filters(&self) -> Result<(), sqlx::Error> {
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS filters (
                name TEXT NOT NULL,
                account_id INTEGER NOT NULL,
                search_string TEXT NOT NULL,
                FOREIGN KEY(account_id) REFERENCES accounts(id),
                PRIMARY KEY (name, account_id))",
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Insert new filter in database
    async fn insert_filter(&self, filter: &Filter) -> Result<(), DataError> {
        sqlx::query("INSERT INTO filters (name, account_id, search_string) VALUES (?1, ?2, ?3)")
            .bind(&filter.name)
            .bind(filter.account_id)
            .bind(&filter.search_string)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Update an existing filter name and/or broker
    async fn update_filter(&self, filter: &Filter) -> Result<(), DataError> {
        sqlx::query(
            "UPDATE filters SET
                search_string=?1
            WHERE name=?2 AND account_id=?3",
        )
        .bind(&filter.search_string)
        .bind(&filter.name)
        .bind(filter.account_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Remove filter from database
    async fn delete_filter(&self, name: &str, account_id: i32) -> Result<(), DataError> {
        sqlx::query("DELETE FROM filters WHERE name=?1 and account_id=?2")
            .bind(name)
            .bind(account_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Get ID of given filter
    async fn get_filters_by_account(&self, account_id: i32) -> Result<Vec<Filter>, DataError> {
        let mut filters = Vec::new();
        for row in
            sqlx::query("SELECT name, account_id, search_string FROM filters where account_id=?1")
                .bind(account_id)
                .fetch_all(&self.pool)
                .await?
        {
            filters.push(Filter {
                name: row.try_get("name")?,
                account_id: row.try_get("account_id")?,
                search_string: row.try_get("search_string")?,
            });
        }
        Ok(filters)
    }
}
