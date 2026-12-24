//! Zero-touch multi-machine `Fly-Replay` sticky routing for RAM-authoritative games.
//!
//! When multiple Fly.io machines are running (e.g. cheap base VM + auto-started
//! `performance-8x` burst VMs under heavy CCU), every request targeting
//! `/v1/games/{game_id}/...` must land on the single machine that owns `game_id`
//! in RAM. This module discovers active peer machine IDs via Fly.io's internal DNS
//! (`TXT vms.<app>.internal` on `[fdaa::3]:53`), consistent-hashes `game_id`, and
//! emits `Fly-Replay: instance=<owner_id>` when a request lands on a non-owner.
//!
//! Completely inert when `FLY_MACHINE_ID` or `FLY_APP_NAME` is unset or when only
//! one machine is running.

use std::{
    net::UdpSocket,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const PEER_CACHE_TTL: Duration = Duration::from_secs(10);
const FLY_INTERNAL_DNS: &str = "[fdaa::3]:53";

#[derive(Clone)]
pub(super) struct FlyGameRouter {
    local_machine_id: String,
    app_name: String,
    local_region: Option<String>,
    peers: Arc<Mutex<PeerCache>>,
}

struct PeerCache {
    refreshed_at: Option<Instant>,
    machine_ids: Vec<String>,
}

impl FlyGameRouter {
    /// Activate sticky routing only when running inside a Fly.io machine with
    /// `FLY_MACHINE_ID` and `FLY_APP_NAME` configured.
    pub(super) fn from_env() -> Option<Self> {
        let local_machine_id = std::env::var("FLY_MACHINE_ID")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())?;
        let app_name = std::env::var("FLY_APP_NAME")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())?;
        let local_region = std::env::var("FLY_REGION")
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());
        Some(Self {
            local_machine_id: local_machine_id.clone(),
            app_name,
            local_region,
            peers: Arc::new(Mutex::new(PeerCache {
                refreshed_at: None,
                machine_ids: vec![local_machine_id],
            })),
        })
    }

    /// Return `Some(target_machine_id)` when `path` is a `/v1/games/{game_id}/...` route
    /// owned by a different live Fly machine; `None` when this machine should handle it.
    pub(super) fn replay_target_for_path(&self, path: &str) -> Option<String> {
        let game_id = extract_game_id(path)?;
        let peers = self.live_peers();
        if peers.len() <= 1 {
            return None;
        }
        let owner = select_owner_machine(game_id, &peers)?;
        if owner == self.local_machine_id {
            None
        } else {
            Some(owner.to_owned())
        }
    }

    fn live_peers(&self) -> Vec<String> {
        if let Ok(guard) = self.peers.lock()
            && guard
                .refreshed_at
                .is_some_and(|at| at.elapsed() < PEER_CACHE_TTL)
        {
            return guard.machine_ids.clone();
        }
        let discovered = query_fly_vms_txt(&self.app_name, self.local_region.as_deref());
        let mut ids = if discovered.is_empty() {
            vec![self.local_machine_id.clone()]
        } else {
            discovered
        };
        if !ids.iter().any(|id| id == &self.local_machine_id) {
            ids.push(self.local_machine_id.clone());
        }
        ids.sort();
        ids.dedup();
        if let Ok(mut guard) = self.peers.lock() {
            guard.refreshed_at = Some(Instant::now());
            guard.machine_ids = ids.clone();
        }
        ids
    }
}

/// Extract the `{game}` segment from `/v1/games/{game}/...` when it is a valid UUID.
pub(super) fn extract_game_id(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("/v1/games/")?;
    let segment = rest.split('/').next()?;
    if segment.len() == 36 && uuid::Uuid::parse_str(segment).is_ok() {
        Some(segment)
    } else {
        None
    }
}

/// Deterministic highest-random-weight (rendezvous) hash owner selection across live machines.
/// Adding or removing a burst machine only moves `1/N` of games (minimal cache disruption).
pub(super) fn select_owner_machine<'a>(
    game_id: &str,
    sorted_machines: &'a [String],
) -> Option<&'a str> {
    sorted_machines
        .iter()
        .max_by_key(|machine_id| rendezvous_score(game_id, machine_id))
        .map(String::as_str)
}

