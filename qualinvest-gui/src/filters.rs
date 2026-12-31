use crate::account::AccountOption;
use crate::time_range::TimeRange;
use cfg_if::cfg_if;
use leptos::prelude::*;
use serde::{Deserialize, Serialize};

/// A named search filter of an account. The pair (name, account_id) is unique.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterView {
    pub name: String,
    pub account_id: i32,
    pub search_string: String,
}

/// Sum of the cash amounts of all transactions matched by the filter with this
/// name, for one currency (mixed currency transactions are reported per currency)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CategoryView {
    pub name: String,
    pub currency: String,
    pub amount: f64,
}

/// A cash transaction that has not been assigned to a category
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UncategorizedTransactionView {
    pub account_id: i32,
    pub id: Option<i32>,
    pub date: String,
    pub amount: f64,
    pub currency: String,
    pub note: Option<String>,
}

/// Result of applying the filters of a set of accounts to their cash transactions
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FilteredTransactionsView {
    pub categories: Vec<CategoryView>,
    pub uncategorized: Vec<UncategorizedTransactionView>,
}

cfg_if! {
    if #[cfg(feature = "ssr")] {
        use qualinvest_core::database::Database;

        /// Returns the database connection if the logged-in user has been granted access
        /// rights to the given account, otherwise an error.
        ///
        /// Filters belong to an account and are only available to the users the account has
        /// been assigned to. This applies to administrators as well: being an admin gives no
        /// access to the filters of accounts the admin has no access right for.
        async fn db_for_account(account_id: i32) -> Result<Database, ServerFnError> {
            use crate::auth::DatabaseBackend;
            use axum_login::AuthSession;

            let auth: AuthSession<DatabaseBackend> = expect_context();
            let user = auth
                .user()
                .await
                .ok_or_else(|| ServerFnError::new("Unauthorized"))?;

            let db = crate::db::get_db()?;
            let valid_ids = db
                .valid_accounts(user.id, &[account_id])
                .await
                .map_err(|e| ServerFnError::new(format!("Failed to check account access: {}", e)))?;
            if !valid_ids.contains(&account_id) {
                return Err(ServerFnError::new(format!(
                    "Forbidden: Cannot access account {}",
                    account_id
                )));
            }
            Ok(db)
        }

        fn validate(filter: &FilterView) -> Result<(), ServerFnError> {
            if filter.name.trim().is_empty() {
                return Err(ServerFnError::new("The name of a filter must not be empty"));
            }
            Ok(())
        }
    }
}

/// The accounts the logged-in user has access rights for, i.e. those whose filters can be
/// accessed. In contrast to `get_accounts` this does not include all accounts for admins.
#[server(GetFilterAccounts, "/api")]
pub async fn get_filter_accounts() -> Result<Vec<AccountOption>, ServerFnError> {
    use crate::auth::DatabaseBackend;
    use axum_login::AuthSession;

    let auth: AuthSession<DatabaseBackend> = expect_context();
    let user = auth
        .user()
        .await
        .ok_or_else(|| ServerFnError::new("Unauthorized"))?;

    let db = crate::db::get_db()?;
    let accounts = db
        .get_user_accounts(user.id)
        .await
        .map_err(|e| ServerFnError::new(format!("Failed to get user accounts: {}", e)))?;
    Ok(accounts
        .into_iter()
        .filter_map(|a| {
            a.id.map(|id| AccountOption {
                id,
                broker: a.broker,
                account_name: a.account_name,
                user_name: None,
            })
        })
        .collect())
}

#[server(GetFilters, "/api")]
pub async fn get_filters(account_id: i32) -> Result<Vec<FilterView>, ServerFnError> {
    use log::debug;

    debug!("get_filters called for account {account_id}");

    let db = db_for_account(account_id).await?;
    let mut filters: Vec<FilterView> = db
        .get_filters_by_account(account_id)
        .await
        .map_err(|e| ServerFnError::new(format!("Failed to get filters: {}", e)))?
        .into_iter()
        .map(|f| FilterView {
            name: f.name,
            account_id: f.account_id,
            search_string: f.search_string,
        })
        .collect();
    filters.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(filters)
}

