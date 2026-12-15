//! Single-card custom compiler and validator for Spellwake Open Play Custom Card Studio.
//!
//! Runs both Stage 1 (`spellwake-oracle-compiler` strict AST parse + readable AST chips) and
//! Stage 2 (`spellwake-card-programs` `Profile::Current` lowering + `Program::validate`),
//! returning an honest playability verdict, deterministic rules-only SHA-256 fingerprint,
//! and optionally the boxed executable `Program` ready for match-scoped `NativeProgramOverlay`.

use crate::catalog_support::SUPPORT_COMPILER_REVISION;
use crate::keyword_creatures::compile_current_card_program;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use spellwake_content::{CatalogFace, Inventory, InventoryCard};
use spellwake_contracts::{creature_types::CreatureTypeVocabulary, names::EnglishCardName};
use spellwake_engine::{
    characteristics::Color,
    effects::Program,
    program::{ArtifactSubtype, EnchantmentSubtype, PlaneswalkerSubtype, SpellSubtype},
};
use spellwake_oracle_compiler::{
    CardInput, FaceInput, Vocabulary as OracleVocabulary,
    v2::{
        compile_card_v2,
        ir::{Ability as V2Ability, CompiledCardV2, CompiledFaceV2, LoyaltyDelta},
    },
};
use std::collections::{BTreeMap, BTreeSet};

/// Rules-relevant printed fields of a single custom card face.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CustomCardFaceRules {
    pub name: String,
    pub mana_cost: Option<String>,
    pub type_line: String,
    pub oracle_text: String,
    pub power: Option<String>,
    pub toughness: Option<String>,
    pub loyalty: Option<String>,
    pub defense: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_indicator: Option<Vec<String>>,
}

/// Maximum number of custom creature types a single Set Rules Engine Plugin may declare.
pub const MAX_SET_PLUGIN_CREATURE_TYPES: usize = 64;
/// Maximum number of custom non-creature subtypes a single Set Rules Engine Plugin may declare.
pub const MAX_SET_PLUGIN_CUSTOM_SUBTYPES: usize = 64;
/// Maximum number of predefined custom tokens a single Set Rules Engine Plugin may declare.
pub const MAX_SET_PLUGIN_CUSTOM_TOKENS: usize = 64;
/// Maximum number of keyword macro rules a single Set Rules Engine Plugin may declare.
pub const MAX_SET_PLUGIN_KEYWORD_MACROS: usize = 64;
/// Maximum number of Layer 3 engine hook rules a single Set Rules Engine Plugin may declare.
pub const MAX_SET_PLUGIN_ENGINE_HOOKS: usize = 32;

/// Layer 3 structured engine hook rule in a set's Rules Engine Plugin.
///
/// Handles mechanics that cannot be expressed purely via custom creature types (Layer 1)
/// or single-line keyword desugaring (Layer 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum EngineHookRule {
    /// Splice-onto-activated-ability keyword (e.g. `Spice {2}` / `Spice {R}` on Food abilities).
    #[serde(rename_all = "camelCase")]
    SpliceOntoActivatedAbility {
        keyword: String,
        source_subtype: String,
        #[serde(default)]
        exclude_mana_abilities: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
    /// Replacement effect evaluated from hand when another player would win the game.
    #[serde(rename_all = "camelCase")]
    WinGameReplacementFromHand {
        clause_prefix: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        match_card_type: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
    /// Silver-border / table-talk trigger lowered to a `{0}` activated ability that any
    /// player may activate when the real-world / outside-the-game event occurs
    /// (e.g. "When another player says the phrase 'Mind Goblin'...").
    /// Strictly restricted to outside-the-game / verbal / physical / social events.
    #[serde(rename_all = "camelCase")]
    TableActionTrigger {
        clause_prefix: String,
        effect_oracle: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Layer 1 predefined custom token declared by a set's Rules Engine Plugin
/// (analogous to official predefined tokens like Food, Treasure, Clue, or Map).
///
/// Matches token-creation clauses referencing `<article|count> <name> token[s]`
/// (e.g. `"Create an Ammo token."`, `"Create two Scrap tokens."`) and expands them
/// into standard MTG token creation text (`definition`) before Stage 1 parsing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CustomTokenRule {
    pub name: String,
    pub definition: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// A custom keyword macro defined by a set's Rules Engine Plugin (Layer 2).
///
/// Matches a keyword line on a card face (e.g. `keyword = "Spice"`,
/// `parameter = Some("cost")` matching `Spice {2}` or `Spice {R}`), or when
/// `inline = true` matches an inline keyword action inside a clause/sentence
/// (e.g. `keyword = "upgrade this creature"`), and desugars it before Stage 1
/// parsing into standard Oracle text (`expansion`) that `spellwake-oracle-compiler`
/// and `spellwake-card-programs` compile natively.
/// Any `{param}` placeholder in `expansion` is replaced with the matched argument.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeywordMacroRule {
    pub keyword: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameter: Option<String>,
    pub expansion: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub inline: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Set-level Rules Engine Plugin attached to a Custom Set.
///
/// - Layer 1 (`creature_types`, `custom_subtypes`, `custom_tokens`): extends
///   `CreatureTypeVocabulary`, non-creature subtypes, and predefined set tokens
///   so custom set vocabulary compiles natively.
/// - Layer 2 (`keyword_macros`): desugars custom set keywords (standalone lines
///   or `inline: true` keyword actions) into standard Oracle clauses before Stage 1
///   AST parsing and Stage 2 lowering.
/// - Layer 3 (`engine_hooks`): structured engine hook declarations (e.g. splice-onto-ability,
///   win-game replacement from hand, silver-border table-action triggers) for mechanics
///   beyond standard Oracle desugaring.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetRulesPlugin {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub creature_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_subtypes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_tokens: Vec<CustomTokenRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keyword_macros: Vec<KeywordMacroRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub engine_hooks: Vec<EngineHookRule>,
}

impl SetRulesPlugin {
    /// Returns `true` when the plugin declares no vocabulary extensions, custom tokens, keyword macros, or engine hooks.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.creature_types.is_empty()
            && self.custom_subtypes.is_empty()
            && self.custom_tokens.is_empty()
            && self.keyword_macros.is_empty()
            && self.engine_hooks.is_empty()
    }
}

/// Slim rules-only compilation input for one custom card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CustomCardCompileInput {
    pub layout: String,
    pub rarity: String,
    pub faces: Vec<CustomCardFaceRules>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_plugin: Option<SetRulesPlugin>,
}

/// Severity of a compilation diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    Info,
}

/// Compiler stage that emitted a diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticStage {
    Metadata,
    Stage1,
    Stage2,
    Validation,
}

/// Structured diagnostic item surfaced beneath the Studio rules textarea.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompileDiagnostic {
    pub severity: DiagnosticSeverity,
    pub stage: DiagnosticStage,
    pub face_index: Option<usize>,
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clause_text: Option<String>,
}

/// Category of a concise human-readable AST reading chip in the Studio dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AstReadingKind {
    Keyword,
    Triggered,
    Activated,
    Static,
    Replacement,
    SpellEffect,
    Loyalty,
    SagaChapter,
    ClassLevel,
}

/// Concise verified AST reading item derived directly from Stage 1 `CardAst`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AstReadingItem {
    pub face_index: usize,
    pub kind: AstReadingKind,
    pub label: String,
    pub summary: String,
}

/// Wire-serializable compilation report returned to Studio and saved to Postgres.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCardCompileReport {
    pub rules_sha256: String,
    pub compiler_revision: String,
    pub stage1_parsed: bool,
    pub stage2_playable: bool,
    pub diagnostics: Vec<CompileDiagnostic>,
    pub ast_reading: Vec<AstReadingItem>,
    pub color_identity: Vec<String>,
    pub mana_value: u32,
}

/// Full result of [`compile_custom_card`], pairing the public report with the boxed `Program`.
#[derive(Debug, Clone)]
pub struct CustomCardCompiled {
    pub report: CustomCardCompileReport,
    pub program: Option<Box<Program>>,
}

/// Compute the deterministic rules-only SHA-256 fingerprint for a custom card.
/// Excludes visual frame accents, flavor text, collector notes, and art bytes.
#[must_use]
pub fn compute_rules_sha256(input: &CustomCardCompileInput) -> String {
    #[derive(Serialize)]
    struct Canonical<'a> {
        version: u32,
        layout: &'a str,
        rarity: &'a str,
        faces: &'a [CustomCardFaceRules],
        #[serde(skip_serializing_if = "Option::is_none")]
        set_plugin: Option<&'a SetRulesPlugin>,
    }
    let active_plugin = input.set_plugin.as_ref().filter(|p| !p.is_empty());
    let bytes = serde_json::to_vec(&Canonical {
        version: 1,
        layout: &input.layout,
        rarity: &input.rarity,
        faces: &input.faces,
        set_plugin: active_plugin,
    })
    .unwrap_or_default();
    format!("{:x}", Sha256::digest(bytes))
}

/// Normalize Studio visual layouts onto the canonical rules-engine layout strings.
#[must_use]
pub fn normalize_engine_layout(layout: &str) -> &str {
    match layout {
        "planeswalker" | "saga" | "class" | "case" | "mutate" | "prototype" | "leveler"
        | "station" | "token" | "emblem" | "meld" | "dungeon" | "conspiracy" => "normal",
        "plane" | "phenomenon" => "planar",
        "omen" => "adventure",
        "room" | "aftermath" => "split",
        other => other,
    }
}

