//!
//! # qualinvest_cli
//!
//! This command line tool is part of qualinvest, a collection of tools for quantitative investment analysis.
//! For more information, see [qualinvest on github](https://github.com/xemwebe/qualinvest)
//!

use std::fs;
use std::io::{Write, stdout};
use std::path::PathBuf;
use std::str::FromStr;

use anyhow::Result;
use clap::{Args, Parser, Subcommand};
use log::{debug, info, trace};
use time::OffsetDateTime;

use finql::datatypes::{Currency, Ticker, date_time_helper::offset_date_time_from_str_standard};
use finql::{Market, portfolio::calc_position};
use qualinvest_core::database::Database;

use qualinvest_core::{Config, performance::calc_performance, setup_market};

#[derive(Parser)]
#[clap(
    name = "qualinvest",
    author = "Mark Beinker <mwb@quantlink.de>",
    version = "0.3.0",
    about = "Tools for quantitative analysis and management of financial asset portfolios"
)]
struct Cli {
    /// Sets a custom config file
    #[arg(short, long, value_name = "file")]
    config: Option<String>,
    /// Prints additional information for debugging purposes
    #[arg(short, long)]
    debug: bool,

    #[clap(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
#[command()]
enum Command {
    /// Clear all data in database
    CleanDb,
    /// Remove all transactions of a given account
    RemoveTransactions(RemoveTransactions),
    Position(Position),
    Update(Update),
    Insert(Insert),
    FillGaps(FillGaps),
    Performance(Performance),
    /// Create a bcrypt password hash
    HashPassword,
    ParsePdf(Pdf),
    ParseIb(IbCsv),
}

#[derive(Args)]
struct Hash {
    /// Input file of which to calculate hash from
    #[arg(required = true, index = 1)]
    input: PathBuf,
}

/// Remove all transactions of an account
#[derive(Args)]
struct RemoveTransactions {
    /// Account id of the account from which all transactions shall be removed
    #[arg(short, long)]
    account: i32,
}

/// Calculate the position per asset
#[derive(Args)]
struct Position {
    /// Display output in JSON format (default is csv)
    #[arg(short, long)]
    json: bool,
    /// Calculate position for the given account only
    #[arg(short, long)]
    account: Option<i32>,
    /// Include fields for latest quotes
    #[arg(short, long)]
    quote: bool,
}

/// Update quotes for all tickers
#[derive(Args)]
struct Update {
    /// Update only the given ticker id
    #[arg(short, long)]
    ticker_id: Option<i32>,
    /// Update history of quotes, only allowed in single ticker mode
    #[arg(short, long)]
    history: bool,
    /// Start of history to be updated
    #[arg(short, long)]
    start: Option<String>,
    /// End of history to be updated
    #[arg(short, long)]
    end: Option<String>,
}

/// Insert object into database
#[derive(Args)]
struct Insert {
    /// Ticker to be inserted as string in JSON format
    #[arg(required = true, index = 1)]
    json_object: String,
}

/// Find gaps in quotes time series' and try to fill them
#[derive(Args)]
struct FillGaps {
    /// Ignore gaps with lass than 'min_size' days.
    #[arg(short, long)]
    min_size: Option<String>,
}

/// Calculate total performance of set of transactions
#[derive(Args)]
struct Performance {
    /// Account id for performance graph
    #[arg(short, long)]
    account: i32,
    /// Start date for performance calculation (default 2000-01-01)
    #[arg(short, long)]
    start: Option<String>,
    /// End date for performance calculation (default today)
    #[arg(short, long)]
    end: Option<String>,
    /// Base currency for performance calculation
    #[arg(short, long)]
    currency: Option<String>,
    /// Output file
    #[arg(short, long)]
    output: Option<String>,
}

/// Parse a pdf file to extract content
#[derive(Args)]
struct Pdf {
    /// pdf file to parse
    #[arg(short, long)]
    input_files: String,
    /// convert files to text, if set, and write files to output dir
    #[arg(short, long)]
    to_text: bool,
    /// ouput folder; default is 'out'
    #[arg(short, long)]
    output_folder: Option<PathBuf>,
    /// store parsed transactions in database
    #[arg(short, long)]
    store: bool,
}

/// Parse Interactive Brokers account statemens from CSV
#[derive(Args)]
struct IbCsv {
    /// csv files to parse
    #[arg(short, long)]
    input_files: String,
    /// store parsed transactions in database
    #[arg(short, long)]
    store: bool,
}

#[derive(Debug)]
pub enum ParseResult {
    ParseSuccess,
    StoreSuccess(i32),
    Error(qualinvest_core::parser::ParseError),
    Skipped,
}

pub struct ParseLogEntry {
    pub file_name: String,
    pub result: ParseResult,
}

impl ParseLogEntry {
    fn parse_success(file_name: String) -> Self {
        Self {
            file_name,
            result: ParseResult::ParseSuccess,
        }
    }
    fn success(file_name: String, transaction_id: i32) -> Self {
        Self {
            file_name,
            result: ParseResult::StoreSuccess(transaction_id),
        }
    }

