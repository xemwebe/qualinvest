use cfg_if::cfg_if;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub struct User {
    pub id: i32,
    pub name: String,
    pub is_admin: bool,
    #[cfg(feature = "ssr")]
    auth_hash: String,
}

cfg_if! {
    if #[cfg(feature = "ssr")] {
        use axum_login::{AuthUser, AuthnBackend, UserId};
        use async_trait::async_trait;
        use log::debug;
        use qualinvest_core::DbType;
        use std::sync::Arc;

        #[derive(Debug, Clone, Serialize, Deserialize)]
        pub struct Credentials {
            pub username: String,
            pub password: String,
        }

        impl std::fmt::Debug for User {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct("User")
                    .field("id", &self.id)
                    .field("name", &self.name)
                    .field("is_admin", &self.is_admin)
                    .field("password", &"[redacted]")
                    .finish()
            }
        }

        impl AuthUser for User {
            type Id = i32;

            fn id(&self) -> Self::Id {
                self.id
            }

            fn session_auth_hash(&self) -> &[u8] {
                self.auth_hash.as_bytes()
            }
        }

        #[derive(Debug, thiserror::Error)]
        pub enum Error {
            #[error(transparent)]
            Sqlx(#[from] sqlx::Error),

            #[error("unknown server error")]
            ServerError,

        }

        #[derive(Clone)]
        pub struct PostgresBackend {
            db: sqlx::PgPool,
        }

        impl PostgresBackend {
            pub fn new(db: sqlx::PgPool
            ) -> Self {
                Self { db
                }
            }
        }

        fn user_from_row(
            id: i32,
            name: String,
            display: String,
            is_admin: bool,
            salt_hash: String,
        ) -> User {
            User {
                id,
                name: if display.is_empty() { name } else { display },
                is_admin,
                auth_hash: salt_hash,
            }
        }

        impl AuthnBackend for PostgresBackend {
            type User = User;
            type Credentials = Credentials;
            type Error = Error;

            async fn authenticate(
                &self,
                creds: Self::Credentials,
            ) -> Result<Option<Self::User>, Self::Error> {
                debug!("Authenticating user: {}", creds.username);
                let row = sqlx::query!(
                    "SELECT id, name, display, is_admin, salt_hash FROM users WHERE name = $1 AND
                        salt_hash = crypt($2, salt_hash)",
                    creds.username,
                    creds.password,
                )
                .fetch_one(&self.db)
                .await?;

                Ok(Some(user_from_row(row.id, row.name, row.display, row.is_admin, row.salt_hash)))

            }

            async fn get_user(&self, user_id: &UserId<Self>) -> Result<Option<Self::User>, Self::Error> {
                let row = sqlx::query!(
                    "SELECT id, name, display, is_admin, salt_hash FROM users WHERE id = $1",
                    user_id,
                )
                .fetch_one(&self.db)
                .await?;

                Ok(Some(user_from_row(row.id, row.name, row.display, row.is_admin, row.salt_hash)))
            }
        }

        /// Authentication backend for SQLite databases. Password hashes are
        /// bcrypt hashes, verified with the `bcrypt` crate (SQLite has no
        /// equivalent to postgres' `crypt()` function).
        #[derive(Clone)]
        pub struct SqliteBackend {
            db: sqlx::SqlitePool,
        }

        impl SqliteBackend {
            pub fn new(db: sqlx::SqlitePool) -> Self {
                Self { db }
            }
        }

        impl SqliteBackend {
            async fn fetch_user_row_by_name(
                &self,
                name: &str,
            ) -> Result<Option<(i32, String, String, bool, String)>, sqlx::Error> {
                use sqlx::Row;

                let row = sqlx::query(
                    "SELECT id, name, display, is_admin, salt_hash FROM users WHERE name = ?1",
                )
                .bind(name)
                .fetch_optional(&self.db)
                .await?;
                match row {
                    Some(row) => Ok(Some((
                        row.try_get::<i32, _>("id")?,
                        row.try_get::<String, _>("name")?,
                        // `display` may be NULL in the database
                        row.try_get::<Option<String>, _>("display")?.unwrap_or_default(),
                        row.try_get::<bool, _>("is_admin")?,
                        row.try_get::<String, _>("salt_hash")?,
                    ))),
                    None => Ok(None),
                }
            }

            async fn fetch_user_row_by_id(
                &self,
                id: i32,
            ) -> Result<Option<(i32, String, String, bool, String)>, sqlx::Error> {
                use sqlx::Row;

                let row = sqlx::query(
                    "SELECT id, name, display, is_admin, salt_hash FROM users WHERE id = ?1",
                )
                .bind(id)
                .fetch_optional(&self.db)
                .await?;
                match row {
                    Some(row) => Ok(Some((
                        row.try_get::<i32, _>("id")?,
                        row.try_get::<String, _>("name")?,
                        // `display` may be NULL in the database
                        row.try_get::<Option<String>, _>("display")?.unwrap_or_default(),
                        row.try_get::<bool, _>("is_admin")?,
                        row.try_get::<String, _>("salt_hash")?,
                    ))),
                    None => Ok(None),
                }
            }
        }

        impl AuthnBackend for SqliteBackend {
            type User = User;
            type Credentials = Credentials;
            type Error = Error;

            async fn authenticate(
                &self,
                creds: Self::Credentials,
            ) -> Result<Option<Self::User>, Self::Error> {
                debug!("Authenticating user: {}", creds.username);
                let Some((id, name, display, is_admin, salt_hash)) =
                    self.fetch_user_row_by_name(&creds.username).await?
                else {
                    return Ok(None);
                };
                match bcrypt::verify(&creds.password, &salt_hash) {
                    Ok(true) => Ok(Some(user_from_row(id, name, display, is_admin, salt_hash))),
                    _ => Ok(None),
                }
            }

            async fn get_user(&self, user_id: &UserId<Self>) -> Result<Option<Self::User>, Self::Error> {
                let Some((id, name, display, is_admin, salt_hash)) =
                    self.fetch_user_row_by_id(*user_id).await?
                else {
                    return Ok(None);
                };
                Ok(Some(user_from_row(id, name, display, is_admin, salt_hash)))
            }
        }

        /// Authentication backend that dispatches to the backend matching the
        /// configured database type. The backend specific code is hidden behind
        /// the small dispatcher trait [`DynAuthn`], such that no backend specific
        /// code is needed at the call sites.
        #[derive(Clone)]
        pub struct DatabaseBackend {
            backend: Arc<dyn DynAuthn>,
        }

        #[async_trait]
        trait DynAuthn: Send + Sync {
            async fn authenticate_dyn(&self, creds: Credentials) -> Result<Option<User>, Error>;
            async fn get_user_dyn(&self, user_id: i32) -> Result<Option<User>, Error>;
        }

        #[async_trait]
        impl<T> DynAuthn for T
        where
            T: AuthnBackend<User = User, Credentials = Credentials, Error = Error> + Send + Sync,
        {
            async fn authenticate_dyn(
                &self,
                creds: Credentials,
            ) -> Result<Option<User>, Error> {
                AuthnBackend::authenticate(self, creds).await
            }

            async fn get_user_dyn(&self, user_id: i32) -> Result<Option<User>, Error> {
                AuthnBackend::get_user(self, &user_id).await
            }
        }

        impl DatabaseBackend {
            pub fn new(db: &qualinvest_core::database::Database) -> Self {
                let backend: Arc<dyn DynAuthn> = match db.db_type() {
                    DbType::Postgres => Arc::new(PostgresBackend::new(
                        db.pg_pool().expect("postgres pool for authentication"),
                    )),
                    DbType::Sqlite => Arc::new(SqliteBackend::new(
                        db.sqlite_pool().expect("sqlite pool for authentication"),
                    )),
                };
                Self { backend }
            }
        }

        impl std::fmt::Debug for DatabaseBackend {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct("DatabaseBackend").finish()
            }
        }

        impl AuthnBackend for DatabaseBackend {
            type User = User;
            type Credentials = Credentials;
            type Error = Error;

            async fn authenticate(
                &self,
                creds: Self::Credentials,
            ) -> Result<Option<Self::User>, Self::Error> {
                self.backend.authenticate_dyn(creds).await
            }

            async fn get_user(&self, user_id: &UserId<Self>) -> Result<Option<Self::User>, Self::Error> {
                self.backend.get_user_dyn(*user_id).await
            }
        }
    } else {

        impl std::fmt::Debug for User {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct("User")
                    .field("id", &self.id)
                    .field("name", &self.name)
                    .field("is_admin", &self.is_admin)
                    .finish()
            }
        }
    }
}