/// Compile and validate one custom card through Stage 1 (`oracle_compiler`) and Stage 2
/// (`card_programs` `Profile::Current` + `Program::validate`).
///
/// Callers in async web runtimes MUST execute this on a thread with at least a 16 MiB stack.
#[inline(never)]
#[must_use]
pub fn compile_custom_card(
    input: &CustomCardCompileInput,
    vocabulary: &CreatureTypeVocabulary,
) -> CustomCardCompiled {
    let rules_sha256 = compute_rules_sha256(input);
    let mut diagnostics = Vec::new();

    let expected_faces = match input.layout.as_str() {
        "normal" | "planeswalker" | "saga" | "class" | "case" | "mutate" | "prototype"
        | "leveler" | "station" | "token" | "emblem" | "meld" | "dungeon" | "plane"
        | "phenomenon" | "scheme" | "conspiracy" => 1,
        "transform" | "modal_dfc" | "adventure" | "omen" | "prepare" | "split" | "room"
        | "aftermath" | "flip" => 2,
        other => {
            diagnostics.push(CompileDiagnostic {
                severity: DiagnosticSeverity::Error,
                stage: DiagnosticStage::Metadata,
                face_index: None,
                code: "unsupported-layout".to_owned(),
                message: format!("Unsupported layout '{other}'."),
                clause_text: None,
            });
            return CustomCardCompiled {
                report: CustomCardCompileReport {
                    rules_sha256,
                    compiler_revision: SUPPORT_COMPILER_REVISION.to_owned(),
                    stage1_parsed: false,
                    stage2_playable: false,
                    diagnostics,
                    ast_reading: Vec::new(),
                    color_identity: Vec::new(),
                    mana_value: 0,
                },
                program: None,
            };
        }
    };

    if input.faces.len() != expected_faces {
        diagnostics.push(CompileDiagnostic {
            severity: DiagnosticSeverity::Error,
            stage: DiagnosticStage::Metadata,
            face_index: None,
            code: "layout-face-count-mismatch".to_owned(),
            message: format!(
                "Layout '{}' requires {} face(s), got {}.",
                input.layout,
                expected_faces,
                input.faces.len()
            ),
            clause_text: None,
        });
        return CustomCardCompiled {
            report: CustomCardCompileReport {
                rules_sha256,
                compiler_revision: SUPPORT_COMPILER_REVISION.to_owned(),
                stage1_parsed: false,
                stage2_playable: false,
                diagnostics,
                ast_reading: Vec::new(),
                color_identity: Vec::new(),
                mana_value: 0,
            },
            program: None,
        };
    }

    // Layer 1: Extend CreatureTypeVocabulary with any valid custom creature types from the set plugin.
    let extended_vocab = input
        .set_plugin
        .as_ref()
        .and_then(|plugin| extend_vocabulary_with_plugin(vocabulary, plugin, &mut diagnostics));
    let effective_vocab: &CreatureTypeVocabulary = extended_vocab.as_ref().unwrap_or(vocabulary);

    // Layer 1++ + Layer 2 + Layer 3: Expand predefined set tokens, keyword macros (standalone
    // and inline), and structured engine hooks on each face's oracle text before Stage 1 AST
    // parse and Stage 2 lowering.
    // Order: keyword macros first (so a macro expansion can itself create a predefined set token),
    // then predefined custom tokens, then Layer 3 engine hooks.
    let mut hook_ast_readings: Vec<AstReadingItem> = Vec::new();
    let effective_faces: Vec<CustomCardFaceRules> = match input.set_plugin.as_ref().filter(|p| {
        !p.custom_tokens.is_empty() || !p.keyword_macros.is_empty() || !p.engine_hooks.is_empty()
    }) {
        Some(plugin) => input
            .faces
            .iter()
            .enumerate()
            .map(|(idx, face)| {
                let mut cloned = face.clone();
                if !plugin.keyword_macros.is_empty() {
                    cloned.oracle_text = expand_keyword_macros(
                        &cloned.oracle_text,
                        &plugin.keyword_macros,
                        idx,
                        &mut diagnostics,
                    );
                }
                if !plugin.custom_tokens.is_empty() {
                    cloned.oracle_text = expand_custom_tokens_with_mode(
                        &cloned.oracle_text,
                        &plugin.custom_tokens,
                        idx,
                        &mut diagnostics,
                        true,
                    );
                }
                if !plugin.engine_hooks.is_empty() {
                    let is_instant_or_sorcery = split_type_line_separator(&cloned.type_line)
                        .0
                        .split_whitespace()
                        .any(|w| matches!(w, "Instant" | "Sorcery"));
                    cloned.oracle_text = apply_engine_hooks(
                        &cloned.oracle_text,
                        &plugin.engine_hooks,
                        idx,
                        is_instant_or_sorcery,
                        &mut diagnostics,
                        &mut hook_ast_readings,
                    );
                }
                cloned
            })
            .collect(),
        None => input.faces.clone(),
    };

    let mut metadata_valid = true;
    for (idx, face) in effective_faces.iter().enumerate() {
        if EnglishCardName::new(face.name.clone()).is_err() {
            metadata_valid = false;
            diagnostics.push(CompileDiagnostic {
                severity: DiagnosticSeverity::Error,
                stage: DiagnosticStage::Metadata,
                face_index: Some(idx),
                code: "invalid-card-name".to_owned(),
                message: "Card name must be a non-empty trimmed English card name without control characters.".to_owned(),
                clause_text: Some(face.name.clone()),
            });
        }
        validate_face_type_line(
            idx,
            face,
            effective_vocab,
            input.set_plugin.as_ref(),
            &mut diagnostics,
            &mut metadata_valid,
        );
    }

    let full_name = if effective_faces.len() == 2 {
        format!("{} // {}", effective_faces[0].name, effective_faces[1].name)
    } else {
        effective_faces[0].name.clone()
    };
    let engine_layout = normalize_engine_layout(&input.layout);
    // Derive color identity from original faces so mana symbols on Layer 3 hook lines
    // (e.g. `Spice {R}` on a `{W}` card) are preserved.
    let color_identity = derive_color_identity(&input.faces);
    let mana_value = parse_mana_value(effective_faces[0].mana_cost.as_deref());

    // Stage 1: strict oracle_compiler AST parse.
    let oracle_vocab = OracleVocabulary::from_creature_members(effective_vocab.members());
    let face_inputs: Vec<FaceInput<'_>> = effective_faces
        .iter()
        .map(|f| FaceInput {
            name: &f.name,
            type_line: &f.type_line,
            oracle_text: &f.oracle_text,
        })
        .collect();
    let card_input = CardInput {
        oracle_id: "00000000-0000-4000-8000-000000000000",
        name: &full_name,
        layout: engine_layout,
        faces: face_inputs,
    };
    let ast = compile_card_v2(&card_input, &oracle_vocab);
    let mut ast_reading = extract_ast_reading(&ast);
    ast_reading.extend(hook_ast_readings);
    let stage1_parsed = metadata_valid && ast.strictly_compiled;
    for (face_idx, face_ast) in ast.faces.iter().enumerate() {
        for err in &face_ast.errors {
            let msg: String = format!("Could not parse clause ({}): {}", err.message, err.text)
                .chars()
                .take(512)
                .collect();
            let clause: String = err.text.chars().take(1024).collect();
            diagnostics.push(CompileDiagnostic {
                severity: DiagnosticSeverity::Warning,
                stage: DiagnosticStage::Stage1,
                face_index: Some(face_idx),
                code: format!("ast-{:?}", err.stage).to_ascii_lowercase(),
                message: msg,
                clause_text: Some(clause),
            });
        }
    }

    if !metadata_valid {
        return CustomCardCompiled {
            report: CustomCardCompileReport {
                rules_sha256,
                compiler_revision: SUPPORT_COMPILER_REVISION.to_owned(),
                stage1_parsed: false,
                stage2_playable: false,
                diagnostics,
                ast_reading,
                color_identity,
                mana_value,
            },
            program: None,
        };
    }

    // Build synthetic single-card Inventory with loyalties, defenses (including single-faced
    // Battles), and back color indicator so Profile::Current lowering has full face metadata.
    let synthetic_oracle = "00000000-0000-4000-8000-000000000001".to_owned();
    let catalog_faces: Vec<CatalogFace> = effective_faces
        .iter()
        .map(|f| CatalogFace {
            name: f.name.clone(),
            type_line: Some(sanitize_custom_type_line_for_lowering(
                &f.type_line,
                effective_vocab,
                input.set_plugin.as_ref(),
            )),
            oracle_text: Some(f.oracle_text.clone()),
            mana_cost: Some(f.mana_cost.clone().unwrap_or_default()),
            power: f.power.clone(),
            toughness: f.toughness.clone(),
            color_indicator: f.color_indicator.clone().filter(|v| !v.is_empty()),
        })
        .collect();
    let card = InventoryCard {
        scryfall_id: synthetic_oracle.clone(),
        oracle_id: Some(synthetic_oracle),
        name: full_name,
        layout: engine_layout.to_owned(),
        faces: catalog_faces,
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: false,
        program_evidence: "custom-card-open-play",
    };
    let loyalties: Vec<Option<String>> =
        effective_faces.iter().map(|f| f.loyalty.clone()).collect();
    let defenses: Vec<Option<String>> = effective_faces.iter().map(|f| f.defense.clone()).collect();
    let back_indicator = effective_faces
        .get(1)
        .and_then(|f| f.color_indicator.clone())
        .filter(|v| !v.is_empty());
    let inventory = Inventory::single_custom(
        card,
        loyalties,
        defenses,
        back_indicator,
        color_identity.clone(),
    );

    let mut nonland_names = None;
    let lowered = compile_current_card_program(
        &inventory.cards[0],
        &inventory,
        effective_vocab,
        &mut nonland_names,
    );

    let (stage2_playable, program) = match lowered {
        Ok(mut prog) => {
            // Preserve basic land subtypes from a custom Planeswalker's printed type line
            // (e.g. `Planeswalker — Plains` with "This permanent is a land in addition to
            // its other types") onto its self-targeting Layer 4 Land type-addition static
            // so it gains the basic land subtype and intrinsic mana ability on the battlefield.
            preserve_custom_planeswalker_land_subtypes(&effective_faces[0].type_line, &mut prog);

            // Apply explicit front-face color indicator if supplied by the author.
            if let Some(front_ind) = effective_faces[0].color_indicator.as_ref()
                && !front_ind.is_empty()
            {
                let set = prog.color_indicator.get_or_insert_with(BTreeSet::new);
                for symbol in front_ind {
                    if let Some(color) = parse_color_symbol(symbol) {
                        set.insert(color);
                    }
                }
                if let Err(err) = prog.validate(effective_vocab) {
                    diagnostics.push(CompileDiagnostic {
                        severity: DiagnosticSeverity::Error,
                        stage: DiagnosticStage::Validation,
                        face_index: Some(0),
                        code: "color-indicator-validation".to_owned(),
                        message: format!("Color indicator validation failed: {err:?}"),
                        clause_text: None,
                    });
                    return CustomCardCompiled {
                        report: CustomCardCompileReport {
                            rules_sha256,
                            compiler_revision: SUPPORT_COMPILER_REVISION.to_owned(),
                            stage1_parsed,
                            stage2_playable: false,
                            diagnostics,
                            ast_reading,
                            color_identity,
                            mana_value,
                        },
                        program: None,
                    };
                }
            }
            (true, Some(prog))
        }
        Err(reason) => {
            diagnostics.push(CompileDiagnostic {
                severity: DiagnosticSeverity::Warning,
                stage: DiagnosticStage::Stage2,
                face_index: None,
                code: reason.clone(),
                message: humanize_stage2_blocker(&reason),
                clause_text: None,
            });
            (false, None)
        }
    };

    CustomCardCompiled {
        report: CustomCardCompileReport {
            rules_sha256,
            compiler_revision: SUPPORT_COMPILER_REVISION.to_owned(),
            stage1_parsed,
            stage2_playable,
            diagnostics,
            ast_reading,
            color_identity,
            mana_value,
        },
        program,
    }
}

fn split_type_line_separator(type_line: &str) -> (&str, Option<&str>) {
    // 1. Unicode dashes / minus sign (em-dash, en-dash, figure dash, horizontal bar, minus).
    if let Some((idx, ch)) = type_line.char_indices().find(|&(_, c)| {
        matches!(
            c,
            '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2015}' | '\u{2212}'
        )
    }) {
        let left = type_line[..idx].trim();
        let right = type_line[idx + ch.len_utf8()..].trim();
        return (left, Some(right));
    }

    // 2. Repeated ASCII hyphens (`--`, `---`).
    if let Some(idx) = type_line.find("--") {
        let left = type_line[..idx].trim();
        let rest = type_line[idx..].trim_start_matches('-').trim();
        return (left, Some(rest));
    }

    // 3. Single ASCII hyphen with at least one adjacent whitespace character.
    for (idx, _) in type_line.match_indices('-') {
        let before_ws = type_line[..idx]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
        let after_ws = type_line[idx + 1..]
            .chars()
            .next()
            .is_some_and(char::is_whitespace);
        if before_ws || after_ws {
            return (type_line[..idx].trim(), Some(type_line[idx + 1..].trim()));
        }
    }

    // 4. Tight single hyphen immediately after a known card type word (e.g. `Creature-Drake`),
    // without splitting hyphenated subtypes like `Assembly-Worker`.
    if let Some(idx) = type_line.find('-') {
        let before = type_line[..idx].trim();
        let last_word = before.split_whitespace().next_back().unwrap_or("");
        if matches!(
            last_word,
            "Creature"
                | "Artifact"
                | "Enchantment"
                | "Land"
                | "Planeswalker"
                | "Instant"
                | "Sorcery"
                | "Battle"
                | "Kindred"
                | "Tribal"
        ) {
            return (before, Some(type_line[idx + 1..].trim()));
        }
    }

    (type_line, None)
}

fn validate_face_type_line(
    face_index: usize,
    face: &CustomCardFaceRules,
    vocabulary: &CreatureTypeVocabulary,
    plugin: Option<&SetRulesPlugin>,
    diagnostics: &mut Vec<CompileDiagnostic>,
    metadata_valid: &mut bool,
) {
    let type_line = face.type_line.trim();
    if type_line.is_empty() {
        *metadata_valid = false;
        diagnostics.push(CompileDiagnostic {
            severity: DiagnosticSeverity::Error,
            stage: DiagnosticStage::Metadata,
            face_index: Some(face_index),
            code: "empty-type-line".to_owned(),
            message: "Type line cannot be empty.".to_owned(),
            clause_text: None,
        });
        return;
    }

    let (left, right_opt) = split_type_line_separator(type_line);

    let mut has_creature = false;
    let mut has_artifact = false;
    let mut has_enchantment = false;
    let mut has_planeswalker = false;
    let mut has_instant_or_sorcery = false;
    let mut has_land = false;
    let mut has_battle = false;
    let mut has_kindred = false;
    let mut has_stickers = false;

    for word in left.split_whitespace() {
        match word {
            "Basic" | "Legendary" | "Snow" | "World" | "Ongoing" => {}
            "Creature" => has_creature = true,
            "Artifact" => has_artifact = true,
            "Enchantment" => has_enchantment = true,
            "Planeswalker" => has_planeswalker = true,
            "Instant" | "Sorcery" => has_instant_or_sorcery = true,
            "Land" => has_land = true,
            "Battle" => has_battle = true,
            "Kindred" | "Tribal" => has_kindred = true,
            "Stickers" => has_stickers = true,
            other => {
                *metadata_valid = false;
                diagnostics.push(CompileDiagnostic {
                    severity: DiagnosticSeverity::Error,
                    stage: DiagnosticStage::Metadata,
                    face_index: Some(face_index),
                    code: "unknown-card-type".to_owned(),
                    message: format!("Unknown card type or supertype '{other}'."),
                    clause_text: Some(type_line.to_owned()),
                });
            }
        }
    }

    if !has_creature
        && !has_artifact
        && !has_enchantment
        && !has_planeswalker
        && !has_instant_or_sorcery
        && !has_land
        && !has_battle
        && !has_stickers
    {
        *metadata_valid = false;
        diagnostics.push(CompileDiagnostic {
            severity: DiagnosticSeverity::Error,
            stage: DiagnosticStage::Metadata,
            face_index: Some(face_index),
            code: "missing-card-type".to_owned(),
            message: "Type line must include at least one valid Magic card type.".to_owned(),
            clause_text: Some(type_line.to_owned()),
        });
    }

    if let Some(subtypes_str) = right_opt {
        for sub in subtypes_str.split_whitespace() {
            let valid_creature =
                (has_creature || has_kindred) && vocabulary.resolve_label(sub).is_some();
            let valid_artifact = has_artifact && ArtifactSubtype::from_wire_label(sub).is_some();
            let valid_enchantment = has_enchantment
                && (sub == "Aura" || EnchantmentSubtype::from_wire_label(sub).is_some());
            let valid_planeswalker = has_planeswalker
                && (PlaneswalkerSubtype::from_label(sub).is_some()
                    || is_valid_custom_planeswalker_subtype(sub));
            let valid_spell =
                has_instant_or_sorcery && SpellSubtype::from_wire_label(sub).is_some();
            let valid_land = has_land
                && matches!(
                    sub,
                    "Plains"
                        | "Island"
                        | "Swamp"
                        | "Mountain"
                        | "Forest"
                        | "Cave"
                        | "Desert"
                        | "Gate"
                        | "Lair"
                        | "Locus"
                        | "Mine"
                        | "Planet"
                        | "Power-Plant"
                        | "Sphere"
                        | "Tower"
                        | "Town"
                        | "Urza's"
                );
            let valid_battle = has_battle && sub == "Siege";
            let valid_plugin_custom_subtype = (has_artifact
                || has_enchantment
                || has_instant_or_sorcery
                || has_land
                || has_battle)
                && plugin.is_some_and(|p| {
                    p.custom_subtypes
                        .iter()
                        .take(MAX_SET_PLUGIN_CUSTOM_SUBTYPES)
                        .any(|s| {
                            let trimmed = s.trim();
                            !trimmed.is_empty() && trimmed.eq_ignore_ascii_case(sub)
                        })
                });

            if !(valid_creature
                || valid_artifact
                || valid_enchantment
                || valid_planeswalker
                || valid_spell
                || valid_land
                || valid_battle
                || valid_plugin_custom_subtype)
            {
                diagnostics.push(CompileDiagnostic {
                    severity: DiagnosticSeverity::Warning,
                    stage: DiagnosticStage::Metadata,
                    face_index: Some(face_index),
                    code: "unsupported-subtype".to_owned(),
                    message: format!(
                        "Subtype '{sub}' is not in Spellwake's supported subtype vocabulary for this card type."
                    ),
                    clause_text: Some(type_line.to_owned()),
                });
            }
        }
    }
}

