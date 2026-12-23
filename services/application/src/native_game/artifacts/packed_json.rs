//! A private, single-member gzip envelope. Legacy JSON remains readable.
//! The enclosing artifact authenticates the stored bytes. Reserve the full
//! expansion before inflating and verify the exact length and trailer at EOF.
use super::MAX_NATIVE_ARTIFACT_BYTES;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    borrow::Cow,
    io::{Read, Write},
};

pub(in crate::native_game) fn envelope(member: &[u8]) -> Vec<u8> {
    format!(r#"{{"gzip":"{}"}}"#, STANDARD.encode(member)).into_bytes()
}

pub(in crate::native_game) fn pack(bytes: &[u8]) -> Option<Cow<'_, [u8]>> {
    if bytes.len() as u64 > MAX_NATIVE_ARTIFACT_BYTES {
        return None;
    }
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(bytes).ok()?;
    let packed = envelope(&encoder.finish().ok()?);
    Some(if packed.len() < bytes.len() {
        Cow::Owned(packed)
    } else {
        Cow::Borrowed(bytes)
    })
}

fn member(bytes: &[u8]) -> Option<Option<Vec<u8>>> {
    if bytes.len() as u64 > MAX_NATIVE_ARTIFACT_BYTES {
        return None;
    }
    let Some(encoded) = bytes.strip_prefix(br#"{"gzip":""#) else {
        return Some(None);
    };
    Some(Some(STANDARD.decode(encoded.strip_suffix(br#""}"#)?).ok()?))
}

fn expanded_size(member: &[u8]) -> Option<u64> {
    let size = u64::from(u32::from_le_bytes(*member.last_chunk::<4>()?));
    (size <= MAX_NATIVE_ARTIFACT_BYTES).then_some(size)
}

/// The caller has already charged the stored size against its walk.
pub(in crate::native_game) fn extra_bytes(bytes: &[u8]) -> Option<u64> {
    match member(bytes)? {
        None => Some(0),
        Some(member) => Some(expanded_size(&member)?.saturating_sub(bytes.len() as u64)),
    }
}

pub(in crate::native_game) fn unpack(bytes: &[u8]) -> Option<Cow<'_, [u8]>> {
    let Some(member) = member(bytes)? else {
        return Some(Cow::Borrowed(bytes));
    };
    let size = expanded_size(&member)?;
    let mut reader = flate2::bufread::GzDecoder::new(member.as_slice());
    let mut json = Vec::new();
    reader.by_ref().take(size + 1).read_to_end(&mut json).ok()?;
    (json.len() as u64 == size && reader.into_inner().is_empty()).then_some(Cow::Owned(json))
}

#[test]
fn reserves_exact_expansion_and_rejects_false_lengths() {
    let raw = vec![42; 519_000];
    let packed = pack(&raw).unwrap();
    assert!(packed.len() < raw.len() / 2);
    assert_eq!(
        extra_bytes(&packed),
        Some((raw.len() - packed.len()) as u64)
    );
    assert_eq!(unpack(&packed).unwrap().as_ref(), raw);
    let mut payload = member(&packed).unwrap().unwrap();
    for size in [0, 1, raw.len() as u32 - 1, raw.len() as u32 + 1, u32::MAX] {
        *payload.last_chunk_mut().unwrap() = size.to_le_bytes();
        assert!(unpack(&envelope(&payload)).is_none());
    }
    assert!(extra_bytes(&envelope(&payload)).is_none());
    assert!(matches!(unpack(&raw), Some(Cow::Borrowed(_))));
}
