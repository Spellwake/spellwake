//! A compatibility check for new play, never an authorization credential.
//! Existing game traffic, reconnect, queue cancellation and disposition reads
//! must continue even for clients predating the version header.
use super::{ActorError, HeaderMap, Method, Request, Response, StatusCode, fail};
use axum::extract::MatchedPath;
use axum::http::HeaderName;

pub(super) const HEADER: HeaderName = HeaderName::from_static("x-spellwake-version");

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Version([u32; 3]);

impl Version {
    fn parse(value: &str) -> Option<Self> {
        let mut fields = value.split('.');
        let mut version = [0; 3];
        for number in &mut version {
            let field = fields.next()?;
            if field.len() > 10
                || !field.bytes().all(|b| b.is_ascii_digit())
                || (field.len() > 1 && field.starts_with('0'))
            {
                return None;
            }
            *number = field.parse().ok()?;
        }
        fields.next().is_none().then_some(Self(version))
    }

    pub(super) fn release_floor(configured: Option<&str>) -> Result<Self, ActorError> {
        let release =
            Self::parse(env!("SPELLWAKE_PLAY_VERSION")).ok_or(ActorError::Configuration)?;
        match configured {
            Some(value) => Self::parse(value)
                .map(|minimum| minimum.max(release))
                .ok_or(ActorError::Configuration),
            None => Ok(release),
        }
    }

    pub(super) fn from_env() -> Result<Self, ActorError> {
        match std::env::var("SPELLWAKE_MIN_PLAY_VERSION") {
            Ok(value) => Self::release_floor(Some(&value)),
            Err(std::env::VarError::NotPresent) => Self::release_floor(None),
            Err(_) => Err(ActorError::Configuration),
        }
    }
}

pub(super) fn outdated(minimum: Option<Version>, headers: &HeaderMap) -> bool {
    let Some(minimum) = minimum else { return false };
    let mut values = headers.get_all(HEADER).iter();
    let version = values
        .next()
        .and_then(|v| v.to_str().ok())
        .and_then(Version::parse);
    values.next().is_some() || version.is_none_or(|v| v < minimum)
}

pub(super) fn reject() -> Response {
    fail(StatusCode::CONFLICT, "update", "required")
}

pub(super) fn blocks(minimum: Option<Version>, request: &Request) -> bool {
    // Mixed room commands and existing event lobby actions are checked in
    // their handlers, where the command and authenticated seat are available.
    request.method() == Method::POST
        && minimum.is_some()
        && matches!(
            request
                .extensions()
                .get::<MatchedPath>()
                .map(MatchedPath::as_str),
            Some(
                "/v1/queue"
                    | "/v1/open-play/quick-test"
                    | "/v1/events"
                    | "/v1/events/{event}/join"
                    | "/v1/events/limited/{event}/enroll"
                    | "/v1/events/swiss/{tournament}/register"
                    | "/v1/rooms/{room}/join"
                    | "/v1/rooms/{room}/force-start"
                    | "/v1/rooms/{room}/draft/start"
            )
        )
        && outdated(minimum, request.headers())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{router, tests::config};
    use axum::body::{Body, to_bytes};
    use serde_json::json;
    use tower::ServiceExt;

    #[test]
    fn release_is_the_minimum_even_without_an_override() {
        let release = Version::parse(env!("SPELLWAKE_PLAY_VERSION")).unwrap();
        assert!(Version::release_floor(None).unwrap() == release);
        assert!(Version::release_floor(Some("0.0.0")).unwrap() == release);
        assert!(Version::release_floor(Some("9999.0.0")).unwrap() >= Version([9999, 0, 0]));
        assert!(Version::release_floor(Some("invalid")).is_err());
    }

    #[test]
    fn requires_one_canonical_version_only_when_configured() {
        let minimum = Version::parse("1.9.10");
        let mut headers = HeaderMap::new();
        assert!(!outdated(None, &headers));
        assert!(outdated(minimum, &headers));
        for value in [
            "1.9.9",
            "1.09.10",
            "1.9",
            "1.9.11.0",
            "+1.9.12",
            "1.10.0-beta",
            "4294967296.0.0",
        ] {
            headers.insert(HEADER, value.parse().unwrap());
            assert!(outdated(minimum, &headers));
        }
        for value in ["1.9.10", "1.10.0", "2.0.0"] {
            headers.insert(HEADER, value.parse().unwrap());
            assert!(!outdated(minimum, &headers));
        }
        headers.append(HEADER, "2.0.0".parse().unwrap());
        assert!(outdated(minimum, &headers));
    }

    #[tokio::test]
    async fn rejects_stale_admissions_before_writes_without_intercepting_gameplay() {
        let mut cfg = config("http://127.0.0.1:1");
        cfg.min_play_version = Version::parse("1.10.0");
        let app = router(cfg);
        let id = "00000000-0000-4000-8000-000000000001";
        for path in [
            "queue",
            "open-play/quick-test",
            "events",
            "events/a/join",
            "events/a/start",
            "events/limited/a/enroll",
            "events/swiss/a/register",
            "rooms/a/join",
            "rooms/a/force-start",
            "rooms/a/draft/start",
            "events/a/ready",
            "events/a/countdown",
            "rooms/commands",
            "events/a/leave",
            "games/a/reconnect",
            "games/a/commands",
            "rooms/a/ready",
            "queue/a/cancel",
        ] {
            let url = format!("/v1/{}", path.replace("/a/", &format!("/{id}/")));
            let input = match path {
                "events/a/ready" => json!({"ready":true}),
                "events/a/countdown" => json!({"cancel":false}),
                "rooms/commands" => json!({"kind":"create","command":{
                    "requestId":id,"formatId":id,"profileId":id,"mode":"open",
                    "competitive":false,"visibility":"public"
                }}),
                _ => json!({}),
            };
            for version in [None, Some("1.9.9"), Some("1.10.0")] {
                let mut builder = Request::post(&url).header("content-type", "application/json");
                if let Some(value) = version {
                    builder = builder.header(HEADER, value);
                }
                // No identity or network is necessary for admission-only routes.
                if matches!(
                    path,
                    "events/a/start" | "events/a/ready" | "events/a/countdown" | "rooms/commands"
                ) && version != Some("1.10.0")
                {
                    builder = builder.header("authorization", "Bearer fixture");
                }
                let response = app
                    .clone()
                    .oneshot(builder.body(Body::from(input.to_string())).unwrap())
                    .await
                    .unwrap();
                let expected = version != Some("1.10.0")
                    && !matches!(
                        path,
                        "events/a/leave"
                            | "games/a/reconnect"
                            | "games/a/commands"
                            | "rooms/a/ready"
                            | "queue/a/cancel"
                    );
                let body = to_bytes(response.into_body(), 65536).await.unwrap();
                let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(
                    value == json!({"status":"fail","data":{"update":"required"}}),
                    expected,
                    "{path} {version:?}: {value}"
                );
            }
        }
    }
}
