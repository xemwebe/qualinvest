use crate::filter::FilterHandler;
use finql::datatypes::Transaction;
use regex::bytes::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use thiserror::Error;
use time::Date;

#[derive(Error, Debug)]
pub enum FilterError {
    #[error("Database Error: {0}")]
    DataError(#[from] finql::datatypes::DataError),
    #[error("Regular expression error: {0}")]
    RegexpError(#[from] regex::Error),
}

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct FilteredTransactions {
    /// Sum of the amounts of all transactions categorized by a filter,
    /// per category and currency (ISO code, e.g. "EUR")
    pub categories: HashMap<String, HashMap<String, f64>>,
    pub uncategorized: HashMap<i32, Vec<Transaction>>,
}

pub async fn categorize_transactions(
    account_ids: &[i32],
    start: Date,
    end: Date,
    // `Sync` makes the returned future `Send`, as required e.g. by server functions
    db: &(dyn FilterHandler + Sync),
) -> Result<FilteredTransactions, FilterError> {
    let mut uncategorized = HashMap::new();
    let mut categories: HashMap<String, HashMap<String, f64>> = HashMap::new();
    for account_id in account_ids {
        let transactions = db
            .get_all_transactions_with_account_in_range_of_type(*account_id, start, end, "c")
            .await?;
        let mut categorized_transactions = HashSet::new();
        for filter in db.get_filters_by_account(*account_id).await? {
            let re = Regex::new(&filter.search_string)?;
            for tr in &transactions {
                if let Some(note) = &tr.note {
                    if re.is_match(note.as_bytes()) {
                        let currency = tr.cash_flow.amount.currency.iso_code.to_string();
                        *categories
                            .entry(filter.name.clone())
                            .or_default()
                            .entry(currency)
                            .or_default() += tr.cash_flow.amount.amount;
                        categorized_transactions.insert(tr.id.unwrap_or_default());
                    }
                }
            }
        }
        let uncategorized_transactions = transactions
            .into_iter()
            .filter(|t| !categorized_transactions.contains(&t.id.unwrap_or_default()))
            .collect();
        uncategorized.insert(*account_id, uncategorized_transactions);
    }
    Ok(FilteredTransactions {
        categories,
        uncategorized,
    })
}
