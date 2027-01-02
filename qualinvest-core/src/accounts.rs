//! Definition of accounts and the according handler trait
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use time::Date;

use finql::datatypes::{DataError, DataItem, Transaction, TransactionHandler};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: Option<i32>,
    pub broker: String,
    pub account_name: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TransactionView {
    pub id: i32,
    pub group_id: Option<i32>,
    pub asset_id: Option<i32>,
    pub asset_name: Option<String>,
    pub position: Option<f64>,
    pub trans_type: String,
    pub cash_amount: f64,
    pub cash_currency: String,
    pub cash_date: String,
    pub note: Option<String>,
    pub account_id: i32,
}

/// Handler for asset depot accounts
#[async_trait]
pub trait AccountHandler: TransactionHandler {
    /// Clean database by dropping all tables and than run init
    async fn clean_accounts(&self) -> Result<(), sqlx::Error>;

    /// Set up new table for account management
    async fn init_accounts(&self) -> Result<(), sqlx::Error>;

    /// Insert new account info in database, if it not yet exist
    async fn insert_account_if_new(&self, account: &Account) -> Result<i32, DataError>;

    /// Update an existing accounts name and/or broker
    async fn update_account(&self, account: &Account) -> Result<(), DataError>;

    /// Remove account from database, including all its transactions (with
    /// related documents), all filters and all user access rights of that
    /// account
    async fn delete_account(&self, account_id: i32) -> Result<(), DataError>;

    /// Get account id for given account
    async fn get_account_id(&self, account: &Account) -> Result<i32, DataError>;

    /// Get all accounts form db
    async fn get_all_account_ids(&self) -> Result<Vec<i32>, DataError>;

    /// Get list of all accounts
    async fn get_all_accounts(&self) -> Vec<Account>;

    /// Add a transaction to the account
    async fn add_transaction_to_account(
        &self,
        account: i32,
        transaction: i32,
    ) -> Result<(), DataError>;

    /// Remove transaction from all accounts
    async fn remove_transaction_from_accounts(&self, transaction: i32) -> Result<(), DataError>;

    /// Remove references to the given transaction stored in the
    /// `related_trans` column of other transactions, by setting them to NULL.
    /// This is required before deleting a transaction, since `related_trans`
    /// refers to the transactions table.
    async fn remove_references_to_transaction(&self, transaction_id: i32) -> Result<(), DataError>;

    /// Get id of account a transaction belongs to
    async fn get_transactions_account_id(&self, transaction_id: i32) -> Result<i32, DataError>;

    /// Get transactions filtered by account id
    async fn get_all_transactions_with_account(
        &self,
        account_id: i32,
    ) -> Result<Vec<Transaction>, DataError>;

    /// Get transactions filtered by account id before time
    async fn get_all_transactions_with_account_before(
        &self,
        account_id: i32,
        time: Date,
    ) -> Result<Vec<Transaction>, DataError>;

    /// Get transactions filtered by account id in time range
    async fn get_all_transactions_with_account_in_range(
        &self,
        account_id: i32,
        start: Date,
        end: Date,
    ) -> Result<Vec<Transaction>, DataError>;

    /// Get transactions filtered by account id in time range of specific transaction type
    async fn get_all_transactions_with_account_in_range_of_type(
        &self,
        account_id: i32,
        start: Date,
        end: Date,
        trans_type: &str,
    ) -> Result<Vec<Transaction>, DataError>;

    /// Get transactions filtered by a list of account ids
    async fn get_all_transactions_with_accounts(
        &self,
        accounts: &[i32],
    ) -> Result<Vec<Transaction>, DataError>;

    /// Get transactions filtered by a list of account ids and cash dates before time
    async fn get_transactions_before_time(
        &self,
        accounts: &[i32],
        time: Date,
    ) -> Result<Vec<Transaction>, DataError>;

    /// Get transactions filtered by a list of account ids and cash dates in time range
    async fn get_transactions_in_range(
        &self,
        accounts: &[i32],
        start: Date,
        end: Date,
    ) -> Result<Vec<Transaction>, DataError>;

    /// Get transactions view for list of account ids that a related to a given asset
    async fn get_transaction_view_for_accounts_and_asset(
        &self,
        accounts: &[i32],
        asset_id: i32,
    ) -> Result<Vec<TransactionView>, DataError>;

    /// Get transactions view by accounts
    async fn get_transaction_view_for_accounts(
        &self,
        accounts: &[i32],
    ) -> Result<Vec<TransactionView>, DataError>;

    /// Change the account a transaction identified by id belongs to
    async fn change_transaction_account(
        &self,
        transaction_id: i32,
        old_account_id: i32,
        new_account_id: i32,
    ) -> Result<(), DataError>;

    /// Remove all transactions that belong to the given account, including
    /// the related entries in the `account_transactions` and `documents`
    /// tables. References to these transactions stored in the `related_trans`
    /// column of other transactions are set to NULL. Returns the number of
    /// removed transactions.
    ///
    /// The default implementation reuses the per-transaction handler methods,
    /// such that no backend specific code is needed.
    async fn delete_transactions_of_account(&self, account_id: i32) -> Result<u64, DataError> {
        let transactions = self.get_all_transactions_with_account(account_id).await?;
        let count = transactions.len() as u64;
        for transaction in transactions {
            let id = transaction.get_id()?;
            self.delete_doc(id).await?;
            self.remove_transaction_from_accounts(id).await?;
            self.remove_references_to_transaction(id).await?;
            self.delete_transaction(id).await?;
        }
        Ok(count)
    }

    /// Check if we have already parsed a given document by look-up its hash
    /// If successful, return the transaction ids and the path of the document
    async fn lookup_hash(&self, hash: &str) -> Result<(Vec<i32>, String), DataError>;

    /// Insert document information for successfully parsed documents
    async fn insert_doc(
        &self,
        transaction_ids: &[i32],
        hash: &str,
        path: &str,
    ) -> Result<Vec<i32>, DataError>;

    /// Insert document information for successfully parsed documents
    async fn delete_doc(&self, transaction_id: i32) -> Result<(), DataError>;
}
