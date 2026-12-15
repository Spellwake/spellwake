//! Ko-fi sends form-encoded payment notifications, including the shared
//! verification token. Never log the request, recipient or claim capability.
use super::ui_surface_routes::{parse_json_body, relay_rpc};
use super::*;
use axum::{Form, extract::FromRequest};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

pub(super) struct Settings {
    verification: String,
    claim_key: [u8; 32],
    origin: String,
    sender: String,
    resend_key: String,
}

impl Settings {
    pub(super) fn from_env(origins: &[HeaderValue]) -> Result<Option<Self>, ActorError> {
        let required = |name| {
            std::env::var(name)
                .ok()
                .filter(|s| !s.trim().is_empty())
                .ok_or(ActorError::Configuration)
        };
        if std::env::var_os("SPELLWAKE_KOFI_VERIFICATION_TOKEN").is_none() {
            return Ok(None);
        }
        let verification = required("SPELLWAKE_KOFI_VERIFICATION_TOKEN")?;
        let origin = required("SPELLWAKE_KOFI_CLAIM_ORIGIN")?;
        if verification.len() < 16
            || !origin.starts_with("https://")
            || !origins.iter().any(|value| value == origin.as_str())
        {
            return Err(ActorError::Configuration);
        }
        Ok(Some(Self {
            verification,
            origin,
            claim_key: crate::capability::decode_key(&required("SPELLWAKE_KOFI_CLAIM_KEY")?)
                .map_err(|_| ActorError::Configuration)?,
            sender: required("EMAIL_FROM")?,
            resend_key: required("RESEND_API_KEY")?,
        }))
    }

    // Derive a stable link for identical retries without storing a bearer secret.
    fn token(&self, transaction: &str, email: &str) -> String {
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&self.claim_key).expect("HMAC accepts a 32-byte key");
        mac.update(b"kofi-claim-v1\0");
        mac.update(transaction.as_bytes());
        mac.update(&[0]);
        mac.update(email.as_bytes());
        URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
    }

    fn send_claim(&self, endpoint: &str, email: &str, token: &str, hash: &str) -> bool {
        let Ok(client) = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(8))
            .redirect(reqwest::redirect::Policy::none())
            .build()
        else {
            return false;
        };
        let url = format!("{}/claim/kofi#{token}", self.origin);
        let idempotency = crate::stripe::service::hash(&format!("mail/{hash}"));
        let message = json!({
            "from": self.sender,
            "to": [email],
            "subject": "Claim your Spellwake cosmetics",
            "text": format!("Open this link within 24 hours and confirm the Spellwake account that should receive your Ko-fi order.\n\n{url}\n\nKeep this link private. If you didn't place this order, ignore this email.")
        });
        client
            .post(endpoint)
            .bearer_auth(&self.resend_key)
            .header("Idempotency-Key", format!("kofi-claim/{idempotency}"))
            .json(&message)
            .send()
            .is_ok_and(|response| response.status().is_success())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delivery {
    data: String,
}

#[derive(Deserialize)]
struct Notification {
    verification_token: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct Order {
    message_id: String,
    kofi_transaction_id: String,
    timestamp: DateTime<Utc>,
    email: String,
    amount: String,
    currency: String,
    shop_items: Vec<Line>,
    is_subscription_payment: bool,
}

#[derive(Deserialize)]
struct Line {
    direct_link_code: String,
    quantity: u32,
    variation_name: Option<String>,
}

fn cents(value: &str) -> Option<u64> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, "00"));
    if whole.is_empty()
        || whole.len() > 9
        || !(1..=2).contains(&fraction.len())
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some(
        whole.parse::<u64>().ok()? * 100
            + fraction.parse::<u64>().ok()? * if fraction.len() == 1 { 10 } else { 1 },
    )
}