/// Returns true for a well-formed custom Planeswalker character subtype (e.g. `Mazirek`, `Vader`).
fn is_valid_custom_planeswalker_subtype(sub: &str) -> bool {
    let mut chars = sub.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_uppercase()
        && sub.chars().count() <= 32
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '\'' | '\u{2019}'))
}

/// Returns true for a well-formed custom subtype label (creature or non-creature)
/// suitable for Layer 1 Set Rules Engine Plugin auto-detection.
pub fn is_valid_custom_subtype_label(sub: &str) -> bool {
    let trimmed = sub.trim();
    let unquoted = trimmed.trim_matches('"');
    let mut chars = unquoted.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_uppercase()
        && trimmed.chars().count() <= 32
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '\'' | '\u{2019}'))
}

/// Deterministically detect well-formed custom subtypes printed on a card's type line(s)
/// that are not in Spellwake's built-in vocabulary or the optional `existing` plugin.
///
/// - Unknown subtypes on `Creature` / `Kindred` / `Tribal` faces are proposed under
///   `creature_types` (Layer 1 vocabulary extension).
/// - Unknown subtypes on non-creature faces (`Instant`, `Sorcery`, `Artifact`, `Enchantment`,
///   `Land`, `Battle`) are proposed under `custom_subtypes`.
#[must_use]
pub fn detect_missing_plugin_subtypes(
    faces: &[CustomCardFaceRules],
    vocabulary: &CreatureTypeVocabulary,
    existing: Option<&SetRulesPlugin>,
) -> SetRulesPlugin {
    let mut out = SetRulesPlugin::default();
    let existing_creatures: BTreeSet<String> = existing
        .map(|p| {
            p.creature_types
                .iter()
                .map(|s| s.trim().to_ascii_lowercase())
                .collect()
        })
        .unwrap_or_default();
    let existing_customs: BTreeSet<String> = existing
        .map(|p| {
            p.custom_subtypes
                .iter()
                .map(|s| s.trim().to_ascii_lowercase())
                .collect()
        })
        .unwrap_or_default();
    let mut seen_creatures = BTreeSet::new();
    let mut seen_customs = BTreeSet::new();

    for face in faces {
        let type_line = face.type_line.trim();
        let (left, Some(right)) = split_type_line_separator(type_line) else {
            continue;
        };
        let mut has_creature = false;
        let mut has_artifact = false;
        let mut has_enchantment = false;
        let mut has_planeswalker = false;
        let mut has_instant_or_sorcery = false;
        let mut has_land = false;
        let mut has_battle = false;
        let mut has_kindred = false;
        let mut has_unknown_card_type = false;

        for word in left.split_whitespace() {
            match word {
                "Basic" | "Legendary" | "Snow" | "World" | "Ongoing" => {}
                "Creature" => has_creature = true,
                "Artifact" => has_artifact = true,
                "Enchantment" => has_enchantment = true,
                "Planeswalker" => has_planeswalker = true,
                "Instant" | "Sorcery" => has_instant_or_sorcery = true,
                "Land" => has_land = true,
                "Battle" => has_battle = true,
                "Kindred" | "Tribal" => has_kindred = true,
                _ => has_unknown_card_type = true,
            }
        }
        if has_unknown_card_type
            || !(has_creature
                || has_artifact
                || has_enchantment
                || has_planeswalker
                || has_instant_or_sorcery
                || has_land
                || has_battle)
        {
            continue;
        }

        for sub in right.split_whitespace() {
            let valid_creature =
                (has_creature || has_kindred) && vocabulary.resolve_label(sub).is_some();
            let valid_artifact = has_artifact && ArtifactSubtype::from_wire_label(sub).is_some();
            let valid_enchantment = has_enchantment
                && (sub == "Aura" || EnchantmentSubtype::from_wire_label(sub).is_some());
            let valid_planeswalker = has_planeswalker
                && (PlaneswalkerSubtype::from_label(sub).is_some()
                    || is_valid_custom_planeswalker_subtype(sub));
            let valid_spell =
                has_instant_or_sorcery && SpellSubtype::from_wire_label(sub).is_some();
            let valid_land = has_land
                && matches!(
                    sub,
                    "Plains"
                        | "Island"
                        | "Swamp"
                        | "Mountain"
                        | "Forest"
                        | "Cave"
                        | "Desert"
                        | "Gate"
                        | "Lair"
                        | "Locus"
                        | "Mine"
                        | "Planet"
                        | "Power-Plant"
                        | "Sphere"
                        | "Tower"
                        | "Town"
                        | "Urza's"
                );
            let valid_battle = has_battle && sub == "Siege";

            if valid_creature
                || valid_artifact
                || valid_enchantment
                || valid_planeswalker
                || valid_spell
                || valid_land
                || valid_battle
            {
                continue;
            }
            if !is_valid_custom_subtype_label(sub) {
                continue;
            }
            let key = sub.to_ascii_lowercase();
            let has_non_creature =
                has_artifact || has_enchantment || has_instant_or_sorcery || has_land || has_battle;
            if has_non_creature && existing_customs.contains(&key) {
                continue;
            }
            if has_creature || has_kindred {
                if !existing_creatures.contains(&key)
                    && seen_creatures.insert(key)
                    && out.creature_types.len() < MAX_SET_PLUGIN_CREATURE_TYPES
                {
                    out.creature_types.push(sub.to_owned());
                }
            } else if has_non_creature
                && !existing_customs.contains(&key)
                && seen_customs.insert(key)
                && out.custom_subtypes.len() < MAX_SET_PLUGIN_CUSTOM_SUBTYPES
            {
                out.custom_subtypes.push(sub.to_owned());
            }
        }
    }
    out
}

/// Strip custom (non-canonical) Planeswalker subtypes and plugin-declared non-creature
/// `custom_subtypes` before feeding the synthetic catalog face into strict Stage 2 lowering
/// so custom cards with custom subtypes compile cleanly without relaxing official card validation.
fn sanitize_custom_type_line_for_lowering(
    type_line: &str,
    vocabulary: &CreatureTypeVocabulary,
    plugin: Option<&SetRulesPlugin>,
) -> String {
    let (left, Some(right)) = split_type_line_separator(type_line) else {
        return type_line.to_owned();
    };
    let left_words: Vec<&str> = left.split_whitespace().collect();
    let has_planeswalker = left_words.contains(&"Planeswalker");
    let has_plugin_customs = plugin.is_some_and(|p| !p.custom_subtypes.is_empty());
    if !has_planeswalker && !has_plugin_customs {
        return type_line.to_owned();
    }
    let has_creature = left_words.contains(&"Creature")
        || left_words.contains(&"Kindred")
        || left_words.contains(&"Tribal");
    let has_artifact = left_words.contains(&"Artifact");
    let has_enchantment = left_words.contains(&"Enchantment");
    let has_instant_or_sorcery = left_words.contains(&"Instant") || left_words.contains(&"Sorcery");
    let has_land = left_words.contains(&"Land");
    let has_battle = left_words.contains(&"Battle");

    let mut kept = Vec::new();
    for sub in right.split_whitespace() {
        let is_canonical = (has_planeswalker && PlaneswalkerSubtype::from_label(sub).is_some())
            || (has_creature && vocabulary.resolve_label(sub).is_some())
            || (has_artifact && ArtifactSubtype::from_wire_label(sub).is_some())
            || (has_enchantment
                && (sub == "Aura" || EnchantmentSubtype::from_wire_label(sub).is_some()))
            || (has_instant_or_sorcery && SpellSubtype::from_wire_label(sub).is_some())
            || (has_land
                && matches!(
                    sub,
                    "Plains"
                        | "Island"
                        | "Swamp"
                        | "Mountain"
                        | "Forest"
                        | "Cave"
                        | "Desert"
                        | "Gate"
                        | "Lair"
                        | "Locus"
                        | "Mine"
                        | "Planet"
                        | "Power-Plant"
                        | "Sphere"
                        | "Tower"
                        | "Town"
                        | "Urza's"
                ))
            || (has_battle && sub == "Siege");
        let is_declared_custom =
            (has_artifact || has_enchantment || has_instant_or_sorcery || has_land || has_battle)
                && plugin.is_some_and(|p| {
                    p.custom_subtypes
                        .iter()
                        .take(MAX_SET_PLUGIN_CUSTOM_SUBTYPES)
                        .any(|s| {
                            let trimmed = s.trim();
                            !trimmed.is_empty() && trimmed.eq_ignore_ascii_case(sub)
                        })
                });
        // Keep canonical subtypes; strip custom Planeswalker subtypes and plugin-declared custom subtypes.
        if is_canonical || (!has_planeswalker && !is_declared_custom) {
            kept.push(sub);
        }
    }
    if kept.is_empty() {
        left.trim().to_owned()
    } else {
        format!("{} — {}", left.trim(), kept.join(" "))
    }
}

/// If a custom Planeswalker carries basic land subtypes on its printed type line
/// (e.g. `Planeswalker — Plains`) and has a self-targeting static ability that makes
/// it a Land in addition to its other types, attach those basic land subtypes to that
/// Layer 4 `StaticTypeChange` so CR 305.6 grants the intrinsic mana ability on the battlefield.
fn preserve_custom_planeswalker_land_subtypes(type_line: &str, prog: &mut Program) {
    use spellwake_engine::{
        characteristics::{
            ControllerSelector, StaticContinuousAbility, StaticLandSubtypeOperand, StaticPart,
            StaticTypeChange, SubtypeOperation, TypeOperation,
        },
        land::LandType,
        program::CardType,
    };
    let (left, Some(right)) = split_type_line_separator(type_line) else {
        return;
    };
    let left_words: Vec<&str> = left.split_whitespace().collect();
    if !left_words.contains(&"Planeswalker") || left_words.contains(&"Land") {
        return;
    }
    let mut basic_lands = BTreeSet::new();
    for sub in right.split_whitespace() {
        let lt = match sub {
            "Plains" => Some(LandType::Plains),
            "Island" => Some(LandType::Island),
            "Swamp" => Some(LandType::Swamp),
            "Mountain" => Some(LandType::Mountain),
            "Forest" => Some(LandType::Forest),
            _ => None,
        };
        if let Some(lt) = lt {
            basic_lands.insert(lt);
        }
    }
    if basic_lands.is_empty() {
        return;
    }
    let patch_ability = |ab: &mut StaticContinuousAbility| {
        if let StaticContinuousAbility::Battlefield {
            selector, parts, ..
        } = ab
            && selector.controller == ControllerSelector::SourceItself
        {
            for part in &mut parts.0 {
                if let StaticPart::Type(StaticTypeChange {
                    types: TypeOperation::Add(added),
                    land_subtypes,
                    ..
                }) = part
                    && added.contains(&CardType::Land)
                    && matches!(land_subtypes, SubtypeOperation::Keep)
                {
                    *land_subtypes = SubtypeOperation::Add(StaticLandSubtypeOperand::Literal(
                        basic_lands.clone(),
                    ));
                }
            }
        }
    };
    if let Some(ab) = prog.continuous.as_mut() {
        patch_ability(ab);
    }
    for ab in &mut prog.additional_battlefield_abilities {
        patch_ability(ab);
    }
}

fn extract_ast_reading(ast: &CompiledCardV2) -> Vec<AstReadingItem> {
    let mut items = Vec::new();
    for (face_index, face) in ast.faces.iter().enumerate() {
        extract_face_ast_reading(face_index, face, &mut items);
    }
    items
}

