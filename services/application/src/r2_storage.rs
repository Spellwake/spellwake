//! Minimal AWS Signature Version 4 S3/Cloudflare R2 client for content-addressed
//! native game artifacts. Offloads high-frequency immutable blob PUT/GET traffic
//! off Supabase Storage (which writes metadata to Postgres) onto object storage
//! with zero Postgres involvement.
use crate::{
    http_transport::bounded_body,
    private_storage::{StorageError, bucket_name},
};
use chrono::Utc;
use hmac::{Hmac, KeyInit, Mac};
use reqwest::{Method, StatusCode, Url, blocking::Client, redirect::Policy};
use sha2::{Digest, Sha256};
use std::{fmt, time::Duration};

type HmacSha256 = Hmac<Sha256>;

const EMPTY_BODY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const DEFAULT_R2_REGION: &str = "auto";
const R2_TIMEOUT: Duration = Duration::from_secs(30);
const R2_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub(crate) struct R2Config {
    endpoint: Url,
    bucket: String,
    access_key_id: String,
    secret_access_key: String,
    region: String,
}

struct SignInput<'a> {
    method: &'a str,
    canonical_uri: &'a str,
    host: &'a str,
    amz_date: &'a str,
    date_stamp: &'a str,
    payload_hash: &'a str,
    content_type: Option<&'a str>,
}

impl fmt::Debug for R2Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("R2Config")
            .field("endpoint", &self.endpoint.origin().ascii_serialization())
            .field("bucket", &self.bucket)
            .field("region", &self.region)
            .finish_non_exhaustive()
    }
}

impl R2Config {
    pub(crate) fn new(
        endpoint: &str,
        bucket: &str,
        access_key_id: &str,
        secret_access_key: &str,
        region: &str,
    ) -> Result<Self, StorageError> {
        let parsed = Url::parse(endpoint.trim()).map_err(|_| StorageError::Contract)?;
        let loopback = matches!(
            parsed.host_str(),
            Some("127.0.0.1" | "[::1]" | "::1" | "localhost")
        );
        if !(parsed.scheme() == "https" || (parsed.scheme() == "http" && loopback))
            || parsed.host_str().is_none()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
            || parsed.path() != "/"
        {
            return Err(StorageError::Contract);
        }
        let bucket = bucket.trim();
        let access_key_id = access_key_id.trim();
        let secret_access_key = secret_access_key.trim();
        let region = region.trim();
        if !bucket_name(bucket)
            || access_key_id.is_empty()
            || secret_access_key.is_empty()
            || region.is_empty()
            || !region
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(StorageError::Contract);
        }
        Ok(Self {
            endpoint: parsed,
            bucket: bucket.to_owned(),
            access_key_id: access_key_id.to_owned(),
            secret_access_key: secret_access_key.to_owned(),
            region: region.to_owned(),
        })
    }

    /// Load optional Cloudflare R2 credentials from environment.
    /// Returns `Ok(None)` when all four variables are unset; rejects partial or
    /// malformed configuration fail-closed.
    pub(crate) fn from_env() -> Result<Option<Self>, StorageError> {
        let read = |name: &str| {
            std::env::var(name)
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let endpoint = read("SPELLWAKE_R2_ENDPOINT");
        let bucket = read("SPELLWAKE_R2_BUCKET");
        let key_id = read("SPELLWAKE_R2_ACCESS_KEY_ID");
        let secret = read("SPELLWAKE_R2_SECRET_ACCESS_KEY");
        match (endpoint, bucket, key_id, secret) {
            (None, None, None, None) => Ok(None),
            (Some(endpoint), Some(bucket), Some(key_id), Some(secret)) => {
                let region =
                    read("SPELLWAKE_R2_REGION").unwrap_or_else(|| DEFAULT_R2_REGION.to_owned());
                Ok(Some(Self::new(
                    &endpoint, &bucket, &key_id, &secret, &region,
                )?))
            }
            _ => Err(StorageError::Contract),
        }
    }
}

pub(crate) struct R2Client {
    config: R2Config,
    http: Client,
}

impl R2Client {
    pub(crate) fn new(config: R2Config) -> Result<Self, StorageError> {
        let http = Client::builder()
            .redirect(Policy::none())
            .connect_timeout(R2_CONNECT_TIMEOUT)
            .timeout(R2_TIMEOUT)
            .pool_max_idle_per_host(64)
            .user_agent("spellwake-r2-artifacts/1")
            .build()
            .map_err(StorageError::from)?;
        Ok(Self { config, http })
    }

    pub(crate) fn bucket(&self) -> &str {
        &self.config.bucket
    }

    fn validate_key(key: &str) -> Result<(), StorageError> {
        if key.is_empty()
            || key.len() > 512
            || key
                .split('/')
                .any(|part| part.is_empty() || part == "." || part == "..")
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-'))
        {
            return Err(StorageError::Contract);
        }
        Ok(())
    }