#[server(InsertFilter, "/api")]
pub async fn insert_filter(filter: FilterView) -> Result<(), ServerFnError> {
    use log::debug;
    use qualinvest_core::filter::Filter;

    debug!("insert_filter called: {filter:?}");

    validate(&filter)?;
    let db = db_for_account(filter.account_id).await?;
    let name = filter.name.trim().to_string();
    // Check explicitly, since a violated primary key would only be reported as a generic
    // database error
    let existing = db
        .get_filters_by_account(filter.account_id)
        .await
        .map_err(|e| ServerFnError::new(format!("Failed to get filters: {}", e)))?;
    if existing.iter().any(|f| f.name == name) {
        return Err(ServerFnError::new(format!(
            "A filter named '{}' already exists for this account",
            name
        )));
    }
    db.insert_filter(&Filter {
        name,
        account_id: filter.account_id,
        search_string: filter.search_string,
    })
    .await
    .map_err(|e| ServerFnError::new(format!("Failed to insert filter: {}", e)))
}

#[server(UpdateFilter, "/api")]
pub async fn update_filter(filter: FilterView) -> Result<(), ServerFnError> {
    use log::debug;
    use qualinvest_core::filter::Filter;

    debug!("update_filter called: {filter:?}");

    validate(&filter)?;
    let db = db_for_account(filter.account_id).await?;
    db.update_filter(&Filter {
        name: filter.name,
        account_id: filter.account_id,
        search_string: filter.search_string,
    })
    .await
    .map_err(|e| ServerFnError::new(format!("Failed to update filter: {}", e)))
}

#[server(DeleteFilter, "/api")]
pub async fn delete_filter(name: String, account_id: i32) -> Result<(), ServerFnError> {
    use log::debug;

    debug!("delete_filter called for '{name}' of account {account_id}");

    let db = db_for_account(account_id).await?;
    db.delete_filter(&name, account_id)
        .await
        .map_err(|e| ServerFnError::new(format!("Failed to delete filter: {}", e)))
}

/// Apply the filters of the given accounts to their cash transactions in the given time
/// range. Returns the total amount per filter (category) and the transactions that have
/// not been categorized.
#[server(GetFilteredTransactions, "/api")]
pub async fn get_filtered_transactions(
    account_ids: Vec<i32>,
    time_range: TimeRange,
) -> Result<FilteredTransactionsView, ServerFnError> {
    use crate::global_settings::GlobalSettings;
    use log::debug;
    use qualinvest_core::filtered_transactions::categorize_transactions;

    debug!("get_filtered_transactions called for accounts {account_ids:?}, {time_range:?}");

    if account_ids.is_empty() {
        return Ok(FilteredTransactionsView::default());
    }
    let mut db = None;
    for account_id in &account_ids {
        db = Some(db_for_account(*account_id).await?);
    }
    let db = db.ok_or_else(|| ServerFnError::new("Database is missing."))?;

    let inception = use_context::<GlobalSettings>()
        .map(|settings| settings.inception_date.date())
        .ok_or_else(|| ServerFnError::new("Global settings are missing."))?;
    let (start, end) = time_range.to_period_dates();
    let start = start
        .date(Some(inception), None)
        .map_err(|e| ServerFnError::new(format!("Invalid start date: {}", e)))?;
    let end = end
        .date(Some(inception), None)
        .map_err(|e| ServerFnError::new(format!("Invalid end date: {}", e)))?;

    let result = categorize_transactions(&account_ids, start, end, &*db)
        .await
        .map_err(|e| ServerFnError::new(e.to_string()))?;

    let mut categories: Vec<CategoryView> = result
        .categories
        .into_iter()
        .flat_map(|(name, amounts)| {
            amounts
                .into_iter()
                .map(move |(currency, amount)| CategoryView {
                    name: name.clone(),
                    currency,
                    amount,
                })
        })
        .collect();
    categories.sort_by(|a, b| a.name.cmp(&b.name).then(a.currency.cmp(&b.currency)));

    let mut uncategorized: Vec<UncategorizedTransactionView> = result
        .uncategorized
        .into_iter()
        .flat_map(|(account_id, transactions)| {
            transactions
                .into_iter()
                .map(move |t| UncategorizedTransactionView {
                    account_id,
                    id: t.id,
                    date: t.cash_flow.date.to_string(),
                    amount: t.cash_flow.amount.amount,
                    currency: t.cash_flow.amount.currency.iso_code.to_string(),
                    note: t.note,
                })
        })
        .collect();
    // newest first; ISO dates sort correctly as strings
    uncategorized.sort_by(|a, b| {
        b.date
            .cmp(&a.date)
            .then(a.account_id.cmp(&b.account_id))
            .then(a.id.cmp(&b.id))
    });

    Ok(FilteredTransactionsView {
        categories,
        uncategorized,
    })
}
