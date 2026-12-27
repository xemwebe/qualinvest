use crate::account::AccountOption;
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

cfg_if! {
    if #[cfg(feature = "ssr")] {
        use finql::postgres::PostgresDB;

        /// Returns the database connection if the logged-in user has been granted access
        /// rights to the given account, otherwise an error.
        ///
        /// Filters belong to an account and are only available to the users the account has
        /// been assigned to. This applies to administrators as well: being an admin gives no
        /// access to the filters of accounts the admin has no access right for.
        async fn db_for_account(account_id: i32) -> Result<PostgresDB, ServerFnError> {
            use crate::auth::PostgresBackend;
            use axum_login::AuthSession;
            use qualinvest_core::user::UserHandler;

            let auth: AuthSession<PostgresBackend> = expect_context();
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
    use crate::auth::PostgresBackend;
    use axum_login::AuthSession;
    use qualinvest_core::user::UserHandler;

    let auth: AuthSession<PostgresBackend> = expect_context();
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
    use qualinvest_core::filter::FilterHandler;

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
    use qualinvest_core::filter::{Filter, FilterHandler};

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
    use qualinvest_core::filter::{Filter, FilterHandler};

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
    use qualinvest_core::filter::FilterHandler;

    debug!("delete_filter called for '{name}' of account {account_id}");

    let db = db_for_account(account_id).await?;
    db.delete_filter(&name, account_id)
        .await
        .map_err(|e| ServerFnError::new(format!("Failed to delete filter: {}", e)))
}
