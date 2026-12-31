use cfg_if::cfg_if;

cfg_if! {
    if #[cfg(feature = "ssr")] {
        use leptos::context::use_context;
        use leptos::prelude::ServerFnError;
        use log::{debug, error};
        use qualinvest_core::database::Database;

        pub fn get_db() -> Result<Database, ServerFnError> {
            debug!("Request database access from context.");
            use_context::<Database>()
                .ok_or_else(|| {
                    error!("Database is missing in context.");
                    ServerFnError::ServerError("Database is missing.".into())
                })
        }

        pub fn get_market() -> Result<finql::market::Market, ServerFnError> {
            debug!("Request market access from context.");
            use_context::<finql::market::Market>()
                .ok_or_else(|| {
                    error!("Market is missing in context.");
                    ServerFnError::ServerError("Market is missing.".into())
                })
        }

    }
}
