//! Controlled Storage responses, not managed Storage qualification.
use super::*;
use crate::{
    backend::BackendConfig,
    test_http::{Mock, Step},
};
use serde_json::json;
use std::time::Duration;

fn backend(mock: &Mock) -> BackendClient {
    BackendClient::new(
        BackendConfig::new(&mock.base, "sb_secret_test_only").unwrap(),
        "storage-shape-test",
        Duration::from_secs(1),
    )
    .unwrap()
}

#[test]
fn a_reused_mock_port_must_verify_the_new_bucket_policy() {
    // Keep the listener open so both providers receive exactly the same address.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let provider = |public| {
        Mock::on_listener(
            listener.try_clone().unwrap(),
            vec![Step::get(
                "/storage/v1/bucket/evidence".into(),
                200,
                serde_json::to_vec(&json!({"id":"evidence", "public":public})).unwrap(),
            )],
            |_| {},
            Duration::from_secs(2),
        )
    };
    let first = provider(false);
    let client = backend(&first);
    private_bucket(&client, "evidence").unwrap();
    private_bucket(&client, "evidence").unwrap();
    assert_eq!(first.finish().len(), 1);

    let second = provider(true);
    assert!(matches!(
        private_bucket(&backend(&second), "evidence"),
        Err(StorageError::Contract)
    ));
    assert_eq!(second.finish().len(), 1);
}

#[test]
fn source_objects_bucket_authority_rejects_arrays_and_duplicate_consumed_keys() {
    for (raw, valid) in [
        (
            r#"{"id":"evidence","public":false,"extension":{"x":1}}"#,
            true,
        ),
        (r#"["evidence",false]"#, false),
        (r#"{"id":"evidence","public":true}"#, false),
        (r#"{"id":"other","id":"evidence","public":false}"#, false),
        (r#"{"id":"evidence","public":true,"public":false}"#, false),
        (r#"{"id":"evidence","public":false,"public":false}"#, false),
        (r#"{"id":"evidence","public":null}"#, false),
        (r#"{"id":"evidence"}"#, false),
    ] {
        let mock = Mock::new(vec![Step::get(
            "/storage/v1/bucket/evidence".into(),
            200,
            raw.as_bytes().to_vec(),
        )]);
        let client = backend(&mock);
        if valid {
            assert!(private_bucket(&client, "evidence").is_ok());
        } else {
            // A malformed privacy assertion must stop before DELETE/object reads.
            assert!(delete_private_object(&client, "evidence", "payments/test.json").is_err());
        }
        assert_eq!(mock.finish().len(), 1);
    }
}

#[test]
fn source_objects_absence_proof_rejects_ambiguous_codes_and_keeps_http_status_rules() {
    let key = format!("payments/stripe/{}.json", "a".repeat(64));
    for (status, raw, absent) in [
        (404, r#"unparsed HTTP 404 body"#, true),
        (
            400,
            r#"{"code":"NoSuchKey","statusCode":"404","message":"extra"}"#,
            true,
        ),
        (400, r#"["NoSuchKey","404"]"#, false),
        (
            400,
            r#"{"code":"AccessDenied","code":"NoSuchKey","statusCode":"404"}"#,
            false,
        ),
        (
            400,
            r#"{"code":"NoSuchKey","statusCode":"403","statusCode":"404"}"#,
            false,
        ),
        (400, r#"{"code":"NoSuchKey","statusCode":404}"#, false),
        (400, r#"{"code":"NoSuchKey"}"#, false),
        (400, r#"{"code":"AccessDenied","statusCode":"404"}"#, false),
        (200, r#"still present"#, false),
    ] {
        let mut deleted = Step::json("/storage/v1/object/evidence", json!([]));
        deleted.method = "DELETE";
        deleted.expect = Some(serde_json::to_vec(&json!({"prefixes":[key]})).unwrap());
        let mock = Mock::new(vec![
            Step::get(
                "/storage/v1/bucket/evidence".into(),
                200,
                br#"{"id":"evidence","public":false}"#.to_vec(),
            ),
            deleted,
            Step::get(
                format!("/storage/v1/object/authenticated/evidence/{key}"),
                status,
                raw.as_bytes().to_vec(),
            ),
        ]);
        assert_eq!(
            delete_private_object(&backend(&mock), "evidence", &key).is_ok(),
            absent,
            "{status}: {raw}"
        );
        assert_eq!(mock.finish().len(), 3);
    }
}

#[test]
fn retain_new_bytes_fast_skips_readback_on_2xx_and_verifies_on_409() {
    let key = format!("native/{}.json", "b".repeat(64));
    let payload = br#"{"hello":"world"}"#;

    let upload_path = format!("/storage/v1/object/evidence/{key}");
    // 2xx POST skips redundant GET readback (only bucket check + POST = 2 requests).
    let mock_ok = Mock::new(vec![
        Step::get(
            "/storage/v1/bucket/evidence".into(),
            200,
            br#"{"id":"evidence","public":false}"#.to_vec(),
        ),
        Step::json(&upload_path, json!({"Key": format!("evidence/{key}")})),
    ]);
    retain_new_bytes_fast(&backend(&mock_ok), "evidence", &key, payload).unwrap();
    assert_eq!(mock_ok.finish().len(), 2);

    // 409 conflict falls back to authenticated exact-byte SHA-256 readback (3 requests).
    let mut conflict = Step::json(
        &upload_path,
        json!({"statusCode": "409", "error": "Duplicate"}),
    );
    conflict.status = 409;
    let mock_conflict = Mock::new(vec![
        Step::get(
            "/storage/v1/bucket/evidence".into(),
            200,
            br#"{"id":"evidence","public":false}"#.to_vec(),
        ),
        conflict,
        Step::get(
            format!("/storage/v1/object/authenticated/evidence/{key}"),
            200,
            payload.to_vec(),
        ),
    ]);
    retain_new_bytes_fast(&backend(&mock_conflict), "evidence", &key, payload).unwrap();
    assert_eq!(mock_conflict.finish().len(), 3);
}
