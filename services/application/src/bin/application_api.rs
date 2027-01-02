//! Application API entry point.
use spellwake_application::api::{ApiConfig, router_with_watchdog_and_shutdown};
use spellwake_application::native_game::ReleaseStartup;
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

    let started = std::time::Instant::now();
    let bind: SocketAddr = std::env::var("SPELLWAKE_API_BIND")
        .unwrap_or_else(|_| "127.0.0.1:58080".into())
        .parse()
        .map_err(|_| "application API bind is invalid")?;
    // Configure a 16 MiB stack so native custom-card compilation and oracle parsing
    // satisfy `card_programs::custom_card`'s stack depth invariant on every worker/blocking thread.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .max_blocking_threads(spellwake_application::api::API_BLOCKING_THREADS)
        .thread_keep_alive(std::time::Duration::from_secs(30))
        .thread_stack_size(16 * 1024 * 1024)
        .build()
        .map_err(|_| "application API runtime failed")?;
    // Bind before catalogue compilation and RPC retries. Keep the same socket
    // through handoff so Fly sees a retryable 503, never a false healthy node.
    let (socket, startup) = bind_for_startup(bind).map_err(|_| "application API bind failed")?;
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let (listener, startup) = {
        let _enter = runtime.enter();
        install_shutdown(shutdown_tx)?;
        (
            tokio::net::TcpListener::from_std(socket)
                .map_err(|_| "application API listener failed")?,
            tokio::net::TcpListener::from_std(startup)
                .map_err(|_| "application API startup listener failed")?,
        )
    };
    let warming = runtime.spawn(async move { axum::serve(startup, startup_router()).await });
    tracing::info!(%bind, elapsed_ms = started.elapsed().as_millis(), "application_api warming");

    let (send, prepared) = tokio::sync::oneshot::channel();
    let stop = shutdown_rx.clone();
    // Never join a blocked HTTP client or catalogue compiler on the signal
    // path. A detached preparation cannot cut over after cancellation.
    std::thread::Builder::new()
        .name("application-api-config".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let prepare = || {
                let startup = ReleaseStartup::new(stop.clone());
                let config = ApiConfig::prepare_from_env(&startup)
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
                // Native admission owns pooled HTTP clients. Construct and retain their
                // router outside Tokio so client startup and final drop run synchronously.
                #[cfg(debug_assertions)]
                let config = config.with_local_developer_tools(bind);
                let rules = config.dynamic_table_rules();
                let presence = config
                    .presence_batch()
                    .map_err(|_| "presence batch configuration failed")?;
                let config = config.with_presence_batch(presence.clone());
                let (app, overload_watchdog, resources) =
                    router_with_watchdog_and_shutdown(config, stop.clone());
                startup.activate()?;
                Ok((
                    app,
                    overload_watchdog,
                    resources,
                    rules,
                    ai_runtime,
                    presence,
                    matchmaking_supervisor,
                    lifecycle_supervisor,
                    ram_flusher,
                ))
            };
            let _ = send.send(prepare());
        })
        .map_err(|_| "application API config thread failed")?;
    let Some((
        app,
        overload_watchdog,
        resources,
        rules,
        ai_runtime,
        presence,
        matchmaking_supervisor,
        lifecycle_supervisor,
        ram_flusher,
    )) = runtime.block_on(wait_for_startup(prepared, shutdown_rx.clone(), warming))?
    else {
        return Ok(());
    };
    runtime.block_on(async {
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
        tracing::info!(bind = %bind, elapsed_ms = started.elapsed().as_millis(), code = "ready", "application_api listening");
        let serve_result = axum::serve(
            listener,
            app.clone()
                .into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            let mut stop = shutdown_rx;
            let _ = stop.wait_for(|stopping| *stopping).await;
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

fn install_shutdown(tx: watch::Sender<bool>) -> Result<(), &'static str> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term =
            signal(SignalKind::terminate()).map_err(|_| "SIGTERM registration failed")?;
        let mut interrupt =
            signal(SignalKind::interrupt()).map_err(|_| "SIGINT registration failed")?;
        tokio::spawn(async move {
            tokio::select! { _ = term.recv() => {}, _ = interrupt.recv() => {} }
            tx.send_replace(true);
        });
    }
    #[cfg(windows)]
    {
        let mut interrupt =
            tokio::signal::windows::ctrl_c().map_err(|_| "interrupt registration failed")?;
        tokio::spawn(async move {
            interrupt.recv().await;
            tx.send_replace(true);
        });
    }
    Ok(())
}

async fn wait_for_startup<T>(
    prepared: tokio::sync::oneshot::Receiver<Result<T, &'static str>>,
    mut shutdown: watch::Receiver<bool>,
    mut warming: tokio::task::JoinHandle<std::io::Result<()>>,
) -> Result<Option<T>, &'static str> {
    let result = tokio::select! {
        biased;
        _ = shutdown.wait_for(|stop| *stop) => Ok(None),
        _ = &mut warming => return Err("application API startup listener failed"),
        result = prepared => result.unwrap_or(Err("application API config panicked")).map(Some),
    };
    warming.abort();
    let _ = warming.await;
    result
}

