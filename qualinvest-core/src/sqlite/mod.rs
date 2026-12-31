//! SQLite specific implementations of the database handler traits
//!
//! This module contains the implementations of the qualinvest database
//! handler traits ([`crate::accounts::AccountHandler`],
//! [`crate::filter::FilterHandler`] and [`crate::user::UserHandler`]) for
//! the SQLite backend [`finql::sqlite::SqliteDB`].
mod accounts;
mod filter;
mod user;

use async_trait::async_trait;

use finql::sqlite::SqliteDB;

use crate::database::DatabaseHandler;

#[async_trait]
impl DatabaseHandler for SqliteDB {
    async fn clean(&self) -> Result<(), sqlx::Error> {
        SqliteDB::clean(self).await
    }
}
