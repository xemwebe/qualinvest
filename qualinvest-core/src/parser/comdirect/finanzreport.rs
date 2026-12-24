use super::{Bank, ParseError, ParsedDocument, ParsedInfo, Result};
use crate::parser::utils::{german_string_to_date, german_string_to_float};
use time::Date;

use crate::parser::AccountHandler;
use async_trait::async_trait;
use finql::{
    Market,
    datatypes::{CashAmount, CashFlow, Currency, Transaction, TransactionType},
};
use lazy_static::lazy_static;
use log::debug;
use regex::Regex;
use std::sync::Arc;

#[derive(Debug)]
struct CashTransfer {
    date: Date,
    amount: f64,
    note: String,
}

#[derive(Debug)]
struct Finanzreport {
    account_info: Option<(String, String)>,
    start_balance: f64,
    end_balance: f64,
    cash_transfers: Vec<CashTransfer>,
    currency: Currency,
}

#[async_trait]
impl ParsedDocument for Finanzreport {
    fn add_account_info(&mut self, bank: Bank, account: &str) {
        self.account_info = Some((format!("{}", bank), account.to_string()));
    }

    fn get_account_info(&self) -> Option<(String, String)> {
        self.account_info.clone()
    }

    fn check_consistency(&self) -> Result<()> {
        let mut balance = self.start_balance;
        for cf in &self.cash_transfers {
            balance += cf.amount;
        }
        let balance_diff = self.end_balance - balance;
        if balance_diff.abs() > 1e-4 {
            return Err(ParseError::ConsistencyCheckFailed(format!(
                "Found cash balance difference of {balance_diff} EUR"
            )));
        }
        Ok(())
    }

    async fn make_transactions(
        &self,
        _db: Arc<dyn AccountHandler + Send + Sync>,
        _markt: &Market,
    ) -> Result<Vec<Transaction>> {
        let mut transactions = Vec::new();
        for cf in &self.cash_transfers {
            transactions.push(Transaction {
                id: None,
                transaction_type: TransactionType::Cash,
                cash_flow: CashFlow {
                    amount: CashAmount {
                        amount: cf.amount,
                        currency: self.currency,
                    },
                    date: cf.date,
                },
                note: Some(cf.note.clone()),
            })
        }
        Ok(transactions)
    }
}

pub async fn parse_report(text: &str, market: &Market) -> Result<ParsedInfo> {
    lazy_static! {
        static ref GIRO_SECTION: Regex =
            Regex::new(r"Girokonto Dispositionskredit ([0-9.]*) EUR(\s*.*\s*)*?Alter Saldo ([0-9.]{10}) (?<start>[+-][0-9.,]*)(?<cfs>(\s*.*\s*)*?)Neuer Saldo ([0-9.]{10}) (?<end>[+-][0-9.,]*)").unwrap();
        static ref GIRO_SECTION_OLD: Regex =
            Regex::new(r"girocard Tages-.Wochenlimit(s*.*\s*)*?Alter Saldo\s+([0-9.]{10}) (?<start>[+-][0-9.,]*)(?<cfs>(\s*.*\s*)*?)Neuer Saldo ([0-9.]{10}) (?<end>[+-][0-9.,]*)").unwrap();
        static ref CASHFLOW: Regex = Regex::new(
            r"(?<booking_date>[0-9.]{10})\s*(?<valuta>[0-9.]{10})(?<note>(\s*.*\s*)*?)\s+(?<amount>[+-][0-9,.]*)"
        ).unwrap();
        static ref CASHFLOW_OLD1: Regex = Regex::new(
            r"(?<booking_date>[0-9.]{10}) (?<transfer_type>Übertrag/Überweisung|Lastschrift/Belast.|Kontoübertrag|Auszahlung GAA|Kartenverfügung)\s*(?<note>(\s*.*\s*)*?)\s+(?<amount>[+-][0-9,.]*)"
        ).unwrap();
        static ref CASHFLOW_OLD2: Regex = Regex::new(
            r"(?<valuta>[0-9.]{10}) (?<reference>[^ ]*)\s*(?<note>.*)$"
        ).unwrap();
        static ref DATE_SPLIT: Regex = Regex::new(
            r" (?<date>[0-9]{2}\.[0-9]{2}\.[0-9]{4})"
        ).unwrap();
    }
    debug!("Reading comdirect Finanzreport");
    debug!("captures: {:?}", GIRO_SECTION.captures(text));
    let (start_balance, end_balance, cash_flows, version) = match GIRO_SECTION.captures(text) {
        Some(cap) => Ok((
            german_string_to_float(&cap["start"])?,
            german_string_to_float(&cap["end"])?,
            cap["cfs"].to_string(),
            2,
        )),
        None => match GIRO_SECTION_OLD.captures(text) {
            Some(cap) => Ok((
                german_string_to_float(&cap["start"])?,
                german_string_to_float(&cap["end"])?,
                cap["cfs"].to_string(),
                1,
            )),
            None => Err(ParseError::NotFound(
                "Giro account section in comdirect Finanzreport not found",
            )),
        },
    }?;
    debug!("Reading cashflows with start balance {start_balance} and end balance {end_balance}");
    let mut cash_transfers = Vec::new();
    if version == 2 {
        for caps in CASHFLOW.captures_iter(&cash_flows) {
            let note = caps["note"].to_string();
            let note = note.replace('\n', " ");
            let transfer = CashTransfer {
                date: german_string_to_date(&caps["valuta"])?,
                amount: german_string_to_float(&caps["amount"])?,
                note,
            };
            cash_transfers.push(transfer);
        }
    } else if version == 1 {
        let mut booking_date = None;
        let mut note = String::new();
        let mut amount = 0.0;
        let cash_flows = DATE_SPLIT.replace_all(&cash_flows, "\n$date");
        for line in cash_flows.split('\n') {
            if booking_date.is_none() {
                match CASHFLOW_OLD1.captures(line) {
                    Some(caps) => {
                        booking_date = Some(german_string_to_date(&caps["booking_date"])?);
                        note = format!("{}|{}", &caps["transfer_type"], &caps["note"]);
                        amount = german_string_to_float(&caps["amount"])?;
                    }
                    None => {}
                }
            } else {
                match CASHFLOW_OLD2.captures(line) {
                    Some(caps) => {
                        let valuta = german_string_to_date(&caps["valuta"])?;
                        note = format!("{note} {}", &caps["note"]);
                        note = note.replace('\n', " ").trim().to_string();
                        cash_transfers.push(CashTransfer {
                            date: valuta,
                            amount,
                            note: note.clone(),
                        });
                        booking_date = None;
                        note = String::new();
                    }
                    None => {}
                }
            }
        }
    }
    // All cash flows are in EUR
    let currency = market.get_currency_from_str("EUR").await?;
    Ok(Arc::new(Finanzreport {
        start_balance,
        end_balance,
        cash_transfers,
        account_info: None,
        currency,
    }))
}
