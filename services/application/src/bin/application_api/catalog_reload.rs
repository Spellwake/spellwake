//! Refresh only a dynamic Commander server, retaining the last verified router
//! until the next registry, admission evidence and AI driver are all ready.
use axum::{Router, extract::Request};
use spellwake_application::{
    ai_runtime::AiRuntimeService,
    api::{ApiConfig, RouterResources},
    automation_sync::creature_rules,
};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::{sync::watch, task::JoinHandle};
use tower::ServiceExt;

type Ai = Option<Arc<AiRuntimeService>>;
struct Candidate {
    rules: Arc<CreatureTypeVocabulary>,
    app: Router,
    ai: Ai,
}

fn prepare(
    active: &CreatureTypeVocabulary,
    _bind: SocketAddr,
    resources: RouterResources,
    shutdown: watch::Receiver<bool>,
) -> Result<Option<Candidate>, &'static str> {
    let Some(expected) = creature_rules::successor(active)? else {
        return Ok(None);
    };
    // BootRules::select keeps the active creature-type vocabulary while Commander games are active.
    let startup = spellwake_application::native_game::ReleaseStartup::new(shutdown);
    let config =
        ApiConfig::prepare_from_env(&startup).map_err(|_| "catalog_configuration_rejected")?;
    let rules = config
        .dynamic_table_rules()
        .ok_or("dynamic_rules_disabled")?;
    if rules.id() != expected {
        return Err("catalog_changed_during_reload");
    }
    #[cfg(debug_assertions)]
    let config = config.with_local_developer_tools(_bind);
    let ai = config
        .build_ai_runtime()
        .map_err(|_| "updated_ai_unavailable")?;
    let config = if let Some(ref svc) = ai {
        config.with_ai_wake(svc.wake_handle())
    } else {
        config
    };
    let candidate = Candidate {
        rules,
        ai,
        app: resources.reload(config),
    };
    startup.activate()?;
    Ok(Some(candidate))
}

fn dispatch(rx: watch::Receiver<Router>) -> Router {
    Router::new().fallback_service(tower::service_fn(move |request: Request| {
        let current = rx.borrow().clone();
        current.oneshot(request)
    }))
}

pub(super) fn serve(
    app: Router,
    rules: Option<Arc<CreatureTypeVocabulary>>,
    ai: Ai,
    mut shutdown: watch::Receiver<bool>,
    bind: SocketAddr,
    resources: RouterResources,
) -> (Router, JoinHandle<()>) {
    let Some(mut active) = rules else {
        return (
            app,
            tokio::spawn(async move {
                if let Some(service) = ai {
                    service.run_supervisor(shutdown).await;
                }
            }),
        );
    };
    let (tx, rx) = watch::channel(app);
    let task = tokio::spawn(async move {
        let mut next_ai = ai;
        loop {
            let (stop, stopped) = watch::channel(false);
            let driver = next_ai
                .take()
                .map(|svc| tokio::spawn(svc.run_supervisor(stopped)));
            let candidate = loop {
                tokio::select! {
                    _=shutdown.changed()=>break None,
                    _=tokio::time::sleep(Duration::from_secs(3600))=>{}
                }
                let stop_reload = shutdown.clone();
                let current = Arc::clone(&active);
                let resources = resources.clone();
                let result = tokio::task::spawn_blocking(move || {
                    std::thread::Builder::new()
                        .name("catalog-reload".into())
                        .stack_size(64 * 1024 * 1024)
                        .spawn(move || prepare(&current, bind, resources, stop_reload))
                        .map_err(|_| "reload_spawn_failed")?
                        .join()
                        .map_err(|_| "reload_worker_failed")?
                })
                .await;
                match result {
                    Ok(Ok(Some(candidate))) => break Some(candidate),
                    Ok(Ok(None)) => {}
                    Ok(Err(code)) => tracing::warn!(code, "keeping current Commander release"),
                    Err(error) => tracing::error!(%error,"catalog monitor failed"),
                }
            };
            let _ = stop.send(true);
            if let Some(driver) = driver {
                let _ = driver.await;
            }
            let Some(candidate) = candidate else {
                break;
            };
            active = candidate.rules;
            next_ai = candidate.ai;
            let retired = tx.send_replace(candidate.app);
            tokio::task::spawn_blocking(move || drop(retired))
                .await
                .ok();
            tracing::info!(
                revision = active.rules_revision(),
                "activated Commander rules"
            );
        }
    });
    (dispatch(rx), task)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn swaps_request_generation_without_rebinding() {
        let (tx, rx) = watch::channel(
            Router::new().route("/health", axum::routing::get(|| async { "first" })),
        );
        let app = dispatch(rx);
        for label in ["first", "second"] {
            let request = Request::builder()
                .uri("/health")
                .body(axum::body::Body::empty())
                .unwrap();
            let result = app.clone().oneshot(request).await.unwrap();
            assert_eq!(
                axum::body::to_bytes(result.into_body(), 64).await.unwrap(),
                label
            );
            let _ = tx.send_replace(
                Router::new().route("/health", axum::routing::get(|| async { "second" })),
            );
        }
    }
}