fn bind_for_startup(
    bind: SocketAddr,
) -> std::io::Result<(std::net::TcpListener, std::net::TcpListener)> {
    let socket = std::net::TcpListener::bind(bind)?;
    let startup = socket.try_clone()?;
    // A duplicated Winsock handle can be blocking even when its source was
    // nonblocking. Configure both after duplication, before entering Tokio.
    socket.set_nonblocking(true)?;
    startup.set_nonblocking(true)?;
    Ok((socket, startup))
}

fn startup_router() -> axum::Router {
    use axum::http::{StatusCode, header};
    axum::Router::new().fallback(|| async {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::RETRY_AFTER, "1"), (header::CONNECTION, "close")],
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancellation_closes_warming_listener_without_waiting_for_configuration() {
        let (socket, startup) = bind_for_startup("127.0.0.1:0".parse().unwrap()).unwrap();
        let address = socket.local_addr().unwrap();
        let warming = tokio::spawn(async move {
            axum::serve(
                tokio::net::TcpListener::from_std(startup)?,
                startup_router(),
            )
            .await
        });
        let (tx, rx) = watch::channel(false);
        let (worker, pending) = tokio::sync::oneshot::channel::<Result<(), &'static str>>();
        tx.send(true).unwrap();
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            wait_for_startup(pending, rx, warming),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(result.is_none());
        assert!(worker.is_closed());
        drop(socket);
        assert!(std::net::TcpListener::bind(address).is_ok());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn warming_returns_503_then_hands_the_same_port_to_the_ready_router() {
        let (socket, startup) = bind_for_startup("127.0.0.1:0".parse().unwrap()).unwrap();
        let address = socket.local_addr().unwrap();
        let warming = tokio::spawn(async move {
            axum::serve(
                tokio::net::TcpListener::from_std(startup).unwrap(),
                startup_router(),
            )
            .await
            .unwrap()
        });
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(3))
            .build()
            .unwrap();
        for path in ["/health", "/v1/account"] {
            let response = client
                .get(format!("http://{address}{path}"))
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), 503);
            assert_eq!(response.headers()["retry-after"], "1");
            assert_eq!(response.headers()["connection"], "close");
        }
        warming.abort();
        assert!(warming.await.unwrap_err().is_cancelled());
        let ready = tokio::spawn(async move {
            let app =
                axum::Router::new().route("/health", axum::routing::get(|| async { "ready" }));
            axum::serve(tokio::net::TcpListener::from_std(socket).unwrap(), app)
                .await
                .unwrap()
        });
        let response = client
            .get(format!("http://{address}/health"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        ready.abort();
    }
}
