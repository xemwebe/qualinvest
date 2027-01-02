//! Implementation of Accounts and an according SQLite handler
use async_trait::async_trait;
use sqlx::Row;
use time::Date;

use finql::{
    datatypes::{Currency, CurrencyISOCode, DataError, Transaction},
    postgres::transaction_handler::RawTransaction,
    sqlite::{SqliteDB, date_from_sql, date_to_sql},
};

use crate::accounts::{Account, AccountHandler, TransactionView};
use crate::filter::FilterHandler;
use crate::user::UserHandler;

/// Map a row of the accounts table to an `Account` object
fn account_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<Account, sqlx::Error> {
    Ok(Account {
        id: Some(row.try_get("id")?),
        broker: row.try_get("broker")?,
        account_name: row.try_get("account_name")?,
    })
}

/// Map a row of the joint transactions/currencies query to a `Transaction` object
fn transaction_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<Transaction, DataError> {
    let id: i32 = row.try_get("id")?;
    let trans_type: String = row.try_get("trans_type")?;
    let asset: Option<i32> = row.try_get("asset_id")?;
    let cash_amount: f64 = row.try_get("cash_amount")?;
    let cash_currency_id: i32 = row.try_get("cash_currency_id")?;
    let cash_date: String = row.try_get("cash_date")?;
    let related_trans: Option<i32> = row.try_get("related_trans")?;
    let position: Option<f64> = row.try_get("position")?;
    let note: Option<String> = row.try_get("note")?;
    let iso_code: String = row.try_get("iso_code")?;
    let rounding_digits: i32 = row.try_get("rounding_digits")?;

    let currency_isocode = CurrencyISOCode::new(&iso_code)?;
    let transaction = RawTransaction {
        id: Some(id),
        trans_type,
        asset,
        cash_amount,
        cash_currency: Currency::new(
            Some(cash_currency_id),
            currency_isocode,
            Some(rounding_digits),
        ),
        cash_date: date_from_sql(&cash_date)?,
        related_trans,
        position,
        note,
    };
    transaction.to_transaction()
}

/// Map a row of the transaction view query to a `TransactionView` object
fn transaction_view_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<TransactionView, DataError> {
    let id: i32 = row.try_get("id")?;
    let group_id: Option<i32> = row.try_get("group_id")?;
    let asset_id: Option<i32> = row.try_get("asset_id")?;
    let stock_name: Option<String> = row.try_get("stock_name")?;
    let currency_name: Option<String> = row.try_get("currency_name")?;
    let position: Option<f64> = row.try_get("position")?;
    let trans_type: String = row.try_get("trans_type")?;
    let cash_amount: f64 = row.try_get("cash_amount")?;
    let cash_date: String = row.try_get("cash_date")?;
    let note: Option<String> = row.try_get("note")?;
    let account_id: i32 = row.try_get("account_id")?;
    let iso_code: String = row.try_get("iso_code")?;

    let currency_isocode = CurrencyISOCode::new(&iso_code)?;
    let asset_name = if let Some(name) = stock_name {
        Some(name)
    } else {
        currency_name
    };
    Ok(TransactionView {
        id,
        asset_name,
        group_id,
        asset_id,
        position,
        trans_type,
        cash_amount,
        cash_currency: currency_isocode.to_string(),
        cash_date: format!("{}", date_from_sql(&cash_date)?),
        note,
        account_id,
    })
}

#[async_trait]
impl AccountHandler for SqliteDB {
    /// Clean database by dropping all tables and than run init
    async fn clean_accounts(&self) -> Result<(), sqlx::Error> {
        sqlx::query("DROP TABLE IF EXISTS account_transactions")
            .execute(&self.pool)
            .await?;
        sqlx::query("DROP TABLE IF EXISTS accounts")
            .execute(&self.pool)
            .await?;
        sqlx::query("DROP TABLE IF EXISTS pdf_files")
            .execute(&self.pool)
            .await?;
        sqlx::query("DROP TABLE IF EXISTS documents")
            .execute(&self.pool)
            .await?;
        sqlx::query("DROP TABLE IF EXISTS users")
            .execute(&self.pool)
            .await?;
        self.init_accounts().await?;
        Ok(())
    }