fn extract_face_ast_reading(
    face_index: usize,
    face: &CompiledFaceV2,
    out: &mut Vec<AstReadingItem>,
) {
    for kw in &face.keywords {
        let name = format!("{:?}", kw.kind);
        let summary = match &kw.param {
            Some(param) => format!("{name} {}", truncate_debug(param, 64)),
            None => name.clone(),
        };
        out.push(AstReadingItem {
            face_index,
            kind: AstReadingKind::Keyword,
            label: name,
            summary,
        });
    }
    for ab in &face.abilities {
        match ab {
            V2Ability::Triggered { trigger, body } => {
                out.push(AstReadingItem {
                    face_index,
                    kind: AstReadingKind::Triggered,
                    label: "Triggered".to_owned(),
                    summary: format!("{:?} -> {} step(s)", trigger.events, body.len()),
                });
            }
            V2Ability::Activated { cost, body, .. } => {
                out.push(AstReadingItem {
                    face_index,
                    kind: AstReadingKind::Activated,
                    label: "Activated".to_owned(),
                    summary: format!("{} cost atom(s) -> {} step(s)", cost.len(), body.len()),
                });
            }
            V2Ability::Loyalty { delta, body } => {
                let d = match delta {
                    LoyaltyDelta::Fixed(n) if *n > 0 => format!("+{n}"),
                    LoyaltyDelta::Fixed(n) => format!("{n}"),
                    LoyaltyDelta::MinusX => "-X".to_owned(),
                };
                out.push(AstReadingItem {
                    face_index,
                    kind: AstReadingKind::Loyalty,
                    label: format!("Loyalty {d}"),
                    summary: format!("{d}: {} step(s)", body.len()),
                });
            }
            V2Ability::SagaChapter { chapters, body } => {
                let chs = chapters
                    .iter()
                    .map(u8::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                out.push(AstReadingItem {
                    face_index,
                    kind: AstReadingKind::SagaChapter,
                    label: format!("Chapter {chs}"),
                    summary: format!("{} step(s)", body.len()),
                });
            }
            V2Ability::TableRow { min, max, .. } => {
                let label = match max {
                    Some(hi) => format!("Row {min}-{hi}"),
                    None => format!("Threshold {min}+"),
                };
                out.push(AstReadingItem {
                    face_index,
                    kind: AstReadingKind::ClassLevel,
                    label: label.clone(),
                    summary: label,
                });
            }
            V2Ability::StickerRow { ticket_cost, .. } => {
                out.push(AstReadingItem {
                    face_index,
                    kind: AstReadingKind::Static,
                    label: format!("Sticker ({ticket_cost} TK)"),
                    summary: format!("Sticker row ({ticket_cost} TK)"),
                });
            }
            V2Ability::CaseSolveCondition(_) => {
                out.push(AstReadingItem {
                    face_index,
                    kind: AstReadingKind::Static,
                    label: "To Solve".to_owned(),
                    summary: "Case solve condition".to_owned(),
                });
            }
            V2Ability::CaseSolved(_) => {
                out.push(AstReadingItem {
                    face_index,
                    kind: AstReadingKind::Static,
                    label: "Solved".to_owned(),
                    summary: "Case solved abilities".to_owned(),
                });
            }
            V2Ability::InfinityHarnessed(_) => {
                out.push(AstReadingItem {
                    face_index,
                    kind: AstReadingKind::Static,
                    label: "Infinity Harnessed".to_owned(),
                    summary: "Harnessed abilities".to_owned(),
                });
            }
            V2Ability::DungeonRoom { name, body, .. } => {
                out.push(AstReadingItem {
                    face_index,
                    kind: AstReadingKind::Triggered,
                    label: format!("Dungeon Room: {name}"),
                    summary: format!("{} instruction(s)", body.len()),
                });
            }
            V2Ability::AugmentTriggerHeader(_) => {
                out.push(AstReadingItem {
                    face_index,
                    kind: AstReadingKind::Triggered,
                    label: "Augment Trigger Header".to_owned(),
                    summary: "Combines with host".to_owned(),
                });
            }
            V2Ability::AugmentActivatedHeader(_) => {
                out.push(AstReadingItem {
                    face_index,
                    kind: AstReadingKind::Activated,
                    label: "Augment Activated Header".to_owned(),
                    summary: "Combines with host".to_owned(),
                });
            }
        }
    }
    if !face.spell_effects.is_empty() {
        out.push(AstReadingItem {
            face_index,
            kind: AstReadingKind::SpellEffect,
            label: "Spell Effect".to_owned(),
            summary: format!("{} instruction(s)", face.spell_effects.len()),
        });
    }
    for st in &face.statics {
        out.push(AstReadingItem {
            face_index,
            kind: AstReadingKind::Static,
            label: "Static".to_owned(),
            summary: truncate_debug(st, 96),
        });
    }
    for rp in &face.replacements {
        out.push(AstReadingItem {
            face_index,
            kind: AstReadingKind::Replacement,
            label: "Replacement".to_owned(),
            summary: truncate_debug(rp, 96),
        });
    }
}

fn truncate_debug<T: std::fmt::Debug>(value: &T, max_len: usize) -> String {
    let raw = format!("{value:?}");
    let head = raw.split(['{', '(']).next().unwrap_or(&raw).trim();
    if head.len() <= max_len {
        head.to_owned()
    } else {
        head.chars().take(max_len).collect()
    }
}

fn parse_color_symbol(symbol: &str) -> Option<Color> {
    match symbol {
        "W" => Some(Color::White),
        "U" => Some(Color::Blue),
        "B" => Some(Color::Black),
        "R" => Some(Color::Red),
        "G" => Some(Color::Green),
        _ => None,
    }
}

fn derive_color_identity(faces: &[CustomCardFaceRules]) -> Vec<String> {
    let mut present: BTreeSet<&'static str> = BTreeSet::new();
    for face in faces {
        if let Some(cost) = face.mana_cost.as_deref() {
            collect_mana_colors(cost, &mut present);
        }
        collect_mana_colors(&face.oracle_text, &mut present);
        if let Some(indicator) = face.color_indicator.as_ref() {
            for c in indicator {
                match c.as_str() {
                    "W" => {
                        present.insert("W");
                    }
                    "U" => {
                        present.insert("U");
                    }
                    "B" => {
                        present.insert("B");
                    }
                    "R" => {
                        present.insert("R");
                    }
                    "G" => {
                        present.insert("G");
                    }
                    _ => {}
                }
            }
        }
    }
    ["W", "U", "B", "R", "G"]
        .into_iter()
        .filter(|c| present.contains(c))
        .map(str::to_owned)
        .collect()
}

fn collect_mana_colors(text: &str, out: &mut BTreeSet<&'static str>) {
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '{' {
            let mut token = String::new();
            for inner in chars.by_ref() {
                if inner == '}' {
                    break;
                }
                token.push(inner);
            }
            for part in token.split('/') {
                match part.trim() {
                    "W" => {
                        out.insert("W");
                    }
                    "U" => {
                        out.insert("U");
                    }
                    "B" => {
                        out.insert("B");
                    }
                    "R" => {
                        out.insert("R");
                    }
                    "G" => {
                        out.insert("G");
                    }
                    _ => {}
                }
            }
        }
    }
}

fn parse_mana_value(mana_cost: Option<&str>) -> u32 {
    let Some(cost) = mana_cost else {
        return 0;
    };
    let mut total = 0_u32;
    let mut chars = cost.chars();
    while let Some(ch) = chars.next() {
        if ch == '{' {
            let mut token = String::new();
            for inner in chars.by_ref() {
                if inner == '}' {
                    break;
                }
                token.push(inner);
            }
            let t = token.trim();
            if t.is_empty() || t == "X" || t == "Y" || t == "Z" {
                continue;
            }
            if let Ok(n) = t.parse::<u32>() {
                total = total.saturating_add(n);
            } else if t.starts_with("2/") {
                total = total.saturating_add(2);
            } else {
                total = total.saturating_add(1);
            }
        }
    }
    total
}

fn humanize_stage2_blocker(code: &str) -> String {
    match code {
        "invalid-english-name" => "Card name contains unsupported characters.".to_owned(),
        other if other.starts_with("validation:") => {
            format!("Engine validation rejected the compiled program ({other}).")
        }
        other => format!(
            "Parsed rules text could not yet be lowered to a playable Spellwake engine program ({other})."
        ),
    }
}

/// Layer 1: Merge valid custom creature subtypes from a [`SetRulesPlugin`] into the
/// base [`CreatureTypeVocabulary`], returning `None` if no new valid members were added.
fn extend_vocabulary_with_plugin(
    base: &CreatureTypeVocabulary,
    plugin: &SetRulesPlugin,
    diagnostics: &mut Vec<CompileDiagnostic>,
) -> Option<CreatureTypeVocabulary> {
    if plugin.creature_types.is_empty() {
        return None;
    }

    let mut merged: BTreeSet<String> = base.members().iter().cloned().collect();
    let mut added = 0usize;

    for raw in plugin
        .creature_types
        .iter()
        .take(MAX_SET_PLUGIN_CREATURE_TYPES)
    {
        let label = raw.trim();
        if label.is_empty()
            || label.chars().count() > 48
            || label.chars().any(char::is_control)
            || label.split_whitespace().count() != 1
        {
            let truncated: String = raw.chars().take(128).collect();
            diagnostics.push(CompileDiagnostic {
                severity: DiagnosticSeverity::Warning,
                stage: DiagnosticStage::Metadata,
                face_index: None,
                code: "set-plugin-invalid-creature-type".to_owned(),
                message: format!(
                    "Ignored invalid custom creature type '{truncated}' in set rules plugin."
                ),
                clause_text: Some(truncated),
            });
            continue;
        }
        if merged.insert(label.to_owned()) {
            added += 1;
        }
    }

    if plugin.creature_types.len() > MAX_SET_PLUGIN_CREATURE_TYPES {
        diagnostics.push(CompileDiagnostic {
            severity: DiagnosticSeverity::Warning,
            stage: DiagnosticStage::Metadata,
            face_index: None,
            code: "set-plugin-creature-type-limit".to_owned(),
            message: format!(
                "Set rules plugin exceeds {MAX_SET_PLUGIN_CREATURE_TYPES} custom creature types; extra entries were ignored."
            ),
            clause_text: None,
        });
    }

    if added == 0 {
        return None;
    }

    let members: Vec<String> = merged.into_iter().collect();
    match CreatureTypeVocabulary::new(
        format!("{}+set-plugin", base.rules_revision()),
        *base.rules_sha256(),
        members,
    ) {
        Ok(extended) => Some(extended),
        Err(err) => {
            diagnostics.push(CompileDiagnostic {
                severity: DiagnosticSeverity::Warning,
                stage: DiagnosticStage::Metadata,
                face_index: None,
                code: "set-plugin-vocabulary-error".to_owned(),
                message: format!("Could not build extended creature vocabulary: {err}."),
                clause_text: None,
            });
            None
        }
    }
}

/// Strip trailing balanced parenthetical reminder text from a single Oracle clause line.
fn strip_trailing_reminder_text(line: &str) -> &str {
    let trimmed = line.trim();
    if !trimmed.ends_with(')') {
        return trimmed;
    }
    let mut depth = 0usize;
    let mut open_idx = None;
    for (idx, ch) in trimmed.char_indices().rev() {
        match ch {
            ')' => depth += 1,
            '(' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    open_idx = Some(idx);
                    break;
                }
            }
            _ => {}
        }
    }
    match open_idx {
        Some(idx) if idx > 0 => trimmed[..idx].trim_end(),
        _ => trimmed,
    }
}

/// Layer 2: Desugar set-defined custom keyword lines into standard Oracle text before
/// Stage 1 AST parsing and Stage 2 lowering.
fn expand_keyword_macros(
    oracle_text: &str,
    macros: &[KeywordMacroRule],
    face_index: usize,
    diagnostics: &mut Vec<CompileDiagnostic>,
) -> String {
    if macros.is_empty() || oracle_text.is_empty() {
        return oracle_text.to_owned();
    }

    if macros.len() > MAX_SET_PLUGIN_KEYWORD_MACROS {
        diagnostics.push(CompileDiagnostic {
            severity: DiagnosticSeverity::Warning,
            stage: DiagnosticStage::Stage1,
            face_index: Some(face_index),
            code: "set-plugin-keyword-macro-limit".to_owned(),
            message: format!(
                "Set rules plugin exceeds {MAX_SET_PLUGIN_KEYWORD_MACROS} keyword macros; extra entries were ignored."
            ),
            clause_text: None,
        });
    }

    let mut active_macros: Vec<&KeywordMacroRule> = macros
        .iter()
        .take(MAX_SET_PLUGIN_KEYWORD_MACROS)
        .filter(|rule| !rule.keyword.trim().is_empty() && !rule.expansion.trim().is_empty())
        .collect();
    // Match longest keywords first so multi-word keywords are not shadowed by shorter prefixes.
    active_macros.sort_by_key(|a| std::cmp::Reverse(a.keyword.trim().len()));
    if active_macros.is_empty() {
        return oracle_text.to_owned();
    }

    let line_macros: Vec<&KeywordMacroRule> = active_macros
        .iter()
        .copied()
        .filter(|rule| !rule.inline)
        .collect();
    let inline_macros: Vec<&KeywordMacroRule> = active_macros
        .iter()
        .copied()
        .filter(|rule| rule.inline && rule.keyword.trim().encode_utf16().count() >= 3)
        .collect();

    let mut out_lines = Vec::new();
    for raw_line in oracle_text.lines() {
        let bare = strip_trailing_reminder_text(raw_line);
        let mut replaced: Option<(String, &str)> = None;

        for rule in &line_macros {
            let kw = rule.keyword.trim();
            let has_param = rule
                .parameter
                .as_deref()
                .is_some_and(|p| !p.trim().is_empty());

            if !has_param {
                if bare.eq_ignore_ascii_case(kw) {
                    replaced = Some((rule.expansion.trim().to_owned(), kw));
                    break;
                }
            } else if bare.len() > kw.len()
                && bare
                    .get(..kw.len())
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case(kw))
            {
                let rest = &bare[kw.len()..];
                let first_sep = rest.chars().next();
                if matches!(first_sep, Some(c) if c.is_whitespace() || c == '\u{2014}' || c == '-')
                {
                    let arg = rest
                        .trim_start_matches(|c: char| {
                            c.is_whitespace() || c == '\u{2014}' || c == '-'
                        })
                        .trim();
                    if !arg.is_empty() {
                        let expanded = rule.expansion.trim().replace("{param}", arg);
                        replaced = Some((expanded, kw));
                        break;
                    }
                }
            }
        }

        let mut working = if let Some((expanded, kw)) = replaced {
            diagnostics.push(CompileDiagnostic {
                severity: DiagnosticSeverity::Info,
                stage: DiagnosticStage::Stage1,
                face_index: Some(face_index),
                code: "set-plugin-keyword-macro".to_owned(),
                message: format!("Expanded set keyword '{kw}' via Rules Engine Plugin."),
                clause_text: Some(raw_line.trim().to_owned()),
            });
            expanded
        } else {
            raw_line.to_owned()
        };

        if !inline_macros.is_empty() {
            working = expand_inline_macros_on_line(
                &working,
                &inline_macros,
                face_index,
                raw_line.trim(),
                diagnostics,
            );
        }

        out_lines.push(working);
    }

    out_lines.join("\n")
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '\''
}

fn adjust_inline_capitalization(expansion: &str, at_sentence_start: bool) -> String {
    let mut chars = expansion.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    if at_sentence_start {
        if first.is_ascii_lowercase() {
            let mut out = String::with_capacity(expansion.len());
            out.push(first.to_ascii_uppercase());
            out.push_str(chars.as_str());
            return out;
        }
        return expansion.to_owned();
    }
    let second = chars.clone().next();
    if first.is_ascii_uppercase() && second.is_some_and(|c| c.is_ascii_lowercase()) {
        let mut out = String::with_capacity(expansion.len());
        out.push(first.to_ascii_lowercase());
        out.push_str(chars.as_str());
        return out;
    }
    expansion.to_owned()
}