    fn error(file_name: String, err: qualinvest_core::parser::ParseError) -> Self {
        Self {
            file_name,
            result: ParseResult::Error(err),
        }
    }

    fn skipped(file_name: String) -> Self {
        Self {
            file_name,
            result: ParseResult::Skipped,
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    pretty_env_logger::init();
    info!("Entering main function.");

    let cli = Cli::parse();
    let mut config: Config = if let Some(config_path) = cli.config.as_deref() {
        confy::load_path(config_path)?
    } else {
        debug!(
            "Reading default configuration file {}",
            confy::get_configuration_file_path("qualinvest", None)?.display()
        );
        confy::load("qualinvest", None)?
    };

    let db = Database::new(&config.db).await.unwrap();

    if cli.debug {
        config.debug = true;
    }

    let market = Market::new(db.handler()).await;

    match cli.command {
        Command::CleanDb => {
            print!("Cleaning database...");
            // Filters have to be removed before the accounts table is dropped,
            // since filters refer to accounts
            db.clean_filters().await.unwrap();
            db.clean_accounts().await.unwrap();
            db.clean().await.unwrap();
            db.init_accounts().await.unwrap();
            println!("done");
        }
        Command::RemoveTransactions(args) => {
            print!("Removing all transactions of account {}...", args.account);
            let count = db.delete_account_transactions(args.account).await.unwrap();
            println!("done ({} transactions)", count);
        }
        Command::Position(args) => {
            let currency = Currency::from_str("EUR").unwrap();
            let account_id = args.account;
            let transactions = match account_id {
                Some(account_id) => db
                    .get_all_transactions_with_account(account_id)
                    .await
                    .unwrap(),
                None => db.get_all_transactions().await.unwrap(),
            };
            let market = Market::new(db.handler()).await;
            let mut position = calc_position(currency, &transactions, None, market.clone())
                .await
                .unwrap();
            position
                .get_asset_names(market.db().into_arc_dispatch())
                .await
                .unwrap();

            if args.quote {
                let time =
                    OffsetDateTime::now_local().expect("Indeterminate local time zone offset");
                position.add_quote(time, &market).await;
            }

            if args.json {
                println!("{}", serde_json::to_string(&position).unwrap());
            } else {
                let mut wtr = csv::Writer::from_writer(stdout());
                wtr.serialize(position.cash).unwrap();
                for (_, pos) in position.assets {
                    wtr.serialize(pos).unwrap();
                }
                wtr.flush().unwrap();
            }
        }
        Command::Update(args) => {
            if args.history {
                let ticker_id = args
                    .ticker_id
                    .expect("Ticker id must be given for history update.");
                let end = if let Some(ref end) = args.end {
                    offset_date_time_from_str_standard(end, 18, None).unwrap()
                } else {
                    OffsetDateTime::now_local().expect("Indeterminate local time zone offset")
                };
                let start = if let Some(ref start) = args.start {
                    offset_date_time_from_str_standard(start, 9, None).unwrap()
                } else {
                    offset_date_time_from_str_standard("2014-01-01", 9, None).unwrap()
                };
                market
                    .update_quote_history(ticker_id, start, end)
                    .await
                    .unwrap();
            } else if let Some(ticker_id) = args.ticker_id {
                market.update_quote_for_ticker(ticker_id).await.unwrap();
            } else {
                let market = setup_market(db.handler(), &config.market_data).await;
                let failed_ticker = market.update_quotes().await.unwrap();
                if !failed_ticker.is_empty() {
                    println!("Some ticker could not be updated: {:?}", failed_ticker);
                }
            }
        }
        Command::Insert(args) => {
            let ticker = args.json_object;
            let ticker: Ticker = serde_json::from_str(&ticker).unwrap();
            db.insert_ticker(&ticker).await.unwrap();
        }
        Command::FillGaps(args) => {
            let min_size = if let Some(size) = args.min_size {
                usize::from_str(&size).unwrap()
            } else {
                1
            };
            let mut market = setup_market(db.handler(), &config.market_data).await;
            qualinvest_core::fill_quote_gaps(&mut market, min_size)
                .await
                .unwrap();
        }
        Command::Performance(args) => {
            let account_id = args.account;

            let start_date = if let Some(start) = args.start {
                offset_date_time_from_str_standard(&start, 9, None)
                    .unwrap()
                    .date()
            } else {
                offset_date_time_from_str_standard("2000-01-01", 9, None)
                    .unwrap()
                    .date()
            };
            let end_date = if let Some(end) = args.end {
                offset_date_time_from_str_standard(&end, 9, None)
                    .unwrap()
                    .date()
            } else {
                OffsetDateTime::now_local()
                    .expect("Indeterminate local time zone offset")
                    .date()
            };
            let market = Market::new_with_date_range(db.handler(), start_date, end_date)
                .await
                .unwrap();
            let currency = if let Some(currency) = args.currency {
                market
                    .get_currency_from_str(&currency)
                    .await
                    .expect("Currency not found")
            } else {
                market
                    .get_currency_from_str("EUR")
                    .await
                    .expect("Currency not found")
            };
            let file_name = if let Some(ref output) = args.output {
                output.to_string()
            } else {
                "total_performance.json".to_string()
            };

            let transactions = db
                .get_all_transactions_with_account_before(account_id, end_date)
                .await
                .unwrap();

            let total_performance = calc_performance(
                currency,
                &transactions,
                start_date,
                end_date,
                &market,
                "TARGET",
            )
            .await
            .unwrap();
            let mut file = fs::File::create(file_name).unwrap();
            write!(file, "{:?}", total_performance).unwrap();
        }
        Command::HashPassword => {
            let password = rpassword::prompt_password("Enter password: ").unwrap();
            let hash = bcrypt::hash_with_result(password, bcrypt::DEFAULT_COST).unwrap();
            let hash_2a = hash.format_for_version(bcrypt::Version::TwoA);
            println!("Password hash: {}", hash_2a);
        }
        Command::ParsePdf(args) => {
            let out_folder = args.output_folder.unwrap_or_else(|| {
                let mut p = PathBuf::new();
                p.push("out");
                p
            });
            let mut error_log = Vec::new();
            for path in glob::glob(&args.input_files)?.flatten() {
                debug!("try parsing {}", path.display());
                match qualinvest_core::parser::parse(&path, &market, args.to_text, &out_folder)
                    .await
                {
                    Ok(transaction_info) => {
                        debug!("parsing was successful");
                        if args.store {
                            let hash = qualinvest_core::parser::sha256_hash(&path)?;
                            trace!("hash of new document: {hash}");
                            if !db.lookup_hash(&hash).await?.0.is_empty() {
                                error_log.push(ParseLogEntry::skipped(
                                    path.to_string_lossy().to_string(),
                                ));
                                continue;
                            }
                            match qualinvest_core::parser::store_parsed_pdf(
                                &hash,
                                &path.to_string_lossy(),
                                transaction_info,
                                db.handler(),
                                &market,
                                &config.pdf,
                            )
                            .await
                            {
                                Ok(id) => error_log.push(ParseLogEntry::success(
                                    path.to_string_lossy().to_string(),
                                    id,
                                )),
                                Err(e) => error_log.push(ParseLogEntry::error(
                                    path.to_string_lossy().to_string(),
                                    e,
                                )),
                            }
                        } else {
                            error_log.push(ParseLogEntry::parse_success(
                                path.to_string_lossy().to_string(),
                            ));
                        }
                    }
                    Err(e) => {
                        error_log.push(ParseLogEntry::error(path.to_string_lossy().to_string(), e))
                    }
                }
            }
            for result in &error_log {
                match result.result {
                    ParseResult::ParseSuccess => {
                        println!("parsing file '{}' was successful", result.file_name,)
                    }
                    ParseResult::StoreSuccess(count) => {
                        println!(
                            "parsing file '{}' was successful, created {count} trade{}",
                            result.file_name,
                            if count == 1 { "" } else { "s" }
                        )
                    }
                    ParseResult::Error(ref err) => {
                        println!(
                            "parsing file '{}' failed with error: {err}",
                            result.file_name
                        )
                    }
                    ParseResult::Skipped => {
                        println!(
                            "parsing file '{}' skipped, pdf has already been processed",
                            result.file_name
                        )
                    }
                }
            }
        }
        Command::ParseIb(args) => {
            let mut error_log: Vec<ParseLogEntry> = Vec::new();
            for path in glob::glob(&args.input_files)?.flatten() {
                debug!("try parsing {}", path.display());
                match ib::read::parse_kontoauszug(&path) {
                    Ok(kontoauszug_data) => {
                        debug!("parsing was successful");
                        if args.store {
                            let hash = qualinvest_core::parser::sha256_hash(&path)?;
                            trace!("hash of new document: {hash}");
                            if !db.lookup_hash(&hash).await?.0.is_empty() {
                                error_log.push(ParseLogEntry::skipped(
                                    path.to_string_lossy().to_string(),
                                ));
                                continue;
                            }
                            match qualinvest_core::parser::ib::store_parsed_csv(
                                &hash,
                                &path.to_string_lossy(),
                                kontoauszug_data,
                                db.handler(),
                                &market,
                                &config.pdf,
                            )
                            .await
                            {
                                Ok(id) => error_log.push(ParseLogEntry::success(
                                    path.to_string_lossy().to_string(),
                                    id,
                                )),
                                Err(e) => error_log.push(ParseLogEntry::error(
                                    path.to_string_lossy().to_string(),
                                    e,
                                )),
                            }
                        } else {
                            error_log.push(ParseLogEntry::parse_success(
                                path.to_string_lossy().to_string(),
                            ));
                        }
                    }
                    // TODO: fix incorrect error
                    Err(_e) => error_log.push(ParseLogEntry::error(
                        path.to_string_lossy().to_string(),
                        qualinvest_core::parser::ParseError::ParseDate,
                    )),
                };
            }
            for result in &error_log {
                match result.result {
                    ParseResult::ParseSuccess => {
                        println!("parsing file '{}' was successful", result.file_name,)
                    }
                    ParseResult::StoreSuccess(count) => {
                        println!(
                            "parsing file '{}' was successful, created {count} trade{}",
                            result.file_name,
                            if count == 1 { "" } else { "s" }
                        )
                    }
                    ParseResult::Error(ref err) => {
                        println!(
                            "parsing file '{}' failed with error: {err}",
                            result.file_name
                        )
                    }
                    ParseResult::Skipped => {
                        println!(
                            "parsing file '{}' skipped, pdf has already been processed",
                            result.file_name
                        )
                    }
                }
            }
        }
    }

    Ok(())
}
