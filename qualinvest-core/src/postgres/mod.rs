//! PostgreSQL specific implementations of the database handler traits
//!
//! This module contains the implementations of the qualinvest database
//! handler traits ([`crate::accounts::AccountHandler`],
//! [`crate::filter::FilterHandler`] and [`crate::user::UserHandler`]) for
//! the PostgreSQL backend [`finql::postgres::PostgresDB`].
mod accounts;
mod filter;
mod user;

use async_trait::async_trait;

use finql::postgres::PostgresDB;

use crate::database::DatabaseHandler;

#[async_trait]
impl DatabaseHandler for PostgresDB {
    async fn clean(&self) -> Result<(), sqlx::Error> {
        PostgresDB::clean(self).await
    }
}