fn is_at_sentence_start(prefix: &str) -> bool {
    let trimmed = prefix.trim_end();
    if trimmed.is_empty() {
        return true;
    }
    matches!(
        trimmed.chars().last(),
        Some('.' | ':' | '!' | '?' | '\u{2014}' | '\u{2022}' | '"' | '\u{201C}')
    )
}

fn capture_inline_param(rest: &str) -> Option<(&str, usize)> {
    let leading_ws = rest.len() - rest.trim_start().len();
    if leading_ws == 0 {
        return None;
    }
    let after_ws = &rest[leading_ws..];
    if after_ws.is_empty() {
        return None;
    }
    if after_ws.starts_with('{') {
        // Capture contiguous `{...}` mana symbols (e.g. `{2}{R}`, `{X}`).
        let mut end = 0usize;
        while after_ws[end..].starts_with('{') {
            let close = after_ws[end..].find('}')?;
            end += close + 1;
        }
        if end > 0 {
            return Some((&after_ws[..end], leading_ws + end));
        }
        return None;
    }
    // Capture a single number or word token (e.g. `2`, `X`, `+1/+1`).
    let mut end = 0usize;
    for (idx, ch) in after_ws.char_indices() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '/') {
            end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    Some((&after_ws[..end], leading_ws + end))
}

fn expand_inline_macros_on_line(
    line: &str,
    inline_macros: &[&KeywordMacroRule],
    face_index: usize,
    raw_clause: &str,
    diagnostics: &mut Vec<CompileDiagnostic>,
) -> String {
    const MAX_INLINE_REPLACEMENTS_PER_LINE: usize = 16;
    let mut current = line.to_owned();
    let mut total_replacements = 0usize;

    for rule in inline_macros {
        if total_replacements >= MAX_INLINE_REPLACEMENTS_PER_LINE {
            break;
        }
        let kw = rule.keyword.trim();
        let has_param = rule
            .parameter
            .as_deref()
            .is_some_and(|p| !p.trim().is_empty());

        let mut out = String::with_capacity(current.len());
        let mut cursor = 0usize;
        let mut paren_depth = 0usize;
        let mut matched_this_rule = false;

        while cursor < current.len() {
            let ch = current[cursor..].chars().next().unwrap_or('\0');
            if ch == '(' {
                paren_depth += 1;
                out.push(ch);
                cursor += ch.len_utf8();
                continue;
            }
            if ch == ')' {
                paren_depth = paren_depth.saturating_sub(1);
                out.push(ch);
                cursor += ch.len_utf8();
                continue;
            }
            if paren_depth == 0
                && total_replacements < MAX_INLINE_REPLACEMENTS_PER_LINE
                && current.len() >= cursor + kw.len()
                && current.is_char_boundary(cursor + kw.len())
                && current[cursor..cursor + kw.len()].eq_ignore_ascii_case(kw)
            {
                let prev_ok = current[..cursor]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !is_word_char(c));
                let after_kw = cursor + kw.len();
                let next_ok = current[after_kw..]
                    .chars()
                    .next()
                    .is_none_or(|c| !is_word_char(c));
                if prev_ok && next_ok {
                    let match_end_and_expansion = if !has_param {
                        Some((after_kw, rule.expansion.trim().to_owned()))
                    } else {
                        capture_inline_param(&current[after_kw..]).map(|(arg, consumed)| {
                            (
                                after_kw + consumed,
                                rule.expansion.trim().replace("{param}", arg),
                            )
                        })
                    };
                    if let Some((match_end, raw_expansion)) = match_end_and_expansion {
                        let at_start = is_at_sentence_start(&out);
                        out.push_str(&adjust_inline_capitalization(&raw_expansion, at_start));
                        cursor = match_end;
                        total_replacements += 1;
                        matched_this_rule = true;
                        continue;
                    }
                }
            }
            out.push(ch);
            cursor += ch.len_utf8();
        }

        if matched_this_rule {
            diagnostics.push(CompileDiagnostic {
                severity: DiagnosticSeverity::Info,
                stage: DiagnosticStage::Stage1,
                face_index: Some(face_index),
                code: "set-plugin-keyword-macro".to_owned(),
                message: format!("Expanded inline set keyword '{kw}' via Rules Engine Plugin."),
                clause_text: Some(raw_clause.to_owned()),
            });
            current = out;
        }
    }

    current
}

fn pluralize_token_definition(definition: &str) -> String {
    let trimmed = definition.trim();
    let lower = trimmed.to_ascii_lowercase();
    let mut search_start = 0usize;
    while let Some(rel) = lower[search_start..].find("token") {
        let idx = search_start + rel;
        let end = idx + "token".len();
        let prev_ok = trimmed[..idx]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word_char(c));
        let next_char = trimmed[end..].chars().next();
        if prev_ok && next_char.is_none_or(|c| !is_word_char(c)) {
            let mut out = String::with_capacity(trimmed.len() + 1);
            out.push_str(&trimmed[..end]);
            out.push('s');
            out.push_str(&trimmed[end..]);
            return out;
        }
        search_start = end;
    }
    trimmed.to_owned()
}

fn starts_with_vowel_sound(text: &str) -> bool {
    matches!(
        text.trim_start()
            .chars()
            .next()
            .map(|c| c.to_ascii_lowercase()),
        Some('a' | 'e' | 'i' | 'o' | 'u')
    )
}

fn is_token_creation_context(clause_prefix: &str) -> bool {
    let slice = clause_prefix
        .rsplit(['.', ';', ':', '!', '?', ',', '\u{2014}', '\u{2022}'])
        .next()
        .unwrap_or(clause_prefix);
    let words: Vec<String> = slice
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '/')
                .to_ascii_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        return false;
    }
    // Never expand inside trigger headers or replacement conditions (e.g. "Whenever you create a Scrap token,").
    if matches!(words[0].as_str(), "when" | "whenever" | "if" | "at") {
        return false;
    }
    let Some(create_pos) = words
        .iter()
        .rposition(|w| matches!(w.as_str(), "create" | "creates"))
    else {
        return false;
    };
    let between = &words[create_pos + 1..];
    if between.is_empty() {
        return false;
    }
    // Every word between `create(s)` and `<Name> token(s)` must be a valid quantifier or entry modifier
    // (no color words, P/T specs, or intervening verbs).
    between.iter().all(|w| {
        matches!(
            w.as_str(),
            "a" | "an"
                | "one"
                | "two"
                | "three"
                | "four"
                | "five"
                | "six"
                | "seven"
                | "eight"
                | "nine"
                | "ten"
                | "x"
                | "that"
                | "many"
                | "tapped"
                | "and"
                | "attacking"
        ) || w.chars().all(|c| c.is_ascii_digit())
    })
}

fn adjust_preceding_article(out: &mut String, definition: &str) {
    let trimmed_len = out.trim_end_matches(' ').len();
    let trailing_spaces = out.len() - trimmed_len;
    if trailing_spaces == 0 {
        return;
    }
    let before_space = &out[..trimmed_len];
    let word_start = before_space
        .rfind(|c: char| !is_word_char(c))
        .map_or(0, |idx| {
            idx + before_space[idx..].chars().next().map_or(1, char::len_utf8)
        });
    let article = &before_space[word_start..];
    let lower = article.to_ascii_lowercase();
    if lower != "a" && lower != "an" {
        return;
    }
    let want_an = starts_with_vowel_sound(definition);
    let capitalized = article
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_uppercase());
    let replacement = match (want_an, capitalized) {
        (true, true) => "An",
        (true, false) => "an",
        (false, true) => "A",
        (false, false) => "a",
    };
    if article != replacement {
        out.replace_range(word_start..trimmed_len, replacement);
    }
}

/// Layer 1++: Expand set-defined predefined custom tokens (`Create a <Name> token.` /
/// `Create two <Name> tokens.`) into standard MTG token creation text before Stage 1 parsing.
#[cfg(test)]
fn expand_custom_tokens(
    oracle_text: &str,
    tokens: &[CustomTokenRule],
    face_index: usize,
    diagnostics: &mut Vec<CompileDiagnostic>,
) -> String {
    expand_custom_tokens_with_mode(oracle_text, tokens, face_index, diagnostics, false)
}

fn expand_custom_tokens_with_mode(
    oracle_text: &str,
    tokens: &[CustomTokenRule],
    face_index: usize,
    diagnostics: &mut Vec<CompileDiagnostic>,
    canonicalize_for_lowering: bool,
) -> String {
    if tokens.is_empty() || oracle_text.is_empty() {
        return oracle_text.to_owned();
    }

    if tokens.len() > MAX_SET_PLUGIN_CUSTOM_TOKENS {
        diagnostics.push(CompileDiagnostic {
            severity: DiagnosticSeverity::Warning,
            stage: DiagnosticStage::Stage1,
            face_index: Some(face_index),
            code: "set-plugin-custom-token-limit".to_owned(),
            message: format!(
                "Set rules plugin exceeds {MAX_SET_PLUGIN_CUSTOM_TOKENS} custom tokens; extra entries were ignored."
            ),
            clause_text: None,
        });
    }

    let mut active: Vec<&CustomTokenRule> = tokens
        .iter()
        .take(MAX_SET_PLUGIN_CUSTOM_TOKENS)
        .filter(|rule| {
            rule.name.trim().encode_utf16().count() >= 2 && !rule.definition.trim().is_empty()
        })
        .collect();
    active.sort_by_key(|a| std::cmp::Reverse(a.name.trim().len()));
    if active.is_empty() {
        return oracle_text.to_owned();
    }

    const MAX_CUSTOM_TOKEN_REPLACEMENTS_PER_LINE: usize = 16;
    let mut out_lines = Vec::new();
    for raw_line in oracle_text.lines() {
        let mut current = raw_line.to_owned();
        let mut total_replacements = 0usize;
        for rule in &active {
            if total_replacements >= MAX_CUSTOM_TOKEN_REPLACEMENTS_PER_LINE {
                break;
            }
            let name = rule.name.trim();
            let raw_def = rule.definition.trim();
            let effective_def = if canonicalize_for_lowering {
                canonicalize_custom_token_definition(raw_def, name)
            } else {
                std::borrow::Cow::Borrowed(raw_def)
            };
            let def = effective_def.as_ref();
            let singular_phrase = format!("{name} token");
            let plural_phrase = format!("{name} tokens");

            let mut out = String::with_capacity(current.len());
            let mut cursor = 0usize;
            let mut paren_depth = 0usize;
            let mut matched = false;

            while cursor < current.len() {
                let ch = current[cursor..].chars().next().unwrap_or('\0');
                if ch == '(' {
                    paren_depth += 1;
                    out.push(ch);
                    cursor += ch.len_utf8();
                    continue;
                }
                if ch == ')' {
                    paren_depth = paren_depth.saturating_sub(1);
                    out.push(ch);
                    cursor += ch.len_utf8();
                    continue;
                }
                if paren_depth == 0 && total_replacements < MAX_CUSTOM_TOKEN_REPLACEMENTS_PER_LINE {
                    let prev_ok = current[..cursor]
                        .chars()
                        .next_back()
                        .is_none_or(|c| !is_word_char(c));
                    if prev_ok {
                        let matched_plural = current.len() >= cursor + plural_phrase.len()
                            && current.is_char_boundary(cursor + plural_phrase.len())
                            && current[cursor..cursor + plural_phrase.len()]
                                .eq_ignore_ascii_case(&plural_phrase)
                            && current[cursor + plural_phrase.len()..]
                                .chars()
                                .next()
                                .is_none_or(|c| !is_word_char(c));
                        let matched_singular = !matched_plural
                            && current.len() >= cursor + singular_phrase.len()
                            && current.is_char_boundary(cursor + singular_phrase.len())
                            && current[cursor..cursor + singular_phrase.len()]
                                .eq_ignore_ascii_case(&singular_phrase)
                            && current[cursor + singular_phrase.len()..]
                                .chars()
                                .next()
                                .is_none_or(|c| !is_word_char(c));

                        if (matched_plural || matched_singular) && is_token_creation_context(&out) {
                            if matched_plural {
                                out.push_str(&pluralize_token_definition(def));
                                cursor += plural_phrase.len();
                            } else {
                                adjust_preceding_article(&mut out, def);
                                out.push_str(def);
                                cursor += singular_phrase.len();
                            }
                            total_replacements += 1;
                            matched = true;
                            continue;
                        }
                    }
                }
                out.push(ch);
                cursor += ch.len_utf8();
            }

            if matched {
                diagnostics.push(CompileDiagnostic {
                    severity: DiagnosticSeverity::Info,
                    stage: DiagnosticStage::Stage1,
                    face_index: Some(face_index),
                    code: "set-plugin-custom-token".to_owned(),
                    message: format!(
                        "Expanded predefined set token '{name}' via Rules Engine Plugin."
                    ),
                    clause_text: Some(raw_line.trim().to_owned()),
                });
                current = out;
            }
        }
        out_lines.push(current);
    }

    out_lines.join("\n")
}

