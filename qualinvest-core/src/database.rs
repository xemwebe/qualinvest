//! Unified database access for the supported database backends
//!
//! The [`Database`] type wraps the backend specific data handlers
//! ([`finql::postgres::PostgresDB`] and [`finql::sqlite::SqliteDB`]) behind a
//! single trait object of type [`DatabaseHandler`], which bundles all database
//! handler traits. This allows the application to be agnostic of the concrete
//! backend, which is selected at runtime from the configuration
//! (see [`crate::DbParams::db_type`]).
use std::ops::Deref;
use std::sync::Arc;

use async_trait::async_trait;
use finql::datatypes::{AssetHandler, DataError, ObjectHandler, QuoteHandler, TransactionHandler};
use finql::postgres::PostgresDB;
use finql::sqlite::SqliteDB;
use serde_json::Value;

use crate::DbType;
use crate::accounts::AccountHandler;
use crate::filter::FilterHandler;
use crate::user::UserHandler;

/// Supertrait bundling all database handler traits
///
/// Implementing this trait for a database backend makes it usable as
/// [`Database`]. `Send` and `Sync` are supertraits, such that
/// `dyn DatabaseHandler` is usable across threads without spelling out
/// additional auto trait bounds.
#[async_trait]
pub trait DatabaseHandler:
    AssetHandler
    + QuoteHandler
    + TransactionHandler
    + ObjectHandler
    + AccountHandler
    + UserHandler
    + FilterHandler
    + Send
    + Sync
{
    /// Clean database by dropping all tables related to financial data
    /// and then run init
    async fn clean(&self) -> Result<(), sqlx::Error>;
}

/// Handle to the database, providing backend agnostic access
///
/// All database handler traits are available through the wrapped trait
/// object, either by deref (e.g. `db.get_asset_by_id(..)`) or by cloning the
/// handler with [`Database::handler`], when an owned handle is needed, e.g.
/// for spawning a task.
#[derive(Clone)]
pub struct Database {
    db: Arc<dyn DatabaseHandler>,
    db_type: DbType,
    pool: Pool,
}

/// Connection pool of the backend, needed for purposes that are not covered
/// by the database handler traits, e.g. the session store
#[derive(Clone)]
enum Pool {
    Postgres(sqlx::PgPool),
    Sqlite(sqlx::SqlitePool),
}

impl Database {
    /// Open a database connection for the given configuration parameters
    pub async fn new(params: &crate::DbParams) -> Result<Self, sqlx::Error> {
        match params.db_type() {
            DbType::Postgres => {
                let db = PostgresDB::new(&params.url).await?;
                let pool = Pool::Postgres(db.pool.clone());
                Ok(Self {
                    db: Arc::new(db),
                    db_type: DbType::Postgres,
                    pool,
                })
            }
            DbType::Sqlite => {
                let db = SqliteDB::new(&params.url).await?;
                let pool = Pool::Sqlite(db.pool.clone());
                Ok(Self {
                    db: Arc::new(db),
                    db_type: DbType::Sqlite,
                    pool,
                })
            }
        }
    }

    /// Type of the wrapped database backend
    pub fn db_type(&self) -> DbType {
        self.db_type
    }

    /// Get a shared handle to the database, implementing all database
    /// handler traits
    pub fn handler(&self) -> Arc<dyn DatabaseHandler> {
        self.db.clone()
    }

    /// Remove all transactions belonging to the given account, including the
    /// related entries in the `account_transactions`, `documents` and
    /// `filters` tables. Returns the number of removed transactions.
    pub async fn delete_account_transactions(&self, account_id: i32) -> Result<u64, DataError> {
        let count = self.delete_transactions_of_account(account_id).await?;
        Ok(count)
    }

    /// The underlying PostgreSQL connection pool, if the backend is PostgreSQL
    pub fn pg_pool(&self) -> Option<sqlx::PgPool> {
        match &self.pool {
            Pool::Postgres(pool) => Some(pool.clone()),
            Pool::Sqlite(_) => None,
        }
    }

    /// The underlying SQLite connection pool, if the backend is SQLite
    pub fn sqlite_pool(&self) -> Option<sqlx::SqlitePool> {
        match &self.pool {
            Pool::Sqlite(pool) => Some(pool.clone()),
            Pool::Postgres(_) => None,
        }
    }
}

impl Deref for Database {
    type Target = dyn DatabaseHandler;

    fn deref(&self) -> &Self::Target {
        &*self.db
    }
}

/// Generic object access on the concrete [`Database`] handle
///
/// The generic methods of [`ObjectHandler`] are not dyn compatible and
/// therefore not available through `dyn DatabaseHandler`. By implementing
/// [`ObjectHandler`] for the sized [`Database`] handle, they become available
/// here, delegating to the JSON based methods of the wrapped handler.
#[async_trait]
impl ObjectHandler for Database {
    async fn store_object_json(&self, id: &str, object_json: Value) -> Result<(), DataError> {
        self.db.store_object_json(id, object_json).await
    }

    async fn update_object_json(&self, id: &str, object_json: Value) -> Result<(), DataError> {
        self.db.update_object_json(id, object_json).await
    }

    async fn get_object_json(&self, id: &str) -> Result<Value, DataError> {
        self.db.get_object_json(id).await
    }
}
