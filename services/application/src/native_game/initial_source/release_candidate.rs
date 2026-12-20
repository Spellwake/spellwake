//! Inspect the saved ordinary constructed pool before an application release is selected.
use super::*;
use crate::{amount::Amount, catalogue_source::read_bounded};
use num_traits::ToPrimitive;
use spellwake_content::Legality;
use std::{collections::BTreeMap, error::Error, path::Path};
mod limited;
pub use limited::inspect_limited_deck;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Deck {
    format: String,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    entries: Vec<Entry>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    oracle_ref: OracleId,
    quantity: Amount,
    section: String,
}
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum DeckFailure {
    UnsupportedFormat,
    InvalidQuantity,
    UnsupportedCard,
    IllegalCard,
    UnsupportedSection,
    CopyLimit,
    PreparationCapacity,
    MainTooSmall,
    SideboardTooLarge,
}
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DeckCounts {
    main: u32,
    sideboard: u32,
}
fn strip_oracle_prefix(raw: &str) -> &str {
    raw.strip_prefix("scryfall:oracle:").unwrap_or(raw)
}

fn basic_land(card: &spellwake_content::InventoryCard) -> bool {
    matches!(card.faces.as_slice(), [face] if face.type_line.as_deref()
                .and_then(|line| line.split('—').next())
                .is_some_and(|types| types.split_whitespace().any(|t| t == "Basic")
                    && types.split_whitespace().any(|t| t == "Land")))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CardSourceRefs {
    definition_revision_ref: EvidenceHash,
    rules_text_ref: EvidenceHash,
    pub(super) program_ref: EvidenceHash,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PublicationWitness {
    schema: String,
    artifact_hash: EvidenceHash,
    oracle_snapshot_hash: EvidenceHash,
    cards: Vec<PublishedCard>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PublishedCard {
    oracle_ref: OracleId,
    printing: Uuid,
    definition_hash: EvidenceHash,
    rules_hash: EvidenceHash,
}
impl NativeProgramSource {
    pub(super) fn card_source_refs(
        &self,
        oracle: &OracleId,
    ) -> Result<CardSourceRefs, NativeInitialError> {
        let card = self
            .source_card(oracle)
            .ok_or(NativeInitialError::ForeignSource)?;
        let program = self
            .registry
            .resolve(oracle)
            .ok_or(NativeInitialError::ForeignSource)?;
        let text: Vec<_> = card
            .faces
            .iter()
            .map(|face| (&face.name, &face.oracle_text))
            .collect();
        let definition =
            serde_json::to_vec(&("native-definition-v1", oracle, &card.name, &card.faces))
                .map_err(NativeInitialError::Json)?;
        let text = serde_json::to_vec(&("native-rules-text-v1", oracle, text))
            .map_err(NativeInitialError::Json)?;
        let executable = serde_json::to_vec(&(
            "native-program-v1",
            self.identity(),
            oracle,
            program.key(),
            program.scope(),
        ))
        .map_err(NativeInitialError::Json)?;
        Ok(CardSourceRefs {
            definition_revision_ref: digest(&definition),
            rules_text_ref: digest(&text),
            program_ref: digest(&executable),
        })
    }

    // A catalogue revision retains publication locators. The native card hashes
    // come from the same canonical English printing in both verified bulk files.
    // SQL additionally ties the revision to the original accepted publisher receipt.
    fn published_program_ref(
        &self,
        release: &preparation_source::PreparationRelease,
        entry: &preparation_source::PreparationEntry,
        oracle: &OracleId,
        refs: &CardSourceRefs,
    ) -> Result<EvidenceHash, NativeInitialError> {
        use std::sync::LazyLock;
        static WITNESS: LazyLock<PublicationWitness> = LazyLock::new(|| {
            serde_json::from_slice(include_bytes!("published-card-witness-v1.json"))
                .expect("compiled publication witness must match its schema")
        });
        let witness = &*WITNESS;
        let publication = entry
            .definition_revision_ref
            .as_str()
            .strip_prefix("catalogue:")
            .and_then(|id| Uuid::parse_str(id).ok())
            .filter(|id| !id.is_nil())
            .ok_or(NativeInitialError::ForeignSource)?;
        let card = self
            .source_card(oracle)
            .ok_or(NativeInitialError::ForeignSource)?;
        if witness.schema != "native-published-card-witness-v1"
            || witness.oracle_snapshot_hash != self.snapshot
            || entry.definition_revision_ref.as_str() != format!("catalogue:{publication}")
            || entry.rules_text_ref.as_str()
                != format!(
                    "prices/scryfall/{}.jsonl.gz#oracle={}",
                    witness.artifact_hash.hex(),
                    entry.oracle_ref.as_str()
                )
            || !witness.cards.iter().any(|w| {
                &w.oracle_ref == oracle
                    && w.printing.to_string() == card.scryfall_id
                    && w.definition_hash == refs.definition_revision_ref
                    && w.rules_hash == refs.rules_text_ref
            })
        {
            return Err(NativeInitialError::ForeignSource);
        }
        let bytes = serde_json::to_vec(&(
            "native-published-program-v1",
            self.identity(),
            oracle,
            release.id,
            entry.definition_id,
            entry.definition_revision_id,
            entry.definition_revision_ref.as_str(),
            entry.rules_text_ref.as_str(),
            &refs.definition_revision_ref,
            &refs.rules_text_ref,
            &refs.program_ref,
        ))
        .map_err(NativeInitialError::Json)?;
        Ok(digest(&bytes))
    }

    /// Check that the stored release and every selected definition, text and program
    /// identify these exact immutable inputs. Admission policy is evaluated separately.
    /// # Errors
    /// Rejects unavailable bindings and source references from another revision.
    pub fn verify_constructed_release_content(
        &self,
        release: &preparation_source::PreparationRelease,
        entries: &[preparation_source::PreparationEntry],
    ) -> Result<(), NativeInitialError> {
        self.verify_constructed_release_content_with_custom(release, entries, &[])
    }

    pub(crate) fn verify_constructed_release_content_with_custom(
        &self,
        release: &preparation_source::PreparationRelease,
        entries: &[preparation_source::PreparationEntry],
        custom_entries: &[preparation_source::PreparationCustomEntry],
    ) -> Result<(), NativeInitialError> {
        if release.kernel_ref.as_str() != format!("sha256:{}", native_runtime_identity())
            || release.rules_ref.as_str() != hash_text(self.vocabulary.rules_sha256()).as_str()
            || release.program_manifest_ref.as_str() != self.identity().as_str()
            || !preparation_source::valid_all_entries(entries, custom_entries)
        {
            return Err(NativeInitialError::ForeignSource);
        }
        for entry in entries {
            let oracle =
                OracleId::try_from(strip_oracle_prefix(entry.oracle_ref.as_str()).to_owned())
                    .map_err(|_| NativeInitialError::ForeignSource)?;
            let refs = self.card_source_refs(&oracle)?;
            let expected = if entry
                .definition_revision_ref
                .as_str()
                .starts_with("catalogue:")
            {
                self.published_program_ref(release, entry, &oracle, &refs)?
            } else if entry
                .definition_revision_ref
                .as_str()
                .starts_with("oracle:")
                || (entry.definition_revision_ref.as_str() == refs.definition_revision_ref.as_str()
                    && entry.rules_text_ref.as_str() == refs.rules_text_ref.as_str())
            {
                refs.program_ref
            } else {
                return Err(NativeInitialError::ForeignSource);
            };
            if entry.program_ref.as_str() != expected.as_str() {
                return Err(NativeInitialError::ForeignSource);
            }
        }
        Ok(())
    }
    /// Inspect the complete selected SQL deck against this finite Legacy catalogue.
    /// Returns main and sideboard counts. Release and table approval are independent.
    /// # Errors
    /// Rejects unsupported identities, sections, quantities, legality or deck size.
    pub fn inspect_selected_legacy_deck(
        &self,
        entries: &[preparation_source::PreparationEntry],
    ) -> Result<(u32, u32), NativeInitialError> {
        self.inspect_selected_constructed_deck("legacy", entries)
    }

    /// Check the complete selected deck against its configured ordinary format.
    /// # Errors
    /// Rejects unknown formats and unsupported or illegal selected cards and quantities.
    pub fn inspect_selected_constructed_deck(
        &self,
        format_key: &str,
        entries: &[preparation_source::PreparationEntry],
    ) -> Result<(u32, u32), NativeInitialError> {
        if super::admission_manifest::is_limited_manifest_format(format_key) {
            return Err(NativeInitialError::ForeignSource);
        }
        self.inspect_selected_match_deck(format_key, entries)
    }

    pub(crate) fn inspect_selected_match_deck(
        &self,
        format_key: &str,
        entries: &[preparation_source::PreparationEntry],
    ) -> Result<(u32, u32), NativeInitialError> {
        self.inspect_selected_match_deck_with_custom(format_key, entries, &[], false)
    }

    pub(crate) fn inspect_selected_match_deck_with_custom(
        &self,
        format_key: &str,
        entries: &[preparation_source::PreparationEntry],
        custom_entries: &[preparation_source::PreparationCustomEntry],
        allow_custom_cards: bool,
    ) -> Result<(u32, u32), NativeInitialError> {
        self.inspect_selected_match_deck_with_custom_plugin(
            format_key,
            entries,
            custom_entries,
            allow_custom_cards,
            None,
        )
    }

    pub(crate) fn inspect_selected_match_deck_with_custom_plugin(
        &self,
        format_key: &str,
        entries: &[preparation_source::PreparationEntry],
        custom_entries: &[preparation_source::PreparationCustomEntry],
        allow_custom_cards: bool,
        set_plugin: Option<&spellwake_card_programs::custom_card::SetRulesPlugin>,
    ) -> Result<(u32, u32), NativeInitialError> {
        let counts = self
            .selected_match_deck_counts_with_custom_plugin(
                format_key,
                entries,
                custom_entries,
                allow_custom_cards,
                set_plugin,
            )?
            .map_err(|_| NativeInitialError::ForeignSource)?;
        Ok((counts.main, counts.sideboard))
    }

    // Separate a supported source's deck-rule refusal from failures to bind
    // the release's native card data.
    pub(super) fn selected_match_deck_counts_with_custom(
        &self,
        format_key: &str,
        entries: &[preparation_source::PreparationEntry],
        custom_entries: &[preparation_source::PreparationCustomEntry],
        allow_custom_cards: bool,
    ) -> Result<Result<DeckCounts, DeckFailure>, NativeInitialError> {
        self.selected_match_deck_counts_with_custom_plugin(
            format_key,
            entries,
            custom_entries,
            allow_custom_cards,
            None,
        )
    }

    pub(super) fn selected_match_deck_counts_with_custom_plugin(
        &self,
        format_key: &str,
        entries: &[preparation_source::PreparationEntry],
        custom_entries: &[preparation_source::PreparationCustomEntry],
        allow_custom_cards: bool,
        set_plugin: Option<&spellwake_card_programs::custom_card::SetRulesPlugin>,
    ) -> Result<Result<DeckCounts, DeckFailure>, NativeInitialError> {
        if !preparation_source::valid_all_entries(entries, custom_entries) {
            return Err(NativeInitialError::ForeignSource);
        }
        if !custom_entries.is_empty() {
            if !allow_custom_cards
                || super::admission_manifest::is_limited_manifest_format(format_key)
            {
                return Err(NativeInitialError::ForeignSource);
            }
            return self.constructed_deck_with_custom(
                format_key,
                entries,
                custom_entries,
                set_plugin,
            );
        }
        let entries = entries
            .iter()
            .map(|e| {
                let oracle_ref =
                    OracleId::try_from(strip_oracle_prefix(e.oracle_ref.as_str()).to_owned())
                        .map_err(|_| NativeInitialError::ForeignSource)?;
                let card = self
                    .source_card(&oracle_ref)
                    .ok_or(NativeInitialError::ForeignSource)?;
                if basic_land(card) != e.unlimited_basic_land {
                    return Err(NativeInitialError::ForeignSource);
                }
                Ok(Entry {
                    oracle_ref,
                    section: e.section.as_str().to_owned(),
                    quantity: e.quantity.clone(),
                })
            })
            .collect::<Result<Vec<_>, NativeInitialError>>()?;
        if super::admission_manifest::is_limited_manifest_format(format_key) {
            // The locked room writer proves membership in the seat's sealed
            // pool. Rust independently checks this release's card programs and
            // the sections and size needed by the native game initializer.
            return Ok(limited::check_match_sections(&entries));
        }
        Ok(self.constructed_deck(&Deck {
            format: format_key.to_owned(),
            entries,
        }))
    }

    fn constructed_deck_with_custom(
        &self,
        format_key: &str,
        entries: &[preparation_source::PreparationEntry],
        custom_entries: &[preparation_source::PreparationCustomEntry],
        set_plugin: Option<&spellwake_card_programs::custom_card::SetRulesPlugin>,
    ) -> Result<Result<DeckCounts, DeckFailure>, NativeInitialError> {
        if !super::admission_manifest::is_1v1_constructed_format(format_key)
            || super::admission_manifest::is_command_zone_1v1_format(format_key)
        {
            return Ok(Err(DeckFailure::UnsupportedFormat));
        }
        let is_canlander = format_key == "canadian-highlander";
        let max_copies: u32 = if is_canlander { 1 } else { 4 };
        let mut counts = DeckCounts {
            main: 0,
            sideboard: 0,
        };
        let mut copies = BTreeMap::<String, u32>::new();
        for e in entries {
            if e.section.as_str() == "considering" {
                continue;
            }
            let oracle_ref =
                OracleId::try_from(strip_oracle_prefix(e.oracle_ref.as_str()).to_owned())
                    .map_err(|_| NativeInitialError::ForeignSource)?;
            let card = self
                .source_card(&oracle_ref)
                .ok_or(NativeInitialError::ForeignSource)?;
            if basic_land(card) != e.unlimited_basic_land {
                return Err(NativeInitialError::ForeignSource);
            }
            let Some(quantity) = e.quantity.integer().to_u32().filter(|n| *n > 0) else {
                return Ok(Err(DeckFailure::InvalidQuantity));
            };
            let limit = if basic_land(card) {
                u32::MAX
            } else {
                max_copies
            };
            let total = copies.entry(card.name.clone()).or_default();
            let Some(next) = total.checked_add(quantity) else {
                return Ok(Err(DeckFailure::InvalidQuantity));
            };
            *total = next;
            if *total > limit {
                return Ok(Err(DeckFailure::CopyLimit));
            }
            let section = match e.section.as_str() {
                "main" => &mut counts.main,
                "sideboard" | "companion" if !is_canlander => &mut counts.sideboard,
                _ => return Ok(Err(DeckFailure::UnsupportedSection)),
            };
            let Some(next_sec) = section.checked_add(quantity) else {
                return Ok(Err(DeckFailure::InvalidQuantity));
            };
            *section = next_sec;
        }
        for ce in custom_entries {
            if ce.section.as_str() == "considering" {
                continue;
            }
            if ce.compiler_revision
                != spellwake_card_programs::catalog_support::SUPPORT_COMPILER_REVISION
            {
                return Err(NativeInitialError::ForeignSource);
            }
            let compiled = spellwake_card_programs::custom_card::compile_custom_card(
                &spellwake_card_programs::custom_card::CustomCardCompileInput {
                    layout: ce.layout.clone(),
                    rarity: ce.rarity.clone(),
                    faces: ce.faces_rules.clone(),
                    set_plugin: set_plugin.cloned(),
                },
                &self.vocabulary,
            );
            if !compiled.report.stage2_playable || compiled.report.rules_sha256 != ce.rules_sha256 {
                return Ok(Err(DeckFailure::UnsupportedCard));
            }
            let Some(quantity) = ce.quantity.integer().to_u32().filter(|n| *n > 0) else {
                return Ok(Err(DeckFailure::InvalidQuantity));
            };
            let total = copies.entry(ce.name.clone()).or_default();
            let Some(next) = total.checked_add(quantity) else {
                return Ok(Err(DeckFailure::InvalidQuantity));
            };
            *total = next;
            if *total > max_copies {
                return Ok(Err(DeckFailure::CopyLimit));
            }
            let section = match ce.section.as_str() {
                "main" => &mut counts.main,
                "sideboard" | "companion" if !is_canlander => &mut counts.sideboard,
                _ => return Ok(Err(DeckFailure::UnsupportedSection)),
            };
            let Some(next_sec) = section.checked_add(quantity) else {
                return Ok(Err(DeckFailure::InvalidQuantity));
            };
            *section = next_sec;
        }
        if u64::from(counts.main) + u64::from(counts.sideboard) > 1000 {
            return Ok(Err(DeckFailure::PreparationCapacity));
        }
        let min_main = if is_canlander { 100 } else { 60 };
        let max_sideboard = if is_canlander { 0 } else { 15 };
        if counts.main < min_main {
            return Ok(Err(DeckFailure::MainTooSmall));
        }
        if counts.sideboard > max_sideboard {
            return Ok(Err(DeckFailure::SideboardTooLarge));
        }
        Ok(Ok(counts))
    }
    /// Materialize an ordinary twenty-life constructed candidate from every reserved seat.
    /// Main-deck occurrences seed into `Library` and sideboard occurrences seed into
    /// `OutsideTheGame` with their exact SQL entry and printing. The caller owns
    /// release/profile admission.
    /// # Errors
    /// Rejects invalid selected decks or an invalid native opening.
    pub fn prepare_selected_constructed_opening(
        &self,
        context_id: Uuid,
        source: &preparation_source::NativeReservedGameSource,
        format: &crate::account::FormatSummary,
        first_player_seat_id: Uuid,
        entropy: Vec<NativeRevision>,
    ) -> Result<PreparedNativeOpening, NativeInitialError> {
        if source.metadata().format_id != format.id {
            return Err(NativeInitialError::ForeignSource);
        }
        self.prepare_reserved_opening(
            context_id,
            source,
            &format.key,
            first_player_seat_id,
            entropy,
        )
    }

    pub(crate) fn prepare_reserved_opening(
        &self,
        context_id: Uuid,
        source: &preparation_source::NativeReservedGameSource,
        format_key: &str,
        first_player_seat_id: Uuid,
        entropy: Vec<NativeRevision>,
    ) -> Result<PreparedNativeOpening, NativeInitialError> {
        super::constructed_policy::verify_reserved_format(source.metadata(), format_key)?;
        let is_command_zone =
            super::admission_manifest::is_command_zone_constructed_format(format_key);
        let mut participants = Vec::new();
        let mut selections = Vec::new();
        let allow_custom = source.metadata().allow_custom_cards
            && source.metadata().mode == crate::decks::PlayMode::Open
            && !source.metadata().competitive;
        let table_variant = spellwake_engine::variants::TableVariant::from_profile_key(
            &source.metadata().profile.key,
        );
        for seat in &source.metadata().seats {
            self.verify_constructed_release_content(&source.metadata().release, &seat.entries)?;
            let (participant, selection) = self.selected_constructed_participant(
                format_key,
                table_variant,
                seat.seat_id,
                &seat.entries,
                &seat.custom_entries,
                allow_custom,
            )?;
            participants.push(participant);
            selections.push(selection);
        }
        super::root::prepare_selected_initial_with_command_zone(
            context_id,
            self,
            source,
            NativeInitialSpec {
                participants,
                first_player_seat_id,
                entropy,
                playing_for_ante: source.metadata().playing_for_ante,
            },
            selections,
            is_command_zone.then(|| format_key.to_owned()),
        )
    }

    fn selected_constructed_participant(
        &self,
        format_key: &str,
        table_variant: spellwake_engine::variants::TableVariant,
        seat_id: Uuid,
        entries: &[preparation_source::PreparationEntry],
        custom_entries: &[preparation_source::PreparationCustomEntry],
        allow_custom: bool,
    ) -> Result<(NativeInitialParticipant, NativeInitialSelection), NativeInitialError> {
        self.inspect_selected_match_deck_with_custom(
            format_key,
            entries,
            custom_entries,
            allow_custom,
        )?;
        let is_command_zone =
            super::admission_manifest::is_command_zone_constructed_format(format_key);
        let starting_life: i64 = if let Some(rules) =
            spellwake_engine::game::CommandZoneRules::for_format_key(format_key)
        {
            spellwake_engine::game::CommandZoneRules::variant_starting_life(
                rules.starting_life,
                table_variant,
            )
        } else {
            spellwake_engine::game::CommandZoneRules::variant_starting_life(20, table_variant)
        };
        let mut cards = Vec::new();
        let mut entry_ids = Vec::new();
        for entry in entries {
            let zone = match entry.section.as_str() {
                "commander" if is_command_zone => NativeInitialZone::Command,
                "main" => NativeInitialZone::Library,
                "sideboard" | "companion" => NativeInitialZone::OutsideTheGame,
                _ => continue,
            };
            let quantity = entry
                .quantity
                .integer()
                .to_usize()
                .ok_or(NativeInitialError::ForeignSource)?;
            let oracle_id =
                OracleId::try_from(strip_oracle_prefix(entry.oracle_ref.as_str()).to_owned())
                    .map_err(|_| NativeInitialError::ForeignSource)?;
            cards.extend((0..quantity).map(|_| NativeInitialCard {
                oracle_id: oracle_id.clone(),
                zone,
            }));
            entry_ids.extend(std::iter::repeat_n(entry.entry_id, quantity));
        }
        for entry in custom_entries {
            let zone = match entry.section.as_str() {
                "main" => NativeInitialZone::Library,
                "sideboard" | "companion" => NativeInitialZone::OutsideTheGame,
                _ => continue,
            };
            let quantity = entry
                .quantity
                .integer()
                .to_usize()
                .ok_or(NativeInitialError::ForeignSource)?;
            let oracle_id = OracleId::try_from(entry.custom_card_revision_id.to_string())
                .map_err(|_| NativeInitialError::ForeignSource)?;
            cards.extend((0..quantity).map(|_| NativeInitialCard {
                oracle_id: oracle_id.clone(),
                zone,
            }));
            entry_ids.extend(std::iter::repeat_n(entry.entry_id, quantity));
        }
        Ok((
            NativeInitialParticipant {
                seat_id,
                life: starting_life.into(),
                cards,
            },
            NativeInitialSelection { seat_id, entry_ids },
        ))
    }
    fn card_format_legality(
        &self,
        oracle_ref: &OracleId,
        format: &str,
        card: &spellwake_content::InventoryCard,
    ) -> Option<Legality> {
        match format {
            "standard" | "pioneer" | "modern" | "legacy" | "vintage" => {
                card.legalities.get(format).cloned()
            }
            "pauper" | "premodern" | "penny" | "oldschool" | "duel" => self
                .commander_inventory
                .as_ref()
                .map(|inv| inv.extended_legality(oracle_ref.as_str(), format))
                .filter(|leg| *leg != Legality::Missing)
                .or_else(|| card.legalities.get(format).cloned()),
            "tlr" => self
                .commander_inventory
                .as_ref()
                .map(|inv| inv.extended_legality(oracle_ref.as_str(), "tlr"))
                .filter(|leg| *leg != Legality::Missing)
                .or_else(|| {
                    card.legalities.get("vintage").map(|leg| match leg {
                        Legality::Restricted => Legality::Legal,
                        other => other.clone(),
                    })
                }),
            // Computed formats without a direct Scryfall legality key inherit paper-legal
            // Vintage here; PostgreSQL `app.card_legality` + `app.format_card_points` enforce
            // exact per-revision Pre-FIRE Modern bans and Canadian Highlander points/bans.
            "pre-fire-modern" | "crucible" => card.legalities.get("vintage").map(|leg| match leg {
                Legality::Restricted => Legality::Legal,
                other => other.clone(),
            }),
            "canadian-highlander" => card.legalities.get("vintage").cloned(),
            other => card.legalities.get(other).cloned(),
        }
    }

    // The constructor pins this finite pool's faces, names, types and texts.
    // Its cards have literal English names and no deck-construction exceptions.
    fn constructed_deck(&self, deck: &Deck) -> Result<DeckCounts, DeckFailure> {
        let format = deck.format.as_str();
        if !super::admission_manifest::is_constructed_manifest_format(format) {
            return Err(DeckFailure::UnsupportedFormat);
        }
        let is_command_zone = super::admission_manifest::is_command_zone_constructed_format(format);
        let is_singleton = format == "canadian-highlander" || is_command_zone;
        let mut counts = DeckCounts {
            main: 0,
            sideboard: 0,
        };
        let mut commander_count: u32 = 0;
        let mut oathbreaker_pw: u32 = 0;
        let mut oathbreaker_sig: u32 = 0;
        let mut commander_oracles: Vec<OracleId> = Vec::new();
        let mut non_commander_oracles: Vec<OracleId> = Vec::new();
        let mut copies = BTreeMap::<&str, u32>::new();
        for entry in &deck.entries {
            if entry.section == "considering" {
                continue;
            }
            let quantity = entry
                .quantity
                .integer()
                .to_u32()
                .filter(|n| *n > 0)
                .ok_or(DeckFailure::InvalidQuantity)?;
            let card = self
                .source_card(&entry.oracle_ref)
                .ok_or(DeckFailure::UnsupportedCard)?;
            if format == "tlr" && card_printed_mana_value(card) > 3 {
                return Err(DeckFailure::IllegalCard);
            }
            let basic = basic_land(card);
            let max_copies = if basic {
                u32::MAX
            } else if is_singleton {
                1
            } else {
                4
            };
            let legality = self.card_format_legality(&entry.oracle_ref, format, card);
            let limit = match legality {
                Some(Legality::Legal) => max_copies,
                Some(Legality::Restricted)
                    if matches!(
                        format,
                        "vintage"
                            | "oldschool"
                            | "duel"
                            | "tlr"
                            | "canadian-highlander"
                            | "paupercommander"
                    ) =>
                {
                    if matches!(format, "duel" | "tlr") && entry.section == "commander" {
                        // In Duel Commander / TLR, `restricted` marks banned-as-commander.
                        return Err(DeckFailure::IllegalCard);
                    }
                    if format == "paupercommander" && entry.section != "commander" {
                        // In PDH, `restricted` marks uncommon commander-only cards.
                        return Err(DeckFailure::IllegalCard);
                    }
                    1
                }
                _ if format == "paupercommander"
                    && entry.section == "commander"
                    && card.legalities.get("commander") == Some(&Legality::Legal)
                    && card_eligible_command_zone_card(card, format) =>
                {
                    1
                }
                _ => return Err(DeckFailure::IllegalCard),
            };
            let total = copies.entry(&card.name).or_default();
            *total = total
                .checked_add(quantity)
                .ok_or(DeckFailure::InvalidQuantity)?;
            if *total > limit {
                return Err(DeckFailure::CopyLimit);
            }
            match entry.section.as_str() {
                "commander" if is_command_zone => {
                    if quantity != 1 || commander_oracles.contains(&entry.oracle_ref) {
                        return Err(DeckFailure::CopyLimit);
                    }
                    if !card_eligible_command_zone_card(card, format) {
                        return Err(DeckFailure::IllegalCard);
                    }
                    if format == "oathbreaker" {
                        if card_has_front_type(card, "Planeswalker") {
                            oathbreaker_pw += 1;
                        } else if card_has_front_type(card, "Instant")
                            || card_has_front_type(card, "Sorcery")
                        {
                            oathbreaker_sig += 1;
                        } else {
                            return Err(DeckFailure::IllegalCard);
                        }
                    }
                    commander_count = commander_count
                        .checked_add(1)
                        .ok_or(DeckFailure::InvalidQuantity)?;
                    commander_oracles.push(entry.oracle_ref.clone());
                }
                "main" => {
                    counts.main = counts
                        .main
                        .checked_add(quantity)
                        .ok_or(DeckFailure::InvalidQuantity)?;
                    if is_command_zone {
                        non_commander_oracles.push(entry.oracle_ref.clone());
                    }
                }
                "sideboard" | "companion"
                    if !matches!(
                        format,
                        "canadian-highlander"
                            | "duel"
                            | "predh"
                            | "paupercommander"
                            | "oathbreaker"
                    ) =>
                {
                    counts.sideboard = counts
                        .sideboard
                        .checked_add(quantity)
                        .ok_or(DeckFailure::InvalidQuantity)?;
                    if is_command_zone {
                        non_commander_oracles.push(entry.oracle_ref.clone());
                    }
                }
                _ => return Err(DeckFailure::UnsupportedSection),
            }
        }
        if u64::from(counts.main) + u64::from(counts.sideboard) + u64::from(commander_count) > 1000
        {
            return Err(DeckFailure::PreparationCapacity);
        }
        if is_command_zone && let Some(inventory) = &self.commander_inventory {
            let mut allowed_colors = std::collections::BTreeSet::<&str>::new();
            for cmd_id in &commander_oracles {
                if let Some(ci) = inventory.source_color_identity(cmd_id.as_str()) {
                    for color in ci {
                        allowed_colors.insert(color.as_str());
                    }
                }
            }
            for card_id in &non_commander_oracles {
                if let Some(ci) = inventory.source_color_identity(card_id.as_str())
                    && ci.iter().any(|c| !allowed_colors.contains(c.as_str()))
                {
                    return Err(DeckFailure::IllegalCard);
                }
            }
        }
        match format {
            "canadian-highlander" => {
                if counts.main < 100 {
                    return Err(DeckFailure::MainTooSmall);
                }
                if counts.sideboard > 0 {
                    return Err(DeckFailure::SideboardTooLarge);
                }
            }
            "duel" | "predh" | "paupercommander" => {
                if !(1..=2).contains(&commander_count) || commander_count + counts.main != 100 {
                    return Err(DeckFailure::MainTooSmall);
                }
                if counts.sideboard > 0 {
                    return Err(DeckFailure::SideboardTooLarge);
                }
            }
            "oathbreaker" => {
                if oathbreaker_pw != 1
                    || oathbreaker_sig != 1
                    || commander_count != 2
                    || commander_count + counts.main != 60
                {
                    return Err(DeckFailure::MainTooSmall);
                }
                if counts.sideboard > 0 {
                    return Err(DeckFailure::SideboardTooLarge);
                }
            }
            "tlr" => {
                if !(1..=2).contains(&commander_count) || commander_count + counts.main != 50 {
                    return Err(DeckFailure::MainTooSmall);
                }
                if counts.sideboard > 10 {
                    return Err(DeckFailure::SideboardTooLarge);
                }
            }
            _ => {
                if counts.main < 60 {
                    return Err(DeckFailure::MainTooSmall);
                }
                if counts.sideboard > 15 {
                    return Err(DeckFailure::SideboardTooLarge);
                }
            }
        }
        Ok(counts)
    }
}

fn card_has_front_type(card: &spellwake_content::InventoryCard, word: &str) -> bool {
    card.faces
        .first()
        .and_then(|f| f.type_line.as_deref())
        .and_then(|line| line.split(" — ").next())
        .is_some_and(|left| left.split_whitespace().any(|segment| segment == word))
}

fn card_eligible_command_zone_card(card: &spellwake_content::InventoryCard, format: &str) -> bool {
    let Some(first) = card.faces.first() else {
        return false;
    };
    let type_line = first.type_line.as_deref().unwrap_or("");
    let (supertypes_and_types, subtypes) = type_line.split_once(" — ").unwrap_or((type_line, ""));
    let has_type = |word: &str| {
        supertypes_and_types
            .split_whitespace()
            .any(|segment| segment == word)
    };
    let has_subtype = |word: &str| subtypes.split_whitespace().any(|segment| segment == word);
    if format == "oathbreaker" {
        return has_type("Planeswalker") || has_type("Instant") || has_type("Sorcery");
    }
    if format == "paupercommander" {
        return has_type("Creature") || has_subtype("Background");
    }
    let text = first.oracle_text.as_deref().unwrap_or("");
    let explicit = format!("{} can be your commander.", first.name);
    if text
        .lines()
        .map(|l| l.split(" (").next().unwrap_or(l).trim())
        .any(|line| line == explicit)
    {
        return true;
    }
    if !has_type("Legendary") {
        return false;
    }
    has_type("Creature")
        || has_subtype("Vehicle")
        || (has_subtype("Spacecraft") && first.power.is_some() && first.toughness.is_some())
        || (format == "tlr" && has_type("Planeswalker"))
}

fn mana_cost_value(cost: &str) -> u32 {
    let mut total: u32 = 0;
    let mut rest = cost;
    while let Some(open) = rest.find('{') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            break;
        };
        let sym = &after_open[..close];
        rest = &after_open[close + 1..];
        if let Ok(num) = sym.parse::<u32>() {
            total = total.saturating_add(num);
        } else if matches!(sym, "X" | "Y" | "Z") {
            // Variable symbols contribute 0 to mana value outside the stack (CR 202.3e).
        } else if let Some((lhs, rhs)) = sym.split_once('/') {
            // Twobrid ({2/W}) contributes 2; regular hybrid ({W/U}) or Phyrexian ({W/P}) contributes 1.
            let lhs_val = lhs.parse::<u32>().unwrap_or(1);
            let rhs_val = rhs.parse::<u32>().unwrap_or(1);
            total = total.saturating_add(lhs_val.max(rhs_val));
        } else if !sym.is_empty() {
            total = total.saturating_add(1);
        }
    }
    total
}

fn card_printed_mana_value(card: &spellwake_content::InventoryCard) -> u32 {
    if card.layout == "split" {
        return card
            .faces
            .iter()
            .filter_map(|f| f.mana_cost.as_deref())
            .map(mana_cost_value)
            .fold(0u32, u32::saturating_add);
    }
    card.faces
        .first()
        .and_then(|f| f.mana_cost.as_deref())
        .map_or(0, mana_cost_value)
}

/// Build a local release review record from the actual executable registry and saved rules.
/// The candidate includes exact input identities, selected bindings and the deck result.
/// # Errors
/// Rejects unavailable, oversized or foreign source files and malformed deck inputs.
/// A structurally invalid deck yields a named rejection in the report.
pub fn inspect_release_candidate(
    pool: NativeProgramPool,
    metadata: &Path,
    snapshot: &Path,
    vocabulary: &Path,
    rules: &Path,
    deck: &Path,
) -> Result<serde_json::Value, Box<dyn Error>> {
    let deck_bytes = read_bounded(deck, 262_144)?;
    let deck: Deck = crate::decode_wire_object(&deck_bytes)?;
    let source = NativeProgramSource::from_bytes(
        pool,
        &read_bounded(metadata, 1_048_576)?,
        read_bounded(snapshot, MAX_NATIVE_ARTIFACT_BYTES)?,
        &read_bounded(vocabulary, 1_048_576)?,
    )?;
    let rules = read_bounded(rules, 8 * 1024 * 1024)?;
    if &<[u8; 32]>::from(Sha256::digest(&rules)) != source.vocabulary.rules_sha256() {
        return Err(NativeInitialError::ForeignSource.into());
    }
    let mut bindings = Vec::with_capacity(source.catalogue.len());
    for row in &source.registry.coverage().cards {
        let Some(id) = &row.oracle_id else { continue };
        let Ok(oracle) = OracleId::try_from(id.clone()) else {
            continue;
        };
        if let Some(card) = source.source_card(&oracle) {
            bindings.push(
                serde_json::json!({"oracleRef":id,"sourcePrinting":card.scryfall_id,"sourceRefs":source.card_source_refs(&oracle)?,
                "name":card.name,"legacy":card.legalities.get("legacy"),"selectedFormatLegality":card.legalities.get(&deck.format),"binding":row.binding}),
            );
        }
    }
    let descriptor: SourceIdentity = crate::decode_wire_object(source.program_identity_bytes())?;
    Ok(serde_json::json!({
        "schema":"spellwake-native-release-candidate-v1",
        "status":"candidate",
        "programIdentity":source.identity(), "descriptor":descriptor,
        "releaseContent":{"kernelRef":format!("sha256:{}",native_runtime_identity()),"rulesRef":hash_text(source.vocabulary.rules_sha256()),"programManifestRef":source.identity()},
        "rulesRevision":source.vocabulary.rules_revision(),"rulesHash":digest(&rules),
        "fullyQualifiedCards":source.fully_qualified_cards(), "bindings":bindings,
        "format":deck.format,"deckInputHash":digest(&deck_bytes),"deckConstruction":source.constructed_deck(&deck),
        "applicationRelease":null
    }))
}

fn candidate_deck_catalogue(
    metadata: &Path,
    snapshot: &Path,
) -> Result<spellwake_content::Inventory, Box<dyn Error>> {
    let archive = read_bounded(snapshot, MAX_NATIVE_ARTIFACT_BYTES)?;
    if digest(&archive).hex() != spellwake_card_programs::TEACHING_SOURCE_SHA256 {
        return Err(NativeInitialError::ForeignSource.into());
    }
    let inventory =
        spellwake_content::snapshot::decode(&read_bounded(metadata, 1_048_576)?, archive)
            .map_err(|error| NativeInitialError::Snapshot(Box::new(error)))?;
    if !inventory.duplicate_oracle_ids.is_empty() {
        return Err(NativeInitialError::ForeignSource.into());
    }
    Ok(inventory)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StandardCardBindingInput {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    oracle_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    definition_revision_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RankedFormatBindingInput {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    format_id: Uuid,
    format_key: String,
    #[serde(default)]
    seat_count: Option<u8>,
    #[serde(default)]
    allow_bo3: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StandardManifestExportInput {
    #[serde(default, deserialize_with = "crate::identifiers::nullable_uuid")]
    format_id: Option<Uuid>,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    legality_revision_id: Uuid,
    #[serde(default)]
    formats: Vec<RankedFormatBindingInput>,
    cards: Vec<StandardCardBindingInput>,
}

fn deterministic_uuid(seed: &str) -> Uuid {
    let h = digest(seed.as_bytes());
    let mut bytes = [0u8; 16];
    for (idx, chunk) in h
        .hex()
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .take(16)
        .enumerate()
    {
        let hex_pair = std::str::from_utf8(chunk).unwrap_or("00");
        bytes[idx] = u8::from_str_radix(hex_pair, 16).unwrap_or(0);
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

/// Table policies bind exactly one roster. Keep them out of the ranked queue's
/// matchmaking configuration and let event admission select by mode and roster.
fn constructed_table_profiles<'a>(
    format_key: &'a str,
    format_id: Uuid,
    rules_ref: &'a str,
) -> Vec<(serde_json::Value, String)> {
    let mut out = Vec::new();
    let is_limited = super::admission_manifest::is_limited_manifest_format(format_key);
    for mode in ["collection", "open"] {
        // 1v1 Duel (2 seats)
        let max_ai = if format_key == "crucible" && mode == "open" {
            2
        } else {
            1
        };
        for ai_count in 0..=max_ai {
            let (roster, controllers): (_, &[&str]) = match ai_count {
                0 => ("human", &["human"]),
                1 => ("ai", &["human", "ai"]),
                _ => ("spectator", &["ai"]),
            };
            let key = format!("{format_key}-{mode}-bo1-{roster}-v1");
            let evidence = digest(format!("local-{key}/{format_id}/{rules_ref}").as_bytes());
            let id = deterministic_uuid(evidence.as_str());
            let revision = format!("{key}-{}", &evidence.hex()[..12]);
            let profile = serde_json::json!({
                "formatId": format_id,
                "formatKey": format_key,
                "profileId": id,
                "profileRevision": revision,
                "profileRules": rules_ref,
                "profileEvidence": evidence.as_str(),
                "tablePolicy": {
                    "mode": mode,
                    "structure": "bo1",
                    "competitive": false,
                    "controllers": controllers,
                    "aiSeats": (ai_count > 0).then_some(ai_count),
                    "betweenGameSeconds": null
                },
                "minimumSeats": "2",
                "seatCapacity": "2"
            });
            let row = format!(
                "  ('{id}', 'duel_1v1', '{revision}', '{rules_ref}', 2, 2,\n   '{}', NULL, 'solo', 2, 2, 2, false, true, false, true, false, true)",
                evidence.as_str()
            );
            out.push((profile, row));
        }

        if is_limited || super::admission_manifest::is_command_zone_1v1_format(format_key) {
            continue;
        }

        // Free-for-All (3-6 seats)
        for seats in 3u8..=6u8 {
            for ai_count in 0..seats {
                let (roster, controllers): (String, &[&str]) = if ai_count == 0 {
                    ("human".to_owned(), &["human"])
                } else {
                    (format!("ai{ai_count}"), &["human", "ai"])
                };
                let key = format!("{format_key}-{mode}-bo1-ffa-{seats}p-{roster}-v1");
                let evidence = digest(format!("local-{key}/{format_id}/{rules_ref}").as_bytes());
                let id = deterministic_uuid(evidence.as_str());
                let revision = format!("{key}-{}", &evidence.hex()[..12]);
                let seats_str = seats.to_string();
                let profile = serde_json::json!({
                    "formatId": format_id,
                    "formatKey": format_key,
                    "profileId": id,
                    "profileRevision": revision,
                    "profileRules": rules_ref,
                    "profileEvidence": evidence.as_str(),
                    "tablePolicy": {
                        "mode": mode,
                        "structure": "bo1",
                        "competitive": false,
                        "controllers": controllers,
                        "aiSeats": (ai_count > 0).then_some(ai_count),
                        "betweenGameSeconds": null
                    },
                    "minimumSeats": seats_str,
                    "seatCapacity": seats_str
                });
                let row = format!(
                    "  ('{id}', 'free_for_all', '{revision}', '{rules_ref}', {seats}, {seats},\n   '{}', NULL, 'solo', NULL, {seats}, {seats}, false, true, false, true, true, true)",
                    evidence.as_str()
                );
                out.push((profile, row));
            }
        }

        // Two-Headed Giant (4 seats, 2 teams of 2)
        for ai_count in 0u8..=3u8 {
            let (roster, controllers): (String, &[&str]) = if ai_count == 0 {
                ("human".to_owned(), &["human"])
            } else {
                (format!("ai{ai_count}"), &["human", "ai"])
            };
            let key = format!("{format_key}-{mode}-bo1-2hg-4p-{roster}-v1");
            let evidence = digest(format!("local-{key}/{format_id}/{rules_ref}").as_bytes());
            let id = deterministic_uuid(evidence.as_str());
            let revision = format!("{key}-{}", &evidence.hex()[..12]);
            let profile = serde_json::json!({
                "formatId": format_id,
                "formatKey": format_key,
                "profileId": id,
                "profileRevision": revision,
                "profileRules": rules_ref,
                "profileEvidence": evidence.as_str(),
                "tablePolicy": {
                    "mode": mode,
                    "structure": "bo1",
                    "competitive": false,
                    "controllers": controllers,
                    "aiSeats": (ai_count > 0).then_some(ai_count),
                    "betweenGameSeconds": null
                },
                "minimumSeats": "4",
                "seatCapacity": "4"
            });
            let row = format!(
                "  ('{id}', 'two_headed_giant', '{revision}', '{rules_ref}', 4, 4,\n   '{}', NULL, 'team_2', 2, 4, 4, false, true, false, true, false, true)",
                evidence.as_str()
            );
            out.push((profile, row));
        }

        // Flexible multiplayer variants (3HG, Emperor, Archenemy, Kingdoms, Teams, Alternating Teams).
        // Unranked BO1 profiles allow any human/AI mix (0..seat_count AI, at least 1 human).
        for (
            variant_key,
            tag,
            min_seats,
            max_seats,
            entry_unit,
            sides_sql,
            asymmetric,
            multi_round,
            schemes,
            roi,
        ) in [
            (
                "three_headed_giant",
                "3hg",
                6u8,
                6u8,
                "team_3",
                "2",
                false,
                true,
                false,
                false,
            ),
            (
                "emperor", "emperor", 6u8, 6u8, "team_3", "2", false, false, false, false,
            ),
            (
                "archenemy",
                "archenemy",
                4u8,
                4u8,
                "asymmetric",
                "2",
                true,
                false,
                true,
                false,
            ),
            (
                "kingdoms",
                "kingdoms",
                5u8,
                6u8,
                "asymmetric",
                "NULL",
                true,
                false,
                false,
                true,
            ),
            (
                "teams", "teams", 2u8, 6u8, "solo", "NULL", false, false, false, false,
            ),
            (
                "alternating_teams",
                "alternating-teams",
                2u8,
                6u8,
                "solo",
                "NULL",
                false,
                false,
                false,
                false,
            ),
        ] {
            let key = format!("{format_key}-{mode}-bo1-{tag}-v1");
            let evidence = digest(format!("local-{key}/{format_id}/{rules_ref}").as_bytes());
            let id = deterministic_uuid(evidence.as_str());
            let revision = format!("{key}-{}", &evidence.hex()[..12]);
            let profile = serde_json::json!({
                "formatId": format_id,
                "formatKey": format_key,
                "profileId": id,
                "profileRevision": revision,
                "profileRules": rules_ref,
                "profileEvidence": evidence.as_str(),
                "tablePolicy": {
                    "mode": mode,
                    "structure": "bo1",
                    "competitive": false,
                    "controllers": ["human", "ai"],
                    "aiSeats": null,
                    "betweenGameSeconds": null
                },
                "minimumSeats": min_seats.to_string(),
                "seatCapacity": max_seats.to_string()
            });
            let row = format!(
                "  ('{id}', '{variant_key}', '{revision}', '{rules_ref}', {min_seats}, {max_seats},\n   '{}', NULL, '{entry_unit}', {sides_sql}, {min_seats}, {max_seats}, {asymmetric}, {multi_round}, {schemes}, true, {roi}, true)",
                evidence.as_str()
            );
            out.push((profile, row));
        }
    }
    out
}

/// Emit a verified Constructed admission manifest and matching PostgreSQL seed
/// for ranked profiles and unranked Standard and Crucible BO1 tables.
/// # Errors
/// Fails if any source artifact, input JSON, or output write fails.
pub fn export_local_standard_admission(
    metadata: &Path,
    snapshot: &Path,
    vocabulary: &Path,
    cards_json: &Path,
    out_dir: &Path,
) -> Result<serde_json::Value, Box<dyn Error>> {
    use std::collections::BTreeMap;
    let metadata_bytes = read_bounded(metadata, 1_048_576)?;
    let snapshot_bytes = read_bounded(snapshot, MAX_NATIVE_ARTIFACT_BYTES)?;
    let vocabulary_bytes = read_bounded(vocabulary, 1_048_576)?;
    let source = NativeProgramSource::from_bytes(
        NativeProgramPool::DynamicCatalog,
        &metadata_bytes,
        snapshot_bytes,
        &vocabulary_bytes,
    )?;
    let input_bytes = std::fs::read(cards_json)?;
    let input: StandardManifestExportInput = serde_json::from_slice(&input_bytes)?;

    let mut target_formats = input.formats;
    if target_formats.is_empty() {
        let std_id = input
            .format_id
            .ok_or("either formatId or formats must be provided")?;
        target_formats.push(RankedFormatBindingInput {
            format_id: std_id,
            format_key: "standard".to_owned(),
            seat_count: Some(2),
            allow_bo3: Some(true),
        });
    }

    let kernel_ref = format!("sha256:{}", native_runtime_identity());
    let rules_ref = hash_text(source.vocabulary.rules_sha256())
        .as_str()
        .to_owned();
    let program_manifest_ref = source.identity().as_str().to_owned();

    let mut manifest_profiles: Vec<serde_json::Value> = Vec::new();
    let mut profile_sql_rows: Vec<String> = Vec::new();
    for fmt in &target_formats {
        let key = fmt.format_key.as_str();
        let seats = fmt.seat_count.unwrap_or(2);
        let allow_bo3 = fmt
            .allow_bo3
            .unwrap_or(seats == 2 && !matches!(key, "duel" | "canadian-highlander"));
        let profile_kind = if seats == 2 {
            "duel_1v1"
        } else {
            "commander_ffa"
        };
        let bo1_id = if key == "standard" && seats == 2 {
            Uuid::parse_str("22222222-2222-4222-8222-222222222211")?
        } else {
            deterministic_uuid(&format!("spellwake-ranked-profile/{key}/bo1/{seats}"))
        };
        let bo1_rev = format!("{key}-ranked-bo1-v1");
        let bo1_ev = digest(format!("local-{bo1_rev}/{bo1_id}/{rules_ref}").as_bytes());
        let teams: Vec<serde_json::Value> = vec![serde_json::Value::Null; usize::from(seats)];
        let mm_bo1 = serde_json::json!({
            "version": "matchmaking-profile-v1",
            "influence": "none",
            "planechase": false,
            "qualificationRef": bo1_ev.as_str(),
            "configurations": [{
                "key": format!("{key}-ranked-bo1"),
                "formatId": fmt.format_id,
                "seatCount": seats.to_string(),
                "structure": "bo1",
                "teams": teams,
            }]
        });
        manifest_profiles.push(serde_json::json!({
            "formatId": fmt.format_id,
            "formatKey": key,
            "profileId": bo1_id,
            "profileRevision": bo1_rev,
            "profileRules": rules_ref,
            "profileEvidence": bo1_ev.as_str(),
            "tablePolicy": {
                "mode": "collection",
                "structure": "bo1",
                "competitive": true,
                "controllers": ["human"],
                "aiSeats": null,
                "betweenGameSeconds": null
            },
            "minimumSeats": seats.to_string(),
            "seatCapacity": seats.to_string()
        }));
        let sides_sql = if seats == 2 { "2" } else { "NULL" };
        profile_sql_rows.push(format!(
            "  ('{bo1_id}', '{profile_kind}', '{bo1_rev}', '{rules_ref}', {seats}, {seats},\n   '{}', '{}'::jsonb, 'solo', {sides_sql}, {seats}, {seats}, false, true, false, false, false, true)",
            bo1_ev.as_str(),
            serde_json::to_string(&mm_bo1)?,
        ));

        if allow_bo3 && seats == 2 {
            let bo3_id = if key == "standard" {
                Uuid::parse_str("22222222-2222-4222-8222-222222222212")?
            } else {
                deterministic_uuid(&format!("spellwake-ranked-profile/{key}/bo3/2"))
            };
            let bo3_rev = format!("{key}-ranked-bo3-v1");
            let bo3_ev = digest(format!("local-{bo3_rev}/{bo3_id}/{rules_ref}").as_bytes());
            let mm_bo3 = serde_json::json!({
                "version": "matchmaking-profile-v1",
                "influence": "none",
                "planechase": false,
                "qualificationRef": bo3_ev.as_str(),
                "configurations": [{
                    "key": format!("{key}-ranked-bo3"),
                    "formatId": fmt.format_id,
                    "seatCount": "2",
                    "structure": "bo3",
                    "teams": [null, null],
                }]
            });
            manifest_profiles.push(serde_json::json!({
                "formatId": fmt.format_id,
                "formatKey": key,
                "profileId": bo3_id,
                "profileRevision": bo3_rev,
                "profileRules": rules_ref,
                "profileEvidence": bo3_ev.as_str(),
                "tablePolicy": {
                    "mode": "collection",
                    "structure": "bo3",
                    "competitive": true,
                    "controllers": ["human"],
                    "aiSeats": null,
                    "betweenGameSeconds": 180
                },
                "minimumSeats": "2",
                "seatCapacity": "2"
            }));
            profile_sql_rows.push(format!(
                "  ('{bo3_id}', 'duel_1v1', '{bo3_rev}', '{rules_ref}', 2, 2,\n   '{}', '{}'::jsonb, 'solo', 2, 2, 2, false, true, false, false, false, true)",
                bo3_ev.as_str(),
                serde_json::to_string(&mm_bo3)?,
            ));
        }
        let is_limited = super::admission_manifest::is_limited_manifest_format(key);
        let is_single_match =
            super::admission_manifest::is_constructed_manifest_format(key) || is_limited;
        if is_single_match {
            for (profile, row) in constructed_table_profiles(key, fmt.format_id, &rules_ref) {
                manifest_profiles.push(profile);
                profile_sql_rows.push(row);
            }
        }
    }

    let only_standard = target_formats.len() == 1 && target_formats[0].format_key == "standard";
    let mut approved_cards: BTreeMap<Uuid, (Uuid, EvidenceHash, bool)> = BTreeMap::new();
    for row in &input.cards {
        let oracle = match OracleId::try_from(row.oracle_id.to_string()) {
            Ok(id) => id,
            Err(_) => continue,
        };
        let Ok(refs) = source.card_source_refs(&oracle) else {
            continue;
        };
        let Some(card) = source.source_card(&oracle) else {
            continue;
        };
        if only_standard && card.legalities.get("standard") != Some(&Legality::Legal) {
            continue;
        }
        approved_cards.insert(
            row.oracle_id,
            (
                row.definition_revision_id,
                refs.program_ref,
                basic_land(card),
            ),
        );
    }
    if approved_cards.is_empty() {
        return Err("no compiled cards matched target formats".into());
    }

    let manifest_cards: Vec<serde_json::Value> = approved_cards
        .iter()
        .map(|(oracle_id, (def_rev_id, prog, _))| {
            serde_json::json!({
                "oracleId": oracle_id,
                "definitionRevisionId": def_rev_id,
                "program": prog.as_str(),
                "behaviorEvidence": prog.as_str(),
            })
        })
        .collect();

    // A reused release ID would silently retain stale evidence under ON CONFLICT.
    // Bind the exact profile policies and ordered definition/program pairs too.
    let content = digest(&serde_json::to_vec(&(&manifest_profiles, &manifest_cards))?);
    let release_seed = format!(
        "local-constructed-v3/{kernel_ref}/{rules_ref}/{program_manifest_ref}/{}/{}",
        input.legality_revision_id,
        content.as_str()
    );
    let release_id = deterministic_uuid(&release_seed);
    let release_ref = format!(
        "local-ranked-{}",
        &digest(release_seed.as_bytes()).hex()[..12]
    );
    let manifest_json = serde_json::json!({
        "schema": "spellwake-accepted-constructed-v2",
        "releaseId": release_id,
        "legalityRevisionId": input.legality_revision_id,
        "profiles": manifest_profiles,
        "cards": manifest_cards,
    });
    let manifest_bytes = serde_json::to_vec(&manifest_json)?;
    let manifest_sha = digest(&manifest_bytes);

    // Self-verify against AdmissionManifest::verified before writing anything!
    let _verified = AdmissionManifest::from_bytes(&manifest_bytes, manifest_sha.as_str())
        .map_err(|_| "generated manifest failed self-verification")?;

    std::fs::create_dir_all(out_dir)?;
    let manifest_path = out_dir.join("constructed-admission-manifest.json");
    let sha_path = out_dir.join("constructed-admission-manifest.sha256");
    let sql_path = out_dir.join("seed-local-standard-ranked.sql");
    std::fs::write(&manifest_path, &manifest_bytes)?;
    std::fs::write(&sha_path, format!("{}\n", manifest_sha.as_str()))?;

    let mut sql = String::with_capacity(approved_cards.len() * 140 + 4096);
    sql.push_str("BEGIN;\n\n");
    sql.push_str(
        "INSERT INTO app.table_profile_revision (\n  id, key, revision_ref, rules_ref, minimum_seats, seat_capacity,\n  admission_qualification_ref, matchmaking_config, entry_unit, sides_per_match,\n  min_seats_per_match, max_seats_per_match, is_asymmetric_roles,\n  allows_multi_round, requires_scheme_pool, supports_planechase,\n  supports_roi, engine_supported\n) VALUES\n",
    );
    sql.push_str(&profile_sql_rows.join(",\n"));
    sql.push_str("\nON CONFLICT (id) DO NOTHING;\n\n");
    sql.push_str(&format!(
        "INSERT INTO app.qualified_release (\n  id, release_ref, kernel_ref, rules_ref, program_manifest_ref, evidence_ref\n) VALUES (\n  '{release_id}', '{release_ref}', '{kernel_ref}', '{rules_ref}', '{program_manifest_ref}', '{}'\n) ON CONFLICT (id) DO NOTHING;\n\n",
        manifest_sha.as_str()
    ));
    sql.push_str("INSERT INTO app.release_card_program (release_id, definition_revision_id, program_ref, unlimited_basic_land) VALUES\n");
    let total = approved_cards.len();
    for (idx, (_, (def_rev_id, prog, is_basic))) in approved_cards.iter().enumerate() {
        let sep = if idx + 1 == total {
            "\nON CONFLICT (release_id, definition_revision_id) DO NOTHING;\n"
        } else {
            ",\n"
        };
        sql.push_str(&format!(
            "  ('{release_id}', '{def_rev_id}', '{}', {}){sep}",
            prog.as_str(),
            if *is_basic { "true" } else { "false" }
        ));
    }
    sql.push_str("\nCOMMIT;\n");
    std::fs::write(&sql_path, sql)?;

    Ok(serde_json::json!({
        "releaseId": release_id,
        "releaseRef": release_ref,
        "manifestSha256": manifest_sha.as_str(),
        "approvedCardCount": total,
        "manifestPath": manifest_path,
        "sqlPath": sql_path,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const FOREST: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
    const BEARS: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

    #[test]
    fn crucible_spectator_profile_is_distinct_and_open_only() {
        use crate::decks::PlayMode;
        let evidence = digest(b"test rules");
        let profiles: Vec<_> =
            constructed_table_profiles("crucible", Uuid::new_v4(), evidence.as_str())
                .into_iter()
                .map(|(profile, _)| profile)
                .collect();
        let mut document = json!({
            "schema":"spellwake-accepted-constructed-v2",
            "releaseId":Uuid::new_v4(), "legalityRevisionId":Uuid::new_v4(),
            "profiles":profiles,
            "cards":[{"oracleId":FOREST,"definitionRevisionId":Uuid::new_v4(),
                      "program":evidence.as_str(),"behaviorEvidence":evidence.as_str()}]
        });
        let verify = |document: &Value| {
            let bytes = serde_json::to_vec(document).unwrap();
            AdmissionManifest::from_bytes(&bytes, digest(&bytes).as_str())
        };
        let manifest = verify(&document).unwrap();
        let mut distinct = std::collections::BTreeSet::new();
        for count in 0..=2 {
            let profile = manifest
                .single_match_profile("crucible", PlayMode::Open, count)
                .unwrap();
            assert!(distinct.insert(profile));
        }
        assert!(
            manifest
                .single_match_profile("crucible", PlayMode::Collection, 2)
                .is_none()
        );
        assert!(
            manifest
                .single_match_profile("crucible", PlayMode::Open, 3)
                .is_none()
        );
        let spectator = profiles
            .iter()
            .position(|p| p["tablePolicy"]["controllers"] == json!(["ai"]))
            .unwrap();
        for (field, value) in [
            ("mode", json!("collection")),
            ("competitive", json!(true)),
            ("structure", json!("bo3")),
            ("aiSeats", json!(1)),
            ("controllers", json!(["human", "ai"])),
        ] {
            let mut invalid = document.clone();
            invalid["profiles"][spectator]["tablePolicy"][field] = value;
            assert!(verify(&invalid).is_err(), "{field}");
        }
        document["profiles"][spectator]["formatKey"] = json!("standard");
        assert!(verify(&document).is_err());
    }

    #[test]
    fn standard_tables_pin_a_distinct_duel_for_each_mode_and_roster() {
        use crate::{decks::PlayMode, rooms::configuration::MatchStructure};
        let rules = digest(b"rules");
        let rows = constructed_table_profiles("standard", Uuid::new_v4(), rules.as_str());
        assert!(rows.len() >= 4);
        let duel_count = rows
            .iter()
            .filter(|(_, sql)| sql.contains("'duel_1v1'"))
            .count();
        assert_eq!(duel_count, 4);
        assert!(
            rows.iter()
                .any(|(_, sql)| sql.contains("'two_headed_giant'") && sql.contains("'team_2'"))
        );
        assert!(rows.iter().any(|(_, sql)| sql.contains("'free_for_all'")));
        for (profile, sql) in &rows {
            for field in [
                "profileId",
                "profileRevision",
                "profileRules",
                "profileEvidence",
            ] {
                assert!(sql.contains(profile[field].as_str().unwrap()));
            }
            if sql.contains("'two_headed_giant'") {
                assert!(sql.contains("NULL, 'team_2'"));
            } else if sql.contains("'three_headed_giant'") || sql.contains("'emperor'") {
                assert!(sql.contains("NULL, 'team_3'"));
            } else if sql.contains("'archenemy'") || sql.contains("'kingdoms'") {
                assert!(sql.contains("NULL, 'asymmetric'"));
            } else {
                assert!(sql.contains("NULL, 'solo'"));
            }
        }
        let profiles: Vec<_> = rows.iter().map(|(profile, _)| profile).collect();
        let bytes = serde_json::to_vec(&json!({
            "schema": "spellwake-accepted-constructed-v2",
            "releaseId": Uuid::new_v4(),
            "legalityRevisionId": Uuid::new_v4(),
            "profiles": profiles,
            "cards": [{"oracleId": FOREST, "definitionRevisionId": Uuid::new_v4(),
                       "program": rules.as_str(), "behaviorEvidence": rules.as_str()}]
        }))
        .unwrap();
        let manifest = AdmissionManifest::from_bytes(&bytes, digest(&bytes).as_str()).unwrap();
        let mut seen = std::collections::BTreeSet::new();
        for mode in [PlayMode::Open, PlayMode::Collection] {
            for ai in [false, true] {
                let (id, structure) = manifest
                    .select_profile_for_event("standard", mode, false, ai)
                    .unwrap();
                assert_eq!(structure, MatchStructure::Bo1);
                assert!(seen.insert(id));
                assert!(
                    manifest
                        .select_profile_for_event("standard", mode, true, ai)
                        .is_none()
                );
            }
        }
    }

    #[test]
    fn full_host_table_matrix_resolves_across_all_constructed_and_command_zone_formats() {
        use crate::{decks::PlayMode, rooms::configuration::MatchStructure};
        let rules = digest(b"matrix-rules");
        let multiplayer_formats = [
            "standard",
            "pioneer",
            "modern",
            "legacy",
            "vintage",
            "pauper",
            "premodern",
            "penny",
            "oldschool",
            "pre-fire-modern",
            "crucible",
            "canadian-highlander",
            "predh",
            "paupercommander",
            "oathbreaker",
        ];
        let strict_1v1_formats = ["duel", "tlr"];
        let limited_formats = ["draft", "sealed"];

        let mut profiles = Vec::new();
        for key in multiplayer_formats
            .iter()
            .chain(&strict_1v1_formats)
            .chain(&limited_formats)
        {
            let fid = deterministic_uuid(&format!("matrix-format/{key}"));
            for (profile, _) in constructed_table_profiles(key, fid, rules.as_str()) {
                profiles.push(profile);
            }
        }
        let bytes = serde_json::to_vec(&json!({
            "schema": "spellwake-accepted-constructed-v2",
            "releaseId": Uuid::new_v4(),
            "legalityRevisionId": Uuid::new_v4(),
            "profiles": profiles,
            "cards": [{"oracleId": FOREST, "definitionRevisionId": Uuid::new_v4(),
                       "program": rules.as_str(), "behaviorEvidence": rules.as_str()}]
        }))
        .unwrap();
        let manifest = AdmissionManifest::from_bytes(&bytes, digest(&bytes).as_str()).unwrap();

        let multiplayer_variants: &[(&str, &[u8])] = &[
            ("duel_1v1", &[2]),
            ("free_for_all", &[3, 4, 5, 6]),
            ("two_headed_giant", &[4]),
            ("three_headed_giant", &[6]),
            ("emperor", &[6]),
            ("archenemy", &[4]),
            ("kingdoms", &[5, 6]),
            ("teams", &[3, 4, 5, 6]),
            ("alternating_teams", &[3, 4, 5, 6]),
        ];

        for fmt in multiplayer_formats {
            for mode in [PlayMode::Open, PlayMode::Collection] {
                for &(variant, seat_counts) in multiplayer_variants {
                    for &seats in seat_counts {
                        for ai in 0..seats {
                            assert!(
                                manifest
                                    .single_match_profile_for_table(
                                        fmt,
                                        mode,
                                        ai,
                                        seats,
                                        Some(variant),
                                    )
                                    .is_some(),
                                "missing profile for {fmt} {mode:?} {variant} {seats}p ai={ai}"
                            );
                        }
                    }
                }
                // Tournament pairings for 1v1, 2HG, and 3HG must all resolve.
                for tournament_variant in ["duel_1v1", "two_headed_giant", "three_headed_giant"] {
                    for has_ai in [false, true] {
                        let resolved = manifest.select_profile_for_event_with_variant(
                            fmt,
                            mode,
                            false,
                            has_ai,
                            Some(tournament_variant),
                        );
                        assert!(
                            resolved.is_some_and(|(_, st)| st == MatchStructure::Bo1),
                            "missing tournament profile for {fmt} {mode:?} {tournament_variant} has_ai={has_ai}"
                        );
                    }
                }
            }
        }

        // Strictly 1v1 command-zone formats resolve for 1v1 and reject multiplayer variants.
        for fmt in strict_1v1_formats {
            for mode in [PlayMode::Open, PlayMode::Collection] {
                for ai in 0..=1 {
                    assert!(
                        manifest
                            .single_match_profile_for_table(fmt, mode, ai, 2, Some("duel_1v1"))
                            .is_some(),
                        "missing 1v1 profile for {fmt} {mode:?} ai={ai}"
                    );
                }
                assert!(
                    manifest
                        .single_match_profile_for_table(fmt, mode, 0, 4, Some("free_for_all"))
                        .is_none(),
                    "{fmt} must reject 4p FFA"
                );
            }
        }
    }
    fn row(id: &str, section: &str, qty: u64) -> Value {
        json!({"oracleRef":id,"section":section,"quantity":qty.to_string()})
    }
    #[test]
    #[ignore = "requires the genuine guarded catalogue and vocabulary"]
    fn constructed_deck_checks_full_sections_and_combined_name_counts() {
        let source = super::super::tests::source(NativeProgramPool::KeywordGameplay);
        let check = |format: &str, rows: Vec<Value>| {
            let bytes = serde_json::to_vec(&json!({"format":format,"entries":rows})).unwrap();
            source.constructed_deck(&crate::decode_wire_object(&bytes).unwrap())
        };
        assert_eq!(
            check(
                "legacy",
                vec![
                    row(FOREST, "main", 58),
                    row(BEARS, "main", 2),
                    row(BEARS, "sideboard", 2),
                    row(FOREST, "sideboard", 13)
                ]
            ),
            Ok(DeckCounts {
                main: 60,
                sideboard: 15
            })
        );
        for format in ["standard", "pioneer", "modern", "legacy", "vintage"] {
            assert_eq!(
                check(format, vec![row(FOREST, "main", 60)]),
                Ok(DeckCounts {
                    main: 60,
                    sideboard: 0
                })
            );
        }
        let edict = "058917c1-21ab-488a-9f9c-591c55f3c596";
        for format in ["standard", "pioneer"] {
            assert_eq!(
                check(
                    format,
                    vec![row(FOREST, "main", 60), row(edict, "sideboard", 1)]
                ),
                Err(DeckFailure::IllegalCard)
            );
        }
        assert!(
            check(
                "legacy",
                vec![row(FOREST, "main", 60), row(edict, "sideboard", 1)]
            )
            .is_ok()
        );
        for (rows, expected) in [
            (
                vec![row(FOREST, "main", 59), row(FOREST, "sideboard", 1)],
                DeckFailure::MainTooSmall,
            ),
            (
                vec![row(FOREST, "main", 60), row(FOREST, "sideboard", 16)],
                DeckFailure::SideboardTooLarge,
            ),
            (
                vec![
                    row(FOREST, "main", 60),
                    row(BEARS, "main", 3),
                    row(BEARS, "sideboard", 2),
                ],
                DeckFailure::CopyLimit,
            ),
            (
                vec![row(FOREST, "main", 60), row(BEARS, "commander", 1)],
                DeckFailure::UnsupportedSection,
            ),
            (
                vec![row(FOREST, "main", 1000), row(FOREST, "sideboard", 1)],
                DeckFailure::PreparationCapacity,
            ),
            (vec![row(FOREST, "main", 0)], DeckFailure::InvalidQuantity),
            (
                vec![row(FOREST, "main", u64::MAX)],
                DeckFailure::InvalidQuantity,
            ),
            (
                vec![row("00000000-0000-4000-8000-000000000001", "main", 60)],
                DeckFailure::UnsupportedCard,
            ),
        ] {
            assert_eq!(check("legacy", rows), Err(expected));
        }
        assert_eq!(
            check("commander", vec![row(FOREST, "main", 100)]),
            Err(DeckFailure::UnsupportedFormat)
        );
    }
    #[test]
    #[ignore = "requires the genuine guarded catalogue and vocabulary"]
    fn selected_library_preserves_occurrences_and_seeds_sideboard_outside_the_game() {
        let source = super::super::tests::source(NativeProgramPool::KeywordGameplay);
        let entry = |id, oracle, section, quantity, basic| {
            let bytes = serde_json::to_vec(&json!({
                "entryId":Uuid::from_u128(id),"definitionId":Uuid::from_u128(id+10),
                "oracleRef":oracle,"definitionRevisionId":Uuid::from_u128(id+20),
                "definitionRevisionRef":"fixture:revision","rulesTextRef":"fixture:rules",
                "programRef":"fixture:program","unlimitedBasicLand":basic,"printing":null,
                "section":section,"quantity":quantity
            }))
            .unwrap();
            crate::decode_wire_object(&bytes).unwrap()
        };
        let mut entries = vec![
            entry(1, FOREST, "main", "56", true),
            entry(2, FOREST, "sideboard", "4", true),
            entry(3, BEARS, "main", "4", false),
        ];
        let seat = Uuid::from_u128(10);
        let (player, selection) = source
            .selected_constructed_participant(
                "legacy",
                spellwake_engine::variants::TableVariant::StandardFfa,
                seat,
                &entries,
                &[],
                false,
            )
            .unwrap();
        assert_eq!(player.cards.len(), 64);
        assert_eq!(selection.entry_ids.len(), 64);
        assert!(
            selection.entry_ids[..56]
                .iter()
                .all(|id| *id == entries[0].entry_id)
        );
        assert!(
            player.cards[..56]
                .iter()
                .all(|card| card.zone == NativeInitialZone::Library)
        );
        assert!(
            selection.entry_ids[56..60]
                .iter()
                .all(|id| *id == entries[1].entry_id)
        );
        assert!(
            player.cards[56..60]
                .iter()
                .all(|card| card.zone == NativeInitialZone::OutsideTheGame)
        );
        assert!(
            selection.entry_ids[60..]
                .iter()
                .all(|id| *id == entries[2].entry_id)
        );
        assert!(
            player.cards[60..]
                .iter()
                .all(|card| card.zone == NativeInitialZone::Library)
        );
        entries[2].unlimited_basic_land = true;
        assert!(
            source
                .selected_constructed_participant(
                    "legacy",
                    spellwake_engine::variants::TableVariant::StandardFfa,
                    seat,
                    &entries,
                    &[],
                    false,
                )
                .is_err()
        );
        entries[2].unlimited_basic_land = false;
        entries[0].unlimited_basic_land = false;
        assert!(
            source
                .selected_constructed_participant(
                    "legacy",
                    spellwake_engine::variants::TableVariant::StandardFfa,
                    seat,
                    &entries,
                    &[],
                    false,
                )
                .is_err()
        );
    }
    #[test]
    #[ignore = "requires the genuine guarded catalogue and vocabulary"]
    fn release_content_links_the_kernel_rules_and_each_selected_card_program() {
        let source = super::super::tests::source(NativeProgramPool::KeywordGameplay);
        let oracle = OracleId::try_from(FOREST.to_owned()).unwrap();
        let refs = source.card_source_refs(&oracle).unwrap();
        let release = json!({"id":Uuid::from_u128(17),"releaseRef":"fixture:controlled-release","evidenceRef":"fixture:controlled-review",
            "kernelRef":format!("sha256:{}",native_runtime_identity()),"rulesRef":hash_text(source.vocabulary.rules_sha256()),"programManifestRef":source.identity()});
        let entry = json!({"entryId":Uuid::from_u128(1),"definitionId":Uuid::from_u128(2),"oracleRef":FOREST,
            "definitionRevisionId":Uuid::from_u128(3),"definitionRevisionRef":refs.definition_revision_ref,
            "rulesTextRef":refs.rules_text_ref,"programRef":refs.program_ref,"unlimitedBasicLand":true,
            "printing":null,"section":"main","quantity":"60"});
        let check = |r: &Value, e: &Value| {
            let release = crate::decode_wire_object(&serde_json::to_vec(r).unwrap()).unwrap();
            let entry = crate::decode_wire_object(&serde_json::to_vec(e).unwrap()).unwrap();
            source.verify_constructed_release_content(&release, &[entry])
        };
        assert!(check(&release, &entry).is_ok());
        let foreign = json!(digest(b"foreign"));
        for field in ["kernelRef", "rulesRef", "programManifestRef"] {
            let mut changed = release.clone();
            changed[field] = foreign.clone();
            assert!(check(&changed, &entry).is_err());
        }
        for field in ["definitionRevisionRef", "rulesTextRef", "programRef"] {
            let mut changed = entry.clone();
            changed[field] = foreign.clone();
            assert!(check(&release, &changed).is_err());
        }
        let mut published = entry.clone();
        let publication = Uuid::from_u128(41);
        published["definitionRevisionRef"] = json!(format!("catalogue:{publication}"));
        let witness: PublicationWitness =
            serde_json::from_slice(include_bytes!("published-card-witness-v1.json")).unwrap();
        published["rulesTextRef"] = json!(format!(
            "prices/scryfall/{}.jsonl.gz#oracle={FOREST}",
            witness.artifact_hash.hex()
        ));
        // The ordinary card program alone cannot authorize a published SQL revision.
        assert!(check(&release, &published).is_err());
        let stored_release =
            crate::decode_wire_object(&serde_json::to_vec(&release).unwrap()).unwrap();
        let stored_entry =
            crate::decode_wire_object(&serde_json::to_vec(&published).unwrap()).unwrap();
        published["programRef"] = json!(
            source
                .published_program_ref(&stored_release, &stored_entry, &oracle, &refs)
                .unwrap()
        );
        assert!(check(&release, &published).is_ok());
        for field in ["definitionId", "definitionRevisionId"] {
            let mut foreign = published.clone();
            foreign[field] = json!(Uuid::from_u128(57));
            assert!(check(&release, &foreign).is_err());
        }
        for (field, value) in [
            (
                "definitionRevisionRef",
                format!("catalogue:{}", Uuid::from_u128(57)),
            ),
            (
                "rulesTextRef",
                format!(
                    "prices/scryfall/{}.jsonl.gz#oracle={BEARS}",
                    witness.artifact_hash.hex()
                ),
            ),
            ("oracleRef", BEARS.into()),
        ] {
            let mut foreign = published.clone();
            foreign[field] = json!(value);
            assert!(check(&release, &foreign).is_err());
        }
        let mut foreign_release = release.clone();
        foreign_release["id"] = json!(Uuid::from_u128(57));
        assert!(check(&foreign_release, &published).is_err());
        let mut substituted = entry;
        substituted["oracleRef"] = json!(BEARS);
        assert!(check(&release, &substituted).is_err());
    }
}
