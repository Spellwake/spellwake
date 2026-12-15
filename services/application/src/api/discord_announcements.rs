//! A webhook URL is a credential. Never log the request, response body or transport error.
use super::*;
use crate::{
    backend::BackendError,
    http_transport::{bounded_body, standard_client},
};
use reqwest::Url;

pub(super) struct Webhook(Url);

impl Webhook {
    pub(super) fn parse(raw: &str) -> Result<Self, ActorError> {
        let (id, token) = raw
            .strip_prefix("https://discord.com/api/webhooks/")
            .and_then(|path| path.split_once('/'))
            .ok_or(ActorError::Configuration)?;
        if id.parse::<u64>().is_err()
            || !id.bytes().all(|b| b.is_ascii_digit())
            || token.is_empty()
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            || matches!(token, "." | "..")
        {
            return Err(ActorError::Configuration);
        }
        Url::parse(raw)
            .map(Self)
            .map_err(|_| ActorError::Configuration)
    }
}

#[derive(Deserialize)]
struct Claim {
    notice: Option<Notice>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Notice {
    claim: Uuid,
    title: String,
    summary: String,
    effective_at: Option<i64>,
    closes_at: Option<i64>,
}

impl Notice {
    fn payload(&self) -> Value {
        let mut fields = Vec::new();
        for (name, time) in [
            ("Effective", self.effective_at),
            ("Voting closes", self.closes_at),
        ] {
            if let Some(seconds) = time {
                fields.push(json!({"name":name, "value":format!("<t:{seconds}:F>")}));
            }
        }
        json!({
            "allowed_mentions": {"parse":[]},
            "embeds": [{"title":self.title, "description":self.summary, "fields":fields}]
        })
    }
}

pub(super) fn reconcile(config: &ApiConfig) -> Response {
    let Some(hook) = &config.discord_announcements else {
        return success(json!({"status":"disabled"}));
    };
    match deliver(config, hook) {
        Ok(status) => success(json!({"status":status})),
        Err(err) => {
            tracing::error!(%err, "Discord announcement reconciliation failed");
            unavailable()
        }
    }
}

fn rate_limit_seconds(reply: reqwest::blocking::Response) -> Option<i32> {
    let seconds = reply
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| {
            let body = bounded_body(reply, 4096).ok()?;
            serde_json::from_slice::<Value>(&body).ok()?["retry_after"].as_f64()
        })?;
    seconds.is_finite().then(|| seconds.ceil() as i32)
}