fn rendezvous_score(game_id: &str, machine_id: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in game_id
        .as_bytes()
        .iter()
        .chain(b":")
        .chain(machine_id.as_bytes())
    {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    // Murmur3 finalizer avalanche so consecutive machine IDs spread uniformly.
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    h ^= h >> 33;
    h
}

/// Parse Fly.io's `vms.<app>.internal` TXT record format (`"id1 region1,id2 region2"`).
pub(super) fn parse_fly_vms_txt(raw: &str, prefer_region: Option<&str>) -> Vec<String> {
    let mut same_region = Vec::new();
    let mut all_ids = Vec::new();
    for entry in raw.split(',') {
        let mut parts = entry.split_whitespace();
        let Some(id) = parts.next().filter(|s| !s.is_empty()) else {
            continue;
        };
        let region = parts.next();
        all_ids.push(id.to_owned());
        if let Some(pref) = prefer_region
            && region == Some(pref)
        {
            same_region.push(id.to_owned());
        }
    }
    if !same_region.is_empty() {
        same_region
    } else {
        all_ids
    }
}

/// Minimal zero-dependency DNS TXT query against Fly.io's private resolver `[fdaa::3]:53`.
fn query_fly_vms_txt(app_name: &str, prefer_region: Option<&str>) -> Vec<String> {
    let qname = format!("vms.{app_name}.internal");
    let Ok(socket) = UdpSocket::bind("[::]:0") else {
        return Vec::new();
    };
    let _ = socket.set_read_timeout(Some(Duration::from_millis(250)));
    let _ = socket.set_write_timeout(Some(Duration::from_millis(250)));
    let query = build_dns_txt_query(&qname, 0x57A1);
    if socket.send_to(&query, FLY_INTERNAL_DNS).is_err() {
        return Vec::new();
    }
    let mut buf = [0u8; 2048];
    let Ok((len, _)) = socket.recv_from(&mut buf) else {
        return Vec::new();
    };
    let txt_records = parse_dns_txt_response(&buf[..len]);
    let mut out = Vec::new();
    for rec in txt_records {
        out.extend(parse_fly_vms_txt(&rec, prefer_region));
    }
    out
}

fn build_dns_txt_query(domain: &str, txid: u16) -> Vec<u8> {
    let mut packet = Vec::with_capacity(64);
    packet.extend_from_slice(&txid.to_be_bytes());
    packet.extend_from_slice(&[0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    for label in domain.split('.') {
        let bytes = label.as_bytes();
        if bytes.len() > 63 {
            continue;
        }
        packet.push(bytes.len() as u8);
        packet.extend_from_slice(bytes);
    }
    packet.push(0);
    packet.extend_from_slice(&16u16.to_be_bytes()); // QTYPE = TXT
    packet.extend_from_slice(&1u16.to_be_bytes()); // QCLASS = IN
    packet
}

fn skip_dns_name(buf: &[u8], mut offset: usize) -> Option<usize> {
    let mut hops = 0usize;
    loop {
        if offset >= buf.len() || hops > 32 {
            return None;
        }
        let len = buf[offset];
        if len == 0 {
            return Some(offset + 1);
        }
        if (len & 0xC0) == 0xC0 {
            return (offset + 2 <= buf.len()).then_some(offset + 2);
        }
        offset = offset.checked_add(1 + usize::from(len))?;
        hops += 1;
    }
}

fn parse_dns_txt_response(buf: &[u8]) -> Vec<String> {
    if buf.len() < 12 {
        return Vec::new();
    }
    let qdcount = u16::from_be_bytes([buf[4], buf[5]]);
    let ancount = u16::from_be_bytes([buf[6], buf[7]]);
    let mut offset = 12usize;
    for _ in 0..qdcount {
        let Some(next) = skip_dns_name(buf, offset) else {
            return Vec::new();
        };
        offset = next + 4;
        if offset > buf.len() {
            return Vec::new();
        }
    }
    let mut out = Vec::new();
    for _ in 0..ancount {
        let Some(next) = skip_dns_name(buf, offset) else {
            break;
        };
        offset = next;
        if offset + 10 > buf.len() {
            break;
        }
        let rtype = u16::from_be_bytes([buf[offset], buf[offset + 1]]);
        let rdlen = usize::from(u16::from_be_bytes([buf[offset + 8], buf[offset + 9]]));
        offset += 10;
        if offset + rdlen > buf.len() {
            break;
        }
        if rtype == 16 {
            let mut pos = offset;
            let end = offset + rdlen;
            let mut joined = String::new();
            while pos < end {
                let slen = usize::from(buf[pos]);
                pos += 1;
                if pos + slen > end {
                    break;
                }
                if let Ok(part) = std::str::from_utf8(&buf[pos..pos + slen]) {
                    joined.push_str(part);
                }
                pos += slen;
            }
            if !joined.is_empty() {
                out.push(joined);
            }
        }
        offset += rdlen;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_valid_game_uuid_paths_only() {
        assert_eq!(
            extract_game_id("/v1/games/550e8400-e29b-41d4-a716-446655440000/commands"),
            Some("550e8400-e29b-41d4-a716-446655440000")
        );
        assert_eq!(
            extract_game_id("/v1/games/550e8400-e29b-41d4-a716-446655440000/stream"),
            Some("550e8400-e29b-41d4-a716-446655440000")
        );
        assert_eq!(extract_game_id("/v1/games/not-a-uuid/commands"), None);
        assert_eq!(extract_game_id("/v1/matches"), None);
    }

    #[test]
    fn parses_fly_vms_txt_and_prefers_local_region() {
        let raw = "8e7eedf7d09638 iad,9185732a11bc08 iad,4d89123f445566 ord";
        assert_eq!(
            parse_fly_vms_txt(raw, Some("iad")),
            vec!["8e7eedf7d09638".to_owned(), "9185732a11bc08".to_owned()]
        );
        assert_eq!(
            parse_fly_vms_txt(raw, None),
            vec![
                "8e7eedf7d09638".to_owned(),
                "9185732a11bc08".to_owned(),
                "4d89123f445566".to_owned()
            ]
        );
    }

    #[test]
    fn rendezvous_hashing_is_deterministic_and_balanced() {
        let machines = vec![
            "4d89123f445566".to_owned(),
            "8e7eedf7d09638".to_owned(),
            "9185732a11bc08".to_owned(),
        ];
        let mut counts = std::collections::HashMap::new();
        for i in 0..300u128 {
            let gid = uuid::Uuid::from_u128(i + 1).to_string();
            let owner = select_owner_machine(&gid, &machines).expect("owner");
            assert_eq!(owner, select_owner_machine(&gid, &machines).unwrap());
            *counts.entry(owner.to_owned()).or_insert(0usize) += 1;
        }
        for m in &machines {
            let c = *counts.get(m).unwrap_or(&0);
            assert!((70..=130).contains(&c), "unbalanced hash count {c} for {m}");
        }
    }
}