/// Rewrite non-builtin custom artifact/enchantment token subtype words inside a token
/// definition (`<Name> artifact token[s]` -> `artifact token[s] named <Name>`) at verified
/// creation sites so Stage 1 & Stage 2 compile custom set tokens like
/// `"colorless Scrap artifact token with ..."` into real named tokens without corrupting
/// non-creation references, already-named tokens, or artifact/enchantment creature tokens.
fn canonicalize_custom_token_definition<'a>(def: &'a str, name: &str) -> std::borrow::Cow<'a, str> {
    let trimmed_name = name.trim();
    if trimmed_name.len() < 2 {
        return std::borrow::Cow::Borrowed(def);
    }
    let def_lower = def.to_ascii_lowercase();
    if def_lower.contains(" named ")
        || def_lower.contains("artifact creature")
        || def_lower.contains("enchantment creature")
    {
        return std::borrow::Cow::Borrowed(def);
    }

    let mut candidates: Vec<(String, String)> = Vec::new();
    if ArtifactSubtype::from_wire_label(trimmed_name).is_none() {
        candidates.push((
            format!("{trimmed_name} artifact tokens"),
            format!("artifact tokens named {trimmed_name}"),
        ));
        candidates.push((
            format!("{trimmed_name} artifact token"),
            format!("artifact token named {trimmed_name}"),
        ));
    }
    if trimmed_name != "Aura" && EnchantmentSubtype::from_wire_label(trimmed_name).is_none() {
        candidates.push((
            format!("{trimmed_name} enchantment tokens"),
            format!("enchantment tokens named {trimmed_name}"),
        ));
        candidates.push((
            format!("{trimmed_name} enchantment token"),
            format!("enchantment token named {trimmed_name}"),
        ));
    }

    for (needle, replacement) in candidates {
        let mut cursor = 0usize;
        while cursor + needle.len() <= def.len() {
            if def.is_char_boundary(cursor)
                && def.is_char_boundary(cursor + needle.len())
                && def[cursor..cursor + needle.len()].eq_ignore_ascii_case(&needle)
            {
                let prev_ok = def[..cursor]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !is_word_char(c));
                let next_ok = def[cursor + needle.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| !is_word_char(c));
                if prev_ok && next_ok {
                    let mut out = String::with_capacity(def.len() + replacement.len());
                    out.push_str(&def[..cursor]);
                    out.push_str(&replacement);
                    out.push_str(&def[cursor + needle.len()..]);
                    return std::borrow::Cow::Owned(out);
                }
            }
            let ch = def[cursor..].chars().next().unwrap_or('\0');
            cursor += ch.len_utf8().max(1);
        }
    }

    std::borrow::Cow::Borrowed(def)
}

