//! Implementation of user management and an according SQLite handler
use async_trait::async_trait;
use sqlx::Row;

use finql::datatypes::DataError;
use finql::sqlite::SqliteDB;

use crate::accounts::Account;
use crate::user::{User, UserHandler};

/// Map a row of the users table to a `User` object
fn user_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<User, sqlx::Error> {
    let id: i32 = row.try_get("id")?;
    let name: String = row.try_get("name")?;
    let display: Option<String> = row.try_get("display")?;
    let is_admin: bool = row.try_get("is_admin")?;
    Ok(User {
        id: Some(id),
        name,
        // An empty display name is treated like no display name
        display: display.filter(|display| !display.is_empty()),
        is_admin,
    })
}

#[async_trait]
impl UserHandler for SqliteDB {
    /// Clean database by dropping all tables related to user management and run init_users
    async fn clean_users(&self) -> Result<(), DataError> {
        sqlx::query("DROP TABLE IF EXISTS account_rights")
            .execute(&self.pool)
            .await?;
        self.init_users().await?;
        sqlx::query("DROP TABLE IF EXISTS users")
            .execute(&self.pool)
            .await?;
        self.init_users().await?;
        Ok(())
    }

    /// Set up new tables for user management
    async fn init_users(&self) -> Result<(), DataError> {
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS users (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            display TEXT,
            salt_hash TEXT NOT NULL,
            is_admin INTEGER NOT NULL DEFAULT 0,
            UNIQUE (name))",
        )
        .execute(&self.pool)
        .await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS account_rights (
            id INTEGER PRIMARY KEY,
            user_id INTEGER NOT NULL,
            account_id INTEGER NOT NULL,
            FOREIGN KEY(user_id) REFERENCES users(id),
            FOREIGN KEY(account_id) REFERENCES accounts(id))",
        )
        .execute(&self.pool)
        .await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS user_settings (
                id INTEGER PRIMARY KEY,
                user_id INTEGER UNIQUE,
                settings TEXT,
                FOREIGN KEY(user_id) REFERENCES users(id))",
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Insert new user into database, fails if user with same name already exists
    async fn insert_user(&self, user: &User, password: &str) -> Result<i32, DataError> {
        let salt_hash = bcrypt::hash(password, bcrypt::DEFAULT_COST)
            .map_err(|e| DataError::DataAccessFailure(format!("password hashing failed: {e}")))?;
        let row = sqlx::query(
            "INSERT INTO users (name, display, salt_hash, is_admin)
                VALUES (?1, ?2, ?3, ?4) RETURNING id",
        )
        .bind(&user.name)
        .bind(&user.display)
        .bind(&salt_hash)
        .bind(user.is_admin)
        .fetch_one(&self.pool)
        .await?;
        Ok(row.try_get("id")?)
    }

    /// Get full user information if user name and password are valid
    async fn get_user_by_credentials(&self, name: &str, password: &str) -> Option<User> {
        let row =
            sqlx::query("SELECT id, name, display, is_admin, salt_hash FROM users WHERE name = ?1")
                .bind(name)
                .fetch_one(&self.pool)
                .await
                .ok()?;
        let salt_hash: String = row.try_get("salt_hash").ok()?;
        match bcrypt::verify(password, &salt_hash) {
            Ok(true) => {}
            _ => return None,
        }
        let id: i32 = row.try_get("id").ok()?;
        Some(User {
            id: Some(id),
            name: row.try_get("name").ok()?,
            display: row
                .try_get::<Option<String>, _>("display")
                .ok()?
                .filter(|display| !display.is_empty()),
            is_admin: row.try_get("is_admin").ok()?,
        })
    }

    /// Get full user information for given user id
    async fn get_user_by_id(&self, user_id: i32) -> Option<User> {
        match sqlx::query("SELECT id, name, display, is_admin FROM users WHERE id = ?1")
            .bind(user_id)
            .fetch_one(&self.pool)
            .await
        {
            Err(_) => None,
            Ok(row) => user_from_row(&row).ok(),
        }
    }

    /// Get user id for given name if it exists
    async fn get_user_id(&self, name: &str) -> Option<i32> {
        match sqlx::query("SELECT id FROM users WHERE name = ?1")
            .bind(name)
            .fetch_one(&self.pool)
            .await
        {
            Err(_) => None,
            Ok(row) => row.try_get("id").ok(),
        }
    }

    /// Get user id for given name if user exists and is admin
    async fn get_admin_id(&self, name: &str) -> Option<i32> {
        match sqlx::query("SELECT id FROM users WHERE name = ?1 AND is_admin")
            .bind(name)
            .fetch_one(&self.pool)
            .await
        {
            Err(_) => None,
            Ok(row) => row.try_get("id").ok(),
        }
    }

    /// Get user id if user name and password are valid
    async fn get_user_id_by_credentials(&self, name: &str, password: &str) -> Option<i32> {
        let row = sqlx::query("SELECT id, salt_hash FROM users WHERE name = ?1")
            .bind(name)
            .fetch_one(&self.pool)
            .await
            .ok()?;
        let salt_hash: String = row.try_get("salt_hash").ok()?;
        match bcrypt::verify(password, &salt_hash) {
            Ok(true) => {}
            _ => return None,
        }
        row.try_get("id").ok()
    }

    /// Get list of all users
    async fn get_all_users(&self) -> Vec<User> {
        let rows = sqlx::query("SELECT id, name, display, is_admin FROM users")
            .fetch_all(&self.pool)
            .await;
        let mut users = Vec::new();
        if let Ok(rows) = rows {
            for row in rows {
                if let Ok(user) = user_from_row(&row) {
                    users.push(user);
                }
            }
        }
        users
    }

    /// Update user, but let password unchanged
    async fn update_user(&self, user: &User) -> Result<(), DataError> {
        if user.id.is_none() {
            return Err(DataError::NotFound(
                "not yet stored to database".to_string(),
            ));
        }
        let id = user.id.unwrap();
        sqlx::query("UPDATE users SET name=?2, display=?3, is_admin=?4 WHERE id=?1")
            .bind(id)
            .bind(&user.name)
            .bind(&user.display)
            .bind(user.is_admin)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Update user password
    async fn update_password(&self, user_id: i32, new_password: &str) -> Result<(), DataError> {
        let salt_hash = bcrypt::hash(new_password, bcrypt::DEFAULT_COST)
            .map_err(|e| DataError::DataAccessFailure(format!("password hashing failed: {e}")))?;
        sqlx::query("UPDATE users SET salt_hash=?2 WHERE id=?1")
            .bind(user_id)
            .bind(&salt_hash)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Remove all user information form data base
    async fn delete_user(&self, user_id: i32) -> Result<(), DataError> {
        sqlx::query("DELETE FROM users WHERE id=?1;")
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Give user identified by user_id the right to access account given by account_id
    async fn add_account_right(&self, user_id: i32, account_id: i32) -> Result<i32, DataError> {
        let rows = sqlx::query("SELECT id FROM account_rights WHERE user_id=?1 AND account_id=?2")
            .bind(user_id)
            .bind(account_id)
            .fetch_all(&self.pool)
            .await?;
        if !rows.is_empty() {
            Ok(rows[0].try_get("id")?)
        } else {
            let row = sqlx::query(
                "INSERT INTO account_rights (user_id, account_id) VALUES (?1, ?2) RETURNING id",
            )
            .bind(user_id)
            .bind(account_id)
            .fetch_one(&self.pool)
            .await?;
            Ok(row.try_get("id")?)
        }
    }

    /// Remove right to access account given by account_id from user with id user_id
    async fn remove_account_right(&self, user_id: i32, account_id: i32) -> Result<(), DataError> {
        sqlx::query("DELETE FROM account_rights WHERE user_id=?1 AND account_id=?2")
            .bind(user_id)
            .bind(account_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Remove all access rights to a given account
    async fn remove_all_account_rights(&self, account_id: i32) -> Result<(), DataError> {
        sqlx::query("DELETE FROM account_rights WHERE account_id=?1")
            .bind(account_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Get list of users IDs with access rights to given account
    async fn get_user_ids_for_account(&self, account_id: i32) -> Result<Vec<i32>, DataError> {
        let rows = sqlx::query("SELECT user_id FROM account_rights WHERE account_id=?1")
            .bind(account_id)
            .fetch_all(&self.pool)
            .await?;
        let mut user_ids = Vec::new();
        for row in rows {
            user_ids.push(row.try_get("user_id")?);
        }
        Ok(user_ids)
    }

    /// Get the name of a user with access rights to the account given by
    /// account_id, if such a user exists
    async fn get_account_owner_name(&self, account_id: i32) -> Result<Option<String>, DataError> {
        let row = sqlx::query(
            "SELECT u.name FROM users u, account_rights ar
            WHERE ar.account_id = ?1 AND ar.user_id = u.id LIMIT 1",
        )
        .bind(account_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|r| r.try_get("name")).transpose()?)
    }

    /// Get list of account ids a user as access to
    async fn get_user_accounts(&self, user_id: i32) -> Result<Vec<Account>, DataError> {
        let rows = sqlx::query("SELECT a.id, a.broker, a.account_name FROM accounts a, account_rights r WHERE r.account_id = a.id AND r.user_id=?1")
            .bind(user_id)
            .fetch_all(&self.pool)
            .await?;
        let mut accounts = Vec::new();
        for row in rows {
            accounts.push(Account {
                id: Some(row.try_get("id")?),
                broker: row.try_get("broker")?,
                account_name: row.try_get("account_name")?,
            });
        }
        Ok(accounts)
    }

    /// Remove all ids form ids the user has no access to
    async fn valid_accounts(&self, user_id: i32, ids: &[i32]) -> Result<Vec<i32>, DataError> {
        let user_accounts = self.get_user_accounts(user_id).await?;
        let mut valid_ids = Vec::new();
        for id in ids {
            for account in &user_accounts {
                if account.id.unwrap() == *id {
                    valid_ids.push(*id);
                    continue;
                }
            }
        }
        Ok(valid_ids)
    }

    /// Get the account the transaction given by id belongs to,
    /// if the user given by user_id as the right to access this account
    async fn get_transaction_account_if_valid(
        &self,
        trans_id: i32,
        user_id: i32,
    ) -> Result<Account, DataError> {
        let row = sqlx::query(
            r#"SELECT DISTINCT a.id, a.broker, a.account_name
            FROM
                accounts a,
                account_rights ar,
                account_transactions at,
                users u
            WHERE
                at.account_id = a.id
                AND at.transaction_id = ?1
                AND u.id = ?2
                AND ar.account_id = a.id
                AND (ar.user_id = u.id
                    OR u.is_admin
                    );
            "#,
        )
        .bind(trans_id)
        .bind(user_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(Account {
            id: Some(row.try_get("id")?),
            broker: row.try_get("broker")?,
            account_name: row.try_get("account_name")?,
        })
    }

    /// Remove this transaction and all its dependencies, if it belongs to an account the user has
    /// access rights for
    async fn remove_transaction(&self, trans_id: i32, user_id: i32) -> Result<(), DataError> {
        // Get list of related trades
        let rows = sqlx::query(
            r#"SELECT DISTINCT t.id FROM transactions t, users u, account_rights ar, accounts a, account_transactions at
        WHERE (t.id=?1 OR t.related_trans=?1)
        AND u.id=?2
        AND (u.is_admin
            OR
            (
                ar.user_id = u.id
                AND ar.account_id = a.id
                AND at.account_id = a.id
                AND at.transaction_id = t.id
            )
        );"#,
        )
        .bind(trans_id)
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row.try_get::<i32, _>("id")?);
        }
        for id in ids {
            sqlx::query("DELETE FROM account_transactions WHERE transaction_id=?1")
                .bind(id)
                .execute(&self.pool)
                .await?;
            sqlx::query("DELETE FROM transactions WHERE id=?1")
                .bind(id)
                .execute(&self.pool)
                .await?;
        }
        Ok(())
    }
}