    fn canonical_path(&self, key: &str) -> Result<(Url, String), StorageError> {
        Self::validate_key(key)?;
        let path = format!("/{}/{key}", self.config.bucket);
        let url = self
            .config
            .endpoint
            .join(path.trim_start_matches('/'))
            .map_err(|_| StorageError::Contract)?;
        if url.origin() != self.config.endpoint.origin() {
            return Err(StorageError::Contract);
        }
        Ok((url, path))
    }

    fn host_header(&self) -> Result<String, StorageError> {
        let host = self
            .config
            .endpoint
            .host_str()
            .ok_or(StorageError::Contract)?;
        Ok(match self.config.endpoint.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        })
    }

    fn sign(&self, input: &SignInput<'_>) -> Result<String, StorageError> {
        let SignInput {
            method,
            canonical_uri,
            host,
            amz_date,
            date_stamp,
            payload_hash,
            content_type,
        } = *input;
        let (canonical_headers, signed_headers) = match content_type {
            Some(ct) => (
                format!(
                    "content-type:{ct}\nhost:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n"
                ),
                "content-type;host;x-amz-content-sha256;x-amz-date",
            ),
            None => (
                format!(
                    "host:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n"
                ),
                "host;x-amz-content-sha256;x-amz-date",
            ),
        };
        let canonical_request = format!(
            "{method}\n{canonical_uri}\n\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
        );
        let canonical_hash = hex_lower(&Sha256::digest(canonical_request.as_bytes()));
        let credential_scope = format!("{date_stamp}/{}/s3/aws4_request", self.config.region);
        let string_to_sign =
            format!("AWS4-HMAC-SHA256\n{amz_date}\n{credential_scope}\n{canonical_hash}");

        let k_secret = format!("AWS4{}", self.config.secret_access_key);
        let k_date = hmac_sha256(k_secret.as_bytes(), date_stamp.as_bytes())?;
        let k_region = hmac_sha256(&k_date, self.config.region.as_bytes())?;
        let k_service = hmac_sha256(&k_region, b"s3")?;
        let k_signing = hmac_sha256(&k_service, b"aws4_request")?;
        let signature = hex_lower(&hmac_sha256(&k_signing, string_to_sign.as_bytes())?);

        Ok(format!(
            "AWS4-HMAC-SHA256 Credential={}/{credential_scope}, SignedHeaders={signed_headers}, Signature={signature}",
            self.config.access_key_id
        ))
    }

    /// Store immutable content-addressed JSON bytes in R2. R2 validates
    /// `x-amz-content-sha256` server-side on every PUT.
    pub(crate) fn put_bytes(&self, key: &str, bytes: &[u8]) -> Result<(), StorageError> {
        let (url, canonical_uri) = self.canonical_path(key)?;
        let host = self.host_header()?;
        let now = Utc::now();
        let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
        let date_stamp = now.format("%Y%m%d").to_string();
        let payload_hash = hex_lower(&Sha256::digest(bytes));
        let auth = self.sign(&SignInput {
            method: "PUT",
            canonical_uri: &canonical_uri,
            host: &host,
            amz_date: &amz_date,
            date_stamp: &date_stamp,
            payload_hash: &payload_hash,
            content_type: Some("application/json"),
        })?;
        let response = self
            .http
            .request(Method::PUT, url)
            .header("Host", &host)
            .header("Content-Type", "application/json")
            .header("x-amz-content-sha256", &payload_hash)
            .header("x-amz-date", &amz_date)
            .header("Authorization", auth)
            .body(bytes.to_vec())
            .send()
            .map_err(StorageError::from)?;
        if !response.status().is_success() {
            return Err(StorageError::Status(response.status()));
        }
        Ok(())
    }

    /// Fetch content-addressed bytes from R2 and verify exact byte length and
    /// SHA-256 digest. Returns `Ok(None)` on HTTP 404 so callers can fall back
    /// to Supabase Storage for pre-cutover historical matches.
    pub(crate) fn get_bytes(
        &self,
        key: &str,
        expected_size: u64,
        expected_hash: &[u8; 32],
    ) -> Result<Option<Vec<u8>>, StorageError> {
        let (url, canonical_uri) = self.canonical_path(key)?;
        let host = self.host_header()?;
        let now = Utc::now();
        let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
        let date_stamp = now.format("%Y%m%d").to_string();
        let auth = self.sign(&SignInput {
            method: "GET",
            canonical_uri: &canonical_uri,
            host: &host,
            amz_date: &amz_date,
            date_stamp: &date_stamp,
            payload_hash: EMPTY_BODY_SHA256,
            content_type: None,
        })?;
        let response = self
            .http
            .request(Method::GET, url)
            .header("Host", &host)
            .header("x-amz-content-sha256", EMPTY_BODY_SHA256)
            .header("x-amz-date", &amz_date)
            .header("Authorization", auth)
            .send()
            .map_err(StorageError::from)?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(StorageError::Status(response.status()));
        }
        let body = bounded_body(response, expected_size).map_err(StorageError::Read)?;
        if u64::try_from(body.len()).ok() != Some(expected_size) {
            return Err(StorageError::Mismatch);
        }
        let actual = Sha256::digest(&body);
        if actual.as_slice() != expected_hash.as_slice() {
            return Err(StorageError::Mismatch);
        }
        Ok(Some(body))
    }
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Result<[u8; 32], StorageError> {
    let mut mac = HmacSha256::new_from_slice(key).map_err(|_| StorageError::Contract)?;
    mac.update(data);
    let out = mac.finalize().into_bytes();
    let mut bytes = [0u8; 32];
    bytes.copy_from_slice(&out);
    Ok(bytes)
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::HashMap,
        io::{Read, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
        thread,
    };

    #[test]
    fn r2_sigv4_signature_is_deterministic_and_well_formed() {
        let cfg = R2Config::new(
            "https://example.r2.cloudflarestorage.com",
            "spellwake-artifacts",
            "AKIAEXAMPLE",
            "SECRETEXAMPLE",
            "auto",
        )
        .unwrap();
        let client = R2Client::new(cfg).unwrap();
        let auth = client
            .sign(&SignInput {
                method: "PUT",
                canonical_uri: "/spellwake-artifacts/g/c/state/abc.json",
                host: "example.r2.cloudflarestorage.com",
                amz_date: "20261223T120000Z",
                date_stamp: "20261223",
                payload_hash: EMPTY_BODY_SHA256,
                content_type: Some("application/json"),
            })
            .unwrap();
        assert!(auth.starts_with(
            "AWS4-HMAC-SHA256 Credential=AKIAEXAMPLE/20261223/auto/s3/aws4_request, SignedHeaders=content-type;host;x-amz-content-sha256;x-amz-date, Signature="
        ));
        let sig = auth.rsplit("Signature=").next().unwrap();
        assert_eq!(sig.len(), 64);
        assert!(sig.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn r2_put_get_404_and_tamper_detection() {
        let store: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::new(Mutex::new(HashMap::new()));
        let store_srv = Arc::clone(&store);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let handle = thread::spawn(move || {
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let header_end = loop {
                    let n = stream.read(&mut tmp).unwrap();
                    if n == 0 {
                        break 0;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos + 4;
                    }
                };
                let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
                let first = head.lines().next().unwrap_or("");
                let mut parts = first.split_whitespace();
                let method = parts.next().unwrap_or("");
                let path = parts.next().unwrap_or("").to_owned();
                let content_len: usize = head
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case("content-length")
                            .then(|| v.trim().parse().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                while buf.len() < header_end + content_len {
                    let n = stream.read(&mut tmp).unwrap();
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                let body = buf[header_end..header_end + content_len].to_vec();
                assert!(
                    head.to_ascii_lowercase()
                        .contains("authorization: aws4-hmac-sha256 ")
                );
                match method {
                    "PUT" => {
                        store_srv.lock().unwrap().insert(path, body);
                        let _ = stream.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                    "GET" => {
                        if let Some(bytes) = store_srv.lock().unwrap().get(&path).cloned() {
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                bytes.len()
                            );
                            let _ = stream.write_all(resp.as_bytes());
                            let _ = stream.write_all(&bytes);
                        } else {
                            let _ = stream.write_all(
                                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            );
                        }
                    }
                    _ => unreachable!(),
                }
            }
        });

        let cfg = R2Config::new(
            &format!("http://{addr}"),
            "native-bucket",
            "test-key",
            "test-secret",
            "auto",
        )
        .unwrap();
        let client = R2Client::new(cfg).unwrap();
        let payload = br#"{"hello":"r2"}"#;
        let hash: [u8; 32] = Sha256::digest(payload).into();

        // 1. PUT succeeds
        client
            .put_bytes("game/ctx/state/obj.json", payload)
            .unwrap();
        // 2. GET returns exact verified bytes
        let got = client
            .get_bytes("game/ctx/state/obj.json", payload.len() as u64, &hash)
            .unwrap();
        assert_eq!(got.as_deref(), Some(payload.as_slice()));
        // 3. Missing key returns Ok(None) for Supabase fallback
        let missing = client
            .get_bytes("game/ctx/state/missing.json", payload.len() as u64, &hash)
            .unwrap();
        assert!(missing.is_none());
        // 4. Tampered bytes rejected
        store.lock().unwrap().insert(
            "/native-bucket/game/ctx/state/obj.json".to_owned(),
            br#"{"hello":"NO"}"#.to_vec(),
        );
        let tampered = client.get_bytes("game/ctx/state/obj.json", payload.len() as u64, &hash);
        assert!(matches!(tampered, Err(StorageError::Mismatch)));

        handle.join().unwrap();
    }
}