/// Validate that `cost` consists exclusively of 1..=16 non-empty `{...}` mana-symbol tokens
/// (no text outside braces, no nested braces, ASCII alphanumeric or `/` inside braces).
fn is_valid_mana_cost_tokens(cost: &str) -> bool {
    let bytes = cost.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    let mut i = 0usize;
    let mut token_count = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'{' {
            return false;
        }
        i += 1;
        let start = i;
        while i < bytes.len() && bytes[i] != b'}' {
            let b = bytes[i];
            if !(b.is_ascii_alphanumeric() || b == b'/') {
                return false;
            }
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'}' || i == start || i - start > 8 {
            return false;
        }
        i += 1;
        token_count += 1;
        if token_count > 16 {
            return false;
        }
    }
    token_count > 0
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// Layer 3: Match structured [`EngineHookRule`] entries on a face's Oracle text, emitting
/// `Info` diagnostics + human-readable AST reading chips and rewriting matched hook lines
/// so the remaining printed effects compile cleanly through Stage 1 & Stage 2.
fn apply_engine_hooks(
    oracle_text: &str,
    hooks: &[EngineHookRule],
    face_index: usize,
    is_instant_or_sorcery: bool,
    diagnostics: &mut Vec<CompileDiagnostic>,
    ast_readings: &mut Vec<AstReadingItem>,
) -> String {
    if hooks.is_empty() || oracle_text.is_empty() {
        return oracle_text.to_owned();
    }
    if hooks.len() > MAX_SET_PLUGIN_ENGINE_HOOKS {
        diagnostics.push(CompileDiagnostic {
            severity: DiagnosticSeverity::Warning,
            stage: DiagnosticStage::Stage1,
            face_index: Some(face_index),
            code: "set-plugin-engine-hook-limit".to_owned(),
            message: format!(
                "Set rules plugin exceeds {MAX_SET_PLUGIN_ENGINE_HOOKS} engine hooks; extra entries were ignored."
            ),
            clause_text: None,
        });
    }

    let active_hooks = &hooks[..hooks.len().min(MAX_SET_PLUGIN_ENGINE_HOOKS)];
    let mut out_lines: Vec<String> = Vec::new();
    let mut matched_win_replacement = false;

    for raw_line in oracle_text.lines() {
        let bare = strip_trailing_reminder_text(raw_line);
        let mut consumed = false;

        for hook in active_hooks {
            match hook {
                EngineHookRule::SpliceOntoActivatedAbility {
                    keyword,
                    source_subtype,
                    exclude_mana_abilities,
                    ..
                } => {
                    let kw = keyword.trim();
                    let sub = source_subtype.trim();
                    if kw.is_empty() || sub.is_empty() {
                        continue;
                    }
                    if bare.len() > kw.len()
                        && bare
                            .get(..kw.len())
                            .is_some_and(|p| p.eq_ignore_ascii_case(kw))
                    {
                        let rest = &bare[kw.len()..];
                        if rest.chars().next().is_some_and(char::is_whitespace) {
                            let cost = rest.trim();
                            if is_valid_mana_cost_tokens(cost) {
                                let qualifier = if *exclude_mana_abilities {
                                    "non-mana activated ability"
                                } else {
                                    "activated ability"
                                };
                                diagnostics.push(CompileDiagnostic {
                                    severity: DiagnosticSeverity::Info,
                                    stage: DiagnosticStage::Stage1,
                                    face_index: Some(face_index),
                                    code: "set-plugin-engine-hook".to_owned(),
                                    message: truncate_chars(
                                        &format!(
                                            "Attached Layer 3 splice hook '{kw} {cost}' onto {sub} {qualifier}."
                                        ),
                                        512,
                                    ),
                                    clause_text: Some(truncate_chars(raw_line.trim(), 1024)),
                                });
                                ast_readings.push(AstReadingItem {
                                    face_index,
                                    kind: AstReadingKind::Keyword,
                                    label: truncate_chars(&format!("{kw} {cost}"), 128),
                                    summary: truncate_chars(
                                        &format!(
                                            "Reveal from hand and pay {cost} to splice onto a {sub} {qualifier}"
                                        ),
                                        512,
                                    ),
                                });
                                consumed = true;
                                break;
                            }
                        }
                    }
                }
                EngineHookRule::WinGameReplacementFromHand {
                    clause_prefix,
                    match_card_type,
                    ..
                } => {
                    let prefix = clause_prefix.trim();
                    if prefix.is_empty() {
                        continue;
                    }
                    if bare.len() >= prefix.len()
                        && bare
                            .get(..prefix.len())
                            .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
                    {
                        let check_label = match_card_type
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or("matching card");
                        diagnostics.push(CompileDiagnostic {
                            severity: DiagnosticSeverity::Info,
                            stage: DiagnosticStage::Stage1,
                            face_index: Some(face_index),
                            code: "set-plugin-engine-hook".to_owned(),
                            message: truncate_chars(
                                &format!(
                                    "Attached Layer 3 win-game replacement hook from hand (checks {check_label})."
                                ),
                                512,
                            ),
                            clause_text: Some(truncate_chars(raw_line.trim(), 1024)),
                        });
                        ast_readings.push(AstReadingItem {
                            face_index,
                            kind: AstReadingKind::Replacement,
                            label: "Win-game replacement (hand)".to_owned(),
                            summary: truncate_chars(
                                &format!(
                                    "When another player would win, draw a card; if it's a {check_label}, you win instead"
                                ),
                                512,
                            ),
                        });
                        matched_win_replacement = true;
                        consumed = true;
                        break;
                    }
                }
                EngineHookRule::TableActionTrigger {
                    clause_prefix,
                    effect_oracle,
                    description,
                } => {
                    // TableActionTrigger lowers to `{0}: ... Any player may activate this ability.`,
                    // which is only valid on permanents (never Instant/Sorcery spells).
                    if is_instant_or_sorcery {
                        continue;
                    }
                    let prefix = clause_prefix.trim();
                    let effect = effect_oracle.trim();
                    // Defense-in-depth: require a specific >= 8-char multi-word single-line prefix
                    // and a single-line bounded effect_oracle so multi-line ability injection is impossible.
                    if prefix.encode_utf16().count() < 8
                        || prefix.split_whitespace().count() < 2
                        || prefix.contains(['\r', '\n', '\0'])
                        || effect.is_empty()
                        || effect.encode_utf16().count() > 256
                        || effect.contains(['\r', '\n', '\0'])
                    {
                        continue;
                    }
                    if bare.len() >= prefix.len()
                        && bare
                            .get(..prefix.len())
                            .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
                    {
                        let normalized_effect = if effect.ends_with(['.', ')', '"', '\u{201d}']) {
                            effect.to_owned()
                        } else {
                            format!("{effect}.")
                        };
                        let rewritten = format!(
                            "{{0}}: {normalized_effect} Any player may activate this ability."
                        );
                        let desc_text = description
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or(prefix);
                        diagnostics.push(CompileDiagnostic {
                            severity: DiagnosticSeverity::Info,
                            stage: DiagnosticStage::Stage1,
                            face_index: Some(face_index),
                            code: "set-plugin-table-action-trigger".to_owned(),
                            message: truncate_chars(
                                &format!(
                                    "Attached Silver-Border table trigger (anyone may activate): {desc_text}"
                                ),
                                512,
                            ),
                            clause_text: Some(truncate_chars(raw_line.trim(), 1024)),
                        });
                        ast_readings.push(AstReadingItem {
                            face_index,
                            kind: AstReadingKind::Activated,
                            label: "Table trigger (Silver-Border)".to_owned(),
                            summary: truncate_chars(
                                &format!("Any player may activate when: {desc_text} -> {normalized_effect}"),
                                512,
                            ),
                        });
                        out_lines.push(rewritten);
                        consumed = true;
                        break;
                    }
                }
            }
        }

        if !consumed {
            out_lines.push(raw_line.to_owned());
        }
    }

    // If a WinGameReplacementFromHand hook consumed the only rules text on an Instant/Sorcery,
    // keep a minimal Stage-2-valid draw clause so the spell still lowers cleanly (permanents
    // compile cleanly with empty oracle text and must not receive bare spell effects).
    let joined = out_lines.join("\n");
    if matched_win_replacement && is_instant_or_sorcery && joined.trim().is_empty() {
        "Draw a card.".to_owned()
    } else {
        joined
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_vocab() -> CreatureTypeVocabulary {
        CreatureTypeVocabulary::new(
            "2026-test".to_owned(),
            [0_u8; 32],
            vec![
                "Artificer".to_owned(),
                "Cat".to_owned(),
                "Dragon".to_owned(),
                "Elf".to_owned(),
                "Goblin".to_owned(),
                "Human".to_owned(),
                "Soldier".to_owned(),
                "Wall".to_owned(),
                "Wizard".to_owned(),
            ],
        )
        .expect("valid test creature vocabulary")
    }

    #[test]
    fn compiles_vanilla_and_keyword_creature_on_16mib_stack() {
        let handle = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let vocab = test_vocab();
                let input = CustomCardCompileInput {
                    layout: "normal".to_owned(),
                    rarity: "rare".to_owned(),
                    faces: vec![CustomCardFaceRules {
                        name: "Aetherblade Vanguard".to_owned(),
                        mana_cost: Some("{2}{U}{R}".to_owned()),
                        type_line: "Creature \u{2014} Human Artificer".to_owned(),
                        oracle_text: "Flying, haste".to_owned(),
                        power: Some("3".to_owned()),
                        toughness: Some("2".to_owned()),
                        loyalty: None,
                        defense: None,
                        color_indicator: None,
                    }],
                    set_plugin: None,
                };
                let compiled = compile_custom_card(&input, &vocab);
                assert!(compiled.report.stage1_parsed);
                assert!(compiled.report.stage2_playable);
                assert!(compiled.program.is_some());
                assert_eq!(compiled.report.mana_value, 4);
                assert_eq!(compiled.report.color_identity, vec!["U", "R"]);
            })
            .expect("spawn compiler thread");
        handle.join().expect("compiler thread succeeded");
    }

    #[test]
    fn compiles_instant_damage_spell_and_hashes_rules_only() {
        let handle = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let vocab = test_vocab();
                let input = CustomCardCompileInput {
                    layout: "normal".to_owned(),
                    rarity: "common".to_owned(),
                    faces: vec![CustomCardFaceRules {
                        name: "Storm Bolt".to_owned(),
                        mana_cost: Some("{R}".to_owned()),
                        type_line: "Instant".to_owned(),
                        oracle_text: "Storm Bolt deals 3 damage to any target.".to_owned(),
                        power: None,
                        toughness: None,
                        loyalty: None,
                        defense: None,
                        color_indicator: None,
                    }],
                    set_plugin: None,
                };
                let compiled = compile_custom_card(&input, &vocab);
                assert!(compiled.report.stage1_parsed);
                assert!(compiled.report.stage2_playable);
                assert_eq!(compiled.report.rules_sha256.len(), 64);
                assert_eq!(compiled.report.mana_value, 1);
            })
            .expect("spawn compiler thread");
        handle.join().expect("compiler thread succeeded");
    }

    #[test]
    fn type_line_separator_accepts_all_dash_variants() {
        assert_eq!(
            split_type_line_separator("Creature \u{2014} Human Artificer"),
            ("Creature", Some("Human Artificer"))
        );
        assert_eq!(
            split_type_line_separator("Creature \u{2013} Human Artificer"),
            ("Creature", Some("Human Artificer"))
        );
        assert_eq!(
            split_type_line_separator("Creature \u{2212} Human Artificer"),
            ("Creature", Some("Human Artificer"))
        );
        assert_eq!(
            split_type_line_separator("Creature - Human Artificer"),
            ("Creature", Some("Human Artificer"))
        );
        assert_eq!(
            split_type_line_separator("Creature -- Human Artificer"),
            ("Creature", Some("Human Artificer"))
        );
        assert_eq!(
            split_type_line_separator("Creature-Drake"),
            ("Creature", Some("Drake"))
        );
        assert_eq!(
            split_type_line_separator("Artifact Creature - Assembly-Worker"),
            ("Artifact Creature", Some("Assembly-Worker"))
        );
        assert_eq!(split_type_line_separator("Instant"), ("Instant", None));
    }

    #[test]
    fn custom_planeswalker_subtype_compiles_playable() {
        let handle = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let vocab = test_vocab();
                let input = CustomCardCompileInput {
                    layout: "planeswalker".to_owned(),
                    rarity: "mythic".to_owned(),
                    faces: vec![CustomCardFaceRules {
                        name: "Mazirek, the Deathrite Shaman".to_owned(),
                        mana_cost: Some("{2}{B}{G}".to_owned()),
                        type_line: "Legendary Planeswalker \u{2014} Mazirek".to_owned(),
                        oracle_text: "+1: Draw a card.\n\u{2212}2: Destroy target creature."
                            .to_owned(),
                        power: None,
                        toughness: None,
                        loyalty: Some("4".to_owned()),
                        defense: None,
                        color_indicator: None,
                    }],
                    set_plugin: None,
                };
                let compiled = compile_custom_card(&input, &vocab);
                assert!(
                    compiled
                        .report
                        .diagnostics
                        .iter()
                        .all(|d| d.code != "unsupported-subtype"),
                    "custom planeswalker subtype should not emit unsupported-subtype: {:?}",
                    compiled.report.diagnostics
                );
                assert!(
                    compiled.report.stage2_playable,
                    "custom planeswalker should compile playable: {:?}",
                    compiled.report.diagnostics
                );
            })
            .expect("spawn compiler thread");
        handle.join().expect("compiler thread succeeded");
    }

    #[test]
    fn normalizes_and_accepts_extended_studio_layouts() {
        assert_eq!(normalize_engine_layout("token"), "normal");
        assert_eq!(normalize_engine_layout("class"), "normal");
        assert_eq!(normalize_engine_layout("case"), "normal");
        assert_eq!(normalize_engine_layout("mutate"), "normal");
        assert_eq!(normalize_engine_layout("prototype"), "normal");
        assert_eq!(normalize_engine_layout("leveler"), "normal");
        assert_eq!(normalize_engine_layout("station"), "normal");
        assert_eq!(normalize_engine_layout("emblem"), "normal");
        assert_eq!(normalize_engine_layout("meld"), "normal");
        assert_eq!(normalize_engine_layout("dungeon"), "normal");
        assert_eq!(normalize_engine_layout("conspiracy"), "normal");
        assert_eq!(normalize_engine_layout("plane"), "planar");
        assert_eq!(normalize_engine_layout("phenomenon"), "planar");
        assert_eq!(normalize_engine_layout("scheme"), "scheme");
        assert_eq!(normalize_engine_layout("omen"), "adventure");
        assert_eq!(normalize_engine_layout("room"), "split");
        assert_eq!(normalize_engine_layout("aftermath"), "split");
        assert_eq!(normalize_engine_layout("flip"), "flip");

        let handle = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let vocab = test_vocab();
                let token_input = CustomCardCompileInput {
                    layout: "token".to_owned(),
                    rarity: "common".to_owned(),
                    faces: vec![CustomCardFaceRules {
                        name: "Angel".to_owned(),
                        mana_cost: None,
                        type_line: "Creature \u{2014} Soldier".to_owned(),
                        oracle_text: "Flying".to_owned(),
                        power: Some("4".to_owned()),
                        toughness: Some("4".to_owned()),
                        loyalty: None,
                        defense: None,
                        color_indicator: Some(vec!["W".to_owned()]),
                    }],
                    set_plugin: None,
                };
                let compiled = compile_custom_card(&token_input, &vocab);
                assert!(
                    compiled
                        .report
                        .diagnostics
                        .iter()
                        .all(|d| d.code != "unsupported-layout"),
                    "token layout must not emit unsupported-layout: {:?}",
                    compiled.report.diagnostics
                );
                assert!(compiled.report.stage1_parsed);
                assert!(compiled.report.stage2_playable);
            })
            .expect("spawn compiler thread");
        handle.join().expect("compiler thread succeeded");
    }

    #[test]
    fn set_plugin_layer1_custom_creature_types_compile_playable() {
        let handle = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let vocab = test_vocab();
                let base_input = CustomCardCompileInput {
                    layout: "normal".to_owned(),
                    rarity: "rare".to_owned(),
                    faces: vec![CustomCardFaceRules {
                        name: "Dave, Speculator".to_owned(),
                        mana_cost: Some("{2}{R}{R}".to_owned()),
                        type_line: "Legendary Creature \u{2014} Human Investor \"Gamer\""
                            .to_owned(),
                        oracle_text: "Haste".to_owned(),
                        power: Some("1".to_owned()),
                        toughness: Some("1".to_owned()),
                        loyalty: None,
                        defense: None,
                        color_indicator: None,
                    }],
                    set_plugin: None,
                };
                let without_plugin = compile_custom_card(&base_input, &vocab);
                assert!(
                    without_plugin
                        .report
                        .diagnostics
                        .iter()
                        .any(|d| d.code == "unsupported-subtype"),
                    "without plugin, Investor/Gamer should fail subtype validation"
                );

                let with_plugin_input = CustomCardCompileInput {
                    set_plugin: Some(SetRulesPlugin {
                        creature_types: vec!["Investor".to_owned(), "\"Gamer\"".to_owned()],
                        ..SetRulesPlugin::default()
                    }),
                    ..base_input
                };
                let with_plugin = compile_custom_card(&with_plugin_input, &vocab);
                assert!(
                    with_plugin
                        .report
                        .diagnostics
                        .iter()
                        .all(|d| d.code != "unsupported-subtype"),
                    "with plugin, custom subtypes should pass: {:?}",
                    with_plugin.report.diagnostics
                );
                assert!(with_plugin.report.stage1_parsed);
                assert!(with_plugin.report.stage2_playable);
                assert_ne!(
                    without_plugin.report.rules_sha256,
                    with_plugin.report.rules_sha256
                );
            })
            .expect("spawn compiler thread");
        handle.join().expect("compiler thread succeeded");
    }

    #[test]
    fn set_plugin_layer2_keyword_macro_expands_and_compiles_playable() {
        let handle = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let vocab = test_vocab();
                let input = CustomCardCompileInput {
                    layout: "normal".to_owned(),
                    rarity: "uncommon".to_owned(),
                    faces: vec![CustomCardFaceRules {
                        name: "Quick Spark".to_owned(),
                        mana_cost: Some("{1}{R}".to_owned()),
                        type_line: "Creature \u{2014} Goblin".to_owned(),
                        oracle_text: "Swiftfoot (This creature has haste.)\nBolster {2} (Pay {2}: draw a card.)".to_owned(),
                        power: Some("2".to_owned()),
                        toughness: Some("1".to_owned()),
                        loyalty: None,
                        defense: None,
                        color_indicator: None,
                    }],
                    set_plugin: Some(SetRulesPlugin {
                        keyword_macros: vec![
                            KeywordMacroRule {
                                keyword: "Swiftfoot".to_owned(),
                                parameter: None,
                                expansion: "Haste".to_owned(),
                                inline: false,
                                description: Some("Alias for haste".to_owned()),
                            },
                            KeywordMacroRule {
                                keyword: "Bolster".to_owned(),
                                parameter: Some("cost".to_owned()),
                                expansion: "{param}: Draw a card.".to_owned(),
                                inline: false,
                                description: None,
                            },
                        ],
                        ..SetRulesPlugin::default()
                    }),
                };
                let compiled = compile_custom_card(&input, &vocab);
                assert!(
                    compiled.report.stage1_parsed,
                    "expanded keywords should parse cleanly: {:?}",
                    compiled.report.diagnostics
                );
                assert!(
                    compiled.report.stage2_playable,
                    "expanded keywords should lower playable: {:?}",
                    compiled.report.diagnostics
                );
                assert_eq!(
                    compiled
                        .report
                        .diagnostics
                        .iter()
                        .filter(|d| d.code == "set-plugin-keyword-macro")
                        .count(),
                    2
                );
            })
            .expect("spawn compiler thread");
        handle.join().expect("compiler thread succeeded");
    }

    #[test]
    fn set_plugin_layer3_spice_splice_hook_compiles_playable() {
        let handle = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let vocab = test_vocab();
                let input = CustomCardCompileInput {
                    layout: "normal".to_owned(),
                    rarity: "common".to_owned(),
                    faces: vec![CustomCardFaceRules {
                        name: "Extra Serving".to_owned(),
                        mana_cost: Some("{W}".to_owned()),
                        type_line: "Instant".to_owned(),
                        oracle_text: "You gain 3 life.\nSpice {2} (As you activate an ability of a Food token that isn't a mana ability, you may reveal this card from your hand and pay its spice cost. If you do, add this card's effects to that ability.)".to_owned(),
                        power: None,
                        toughness: None,
                        loyalty: None,
                        defense: None,
                        color_indicator: None,
                    }],
                    set_plugin: Some(SetRulesPlugin {
                        engine_hooks: vec![EngineHookRule::SpliceOntoActivatedAbility {
                            keyword: "Spice".to_owned(),
                            source_subtype: "Food".to_owned(),
                            exclude_mana_abilities: true,
                            description: Some("Splice onto Food activated abilities".to_owned()),
                        }],
                        ..SetRulesPlugin::default()
                    }),
                };
                let compiled = compile_custom_card(&input, &vocab);
                assert!(
                    compiled.report.stage1_parsed,
                    "Extra Serving with Spice hook should parse: {:?}",
                    compiled.report.diagnostics
                );
                assert!(
                    compiled.report.stage2_playable,
                    "Extra Serving with Spice hook should compile playable: {:?}",
                    compiled.report.diagnostics
                );
                assert!(
                    compiled
                        .report
                        .ast_reading
                        .iter()
                        .any(|item| item.label == "Spice {2}")
                );
            })
            .expect("spawn compiler thread");
        handle.join().expect("compiler thread succeeded");
    }

    #[test]
    fn set_plugin_custom_non_creature_subtypes_and_detection() {
        let handle = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let vocab = test_vocab();
                let face = CustomCardFaceRules {
                    name: "Winrar".to_owned(),
                    mana_cost: Some("{0}".to_owned()),
                    type_line: "Artifact \u{2014} Software".to_owned(),
                    oracle_text:
                        "At the beginning of each player's upkeep, that player may pay {3}."
                            .to_owned(),
                    power: None,
                    toughness: None,
                    loyalty: None,
                    defense: None,
                    color_indicator: None,
                };
                let detected =
                    detect_missing_plugin_subtypes(std::slice::from_ref(&face), &vocab, None);
                assert!(detected.creature_types.is_empty());
                assert_eq!(detected.custom_subtypes, vec!["Software".to_owned()]);

                let compiled = compile_custom_card(
                    &CustomCardCompileInput {
                        layout: "normal".to_owned(),
                        rarity: "common".to_owned(),
                        faces: vec![face],
                        set_plugin: Some(detected),
                    },
                    &vocab,
                );
                assert!(
                    compiled
                        .report
                        .diagnostics
                        .iter()
                        .all(|d| d.code != "unsupported-subtype"),
                    "custom artifact subtype should pass: {:?}",
                    compiled.report.diagnostics
                );
                assert!(
                    compiled.report.stage2_playable,
                    "{:?}",
                    compiled.report.diagnostics
                );
            })
            .expect("spawn compiler thread");
        handle.join().expect("compiler thread succeeded");
    }

    #[test]
    fn set_plugin_layer3_table_action_trigger_compiles_silver_border_card() {
        let handle = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let vocab = test_vocab();
                let input = CustomCardCompileInput {
                    layout: "normal".to_owned(),
                    rarity: "uncommon".to_owned(),
                    faces: vec![CustomCardFaceRules {
                        name: "Mind Goblin".to_owned(),
                        mana_cost: Some("{1}{R}".to_owned()),
                        type_line: "Creature \u{2014} Goblin Wizard".to_owned(),
                        oracle_text: "{T}: Mind Goblin deals 1 damage to target player.\nWhen another player says the phrase \"Mind Goblin\", interrupt them and draw a card.".to_owned(),
                        power: Some("1".to_owned()),
                        toughness: Some("1".to_owned()),
                        loyalty: None,
                        defense: None,
                        color_indicator: None,
                    }],
                    set_plugin: Some(SetRulesPlugin {
                        engine_hooks: vec![EngineHookRule::TableActionTrigger {
                            clause_prefix: "When another player says the phrase".to_owned(),
                            effect_oracle: "You draw a card.".to_owned(),
                            description: Some("Another player says 'Mind Goblin'".to_owned()),
                        }],
                        ..SetRulesPlugin::default()
                    }),
                };
                let compiled = compile_custom_card(&input, &vocab);
                assert!(
                    compiled.report.stage2_playable,
                    "Silver-border card with TableActionTrigger should compile playable: {:?}",
                    compiled.report.diagnostics
                );
                assert!(
                    compiled
                        .report
                        .ast_reading
                        .iter()
                        .any(|item| item.label == "Table trigger (Silver-Border)")
                );
            })
            .expect("spawn compiler thread");
        handle.join().expect("compiler thread succeeded");
    }

    #[test]
    fn batch_b_colorless_devotion_and_flash_during_combat_phase() {
        let handle = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let vocab = test_vocab();

                // 1. Your devotion to colorless
                let alderek = compile_custom_card(
                    &CustomCardCompileInput {
                        layout: "normal".to_owned(),
                        rarity: "mythic".to_owned(),
                        faces: vec![CustomCardFaceRules {
                            name: "Alderek, the First Eldrazi".to_owned(),
                            mana_cost: Some("{4}{C}{C}".to_owned()),
                            type_line: "Legendary Enchantment Creature \u{2014} Goblin".to_owned(),
                            oracle_text: "Indestructible\nAs long as your devotion to colorless is less than 8, Alderek, the First Eldrazi isn't a creature.\nWhenever an opponent sacrifices a permanent, draw a card.".to_owned(),
                            power: Some("7".to_owned()),
                            toughness: Some("7".to_owned()),
                            loyalty: None,
                            defense: None,
                            color_indicator: None,
                        }],
                        set_plugin: None,
                    },
                    &vocab,
                );
                assert!(
                    alderek.report.stage2_playable,
                    "Devotion to colorless should compile playable: {:?}",
                    alderek.report.diagnostics
                );

                // 2. Flash during your combat phase
                let combat_flash = compile_custom_card(
                    &CustomCardCompileInput {
                        layout: "normal".to_owned(),
                        rarity: "rare".to_owned(),
                        faces: vec![CustomCardFaceRules {
                            name: "Combat Strike".to_owned(),
                            mana_cost: Some("{2}{R}".to_owned()),
                            type_line: "Sorcery".to_owned(),
                            oracle_text: "You may cast this spell as though it had flash during your combat phase.\nDestroy target land.".to_owned(),
                            power: None,
                            toughness: None,
                            loyalty: None,
                            defense: None,
                            color_indicator: None,
                        }],
                        set_plugin: None,
                    },
                    &vocab,
                );
                assert!(
                    combat_flash.report.stage2_playable,
                    "Flash during your combat phase should compile playable: {:?}",
                    combat_flash.report.diagnostics
                );
            })
            .expect("spawn compiler thread");
        handle.join().expect("compiler thread succeeded");
    }

    #[test]
    fn batch_a_defender_counter_cant_produce_mana_life_lost_and_gift_monarchy() {
        let handle = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let vocab = test_vocab();

                // 1. Defender keyword counter
                let defender_card = compile_custom_card(
                    &CustomCardCompileInput {
                        layout: "normal".to_owned(),
                        rarity: "uncommon".to_owned(),
                        faces: vec![CustomCardFaceRules {
                            name: "Nesting Horror".to_owned(),
                            mana_cost: Some("{3}".to_owned()),
                            type_line: "Artifact Creature \u{2014} Goblin".to_owned(),
                            oracle_text: "Nesting Horror enters with a defender counter and two +1/+1 counters on it.".to_owned(),
                            power: Some("1".to_owned()),
                            toughness: Some("1".to_owned()),
                            loyalty: None,
                            defense: None,
                            color_indicator: None,
                        }],
                        set_plugin: None,
                    },
                    &vocab,
                );
                assert!(
                    defender_card.report.stage2_playable,
                    "Defender counter should compile playable: {:?}",
                    defender_card.report.diagnostics
                );

                // 2. This land can't produce mana
                let oil_well = compile_custom_card(
                    &CustomCardCompileInput {
                        layout: "normal".to_owned(),
                        rarity: "rare".to_owned(),
                        faces: vec![CustomCardFaceRules {
                            name: "Dried-Up Oil Well".to_owned(),
                            mana_cost: None,
                            type_line: "Legendary Land".to_owned(),
                            oracle_text: "Dried-Up Oil Well can't produce mana.\nWhenever you sacrifice a nontoken creature, create two tapped Treasure tokens.".to_owned(),
                            power: None,
                            toughness: None,
                            loyalty: None,
                            defense: None,
                            color_indicator: None,
                        }],
                        set_plugin: None,
                    },
                    &vocab,
                );
                assert!(
                    oil_well.report.stage2_playable,
                    "CantProduceMana land should compile playable: {:?}",
                    oil_well.report.diagnostics
                );

                // 3. Amount of life target opponent has lost this turn
                let sharks = compile_custom_card(
                    &CustomCardCompileInput {
                        layout: "normal".to_owned(),
                        rarity: "uncommon".to_owned(),
                        faces: vec![CustomCardFaceRules {
                            name: "Blood In the Water".to_owned(),
                            mana_cost: Some("{2}{U}".to_owned()),
                            type_line: "Instant".to_owned(),
                            oracle_text: "Create X 2/2 blue Goblin creature tokens, where X is the amount of life target opponent has lost this turn.".to_owned(),
                            power: None,
                            toughness: None,
                            loyalty: None,
                            defense: None,
                            color_indicator: None,
                        }],
                        set_plugin: None,
                    },
                    &vocab,
                );
                assert!(
                    sharks.report.stage2_playable,
                    "Life lost by target opponent should compile playable: {:?}",
                    sharks.report.diagnostics
                );

                // 4. Gift the monarchy
                let crown = compile_custom_card(
                    &CustomCardCompileInput {
                        layout: "normal".to_owned(),
                        rarity: "rare".to_owned(),
                        faces: vec![CustomCardFaceRules {
                            name: "Heavy is the Crown".to_owned(),
                            mana_cost: Some("{2}{W}".to_owned()),
                            type_line: "Sorcery".to_owned(),
                            oracle_text: "Gift the monarchy\nEach player draws a card.".to_owned(),
                            power: None,
                            toughness: None,
                            loyalty: None,
                            defense: None,
                            color_indicator: None,
                        }],
                        set_plugin: None,
                    },
                    &vocab,
                );
                assert!(
                    crown.report.stage2_playable,
                    "Gift the monarchy should compile playable: {:?}",
                    crown.report.diagnostics
                );
            })
            .expect("spawn compiler thread");
        handle.join().expect("compiler thread succeeded");
    }

    #[test]
    fn layer3_mana_cost_validator_rejects_non_cost_clauses() {
        assert!(is_valid_mana_cost_tokens("{2}"));
        assert!(is_valid_mana_cost_tokens("{1}{R/G}{P}"));
        assert!(!is_valid_mana_cost_tokens("{}"));
        assert!(!is_valid_mana_cost_tokens("{2} or {R}"));
        assert!(!is_valid_mana_cost_tokens(
            "{2} — Whenever you activate, add {R}"
        ));
    }

    #[test]
    fn layer3_win_game_replacement_respects_spell_vs_permanent() {
        let hooks = vec![EngineHookRule::WinGameReplacementFromHand {
            clause_prefix: "If another player wins the game".to_owned(),
            match_card_type: Some("Land".to_owned()),
            description: None,
        }];
        let mut diags = Vec::new();
        let mut ast = Vec::new();
        let spell_out = apply_engine_hooks(
            "If another player wins the game and this card is in your hand, you may draw a card.",
            &hooks,
            0,
            true,
            &mut diags,
            &mut ast,
        );
        assert_eq!(spell_out, "Draw a card.");

        let perm_out = apply_engine_hooks(
            "If another player wins the game and this card is in your hand, you may draw a card.",
            &hooks,
            0,
            false,
            &mut diags,
            &mut ast,
        );
        assert_eq!(perm_out, "");
    }

    #[test]
    fn batch_c_group4_clauses_compile_and_lower() {
        let handle = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let vocab = test_vocab();

                // 1. Named `*walk` counter (ghostwalk) must not be misclassified as Landwalk.
                let ghostwalk = compile_custom_card(
                    &CustomCardCompileInput {
                        layout: "normal".to_owned(),
                        rarity: "rare".to_owned(),
                        faces: vec![CustomCardFaceRules {
                            name: "Alison Cooper".to_owned(),
                            mana_cost: Some("{2}{W}".to_owned()),
                            type_line: "Legendary Creature — Human".to_owned(),
                            oracle_text: "When Alison Cooper dies, if it had no ghostwalk counters on it, return it to the battlefield under its owner's control with a ghostwalk counter on it.".to_owned(),
                            power: Some("2".to_owned()),
                            toughness: Some("2".to_owned()),
                            loyalty: None,
                            defense: None,
                            color_indicator: None,
                        }],
                        set_plugin: None,
                    },
                    &vocab,
                );
                assert!(
                    ghostwalk.report.stage2_playable,
                    "ghostwalk counter should compile playable: {:?}",
                    ghostwalk.report.diagnostics
                );

                // Real landwalk (islandwalk / desertwalk) still compiles as Landwalk.
                let real_walk = compile_custom_card(
                    &CustomCardCompileInput {
                        layout: "normal".to_owned(),
                        rarity: "rare".to_owned(),
                        faces: vec![CustomCardFaceRules {
                            name: "Dune Strider".to_owned(),
                            mana_cost: Some("{2}{R}".to_owned()),
                            type_line: "Creature — Human".to_owned(),
                            oracle_text: "Desertwalk".to_owned(),
                            power: Some("2".to_owned()),
                            toughness: Some("2".to_owned()),
                            loyalty: None,
                            defense: None,
                            color_indicator: None,
                        }],
                        set_plugin: None,
                    },
                    &vocab,
                );
                assert!(
                    real_walk.report.stage2_playable,
                    "desertwalk should still compile playable: {:?}",
                    real_walk.report.diagnostics
                );

                // 2. Spell filter with offspring (`HAS_OFFSPRING`).
                let abort = compile_custom_card(
                    &CustomCardCompileInput {
                        layout: "normal".to_owned(),
                        rarity: "rare".to_owned(),
                        faces: vec![CustomCardFaceRules {
                            name: "Abort".to_owned(),
                            mana_cost: Some("{U}".to_owned()),
                            type_line: "Instant".to_owned(),
                            oracle_text: "Counter target spell with offspring.".to_owned(),
                            power: None,
                            toughness: None,
                            loyalty: None,
                            defense: None,
                            color_indicator: None,
                        }],
                        set_plugin: None,
                    },
                    &vocab,
                );
                assert!(
                    abort.report.stage2_playable,
                    "Counter target spell with offspring should compile playable: {:?}",
                    abort.report.diagnostics
                );

                // 3. `damage marked on <object>` (`ObjectStatKind::MarkedDamage`).
                let data_window = compile_custom_card(
                    &CustomCardCompileInput {
                        layout: "normal".to_owned(),
                        rarity: "rare".to_owned(),
                        faces: vec![CustomCardFaceRules {
                            name: "Data Window".to_owned(),
                            mana_cost: Some("{1}{U}".to_owned()),
                            type_line: "Instant".to_owned(),
                            oracle_text: "Draw X cards, where X is the amount of damage marked on target Wall you control.".to_owned(),
                            power: None,
                            toughness: None,
                            loyalty: None,
                            defense: None,
                            color_indicator: None,
                        }],
                        set_plugin: None,
                    },
                    &vocab,
                );
                assert!(
                    data_window.report.stage2_playable,
                    "damage marked on target Wall should compile playable: {:?}",
                    data_window.report.diagnostics
                );
            })
            .expect("spawn compiler thread");
        handle.join().expect("compiler thread succeeded");
    }

    #[test]
    fn set_plugin_layer1_custom_tokens_and_layer2_inline_macros() {
        let handle = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let vocab = test_vocab();

                // 1. Predefined custom token expansion (singular with article fix, plural,
                //    non-creation sacrifice cost preserved, trigger header preserved).
                let ammo_token = CustomTokenRule {
                    name: "Ammo".to_owned(),
                    definition: "colorless Ammo artifact token with \"{2}, {T}, Sacrifice this artifact: Draw a card.\"".to_owned(),
                    description: Some("Predefined set token".to_owned()),
                };
                let mut diags = Vec::new();
                let expanded_text = expand_custom_tokens(
                    "Create an Ammo token.\nCreate two Ammo tokens.\nWhenever you create an Ammo token, gain 1 life.\nSacrifice an Ammo token: Draw a card.",
                    std::slice::from_ref(&ammo_token),
                    0,
                    &mut diags,
                );
                assert_eq!(
                    expanded_text,
                    "Create a colorless Ammo artifact token with \"{2}, {T}, Sacrifice this artifact: Draw a card.\".\nCreate two colorless Ammo artifact tokens with \"{2}, {T}, Sacrifice this artifact: Draw a card.\".\nWhenever you create an Ammo token, gain 1 life.\nSacrifice an Ammo token: Draw a card."
                );

                // Full compile of a card creating predefined custom tokens + using an inline keyword action
                // whose expansion itself creates a predefined custom token.
                let card = compile_custom_card(
                    &CustomCardCompileInput {
                        layout: "normal".to_owned(),
                        rarity: "uncommon".to_owned(),
                        faces: vec![CustomCardFaceRules {
                            name: "Quartermaster".to_owned(),
                            mana_cost: Some("{2}{R}".to_owned()),
                            type_line: "Creature — Human Soldier".to_owned(),
                            oracle_text: "When Quartermaster enters, reload.\n{T}: Charge 2. (Put two +1/+1 counters on this creature.)".to_owned(),
                            power: Some("2".to_owned()),
                            toughness: Some("2".to_owned()),
                            loyalty: None,
                            defense: None,
                            color_indicator: None,
                        }],
                        set_plugin: Some(SetRulesPlugin {
                            custom_subtypes: vec!["Ammo".to_owned()],
                            custom_tokens: vec![CustomTokenRule {
                                name: "Ammo".to_owned(),
                                definition: "1/1 colorless Soldier creature token".to_owned(),
                                description: None,
                            }],
                            keyword_macros: vec![
                                KeywordMacroRule {
                                    keyword: "reload".to_owned(),
                                    parameter: None,
                                    expansion: "create an Ammo token".to_owned(),
                                    inline: true,
                                    description: Some("Create an Ammo token".to_owned()),
                                },
                                KeywordMacroRule {
                                    keyword: "charge".to_owned(),
                                    parameter: Some("number".to_owned()),
                                    expansion: "put {param} +1/+1 counters on Quartermaster".to_owned(),
                                    inline: true,
                                    description: Some("Put N +1/+1 counters on this creature".to_owned()),
                                },
                            ],
                            ..SetRulesPlugin::default()
                        }),
                    },
                    &vocab,
                );
                assert!(
                    card.report.stage2_playable,
                    "Inline keyword macros + predefined custom tokens should compose and compile playable: {:?}",
                    card.report.diagnostics
                );
            })
            .expect("spawn compiler thread");
        handle.join().expect("compiler thread succeeded");
    }
}
