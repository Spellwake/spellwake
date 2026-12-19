//! Live discovery is separate from historical qualification and replay.
use crate::custom_cards::{
    compiler_pool::EMBEDDED_STUDIO_CREATURE_VOCABULARY, load_vocabulary_from_bytes,
};
use chrono::{Datelike, NaiveDate, Utc};
use reqwest::{blocking::Client, redirect::Policy};
use serde::Serialize;
use sha2::{Digest, Sha256};
use spellwake_contracts::creature_types::{CreatureTypeVocabulary, CreatureVocabularyId};
use std::{collections::BTreeSet, io::Read, time::Duration};

const INDEX: &str = "https://magic.wizards.com/en/rules";
const MEDIA: &str = "https://media.wizards.com/";
const MAX_BYTES: u64 = 4 * 1024 * 1024;

fn download(client: &Client, url: &str) -> Result<Vec<u8>, &'static str> {
    let response = client.get(url).send().map_err(|_| "rules_fetch_failed")?;
    if !response.status().is_success() {
        return Err("rules_source_unavailable");
    }
    let mut bytes = Vec::new();
    response
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "rules_read_failed")?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_BYTES {
        return Err("rules_size_invalid");
    }
    Ok(bytes)
}

// Reconstruct the URL from a strict path and calendar date. Never follow a
// provider-supplied arbitrary URL, redirect, or guessed future revision.
fn linked_rules(html: &str) -> Result<(NaiveDate, String), &'static str> {
    let mut links = BTreeSet::new();
    for value in html.split(['"', '\'']) {
        let Some(path) = value
            .strip_prefix(MEDIA)
            .and_then(|p| p.strip_suffix(".txt"))
        else {
            continue;
        };
        let Some((year, file)) = path.split_once("/downloads/MagicCompRules") else {
            continue;
        };
        let raw = file
            .strip_prefix("%20")
            .or_else(|| file.strip_prefix(' '))
            .unwrap_or(file);
        if raw.len() != 8 || !raw.bytes().all(|b| b.is_ascii_digit()) {
            return Err("invalid_rules_filename");
        }
        let date = NaiveDate::parse_from_str(raw, "%Y%m%d").map_err(|_| "invalid_rules_date")?;
        if year != date.year().to_string() {
            return Err("invalid_rules_year");
        }
        links.insert((date, value.replace(' ', "%20")));
    }
    if links.len() != 1 {
        return Err("missing_or_ambiguous_rules_link");
    }
    links.pop_first().ok_or("missing_rules_link")
}

fn checked_rules(
    date: NaiveDate,
    raw: &[u8],
    minimum: &CreatureTypeVocabulary,
) -> Result<CreatureTypeVocabulary, &'static str> {
    let text = std::str::from_utf8(raw)
        .map_err(|_| "rules_not_utf8")?
        .trim_start_matches('\u{feff}');
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let effective = format!(
        "These rules are effective as of {}.",
        date.format("%B %-d, %Y")
    );
    if lines.next() != Some("Magic: The Gathering Comprehensive Rules")
        || lines.next() != Some(effective.as_str())
    {
        return Err("rules_header_mismatch");
    }
    let revision = format!("CR-{}", date.format("%Y%m%d"));
    let members = spellwake_content::creature_types::live_creature_members(text)
        .map_err(|_| "rules_section_invalid")?;
    let next = CreatureTypeVocabulary::new(revision, Sha256::digest(raw).into(), members)
        .map_err(|_| "rules_vocabulary_invalid")?;
    check_successor(minimum, &next)?;
    Ok(next)
}

pub(crate) fn check_successor(
    previous: &CreatureTypeVocabulary,
    next: &CreatureTypeVocabulary,
) -> Result<(), &'static str> {
    if next.rules_revision() < previous.rules_revision()
        || (next.rules_revision() == previous.rules_revision() && next.id() != previous.id())
    {
        return Err("rules_revision_conflict");
    }
    if previous
        .members()
        .iter()
        .any(|label| next.resolve_label(label).is_none())
    {
        return Err("creature_type_removed");
    }
    Ok(())
}

