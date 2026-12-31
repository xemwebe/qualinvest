use cfg_if::cfg_if;

cfg_if! {
    if #[cfg(feature = "ssr")] {

        use finql::{
            datatypes::ObjectHandler,
            market::Market,
            market_quotes::MarketDataSource,
        };
        use leptos::prelude::LeptosOptions;
        use qualinvest_gui::{
            app::*,
            auth::DatabaseBackend,
            error_template::{AppError, ErrorTemplate},
            global_settings::GlobalSettings,
        };
        use qualinvest_core::{Config, DbType, database::Database};
        use axum_login::{AuthSession};

        use anyhow::Result;
        use axum::{
            body::Body as AxumBody,
            extract::{FromRef, Path, RawQuery, State},
            response::{IntoResponse, Response as AxumResponse},
            routing::{get, post},
            Router,
            http::{HeaderMap, Request, StatusCode, Uri},
        };

        use clap::Parser;
        //use http::{HeaderMap, Request};
        use leptos::prelude::*;
        use leptos_axum::{generate_route_list, handle_server_fns_with_context, LeptosRoutes};
        use log::{debug, info, error};
        use std::path::PathBuf;
        use std::net::{IpAddr, Ipv4Addr, SocketAddr};
        use tower::ServiceExt;
        use tower_http::services::ServeDir;
        use axum_login::AuthManagerLayerBuilder;
        use tower_sessions::{SessionManagerLayer, cookie::{Key, SameSite}, Expiry, ExpiredDeletion, SessionStore};
        use tower_sessions_sqlx_store::{PostgresStore, SqliteStore};
        use tokio::{signal, task::AbortHandle};
        use time::Duration;

        pub async fn file_and_error_handler(
            uri: Uri,
            State(options): State<LeptosOptions>,
            req: Request<AxumBody>,
        ) -> AxumResponse {
            debug!("File and error handler called");
            let root = options.site_root.clone();
            let res = get_static_file(uri.clone(), &root).await.unwrap();

            if res.status() == StatusCode::OK {
                res.into_response()
            } else {
                let mut errors = Errors::default();
                errors.insert_with_default_key(AppError::NotFound);
                let handler = leptos_axum::render_app_to_stream(
                    move || view! { <ErrorTemplate outside_errors=errors.clone()/>},
                );
                handler(req).await.into_response()
            }
        }

        async fn get_static_file(uri: Uri, root: &str) -> Result<AxumResponse<AxumBody>, (StatusCode, String)> {
            let req = Request::builder()
                .uri(uri.clone())
                .body(AxumBody::empty())
                .unwrap();
            // `ServeDir` implements `tower::Service` so we can call it with `tower::ServiceExt::oneshot`
            // This path is relative to the cargo root
            debug!("Serving file {:?}", req);
            match ServeDir::new(root).oneshot(req).await {
                Ok(res) => Ok(res.into_response()),
                Err(err) => {
                    error!("Error serving file: {}", err);
                    Err((
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Something went wrong: {err}"),
                ))},
            }
        }

        async fn leptos_routes_handler(
            State(app_state): State<AppState>,
            auth_session: AuthSession<DatabaseBackend>,
            req: Request<AxumBody>,
        ) -> AxumResponse {
            let db = app_state.db.clone();
            let market = app_state.market.clone();
            let global_settings = app_state.global_settings.clone();
            let handler = leptos_axum::render_app_to_stream_with_context(
                move || {
                    provide_context(db.clone());
                    provide_context(market.clone());
                    provide_context(global_settings.clone());
                    provide_context(auth_session.clone());
                },
                move || shell(app_state.leptos_options.clone()),
            );
            handler(req).await.into_response()
        }

        #[derive(Clone, FromRef)]
        pub struct AppState {
            pub db: Database,
            pub market: Market,
            pub leptos_options: LeptosOptions,
            pub global_settings: GlobalSettings,
        }

        #[derive(Parser)]
        #[command(author, version, about, long_about = None)]
        struct Cli {
            #[arg(short, long, value_name = "FILE")]
            config: Option<PathBuf>,
        }

        async fn server_fn_handler(
            State(app_state): State<AppState>,
            auth_session: AuthSession<DatabaseBackend>,
            path: Path<String>,
            _headers: HeaderMap,
            _raw_query: RawQuery,
            request: Request<AxumBody>,
        ) -> impl IntoResponse {
            info!("{:?}", path);

            handle_server_fns_with_context(
                move || {
                    provide_context(app_state.db.clone());
                    provide_context(app_state.market.clone());
                    provide_context(app_state.global_settings.clone());
                    provide_context(auth_session.clone());
                },
                request,
            )
            .await
        }

        async fn create_market(db: &Database, inception_date: time::Date) -> Result<Market> {
            let end_date = time::Date::from_calendar_date(inception_date.year() + 100, inception_date.month(), inception_date.day())?;
            let market = Market::new_with_date_range(db.handler(), inception_date, end_date).await?;
            let yahoo = MarketDataSource::Yahoo;
            market.add_provider(
                yahoo.to_string(),
                yahoo.get_provider(String::new()).unwrap(),
            );
            info!("Market created.");
            Ok(market)
        }

        /// Build the application router and serve it until shutdown
        async fn run_server<S>(
            session_store: S,
            backend: DatabaseBackend,
            app_state: AppState,
            socket: SocketAddr,
            deletion_task: AbortHandle,
        ) -> Result<()>
        where
            S: SessionStore + Clone + Send + Sync + 'static,
        {
            // Session layer
            //
            // This uses `tower-sessions` to establish a layer that will provide the
            // session as a request service.
            //
            // Generate a cryptographic key for session management
            // Note: Currently generates a random key on each startup. This means sessions
            // will be invalidated when the server restarts, which is acceptable for
            // development but may need to be loaded from config for production persistence.
            let key = Key::generate();
            // Set up session management with secure cookie settings
            let session_layer = SessionManagerLayer::new(session_store)
                .with_secure(true)  // Only send cookies over HTTPS
                .with_http_only(true)  // Prevent JavaScript access to cookies
                .with_same_site(SameSite::Strict)  // CSRF protection
                .with_expiry(Expiry::OnInactivity(Duration::days(1)))
                .with_signed(key);

            // Auth service
            //
            // This combines the session layer with our backend to establish the auth
            // service which will provide the auth session as a request extension
            let auth_layer = AuthManagerLayerBuilder::new(backend, session_layer).build();

            let routes = generate_route_list(|| view! { <App/> });
            // build our application with a route
            let app = Router::new()
                .nest_service("/public", ServeDir::new("public"))
                .route("/api/{*fn_name}", post(server_fn_handler))
                .leptos_routes_with_handler(routes, get(leptos_routes_handler))
                .fallback(file_and_error_handler)
                .layer(auth_layer)
                .with_state(app_state);

            // run our app with hyper
            // `axum::Server` is a re-export of `hyper::Server`
            info!("listening on http://{}", &socket);
            let listener = tokio::net::TcpListener::bind(&socket).await.unwrap();
            axum::serve(listener, app.into_make_service())
                .with_graceful_shutdown(shutdown_signal(deletion_task))
                .await
                .unwrap();
            Ok(())
        }
        #[tokio::main]
        async fn main() -> Result<()> {
            pretty_env_logger::init();
            let cli = Cli::parse();
            let config: Config = if let Some(config_path) = cli.config.as_deref() {
                confy::load_path(config_path)?
            } else {
                debug!(
                    "Reading default configuration file {}",
                    confy::get_configuration_file_path("qualinvest", None)?.display()
                );
                confy::load("qualinvest", None)?
            };

            debug!("connect to database with url '{}' (backend: {:?})", config.db.url, config.db.db_type());
            let db = Database::new(&config.db)
                .await
                .expect("failed to open database");
            let mut leptos_options = get_configuration(None)
                .expect("failed to load leptos options")
                .leptos_options;
            // When running under `cargo leptos serve`/`watch`, `LEPTOS_SITE_ADDR` is set
            // explicitly by cargo-leptos to match `site-addr` in Cargo.toml, and must be
            // honored as-is so the server is reachable where cargo-leptos (and its
            // live-reload script) expect it. Otherwise (e.g. a standalone/production
            // deployment that doesn't set `LEPTOS_SITE_ADDR`), fall back to the port
            // configured in the config file.
            if std::env::var("LEPTOS_SITE_ADDR").is_err() {
                if let Some(port) = config.server.port {
                    leptos_options.site_addr =
                        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)), port);
                }
            }
            let socket = leptos_options.site_addr;

            // get global settings from database
            let global_settings = if let Ok(global_settings) = db.get_object("global_settings").await {
                global_settings
            } else {
                let global_settings = GlobalSettings::default();
                db.store_object("global_settings", &global_settings).await?;
                global_settings
            };
            info!("Global settings loaded: {:?}", global_settings);

            let market = create_market(&db, global_settings.inception_date.date()).await?;

            // Session layer
            //
            // This uses `tower-sessions` to establish a layer that will provide the
            // session as a request service. The session store must match the
            // database backend selected in the configuration.
            match db.db_type() {
                DbType::Postgres => {
                    let session_store = PostgresStore::new(db.pg_pool().expect("postgres pool"));
                    session_store.migrate().await?;
                    let deletion_task = tokio::task::spawn(
                        session_store
                            .clone()
                            .continuously_delete_expired(tokio::time::Duration::from_secs(600)),
                    );
                    let backend = DatabaseBackend::new(&db);
                    let app_state = AppState {
                        db,
                        market,
                        leptos_options,
                        global_settings,
                    };
                    run_server(
                        session_store,
                        backend,
                        app_state,
                        socket,
                        deletion_task.abort_handle(),
                    )
                    .await
                }
                DbType::Sqlite => {
                    let session_store = SqliteStore::new(db.sqlite_pool().expect("sqlite pool"));
                    session_store.migrate().await?;
                    let deletion_task = tokio::task::spawn(
                        session_store
                            .clone()
                            .continuously_delete_expired(tokio::time::Duration::from_secs(600)),
                    );
                    let backend = DatabaseBackend::new(&db);
                    let app_state = AppState {
                        db,
                        market,
                        leptos_options,
                        global_settings,
                    };
                    run_server(
                        session_store,
                        backend,
                        app_state,
                        socket,
                        deletion_task.abort_handle(),
                    )
                    .await
                }
            }
        }

        async fn shutdown_signal(deletion_task_abort_handle: AbortHandle) {
            let ctrl_c = async {
                signal::ctrl_c()
                    .await
                    .expect("failed to install Ctrl+C handler");
            };

            #[cfg(unix)]
            let terminate = async {
                signal::unix::signal(signal::unix::SignalKind::terminate())
                    .expect("failed to install signal handler")
                    .recv()
                    .await;
            };

            #[cfg(not(unix))]
            let terminate = std::future::pending::<()>();

            tokio::select! {
                _ = ctrl_c => { deletion_task_abort_handle.abort() },
                _ = terminate => { deletion_task_abort_handle.abort() },
            }
        }

    } else {
        pub fn main() {
            // no client-side main function
        }
    }
}
