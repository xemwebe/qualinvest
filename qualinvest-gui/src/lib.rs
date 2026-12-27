pub mod account;
pub mod account_view;
pub mod app;
pub mod asset_view;
pub mod assets;
pub mod auth;
pub mod db;
pub mod error;
pub mod error_template;
pub mod filter_view;
pub mod filters;
pub mod global_settings;
pub mod position;
pub mod position_view;
pub mod quote_graph;
pub mod quote_view;
pub mod quotes;
pub mod settings;
pub mod settings_view;
pub mod simulation;
pub mod simulation_view;
pub mod ticker;
pub mod ticker_view;
pub mod time_range;
pub mod transaction_view;
pub mod transactions;

#[cfg(feature = "hydrate")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn hydrate() {
    use crate::app::*;
    console_error_panic_hook::set_once();
    leptos::mount::hydrate_body(App);
}