/// Fetch the effective vocabulary from the official rules distribution.
///
/// # Errors
/// Rejects ambiguous sources, malformed rules and regressions against the verified baseline.
pub fn current() -> Result<CreatureTypeVocabulary, &'static str> {
    let minimum = load_vocabulary_from_bytes(EMBEDDED_STUDIO_CREATURE_VOCABULARY)
        .map_err(|_| "invalid_rules_minimum")?;
    let client = Client::builder()
        .user_agent("SpellwakeRules/1.0 (+https://spellwake.com)")
        .timeout(Duration::from_secs(15))
        .redirect(Policy::none())
        .build()
        .map_err(|_| "rules_client_failed")?;
    let index = download(&client, INDEX)?;
    let (date, url) =
        linked_rules(std::str::from_utf8(&index).map_err(|_| "rules_index_invalid")?)?;
    if date > Utc::now().date_naive() {
        return Err("rules_not_yet_effective");
    }
    checked_rules(date, &download(&client, &url)?, &minimum)
}

/// Extend verified official rules with the same supplemental subtypes used by
/// the catalogue compiler. Retained game inputs keep their original identity.
pub(crate) fn catalogue() -> Result<CreatureTypeVocabulary, &'static str> {
    let base = current()?;
    Ok(spellwake_card_programs::catalog_support::vocabulary_with_extra_subtypes(&base))
}

/// Check a running table against the current rules before rebuilding its registry.
///
/// # Errors
/// Returns a safe diagnostic if the source cannot be verified or regresses.
pub fn successor(
    previous: &CreatureTypeVocabulary,
) -> Result<Option<CreatureVocabularyId>, &'static str> {
    let next = catalogue()?;
    check_successor(previous, &next)?;
    Ok((next.id() != previous.id()).then_some(next.id()))
}

/// Stable native input encoding. The runtime hashes the actual file bytes.
pub(crate) fn encode(v: &CreatureTypeVocabulary) -> Result<Vec<u8>, &'static str> {
    #[derive(Serialize)]
    struct Input<'a> {
        rules_revision: &'a str,
        rules_sha256: String,
        members: &'a [String],
        id: CreatureVocabularyId,
    }
    let input = Input {
        rules_revision: v.rules_revision(),
        rules_sha256: crate::price_source::hash_text(v.rules_sha256())
            .hex()
            .to_owned(),
        members: v.members(),
        id: v.id(),
    };
    let mut bytes = serde_json::to_vec_pretty(&input).map_err(|_| "rules_encoding_failed")?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Resolve today's validated live vocabulary for catalog jobs.
///
/// # Errors
/// Fails closed on transport, source, grammar, or membership regressions.
pub fn live_input() -> Result<Vec<u8>, &'static str> {
    encode(&catalogue()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_link_is_unique_and_origin_bound() {
        let href =
            r#"<a href="https://media.wizards.com/2026/downloads/MagicCompRules 20261106.txt">"#;
        let (_, url) = linked_rules(href).unwrap();
        assert!(url.ends_with("MagicCompRules%2020261106.txt"));
        assert!(linked_rules(&href.replace("media.wizards.com", "example.org")).is_err());
        assert!(linked_rules(&format!("{href}{}", href.replace("1106", "1107"))).is_err());
        assert!(linked_rules(&href.replace("1106", "1131")).is_err());
    }

    #[test]
    fn validated_addition_round_trips_and_rejects_regressions() {
        let v = load_vocabulary_from_bytes(EMBEDDED_STUDIO_CREATURE_VOCABULARY).unwrap();
        let date = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let mut labels: Vec<_> = v
            .members()
            .iter()
            .map(String::as_str)
            .filter(|m| *m != "Time Lord")
            .collect();
        labels.push("Newtype");
        let last = labels.pop().unwrap();
        let text = format!(
            "Magic: The Gathering Comprehensive Rules\r\n\r\nThese rules are effective as of December 1, 2026.\r\n205.3m Creatures and kindreds share their lists of subtypes; these subtypes are called creature types. One creature type is two words long: Time Lord. All other creature types are one word long: {}, and {last}.\r\n",
            labels.join(", ")
        );
        let next = checked_rules(date, text.as_bytes(), &v).unwrap();
        assert!(next.resolve_label("Newtype").is_some());
        assert!(
            next.resolve_label_normalized_apostrophe("Vau-N'Akat")
                .is_some()
        );
        assert_eq!(
            load_vocabulary_from_bytes(&encode(&next).unwrap()).unwrap(),
            next
        );
        for invalid in [
            text.replace("Advisor, ", ""),
            text.repeat(2),
            text.replace("205.3m", "205.3n"),
            text.replace("December", "January"),
            text.replace("Newtype", "Advisor"),
        ] {
            assert!(checked_rules(date, invalid.as_bytes(), &v).is_err());
        }
        assert!(check_successor(&next, &v).is_err());
    }
}