fn deliver(config: &ApiConfig, hook: &Webhook) -> Result<String, BackendError> {
    let backend = BackendClient::new(
        config.backend_config()?,
        "spellwake-discord-announcements",
        Duration::from_secs(4),
    )?;
    let http = standard_client(
        HeaderMap::new(),
        "Spellwake announcements",
        Duration::from_secs(8),
    )
    .map_err(|_| BackendError::Configuration)?;
    let claim: Claim = backend.rpc("claim_discord_announcement", &json!({}))?;
    let Some(notice) = claim.notice else {
        return Ok("idle".into());
    };

    // wait=true requests a confirmed send. A lost acknowledgement is ambiguous,
    // so leave it for operator review rather than replaying a possible public post.
    let response = http
        .post(hook.0.clone())
        .query(&[("wait", "true")])
        .json(&notice.payload())
        .send();
    let (status, retry_after) = match response {
        Ok(reply) => {
            let status = reply.status();
            let delay = if status == StatusCode::TOO_MANY_REQUESTS {
                rate_limit_seconds(reply)
            } else {
                None
            };
            (Some(status.as_u16()), delay)
        }
        Err(err) if err.is_connect() => (Some(0), None),
        Err(_) => (None, None),
    };
    let outcome: String = backend.rpc(
        "finish_discord_announcement",
        &json!({
            "p_claim":notice.claim, "p_status":status, "p_retry_after":retry_after
        }),
    )?;
    if outcome != "sent" {
        tracing::warn!(?status, %outcome, "Discord announcement was not confirmed");
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_http::{Credentials, Mock, Step};
    use axum::body::Body;
    use tower::ServiceExt;

    #[test]
    fn webhook_accepts_only_discord_execution_urls() {
        let origin = "https://discord.com/api/webhooks";
        assert!(Webhook::parse(&format!("{origin}/123/fixture_t-oken")).is_ok());
        for url in [
            "http://discord.com/api/webhooks/123/fixture",
            "https://discord.com.example.org/api/webhooks/123/fixture",
            "https://discord.com@localhost/api/webhooks/123/fixture",
        ] {
            assert!(Webhook::parse(url).is_err());
        }
        for path in [
            "abc/token",
            "123/",
            "123/../other",
            "123/test?wait=false",
            "123/test#frag",
        ] {
            assert!(Webhook::parse(&format!("{origin}/{path}")).is_err());
        }
    }

    async fn wake(cfg: ApiConfig, secret: &str) -> Response {
        router(cfg)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/internal/reconcile")
                    .header("x-spellwake-reconcile", secret)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"domains":["discord_announcements"]}"#))
                    .unwrap(),
            )
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn disabled_or_unauthorized_wakes_never_claim() {
        let backend = Mock::new(vec![]);
        let secret = "a".repeat(64);
        for authorized in [false, true] {
            let mut cfg = super::super::tests::config(&backend.base);
            cfg.reconcile_secret = Some(secret.clone());
            let response = wake(cfg, if authorized { &secret } else { "invalid" }).await;
            assert_eq!(
                response.status(),
                if authorized {
                    StatusCode::OK
                } else {
                    StatusCode::UNAUTHORIZED
                }
            );
        }
        backend.finish();
    }

    #[tokio::test]
    async fn sends_only_public_copy_and_reports_delivery_without_credentials() {
        for (code, outcome) in [
            (200, "sent"),
            (429, "retry"),
            (404, "failed"),
            (503, "retry"),
            (0, "unconfirmed"),
        ] {
            let claim = Uuid::new_v4();
            let backend = Mock::new(vec![
                Step::json(
                    "/rest/v1/rpc/claim_discord_announcement",
                    json!({"notice":{
                        "claim":claim,"title":"Site update","summary":"Details @everyone",
                        "effectiveAt":null,"closesAt":1800000000
                    }}),
                ),
                Step::json("/rest/v1/rpc/finish_discord_announcement", json!(outcome)),
            ]);
            let mut post = Step::json("/hook?wait=true", json!({"id":"123"}));
            post.credentials = Credentials::None;
            post.status = code;
            post.drop_ack = code == 0;
            if code == 429 {
                post.response_headers
                    .push(("Retry-After".into(), "135".into()));
            }
            let discord = Mock::new(vec![post]);
            let secret = "a".repeat(64);
            let mut cfg = super::super::tests::config(&backend.base);
            cfg.reconcile_secret = Some(secret.clone());
            cfg.discord_announcements = Some(Webhook(
                Url::parse(&discord.base).unwrap().join("hook").unwrap(),
            ));
            let response = wake(cfg, &secret).await;
            assert_eq!(response.status(), StatusCode::OK);
            let sent = discord.finish();
            assert_eq!(
                serde_json::from_slice::<Value>(&sent[0].2).unwrap(),
                json!({
                    "allowed_mentions":{"parse":[]},
                    "embeds":[{"title":"Site update","description":"Details @everyone",
                        "fields":[{"name":"Voting closes","value":"<t:1800000000:F>"}]}]
                })
            );
            let calls = backend.finish();
            assert_eq!(
                serde_json::from_slice::<Value>(&calls[1].2).unwrap(),
                json!({
                    "p_claim":claim,"p_status":(code != 0).then_some(code),
                    "p_retry_after":(code == 429).then_some(135)
                })
            );
        }
    }
}