    /// Set up new table for account management
    async fn init_accounts(&self) -> Result<(), sqlx::Error> {
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS users (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                display TEXT NOT NULL,
                salt_hash TEXT NOT NULL,
                is_admin INTEGER NOT NULL DEFAULT 0,
                UNIQUE (name))",
        )
        .execute(&self.pool)
        .await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS accounts (
                id INTEGER PRIMARY KEY,
                broker TEXT NOT NULL,
                account_name TEXT NOT NULL,
                UNIQUE (broker, account_name))",
        )
        .execute(&self.pool)
        .await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS account_transactions (
                id INTEGER PRIMARY KEY,
                account_id INTEGER NOT NULL,
                transaction_id INTEGER NOT NULL,
                FOREIGN KEY(account_id) REFERENCES accounts(id),
                FOREIGN KEY(transaction_id) REFERENCES transactions(id))",
        )
        .execute(&self.pool)
        .await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS documents (
                id INTEGER PRIMARY KEY,
                transaction_id INTEGER NOT NULL,
                hash TEXT NOT NULL,
                path TEXT NOT NULL,
                FOREIGN KEY(transaction_id) REFERENCES transactions(id))",
        )
        .execute(&self.pool)
        .await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS pdf_files (
                id INTEGER NOT NULL,
                pdf BLOB NOT NULL,
                FOREIGN KEY (id) REFERENCES documents(id))",
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Insert new account info in database
    async fn insert_account_if_new(&self, account: &Account) -> Result<i32, DataError> {
        let id = self.get_account_id(account).await;
        match id {
            Ok(id) => Ok(id),
            _ => {
                let row = sqlx::query(
                    "INSERT INTO accounts (broker, account_name) VALUES (?1, ?2) RETURNING id",
                )
                .bind(&account.broker)
                .bind(&account.account_name)
                .fetch_one(&self.pool)
                .await?;
                Ok(row.try_get("id")?)
            }
        }
    }

    /// Update an existing accounts name and/or broker
    async fn update_account(&self, account: &Account) -> Result<(), DataError> {
        if let Some(id) = account.id {
            sqlx::query(
                "UPDATE accounts SET
                    account_name=?1,
                    broker=?2
                WHERE id=(?3)",
            )
            .bind(&account.account_name)
            .bind(&account.broker)
            .bind(id)
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    /// Remove account from database, including all its transactions (with
    /// related documents), all filters and all user access rights of that
    /// account
    async fn delete_account(&self, account_id: i32) -> Result<(), DataError> {
        self.delete_transactions_of_account(account_id).await?;
        self.delete_filters_of_account(account_id).await?;
        self.remove_all_account_rights(account_id).await?;
        sqlx::query("DELETE FROM accounts WHERE id=(?1)")
            .bind(account_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Get ID of given account
    async fn get_account_id(&self, account: &Account) -> Result<i32, DataError> {
        let row = sqlx::query("SELECT id FROM accounts where broker=?1 AND account_name=?2")
            .bind(&account.broker)
            .bind(&account.account_name)
            .fetch_one(&self.pool)
            .await?;
        Ok(row.try_get("id")?)
    }

    async fn get_all_account_ids(&self) -> Result<Vec<i32>, DataError> {
        let rows = sqlx::query("SELECT id FROM accounts")
            .fetch_all(&self.pool)
            .await?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row.try_get("id")?);
        }
        Ok(ids)
    }

    async fn get_all_accounts(&self) -> Vec<Account> {
        let rows = sqlx::query("SELECT id, broker, account_name FROM accounts")
            .fetch_all(&self.pool)
            .await;
        let mut accounts = Vec::new();
        if let Ok(rows) = rows {
            for row in rows {
                if let Ok(account) = account_from_row(&row) {
                    accounts.push(account);
                }
            }
        }
        accounts
    }

    /// Insert transaction to account relation
    async fn add_transaction_to_account(
        &self,
        account: i32,
        transaction: i32,
    ) -> Result<(), DataError> {
        sqlx::query(
            "INSERT INTO account_transactions (account_id, transaction_id) VALUES (?1, ?2)",
        )
        .bind(account)
        .bind(transaction)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Remove transaction from all accounts
    async fn remove_transaction_from_accounts(&self, transaction: i32) -> Result<(), DataError> {
        sqlx::query("DELETE FROM account_transactions WHERE transaction_id = ?1")
            .bind(transaction)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Remove references to the given transaction stored in the
    /// `related_trans` column of other transactions
    async fn remove_references_to_transaction(&self, transaction_id: i32) -> Result<(), DataError> {
        sqlx::query("UPDATE transactions SET related_trans = NULL WHERE related_trans = ?1")
            .bind(transaction_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Insert document information for successfully parsed documents
    async fn lookup_hash(&self, hash: &str) -> Result<(Vec<i32>, String), DataError> {
        let mut trans_ids = Vec::new();
        let mut path = "".to_string();
        for row in sqlx::query("SELECT transaction_id, path FROM documents WHERE hash=?1")
            .bind(hash)
            .fetch_all(&self.pool)
            .await?
        {
            trans_ids.push(row.try_get("transaction_id")?);
            path = row.try_get("path")?;
        }
        Ok((trans_ids, path))
    }

    /// Insert document information for successfully parsed documents
    async fn insert_doc(
        &self,
        transaction_ids: &[i32],
        hash: &str,
        path: &str,
    ) -> Result<Vec<i32>, DataError> {
        let mut doc_ids = Vec::new();
        for trans_id in transaction_ids {
            let row = sqlx::query(
                "INSERT INTO documents (transaction_id, hash, path) VALUES (?1, ?2, ?3) RETURNING id",
            )
            .bind(*trans_id)
            .bind(hash)
            .bind(path)
            .fetch_one(&self.pool)
            .await?;
            doc_ids.push(row.try_get("id")?);
        }
        Ok(doc_ids)
    }

    /// Delete document information for specific transaction id
    async fn delete_doc(&self, transaction_id: i32) -> Result<(), DataError> {
        sqlx::query("DELETE FROM documents WHERE transaction_id=?1;")
            .bind(transaction_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Get id of account a transaction belongs to
    async fn get_transactions_account_id(&self, transaction_id: i32) -> Result<i32, DataError> {
        let row =
            sqlx::query("SELECT account_id FROM account_transactions WHERE transaction_id = ?1")
                .bind(transaction_id)
                .fetch_one(&self.pool)
                .await?;
        Ok(row.try_get("account_id")?)
    }

    /// Get transactions filtered by account id
    async fn get_all_transactions_with_account(
        &self,
        account_id: i32,
    ) -> Result<Vec<Transaction>, DataError> {
        let mut transactions = Vec::new();
        for row in sqlx::query(
            "SELECT
                    t.id,
                    t.trans_type,
                    t.asset_id,
                    t.cash_amount,
                    t.cash_currency_id,
                    t.cash_date,
                    t.related_trans,
                    t.position,
                    t.note,
                    c.iso_code,
                    c.rounding_digits
                FROM
                    transactions t,
                    account_transactions a,
                    currencies c
                WHERE
                    a.account_id = ?1
                    AND a.transaction_id = t.id
                    AND c.id = t.cash_currency_id
                ORDER BY
                    t.cash_date",
        )
        .bind(account_id)
        .fetch_all(&self.pool)
        .await?
        {
            transactions.push(transaction_from_row(&row)?);
        }
        Ok(transactions)
    }

    /// Get transactions filtered by account id before time
    async fn get_all_transactions_with_account_before(
        &self,
        account_id: i32,
        time: Date,
    ) -> Result<Vec<Transaction>, DataError> {
        let mut transactions = Vec::new();
        for row in sqlx::query(
            "SELECT
                    t.id,
                    t.trans_type,
                    t.asset_id,
                    t.cash_amount,
                    t.cash_currency_id,
                    t.cash_date,
                    t.related_trans,
                    t.position,
                    t.note,
                    c.iso_code,
                    c.rounding_digits
                FROM
                    transactions t,
                    account_transactions a,
                    currencies c
                WHERE
                    a.account_id = ?1
                    AND a.transaction_id = t.id
                    AND t.cash_date < ?2
                    AND c.id = t.cash_currency_id",
        )
        .bind(account_id)
        .bind(date_to_sql(time))
        .fetch_all(&self.pool)
        .await?
        {
            transactions.push(transaction_from_row(&row)?);
        }
        Ok(transactions)
    }

    /// Get transactions filtered by account id in time range
    async fn get_all_transactions_with_account_in_range(
        &self,
        account_id: i32,
        start: Date,
        end: Date,
    ) -> Result<Vec<Transaction>, DataError> {
        let mut transactions = Vec::new();
        for row in sqlx::query(
            "SELECT
                    t.id,
                    t.trans_type,
                    t.asset_id,
                    t.cash_amount,
                    t.cash_currency_id,
                    t.cash_date,
                    t.related_trans,
                    t.position,
                    t.note,
                    c.iso_code,
                    c.rounding_digits
                FROM
                    transactions t,
                    account_transactions a,
                    currencies c
                WHERE
                    a.account_id = ?1
                    AND a.transaction_id = t.id
                    AND t.cash_date BETWEEN ?2 AND ?3
                    AND c.id = t.cash_currency_id",
        )
        .bind(account_id)
        .bind(date_to_sql(start))
        .bind(date_to_sql(end))
        .fetch_all(&self.pool)
        .await?
        {
            transactions.push(transaction_from_row(&row)?);
        }
        Ok(transactions)
    }

    /// Get transactions filtered by account id in time range of specific transaction type
    async fn get_all_transactions_with_account_in_range_of_type(
        &self,
        account_id: i32,
        start: Date,
        end: Date,
        trans_type: &str,
    ) -> Result<Vec<Transaction>, DataError> {
        let mut transactions = Vec::new();
        for row in sqlx::query(
            "SELECT
                    t.id,
                    t.trans_type,
                    t.asset_id,
                    t.cash_amount,
                    t.cash_currency_id,
                    t.cash_date,
                    t.related_trans,
                    t.position,
                    t.note,
                    c.iso_code,
                    c.rounding_digits
                FROM
                    transactions t,
                    account_transactions a,
                    currencies c
                WHERE
                    a.account_id = ?1
                    AND a.transaction_id = t.id
                    AND t.cash_date BETWEEN ?2 AND ?3
                    AND c.id = t.cash_currency_id
                    AND t.trans_type = ?4",
        )
        .bind(account_id)
        .bind(date_to_sql(start))
        .bind(date_to_sql(end))
        .bind(trans_type)
        .fetch_all(&self.pool)
        .await?
        {
            transactions.push(transaction_from_row(&row)?);
        }
        Ok(transactions)
    }

    /// Get transactions filtered by a list of account ids
    async fn get_all_transactions_with_accounts(
        &self,
        accounts: &[i32],
    ) -> Result<Vec<Transaction>, DataError> {
        let mut transactions = Vec::new();
        for i in accounts {
            transactions.extend(self.get_all_transactions_with_account(*i).await?);
        }
        Ok(transactions)
    }

    /// Get transactions filtered by a list of account ids and cash dates before time
    async fn get_transactions_before_time(
        &self,
        accounts: &[i32],
        time: Date,
    ) -> Result<Vec<Transaction>, DataError> {
        let mut transactions = Vec::new();
        for i in accounts {
            transactions.extend(
                self.get_all_transactions_with_account_before(*i, time)
                    .await?,
            );
        }
        Ok(transactions)
    }

    /// Get transactions filtered by a list of account ids and cash dates in time range
    async fn get_transactions_in_range(
        &self,
        accounts: &[i32],
        start: Date,
        end: Date,
    ) -> Result<Vec<Transaction>, DataError> {
        let mut transactions = Vec::new();
        for i in accounts {
            transactions.extend(
                self.get_all_transactions_with_account_in_range(*i, start, end)
                    .await?,
            );
        }
        Ok(transactions)
    }

    /// Get transactions view by accounts
    async fn get_transaction_view_for_accounts(
        &self,
        accounts: &[i32],
    ) -> Result<Vec<TransactionView>, DataError> {
        if accounts.is_empty() {
            return Err(DataError::DataAccessFailure(
                "transaction view requires account list".to_string(),
            ));
        }
        let placeholder_list = (1..=accounts.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let sql_string = format!(
            r#"SELECT
            t.id
            ,(CASE WHEN t.related_trans IS null THEN t.id
                ELSE t.related_trans
                END) AS group_id
            , a.id AS asset_id
            , s.name AS stock_name
            , cn.iso_code AS currency_name
            , t.position
            , t.trans_type
            , t.cash_amount
            , t.cash_currency_id
            , t.cash_date
            , t.note
            , at.account_id
            , c.iso_code
            , c.rounding_digits
        FROM
            currencies c,
            transactions t
            LEFT JOIN assets a ON a.id = t.asset_id
            LEFT JOIN stocks s ON s.id = t.asset_id
            LEFT JOIN currencies cn ON cn.id = t.asset_id
            JOIN account_transactions at ON at.transaction_id = t.id
        WHERE
            c.id = t.cash_currency_id
            AND at.account_id IN ({placeholder_list})
            ORDER BY t.cash_date DESC, group_id, t.id"#
        );
        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql_string));
        for account_id in accounts {
            query = query.bind(*account_id);
        }
        let mut transactions = Vec::new();
        for row in query.fetch_all(&self.pool).await? {
            transactions.push(transaction_view_from_row(&row)?);
        }
        Ok(transactions)
    }

    /// Get transactions view for list of account ids that are related to a given asset
    async fn get_transaction_view_for_accounts_and_asset(
        &self,
        accounts: &[i32],
        asset_id: i32,
    ) -> Result<Vec<TransactionView>, DataError> {
        if accounts.is_empty() {
            return Err(DataError::DataAccessFailure(
                "transaction view requires account list".to_string(),
            ));
        }
        let placeholder_list = (2..=accounts.len() + 1)
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let sql_string = format!(
            r#"SELECT
            t.id
            ,(CASE WHEN t.related_trans IS null THEN t.id
                ELSE t.related_trans
                END) AS group_id
            , a.id AS asset_id
            , s.name AS stock_name
            , cn.iso_code AS currency_name
            , t.position
            , t.trans_type
            , t.cash_amount
            , t.cash_currency_id
            , t.cash_date
            , t.note
            , at.account_id
            , c.iso_code
            , c.rounding_digits
        FROM
            currencies c,
            transactions t
            LEFT JOIN assets a ON a.id = t.asset_id
            LEFT JOIN stocks s ON s.id = t.asset_id
            LEFT JOIN currencies cn ON cn.id = t.asset_id
            JOIN account_transactions at ON at.transaction_id = t.id
        WHERE
            a.id = ?1
            AND c.id = t.cash_currency_id
            AND at.account_id IN ({placeholder_list})
        ORDER BY t.cash_date desc, group_id, t.id"#
        );
        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql_string));
        query = query.bind(asset_id);
        for account_id in accounts {
            query = query.bind(*account_id);
        }
        let mut transactions = Vec::new();
        for row in query.fetch_all(&self.pool).await? {
            transactions.push(transaction_view_from_row(&row)?);
        }
        Ok(transactions)
    }

    /// Change the account a transaction identified by id belongs to
    async fn change_transaction_account(
        &self,
        transaction_id: i32,
        old_account_id: i32,
        new_account_id: i32,
    ) -> Result<(), DataError> {
        sqlx::query(
            "UPDATE account_transactions SET account_id=?3 WHERE transaction_id=?1 AND account_id=?2",
        )
        .bind(transaction_id)
        .bind(old_account_id)
        .bind(new_account_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
