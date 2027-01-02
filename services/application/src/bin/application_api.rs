//! Application API entry point.
use spellwake_application::api::{ApiConfig, router_with_watchdog_and_shutdown};
use std::net::SocketAddr;
use tokio::sync::watch;
use tracing_subscriber::{EnvFilter, fmt};

#[path = "application_api/catalog_reload.rs"]
mod catalog_reload;

fn main() -> Result<(), &'static str> {
    // Let the local harness verify the selected executable before provisioning
    // a database. The actual router still checks its listener and issuer.
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--check-interaction-lab"))
    {
        if cfg!(all(debug_assertions, feature = "isolated-browser-tests")) {
            println!("interaction-lab-v1");
            return Ok(());
        }
        return Err("requires a debug build with isolated-browser-tests");
    }
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("spellwake_application=info,application_api=info"));
    fmt()
        .with_env_filter(filter)
        .with_target(true)
        .compact()
        .init();

    let config = std::thread::Builder::new()
        .name("application-api-config".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(ApiConfig::from_env)
        .map_err(|_| "application API config thread failed")?
        .join()
        .map_err(|_| "application API config panicked")?
        .map_err(|_| "application API configuration is invalid")?;
    let ai_runtime = config
        .build_ai_runtime()
        .map_err(|_| "application AI runtime configuration is invalid")?;
    let config = if let Some(ref svc) = ai_runtime {
        config.with_ai_wake(svc.wake_handle())
    } else {
        config
    };
    let matchmaking_supervisor = config.build_matchmaking_supervisor();
    let lifecycle_supervisor = config.build_native_lifecycle_supervisor();
    let ram_flusher = config.ram_live_flusher();
    let bind: SocketAddr = std::env::var("SPELLWAKE_API_BIND")
        .unwrap_or_else(|_| "127.0.0.1:58080".into())
        .parse()
        .map_err(|_| "application API bind is invalid")?;
    // Native admission owns pooled HTTP clients. Construct and retain their
    // router outside Tokio so client startup and final drop run synchronously.
    #[cfg(debug_assertions)]
    let config = config.with_local_developer_tools(bind);
    let rules = config.dynamic_table_rules();
    let presence = config
        .presence_batch()
        .map_err(|_| "presence batch configuration failed")?;
    let config = config.with_presence_batch(presence.clone());
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let (app, overload_watchdog, resources) =
        router_with_watchdog_and_shutdown(config, shutdown_rx.clone());
    // Configure a 16 MiB stack so native custom-card compilation and oracle parsing
    // satisfy `card_programs::custom_card`'s stack depth invariant on every worker/blocking thread.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .max_blocking_threads(spellwake_application::api::API_BLOCKING_THREADS)
        .thread_keep_alive(std::time::Duration::from_secs(30))
        .thread_stack_size(16 * 1024 * 1024)
        .build()
        .map_err(|_| "application API runtime failed")?;
    runtime.block_on(async {
        #[cfg(unix)]
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .map_err(|_| "application API shutdown signal registration failed")?;
        let listener = tokio::net::TcpListener::bind(bind)
            .await
            .map_err(|_| "application API bind failed")?;
        let (app, supervisor) = catalog_reload::serve(
            app.clone(),
            rules,
            ai_runtime,
            shutdown_rx.clone(),
            bind,
            resources,
        );
        let (stop_presence, presence_stop) = tokio::sync::oneshot::channel();
        let presence_handle = tokio::spawn(presence.run(presence_stop));
        let matchmaking_handle =
            tokio::spawn(matchmaking_supervisor.run_supervisor(shutdown_rx.clone()));
        let lifecycle_handle =
            tokio::spawn(lifecycle_supervisor.run_supervisor(shutdown_rx.clone()));
        let overload_handle = tokio::spawn(overload_watchdog.run(shutdown_rx.clone()));
        let ram_flusher_for_shutdown = ram_flusher.clone();
        let ram_flush_handle = ram_flusher.map(|flusher| {
            let mut rx = shutdown_rx.clone();
            tokio::spawn(async move {
                let mut ticker = tokio::time::interval(std::time::Duration::from_secs(10));
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                loop {
                    tokio::select! {
                        _ = ticker.tick() => {
                            let worker = flusher.clone();
                            let _ = tokio::task::spawn_blocking(move || worker.flush_due()).await;
                        }
                        _ = rx.changed() => {
                            if *rx.borrow() {
                                break;
                            }
                        }
                    }
                }
            })
        });
        tracing::info!(bind = %bind, code = "ready", "application_api listening");
        let serve_result = axum::serve(
            listener,
            app.clone()
                .into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            #[cfg(unix)]
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            #[cfg(not(unix))]
            let _ = tokio::signal::ctrl_c().await;
            let _ = shutdown_tx.send(true);
        })
        .await;
        // Drain after Axum has stopped admitting heartbeats.
        let _ = stop_presence.send(());
        if presence_handle.await.is_err() {
            tracing::warn!("presence worker failed");
        }
        let _ = supervisor.await;
        let _ = matchmaking_handle.await;
        let _ = lifecycle_handle.await;
        let _ = overload_handle.await;
        if let Some(handle) = ram_flush_handle {
            let _ = handle.await;
        }
        if let Some(flusher) = ram_flusher_for_shutdown {
            match tokio::task::spawn_blocking(move || flusher.flush_all()).await {
                Ok(drained) => {
                    tracing::info!(
                        drained_games = drained,
                        "graceful shutdown flushed RAM-authoritative live games"
                    );
                }
                Err(err) => {
                    tracing::warn!(error = %err, "graceful shutdown RAM flush task failed");
                }
            }
        }
        serve_result.map_err(|_| "application API server failed")
    })
}