fn valid_reference(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn recipient(address: &str) -> Option<String> {
    let (local, domain) = address.split_once('@')?;
    if local.is_empty()
        || domain.is_empty()
        || address.len() > 254
        || !local
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_`{|}~".contains(&c))
        || !domain
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
    {
        return None;
    }
    Some(format!("{local}@{}", domain.to_ascii_lowercase()))
}

pub(super) async fn webhook(State(state): State<ApiState>, request: Request) -> Response {
    let Some(settings) = &state.config.kofi else {
        return unavailable();
    };
    if request.uri().query().is_some() || single_content_type(request.headers()).is_none() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Ok(Form(form)) = Form::<Delivery>::from_request(request, &()).await else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Ok(header) = parse_object::<Notification>(form.data.as_bytes()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let expected = Sha256::digest(settings.verification.as_bytes());
    let supplied = Sha256::digest(header.verification_token.as_bytes());
    let mismatch = expected
        .iter()
        .zip(supplied)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b));
    if mismatch != 0 {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if header.kind != "Shop Order" {
        return StatusCode::OK.into_response();
    }
    let Ok(order) = parse_object::<Order>(form.data.as_bytes()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let (Some(total), Some(email)) = (cents(&order.amount), recipient(&order.email)) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !valid_reference(&order.message_id)
        || !valid_reference(&order.kofi_transaction_id)
        || order.is_subscription_payment
        || order.shop_items.len() > 50
        || order.currency.len() != 3
        || order
            .shop_items
            .iter()
            .any(|i| !valid_reference(&i.direct_link_code))
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let items: Vec<_> = order
        .shop_items
        .iter()
        .map(|line| {
            json!({
                "code": line.direct_link_code,
                "quantity": line.quantity,
                "variant": line.variation_name.as_ref().is_some_and(|s| !s.is_empty())
            })
        })
        .collect();
    let token = settings.token(&order.kofi_transaction_id, &email);
    let Ok(hash) = crate::capability::key_hash(&token) else {
        return unavailable();
    };
    state
        .blocking(move |config| {
            let (Some(settings), Ok(client)) = (&config.kofi, config.backend("spellwake-kofi"))
            else {
                return unavailable();
            };
            let payload = json!({
                "p_ref": order.kofi_transaction_id, "p_message": order.message_id,
                "p_paid": order.timestamp, "p_currency": order.currency, "p_total": total,
                "p_items": items, "p_email_hash": crate::stripe::service::hash(&email),
                "p_claim_hash": hash
            });
            let result = client.rpc::<String>("capture_kofi_order", &payload);
            match result.as_deref() {
                Ok("paid" | "duplicate" | "reversed") => (),
                Ok("review" | "conflict") => tracing::warn!("Ko-fi payment needs manual review"),
                Ok("email") => {
                    if !settings.send_claim(crate::alerts::RESEND_API_URL, &email, &token, &hash)
                        || !matches!(
                            client.rpc::<bool>(
                                "ack_kofi_mail",
                                &json!({"p_ref":order.kofi_transaction_id})
                            ),
                            Ok(true)
                        )
                    {
                        return unavailable();
                    }
                }
                _ => return unavailable(),
            }
            StatusCode::OK.into_response()
        })
        .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Start {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    cosmetic_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    listing_id: Uuid,
    adult_confirmed: bool,
}

pub(super) async fn start(State(state): State<ApiState>, request: Request) -> Response {
    let (token, input) = match parse_json_body::<Start>(request, 1024).await {
        Ok(input) => input,
        Err(e) => return e,
    };
    if state.config.kofi.is_none() || !input.adult_confirmed {
        return fail(StatusCode::CONFLICT, "cosmetic", "unavailable");
    }
    state
        .blocking(move |config| {
            relay_rpc(
                config.actor().and_then(|client| {
                    client.authenticated_rpc(
                        &token,
                        "start_kofi_checkout",
                        &json!({"p_cosmetic":input.cosmetic_id,"p_listing":input.listing_id}),
                    )
                }),
                &[],
                StatusCode::OK,
            )
        })
        .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    token: String,
    confirm: bool,
}

pub(super) async fn claim(State(state): State<ApiState>, request: Request) -> Response {
    let (token, input) = match parse_json_body::<Claim>(request, 1024).await {
        Ok(input) => input,
        Err(e) => return e,
    };
    let Ok(hash) = crate::capability::key_hash(&input.token) else {
        return fail(StatusCode::BAD_REQUEST, "claim", "invalid");
    };
    state
        .blocking(move |config| {
            relay_rpc(
                config.actor().and_then(|client| {
                    client.authenticated_rpc(
                        &token,
                        "claim_kofi_order",
                        &json!({"p_hash":hash,"p_confirm":input.confirm}),
                    )
                }),
                &["claim"],
                StatusCode::OK,
            )
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_http::{Credentials, Mock, Step};
    use axum::body::Body;
    use tower::ServiceExt;

    fn delivery(body: Value) -> Request {
        let mut url = reqwest::Url::parse("https://example.org").unwrap();
        url.query_pairs_mut().append_pair("data", &body.to_string());
        Request::post("/v1/webhooks/kofi")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(Body::from(url.query().unwrap().to_owned()))
            .unwrap()
    }

    #[test]
    fn claim_mail_retry_is_stable_and_does_not_expose_a_capability_in_headers() {
        let settings = Settings {
            verification: String::new(),
            claim_key: [42; 32],
            origin: "https://app.example.org".into(),
            sender: "mail@example.org".into(),
            resend_key: "mail-test".into(),
        };
        let mail = Mock::new(
            (0..2)
                .map(|_| {
                    let mut step = Step::json("/emails", json!({"id":"mail-id"}));
                    step.credentials = Credentials::Bearer(settings.resend_key.clone());
                    step
                })
                .collect(),
        );
        let address = "buyer@example.org";
        let token = settings.token("order42", address);
        assert_ne!(token, settings.token("order42", "other@example.org"));
        let hash = crate::capability::key_hash(&token).unwrap();
        for _ in 0..2 {
            assert!(settings.send_claim(&format!("{}emails", mail.base), address, &token, &hash));
        }
        let calls = mail.finish();
        let key = &calls[0].1["idempotency-key"];
        assert!(!key.contains(&token) && !key.contains(&hash));
        assert_eq!(*key, calls[1].1["idempotency-key"]);
        let body: Value = serde_json::from_slice(&calls[0].2).unwrap();
        assert_eq!(body["to"], json!([address]));
        assert!(
            body["text"]
                .as_str()
                .unwrap()
                .contains(&format!("/claim/kofi#{token}"))
        );
    }

    #[tokio::test]
    async fn only_verified_shop_orders_reach_the_payment_writer() {
        let backend = Mock::new(vec![Step::json(
            "/rest/v1/rpc/capture_kofi_order",
            json!("paid"),
        )]);
        let mut config = super::super::tests::config(&backend.base);
        let secret = "synthetic-notification-key";
        config.kofi = Some(Settings {
            verification: secret.into(),
            claim_key: [7; 32],
            origin: "https://example.org".into(),
            sender: String::new(),
            resend_key: String::new(),
        });
        let app = router(config);
        for (body, status) in [
            (
                json!({"type":"Shop Order","verification_token":"wrong"}),
                StatusCode::UNAUTHORIZED,
            ),
            (
                json!({"type":"Donation","verification_token":secret}),
                StatusCode::OK,
            ),
            (
                json!({"type":"Shop Order","verification_token":secret}),
                StatusCode::BAD_REQUEST,
            ),
            (
                json!({
                    "type":"Shop Order","verification_token":secret,
                    "message_id":"message-1","kofi_transaction_id":"order-1",
                    "timestamp":"2026-12-15T16:20:00Z","email":"Buyer+cart@EXAMPLE.org",
                    "currency":"USD","amount":"3.05","is_subscription_payment":false,
                    "shop_items":[{"direct_link_code":"sleeve1","quantity":1}],
                    "message":"private note"
                }),
                StatusCode::OK,
            ),
        ] {
            let response = app.clone().oneshot(delivery(body)).await.unwrap();
            assert_eq!(response.status(), status);
        }
        let requests = backend.finish();
        let payload: Value = serde_json::from_slice(&requests[0].2).unwrap();
        assert_eq!(payload["p_total"], 305);
        assert_eq!(
            payload["p_email_hash"],
            crate::stripe::service::hash("Buyer+cart@example.org")
        );
        assert_eq!(
            payload["p_items"],
            json!([{"code":"sleeve1","quantity":1,"variant":false}])
        );
        for private in [secret, "Buyer", "private note"] {
            assert!(!payload.to_string().contains(private));
        }
    }

    #[test]
    fn exact_price_and_recipient() {
        assert_eq!(cents("3.05"), Some(305));
        assert_eq!(cents("3.5"), Some(350));
        assert_eq!(cents("3"), Some(300));
        for value in ["1e2", "0.009", "-1", "3.", "3,00", "1.2.3"] {
            assert_eq!(cents(value), None);
        }
        assert_eq!(
            recipient("Me+game@EXAMPLE.org").as_deref(),
            Some("Me+game@example.org")
        );
        assert_eq!(recipient("a@b.org,c@d.org"), None);
    }
}
