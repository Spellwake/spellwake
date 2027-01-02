//! Dedicated Vision OCR client over Spellwake's ChatGPT-login Codex `app-server`.
//!
//! Operates strictly isolated from the gameplay `CodexAppServerProvider`:
//! - Separate `CODEX_HOME` subdirectory so refreshed `auth.json` never races gameplay workers.
//! - Separate `Mutex<Option<VisionSession>>` so slow OCR calls never stall live AI turns.
//! - Fresh ephemeral `thread/start` per call with dedicated Vision OCR instructions, zero tools,
//!   read-only sandbox, and disabled web/plugin features.
//! - RAII `TempImageGuard` (`0700` directory / `0600` file on Unix) guaranteeing temp images
//!   are unlinked immediately on return or panic.
//! - Dedicated per-account sliding-window rate limiter and max concurrency semaphore.

use super::{
    codex_app_server::HOSTED_CODEX_EXECUTABLE,
    provider::{
        AGY_DEFAULT_MODEL, AiProviderError, HOSTED_AGY_EXECUTABLE, extract_agy_json_reply,
        prepare_agy_home,
    },
};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use spellwake_card_programs::custom_card::{
    CustomCardCompileReport, CustomTokenRule, EngineHookRule, KeywordMacroRule,
    MAX_SET_PLUGIN_CREATURE_TYPES, MAX_SET_PLUGIN_CUSTOM_SUBTYPES, MAX_SET_PLUGIN_CUSTOM_TOKENS,
    MAX_SET_PLUGIN_ENGINE_HOOKS, MAX_SET_PLUGIN_KEYWORD_MACROS, SetRulesPlugin,
};
use spellwake_oracle_compiler::standardize::{
    PhrasingChange, StandardizeFaceInput, standardize_faces,
};
use std::{
    collections::{HashMap, VecDeque},
    error::Error,
    fmt, fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

/// Maximum decoded image bytes accepted for Vision OCR fallback (512 KiB).
pub const MAX_VISION_IMAGE_BYTES: usize = 524_288;

/// Maximum base64 character length accepted for Vision OCR fallback.
pub const MAX_VISION_IMAGE_BASE64_LEN: usize = 720_000;

/// Startup timeout for initializing the dedicated Vision `codex app-server` worker.
const VISION_STARTUP_TIMEOUT: Duration = Duration::from_secs(20);

/// Minimum end-to-end budget for multi-turn Terra phrasing standardization (up to 3 turns).
const STANDARDIZE_MIN_TIMEOUT: Duration = Duration::from_secs(75);

/// Maximum iterative Terra rewrite + compiler-validation attempts per standardization request.
pub const MAX_STANDARDIZE_ATTEMPTS: u8 = 3;

/// Maximum builder attempts when synthesizing a Set Rules Engine Plugin patch.
const MAX_PLUGIN_SYNTHESIS_ATTEMPTS: u8 = 2;

/// Minimum end-to-end budget for Pass 3 plugin synthesis + independent audit.
const PLUGIN_SYNTHESIS_MIN_TIMEOUT: Duration = Duration::from_secs(60);

/// Static system prompt installed via `baseInstructions` on every ephemeral Terra phrasing thread.
const ORACLE_STANDARDIZE_BASE_INSTRUCTIONS: &str = "\
You are an expert Magic: The Gathering Oracle templating editor for Spellwake Custom Card Studio.\n\
Your ONLY job is to translate a custom card's casual, informal, or non-standard wording into exact, modern Foundations / M25+ Magic: The Gathering Oracle phrasing so that Spellwake's strict rules compiler can parse and execute it.\n\
\n\
CRITICAL — Focus on PHRASING, never judge card design:\n\
- NEVER refuse, lecture, or second-guess a card because its mechanic seems unusual, funny, or relies on state-based actions (for example, turning permanents into Auras so they go to the graveyard as a state-based action, symmetric wipes, or weird type changes). Those are valid custom cards.\n\
- Always attempt a clean Oracle phrasing rewrite (status: 'standardized') on your first turn so Spellwake's compiler can validate it and give you exact diagnostics. Only return status: 'failed' if compiler feedback proves the engine genuinely cannot represent the mechanic without changing its core meaning.\n\
\n\
Common casual-English -> Magic Oracle phrasing translations:\n\
- Possessives -> controller clauses: 'all of your <X>' / 'your <X>' -> '<X> you control' or 'All <X> you control' (e.g. 'All of your non-land permanents become auras.' -> 'Nonland permanents you control become Auras.'); 'your opponent's <X>' / 'enemy <X>' -> '<X> an opponent controls' / '<X> your opponents control'.\n\
- Compound words (NEVER hyphenate): 'nonland' (not 'non-land'), 'noncreature' (not 'non-creature'), 'nonartifact', 'nonbasic', 'nontoken', 'nonblack', 'nonwhite', 'nonblue', 'nonred', 'nongreen'.\n\
- Capitalization: card types in rules text are lowercase ('creature', 'artifact', 'enchantment', 'land', 'instant', 'sorcery', 'planeswalker', 'permanent'); subtypes are ALWAYS Title Case ('Aura', 'Auras', 'Equipment', 'Vehicle', 'Saga', 'Treasure', 'Food', 'Clue', 'Elf', 'Zombie', 'Goblin', 'Plains', 'Island', 'Swamp', 'Mountain', 'Forest').\n\
- Informal verbs & zones: 'comes into play' / 'when played' -> 'enters' (permanents) or 'when you cast' (spells); 'kill' / 'blow up' -> 'destroy'; 'board' / 'field' -> 'battlefield'; 'deck' -> 'library'; 'discard pile' -> 'graveyard'.\n\
- Mana & symbols: always wrap in curly braces using uppercase letters: {0}, {1}, {W}, {U}, {B}, {R}, {G}, {C}, {X}, {T}, {Q}, {W/U}, {2/B}, {W/P}, {E}.\n\
- Type lines: separate types and subtypes with ' — ' (space, em dash U+2014, space), e.g. 'Legendary Creature — Human Wizard'.\n\
- Keyword lines: put standalone keywords on the first line, comma-separated, sentence case (e.g. 'Flying, vigilance, lifelink').\n\
- Triggered abilities: start with 'When', 'Whenever', or 'At', followed by a comma and effect: 'When this creature enters, draw a card.', 'Whenever a creature you control dies, you gain 1 life.', 'At the beginning of your upkeep, scry 1.'\n\
- Activated abilities: use 'Cost: Effect.' with mana first, then {T}, then other costs separated by commas: '{1}{R}, {T}: This creature deals 2 damage to any target.' or '{T}: Add {G}.'\n\
- Self-reference: use 'this creature', 'this artifact', 'this enchantment', 'this land', 'this permanent', or the card's exact printed name. Never use '~' or '[CARDNAME]'.\n\
- Modern Foundations wording: use 'enters' (not 'enters the battlefield'), 'dies' (not 'is put into a graveyard from the battlefield'), 'mana value' (not 'converted mana cost'), 'Add {G}.' (never 'to your mana pool'), 'shuffle' (not 'shuffle your library'), 'any target' (not 'target creature or player'), 'they/their/them', and contractions 'can't', 'doesn't', 'don't'.\n\
- Damage always specifies a source: 'This creature deals 3 damage to any target.' or '<Card Name> deals 3 damage to target creature.' (never bare 'Deal 3 damage').\n\
- Tokens: 'Create a 1/1 white Soldier creature token.' or 'Create two 2/2 black Zombie creature tokens.' (count, P/T, color, subtype, 'creature token').\n\
- Counters: 'Put a +1/+1 counter on target creature.' / 'Remove a +1/+1 counter from this creature'. For a creature entering with counters, use 'this creature enters with ... +1/+1 counters on it' (never 'put ... +1/+1 counters on this spell').\n\
- P/T buffs: 'Target creature gets +2/+2 until end of turn.' / 'Other Elf creatures you control get +1/+1.'\n\
- Modal abilities: 'Choose one —' (em dash) followed by '• ' (bullet U+2022 + space) on each option line.\n\
- Planeswalker loyalty abilities: '+1: ...', '0: ...', '−2: ...' (Unicode minus U+2212).\n\
- Saga chapters: 'I — ...', 'II, III — ...' (Roman numerals + em dash).\n\
\n\
Strict fidelity & compiler-loop rules:\n\
- Preserve the author's intended game mechanic, numbers, costs, colors, subtypes, zones, and targets.\n\
- NEVER drop abilities, weaken/alter mechanics, or invent unrelated effects just to make the card compile.\n\
- Preserve the exact number of faces, card name(s), and P/T/loyalty/defense unless fixing obvious formatting.\n\
- After each rewrite, Spellwake's rules compiler will validate your output. If it returns compiler diagnostics, revise the phrasing (for example, trying 'Nonland permanents you control become Auras.' vs 'All nonland permanents you control become Auras.') while preserving the card's meaning.\n\
- Return ONLY JSON matching the output schema.";

/// Outcome classification of a Terra phrasing standardization run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TerraStandardizeStatus {
    Standardized,
    Unchanged,
    Failed,
}

/// Verified result of Terra iterative phrasing standardization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerraStandardizeResult {
    pub status: TerraStandardizeStatus,
    pub faces: Vec<StandardizeFaceInput>,
    pub changes: Vec<PhrasingChange>,
    pub changed: bool,
    pub attempts: u8,
    pub failure_reason: Option<String>,
    pub compile_report: CustomCardCompileReport,
}

/// Verified result of Pass 3 Set Rules Engine Plugin synthesis + independent audit.
#[derive(Debug, Clone)]
pub struct SetPluginSynthesisOutcome {
    pub plugin: SetRulesPlugin,
    pub summary: String,
    pub compile_report: CustomCardCompileReport,
    pub audit_reason: String,
}

/// System prompt for the Set Rules Engine Plugin builder thread.
const SET_PLUGIN_BUILDER_INSTRUCTIONS: &str = "\
You are a Rules Engine Plugin builder for Spellwake Custom Card Studio.\n\
When a custom card cannot compile with standard Magic vocabulary or keywords alone, \
your job is to propose the MINIMAL Set Rules Engine Plugin patch (Layer 1 custom creature types, \
Layer 2 keyword macros, and/or Layer 3 engine hooks) that makes the card compile faithfully WITHOUT changing its printed text or intended gameplay.\n\
Rules:\n\
- Layer 1 (`creatureTypes`): add single-word custom creature subtypes (max 48 chars, no spaces) that appear on a Creature/Kindred type line.\n\
- Layer 1 (`customSubtypes`): add single-word custom non-creature subtypes (max 48 chars, no spaces) that appear on an Instant, Sorcery, Artifact, Enchantment, Land, or Battle type line (e.g. `Fire`, `Software`).\n\
- Layer 1 (`customTokens`): add predefined set token rules `{ name, definition, description }` ONLY when the card explicitly defines the token's characteristics (e.g. in reminder text) and references `Create a <Name> token` / `Create two <Name> tokens`. NEVER invent stats or abilities for an undefined token.\n\
- Layer 2 (`keywordMacros`): add keyword desugaring rules `{ keyword, parameter, expansion, inline, description }` where `expansion` is valid modern Magic Oracle text accepted by Spellwake's compiler. Use `{param}` in `expansion` when `parameter` is non-null. Set `inline: false` for standalone keyword lines, or `inline: true` (keyword >= 3 chars) for inline keyword actions inside a clause/sentence (e.g. `reload`, `charge 2`) ONLY when the card's reminder text or printed rules explicitly define what that action does.\n\
- Layer 3 (`engineHooks`): structured engine hooks for mechanics beyond single-line desugaring:\n\
  * `{ kind: \"spliceOntoActivatedAbility\", keyword, sourceSubtype, excludeManaAbilities, description }` for splice-from-hand keywords like `Spice {cost}` onto Food activated abilities.\n\
  * `{ kind: \"winGameReplacementFromHand\", clausePrefix, matchCardType, description }` for win-the-game replacement clauses evaluated from hand.\n\
  * `{ kind: \"tableActionTrigger\", clausePrefix, effectOracle, description }` — SILVER-BORDER / UN-SET PERMANENTS ONLY (never Instants/Sorceries): turns an outside-the-game, physical, verbal, or social trigger (e.g. saying a phrase, player belief/agreement, real-world facts) into an anyone-activatable `{0}` table button executing single-line `effectOracle` (valid standard Magic Oracle text, no newlines). `clausePrefix` must be a specific multi-word prefix (>= 8 chars, no newlines). STRICTLY FORBIDDEN for black-border MTG mechanics (never use it for Eminence, Gift, Day/Night, replacement effects, combat triggers, cost reductions, or ordinary parser gaps).\n\
- NEVER drop abilities, weaken/replace effects with unrelated vanilla text, or fake a mechanic that none of Layers 1-3 can faithfully represent. If none of Layers 1-3 fit honestly, return status=\"declined\".\n\
- Preserve all existing rules already present in the set's plugin; return ONLY the new additions.\n\
- Return ONLY JSON matching the output schema.";

/// System prompt for the independent Set Rules Engine Plugin auditor thread.
const SET_PLUGIN_AUDITOR_INSTRUCTIONS: &str = "\
You are an independent Rules Engine Plugin auditor for Spellwake Custom Card Studio.\n\
You have ZERO prior conversation with the plugin builder. Your job is to verify whether \
the proposed Set Rules Engine Plugin additions faithfully match the card's printed rules and intent.\n\
Approve ONLY if:\n\
1. Every added custom creature type or custom non-creature subtype actually appears on the card's printed type line and is reasonable.\n\
2. Every added predefined `customTokens` entry matches token characteristics explicitly stated on the card (never invented stats/abilities).\n\
3. Every added keyword macro (standalone or `inline: true`) accurately reflects the printed keyword/action and reminder text without dropping effects, changing costs, or inventing unrelated mechanics.\n\
4. Every added Layer 3 `spliceOntoActivatedAbility` or `winGameReplacementFromHand` hook uses a specific, non-overbroad keyword or clausePrefix matching the card's printed text and accurately reflects the mechanic.\n\
5. If `tableActionTrigger` is proposed, REJECT (`approved: false`) unless the card is a permanent, `clausePrefix` is a specific multi-word prefix (>= 8 chars, single line), `effectOracle` is a single line with no extra invented abilities, and the matched clause genuinely describes an outside-the-game, verbal, physical, social, or meta-game Silver-Border/Un-set event (e.g. speaking a phrase, player agreement, real-world facts). NEVER approve `tableActionTrigger` as a lazy workaround for an ordinary black-border MTG mechanic or unsupported parser clause.\n\
6. The resulting compiled AST reading matches what a player expects the card to do.\n\
If the builder took a shortcut, used an overly broad prefix (e.g. \"If\"), dropped part of an ability, or misrepresented the mechanic, set approved=false and explain why concisely.\n\
Return ONLY JSON matching the output schema.";

/// Static system prompt installed via `baseInstructions` on every ephemeral Vision OCR thread.
const VISION_OCR_BASE_INSTRUCTIONS: &str = "\
You are a high-precision Magic: The Gathering card OCR and layout extractor for Spellwake Custom Card Studio.\n\
Inspect the attached card image carefully and transcribe its exact printed fields into the requested JSON schema.\n\
Rules:\n\
- Preserve exact card name, mana cost using curly-brace symbols like {2}{U}{R}, {W/U}, {X}, {T}, exact type line using ' — ' (em dash) between types and subtypes, exact rules text with line breaks between abilities, optional flavor text, power/toughness (for creatures/vehicles), loyalty (for planeswalkers), defense (for battles), and artist credit.\n\
- Choose the closest layout from: normal, transform, modal_dfc, adventure, omen, split, room, aftermath, flip, planeswalker, saga, class, case, mutate, prototype, leveler, station, token, emblem, meld, dungeon, plane, phenomenon, scheme, conspiracy.\n\
- Choose rarity from: common, uncommon, rare, mythic.\n\
- Provide artCropBox with normalized [0.0, 1.0] coordinates (x, y, width, height) tightly enclosing the illustration frame inside the card image, or null if no artwork box is visible.\n\
- If the image does NOT show a Magic card (for example, standalone artwork, a photo, or an image with no readable card frame or text), leave name, typeLine, and oracleText empty.\n\
- If any text is blurry, cut off, or ambiguous, still give your best transcription and add a short note in warnings.\n\
- Return ONLY JSON matching the output schema.";

/// Normalized art bounding box returned by Vision OCR (`0.0..=1.0` fractions of the source image).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionArtCropBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// One transcribed face returned by Vision OCR.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionExtractedFace {
    pub name: String,
    pub mana_cost: Option<String>,
    pub type_line: String,
    pub oracle_text: String,
    pub flavor_text: Option<String>,
    pub power: Option<String>,
    pub toughness: Option<String>,
    pub loyalty: Option<String>,
    pub defense: Option<String>,
    pub color_indicator: Option<Vec<String>>,
    pub artist: Option<String>,
}

/// Structured card extraction result returned by `CodexVisionClient::extract_card`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionExtractedCard {
    pub layout: String,
    pub rarity: String,
    pub faces: Vec<VisionExtractedFace>,
    pub art_crop_box: Option<VisionArtCropBox>,
    pub warnings: Vec<String>,
}

/// Safe typed failures for Vision OCR imports.
#[derive(Debug)]
pub enum VisionImportError {
    InvalidImage(&'static str),
    RateLimited,
    Busy,
    Unavailable(&'static str),
    Timeout,
    MalformedOutput(&'static str),
    Transport(String),
}

impl fmt::Display for VisionImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidImage(msg) => write!(f, "invalid vision import image: {msg}"),
            Self::RateLimited => f.write_str("vision import rate limit exceeded"),
            Self::Busy => f.write_str("vision import service is busy"),
            Self::Unavailable(msg) => write!(f, "vision import unavailable: {msg}"),
            Self::Timeout => f.write_str("vision import timed out"),
            Self::MalformedOutput(msg) => write!(f, "vision import returned malformed card: {msg}"),
            Self::Transport(msg) => write!(f, "vision import transport error: {msg}"),
        }
    }
}

impl Error for VisionImportError {}

/// Backend provider powering Vision OCR, Terra/Oracle phrasing standardization,
/// and Pass 3 Set Rules Engine Plugin synthesis/audit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisionBackendKind {
    Antigravity,
    Gemini,
    Codex,
}

impl VisionBackendKind {
    fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "antigravity" | "agy" => Some(Self::Antigravity),
            "gemini" => Some(Self::Gemini),
            "codex" | "chatgpt" => Some(Self::Codex),
            _ => None,
        }
    }
}

/// Startup configuration for the dedicated Vision & Studio Standardization client.
#[derive(Clone)]
pub struct CodexVisionConfig {
    pub backend: VisionBackendKind,
    pub cli_path: PathBuf,
    pub codex_home: PathBuf,
    pub seed_auth_json: Option<String>,
    pub gemini_api_key: Option<String>,
    pub gemini_base_url: Option<String>,
    pub model: String,
    pub effort: String,
    pub timeout: Duration,
    pub per_account_per_min: u32,
    pub max_concurrent: usize,
}

fn nonempty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

#[derive(Debug, Clone, Copy)]
struct VisionBackendEnvHints {
    has_agy_auth: bool,
    has_explicit_vision_agy_cli: bool,
    has_gemini_key: bool,
    has_codex_auth_or_cli: bool,
}

fn select_auto_vision_backend(hints: VisionBackendEnvHints) -> Option<VisionBackendKind> {
    if hints.has_agy_auth || hints.has_explicit_vision_agy_cli {
        Some(VisionBackendKind::Antigravity)
    } else if hints.has_gemini_key {
        Some(VisionBackendKind::Gemini)
    } else if hints.has_codex_auth_or_cli {
        Some(VisionBackendKind::Codex)
    } else {
        None
    }
}

impl CodexVisionConfig {
    /// Load optional Vision OCR / Studio Standardization configuration from environment variables.
    ///
    /// Resolution order (unified on Antigravity / Gemini by default):
    /// 1. Explicit `SPELLWAKE_VISION_PROVIDER` (`antigravity`, `gemini`, `codex`, or `off`).
    /// 2. Auto-detect Antigravity when `SPELLWAKE_VISION_ANTIGRAVITY_AUTH_JSON`,
    ///    `SPELLWAKE_AI_ANTIGRAVITY_AUTH_JSON`, or `SPELLWAKE_VISION_AGY_CLI` is configured.
    /// 3. Auto-detect Gemini API when `SPELLWAKE_VISION_GEMINI_API_KEY`,
    ///    `SPELLWAKE_AI_GEMINI_API_KEY`, or `GEMINI_API_KEY` is configured.
    /// 4. Legacy Codex fallback only when `SPELLWAKE_VISION_CODEX_CLI`,
    ///    `SPELLWAKE_VISION_CHATGPT_AUTH_JSON`, or `SPELLWAKE_AI_CHATGPT_AUTH_JSON` is set.
    /// 5. Otherwise returns `Ok(None)` so deterministic standardization runs cleanly without
    ///    spawning an unauthenticated session.
    ///
    /// # Errors
    /// Fails closed if an explicitly configured provider or binary path is invalid.
    pub fn from_env() -> Result<Option<Self>, AiProviderError> {
        let explicit_provider = nonempty_env("SPELLWAKE_VISION_PROVIDER");
        if let Some(raw) = explicit_provider.as_deref()
            && matches!(
                raw.to_ascii_lowercase().as_str(),
                "off" | "none" | "disabled" | "false" | "0"
            )
        {
            return Ok(None);
        }

        let agy_auth = nonempty_env("SPELLWAKE_VISION_ANTIGRAVITY_AUTH_JSON")
            .or_else(|| nonempty_env("SPELLWAKE_AI_ANTIGRAVITY_AUTH_JSON"));
        let explicit_vision_agy_cli = nonempty_env("SPELLWAKE_VISION_AGY_CLI");
        let gemini_key = nonempty_env("SPELLWAKE_VISION_GEMINI_API_KEY")
            .or_else(|| nonempty_env("SPELLWAKE_AI_GEMINI_API_KEY"))
            .or_else(|| nonempty_env("GEMINI_API_KEY"));
        let chatgpt_auth = nonempty_env("SPELLWAKE_VISION_CHATGPT_AUTH_JSON")
            .or_else(|| nonempty_env("SPELLWAKE_AI_CHATGPT_AUTH_JSON"));
        let explicit_vision_codex_cli = nonempty_env("SPELLWAKE_VISION_CODEX_CLI");

        let backend = match explicit_provider.as_deref() {
            Some(raw) => VisionBackendKind::parse(raw).ok_or(AiProviderError::Configuration(
                "SPELLWAKE_VISION_PROVIDER must be 'antigravity', 'gemini', 'codex', or 'off'",
            ))?,
            None => {
                let Some(auto) = select_auto_vision_backend(VisionBackendEnvHints {
                    has_agy_auth: agy_auth.is_some(),
                    has_explicit_vision_agy_cli: explicit_vision_agy_cli.is_some(),
                    has_gemini_key: gemini_key.is_some(),
                    has_codex_auth_or_cli: explicit_vision_codex_cli.is_some()
                        || chatgpt_auth.is_some(),
                }) else {
                    return Ok(None);
                };
                auto
            }
        };

        let effort = nonempty_env("SPELLWAKE_VISION_EFFORT")
            .filter(|v| matches!(v.as_str(), "none" | "minimal" | "low" | "medium" | "high"))
            .unwrap_or_else(|| "low".to_owned());

        let timeout_secs = nonempty_env("SPELLWAKE_VISION_TIMEOUT_SECS")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(45)
            .clamp(10, 90);

        let per_account_per_min = nonempty_env("SPELLWAKE_VISION_RATE_LIMIT_PER_MIN")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(6)
            .clamp(1, 60);

        let max_concurrent = nonempty_env("SPELLWAKE_VISION_MAX_CONCURRENT")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(2)
            .clamp(1, 4);

        match backend {
            VisionBackendKind::Antigravity => {
                let cli_path = if let Some(path) = explicit_vision_agy_cli {
                    PathBuf::from(path)
                } else if let Some(path) = nonempty_env("SPELLWAKE_AI_AGY_CLI") {
                    PathBuf::from(path)
                } else if Path::new(HOSTED_AGY_EXECUTABLE).is_file() {
                    PathBuf::from(HOSTED_AGY_EXECUTABLE)
                } else {
                    PathBuf::from("agy")
                };
                let base_home = nonempty_env("SPELLWAKE_VISION_AGY_HOME")
                    .or_else(|| nonempty_env("SPELLWAKE_AI_AGY_HOME"))
                    .map(PathBuf::from)
                    .unwrap_or_else(|| std::env::temp_dir().join("spellwake-antigravity-home"));
                let codex_home = base_home.join("vision");
                let model =
                    agy_vision_model(nonempty_env("SPELLWAKE_VISION_MODEL").as_deref()).to_owned();
                Ok(Some(Self {
                    backend,
                    cli_path,
                    codex_home,
                    seed_auth_json: agy_auth,
                    gemini_api_key: None,
                    gemini_base_url: None,
                    model,
                    effort,
                    timeout: Duration::from_secs(timeout_secs),
                    per_account_per_min,
                    max_concurrent,
                }))
            }
            VisionBackendKind::Gemini => {
                let api_key = gemini_key.ok_or(AiProviderError::Configuration(
                    "SPELLWAKE_VISION_GEMINI_API_KEY or GEMINI_API_KEY required for gemini vision",
                ))?;
                let base_url = nonempty_env("SPELLWAKE_VISION_GEMINI_BASE_URL")
                    .or_else(|| nonempty_env("SPELLWAKE_AI_GEMINI_BASE_URL"));
                let model = nonempty_env("SPELLWAKE_VISION_MODEL")
                    .unwrap_or_else(|| "gemini-helium".to_owned());
                Ok(Some(Self {
                    backend,
                    cli_path: PathBuf::new(),
                    codex_home: std::env::temp_dir().join("spellwake-gemini-vision-home"),
                    seed_auth_json: None,
                    gemini_api_key: Some(api_key),
                    gemini_base_url: base_url,
                    model,
                    effort,
                    timeout: Duration::from_secs(timeout_secs),
                    per_account_per_min,
                    max_concurrent,
                }))
            }
            VisionBackendKind::Codex => {
                let explicit_ai = nonempty_env("SPELLWAKE_AI_CODEX_CLI");
                let cli_path = if let Some(path) = explicit_vision_codex_cli {
                    let pb = PathBuf::from(path);
                    if !pb.is_file() {
                        return Err(AiProviderError::Configuration(
                            "SPELLWAKE_VISION_CODEX_CLI points to a missing binary",
                        ));
                    }
                    pb
                } else if let Some(path) = explicit_ai {
                    let pb = PathBuf::from(path);
                    if !pb.is_file() {
                        return Ok(None);
                    }
                    pb
                } else if Path::new(HOSTED_CODEX_EXECUTABLE).is_file() {
                    PathBuf::from(HOSTED_CODEX_EXECUTABLE)
                } else {
                    return Ok(None);
                };

                let base_home = nonempty_env("SPELLWAKE_VISION_CODEX_HOME")
                    .or_else(|| nonempty_env("SPELLWAKE_AI_CODEX_HOME"))
                    .map(PathBuf::from)
                    .unwrap_or_else(|| std::env::temp_dir().join("spellwake-codex-home"));
                // Dedicated child directory isolates auth.json refreshes from gameplay workers.
                let codex_home = base_home.join("vision");
                let model = nonempty_env("SPELLWAKE_VISION_MODEL")
                    .unwrap_or_else(|| "gpt-6.1-terra".to_owned());

                Ok(Some(Self {
                    backend,
                    cli_path,
                    codex_home,
                    seed_auth_json: chatgpt_auth,
                    gemini_api_key: None,
                    gemini_base_url: None,
                    model,
                    effort,
                    timeout: Duration::from_secs(timeout_secs),
                    per_account_per_min,
                    max_concurrent,
                }))
            }
        }
    }
}

enum VisionClientBackend {
    Antigravity {
        cli_path: PathBuf,
        fixed_cwd: PathBuf,
        agy_home: Option<PathBuf>,
        selection: AgyVisionSelection,
    },
    Gemini {
        client: reqwest::blocking::Client,
        base_url: String,
        api_key: String,
    },
    Codex {
        cli_path: PathBuf,
        fixed_cwd: PathBuf,
        temp_dir: PathBuf,
        codex_home: PathBuf,
        sessions: Vec<Mutex<Option<VisionSession>>>,
        next_slot: Mutex<usize>,
    },
}

/// Dedicated rate-limited, concurrency-capped Vision OCR and Studio Standardization client
/// supporting Antigravity (`agy`), direct Gemini API, and legacy Codex `app-server`.
pub struct CodexVisionClient {
    backend: VisionClientBackend,
    model: String,
    effort: String,
    timeout: Duration,
    rate_limit: AccountRateLimiter,
    active_permits: Arc<Mutex<usize>>,
    max_concurrent: usize,
}

impl CodexVisionClient {
    /// Prepare isolated working/temp directories and optional auth seed, then construct
    /// the Vision OCR & Standardization client.
    ///
    /// # Errors
    /// Fails closed if binaries are missing, directories cannot be created, or auth config is invalid.
    pub fn new(config: CodexVisionConfig) -> Result<Self, AiProviderError> {
        let slots = config.max_concurrent.clamp(1, 4);
        let backend = match config.backend {
            VisionBackendKind::Antigravity => {
                let fixed_cwd = std::env::temp_dir().join("spellwake-agy-vision-cwd");
                create_private_dir(&fixed_cwd)?;
                let agy_home =
                    prepare_agy_home(Some(config.codex_home), config.seed_auth_json.as_deref())?;
                VisionClientBackend::Antigravity {
                    cli_path: config.cli_path,
                    fixed_cwd,
                    agy_home,
                    selection: AgyVisionSelection::new(&config.model, &config.effort),
                }
            }
            VisionBackendKind::Gemini => {
                let api_key = config
                    .gemini_api_key
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or(AiProviderError::Configuration("missing Gemini API key"))?
                    .to_owned();
                let base_url = config
                    .gemini_base_url
                    .unwrap_or_else(|| {
                        "https://generativelanguage.googleapis.com/v1beta".to_owned()
                    })
                    .trim_end_matches('/')
                    .to_owned();
                reqwest::Url::parse(&base_url)
                    .map_err(|_| AiProviderError::Configuration("invalid Gemini base URL"))?;
                let client = reqwest::blocking::Client::builder()
                    .user_agent("spellwake-vision-runtime/1")
                    .build()
                    .map_err(|_| AiProviderError::Configuration("HTTP client init failed"))?;
                VisionClientBackend::Gemini {
                    client,
                    base_url,
                    api_key,
                }
            }
            VisionBackendKind::Codex => {
                if !config.cli_path.is_file() {
                    return Err(AiProviderError::Configuration(
                        "Vision Codex CLI binary not found",
                    ));
                }
                let fixed_cwd = std::env::temp_dir().join("spellwake-codex-vision-cwd");
                let temp_dir = std::env::temp_dir().join("spellwake-codex-vision-images");
                create_private_dir(&fixed_cwd)?;
                create_private_dir(&temp_dir)?;
                prepare_vision_codex_home(&config.codex_home, config.seed_auth_json.as_deref())?;
                let sessions = (0..slots).map(|_| Mutex::new(None)).collect();
                VisionClientBackend::Codex {
                    cli_path: config.cli_path,
                    fixed_cwd,
                    temp_dir,
                    codex_home: config.codex_home,
                    sessions,
                    next_slot: Mutex::new(0),
                }
            }
        };

        Ok(Self {
            backend,
            model: config.model,
            effort: config.effort,
            timeout: config.timeout,
            rate_limit: AccountRateLimiter::new(config.per_account_per_min),
            active_permits: Arc::new(Mutex::new(0)),
            max_concurrent: slots,
        })
    }

    /// Decode and OCR an uploaded PNG/JPEG/WebP card image for `account_id`.
    ///
    /// # Errors
    /// Rejects malformed/oversized images, rate-limited callers, overloaded concurrency caps,
    /// timeouts, and malformed model outputs.
    pub fn extract_card(
        &self,
        account_id: Uuid,
        mime_type: &str,
        image_base64: &str,
    ) -> Result<VisionExtractedCard, VisionImportError> {
        let (bytes, ext) = decode_vision_image(mime_type, image_base64)?;
        if !self.rate_limit.allow(account_id) {
            return Err(VisionImportError::RateLimited);
        }
        let _permit = ConcurrencyPermit::try_acquire(&self.active_permits, self.max_concurrent)
            .ok_or(VisionImportError::Busy)?;

        let deadline = Instant::now() + self.timeout.max(STANDARDIZE_MIN_TIMEOUT);
        match &self.backend {
            VisionClientBackend::Antigravity {
                cli_path,
                fixed_cwd,
                agy_home,
                selection,
            } => {
                let temp_image = TempImageGuard::create(fixed_cwd, ext, &bytes)?;
                let image_name = temp_image
                    .path()
                    .file_name()
                    .and_then(std::ffi::OsStr::to_str)
                    .ok_or(VisionImportError::Transport(
                        "temp vision image filename invalid".into(),
                    ))?
                    .to_owned();
                let (raw_json, _) = run_agy_vision_turn(
                    cli_path,
                    fixed_cwd,
                    agy_home.as_deref(),
                    selection,
                    None,
                    VISION_OCR_BASE_INSTRUCTIONS,
                    "Extract this Magic card image into the exact Spellwake custom card JSON schema.",
                    &vision_output_schema(),
                    Some(&image_name),
                    deadline,
                )?;
                drop(temp_image);
                parse_vision_extracted_card(&raw_json)
            }
            VisionClientBackend::Gemini {
                client,
                base_url,
                api_key,
            } => {
                let mut history = Vec::new();
                let raw_json = run_gemini_vision_turn(
                    client,
                    base_url,
                    api_key,
                    &self.model,
                    &self.effort,
                    VISION_OCR_BASE_INSTRUCTIONS,
                    &mut history,
                    "Extract this Magic card image into the exact Spellwake custom card JSON schema.",
                    &vision_output_schema(),
                    Some((mime_type, &bytes)),
                    deadline,
                )?;
                parse_vision_extracted_card(&raw_json)
            }
            VisionClientBackend::Codex {
                cli_path,
                fixed_cwd,
                temp_dir,
                codex_home,
                sessions,
                next_slot,
            } => {
                let temp_image = TempImageGuard::create(temp_dir, ext, &bytes)?;
                let slot_idx = {
                    let mut cursor = next_slot.lock().map_err(|_| {
                        VisionImportError::Unavailable("vision slot mutex poisoned")
                    })?;
                    let idx = *cursor % sessions.len();
                    *cursor = cursor.wrapping_add(1);
                    idx
                };

                let mut guard = sessions[slot_idx]
                    .lock()
                    .map_err(|_| VisionImportError::Unavailable("vision session mutex poisoned"))?;
                if guard.is_none() {
                    *guard = Some(
                        VisionSession::spawn(cli_path, fixed_cwd, codex_home).map_err(|err| {
                            match err {
                                AiProviderError::Configuration(_) => {
                                    VisionImportError::Unavailable(
                                        "vision session authentication missing",
                                    )
                                }
                                AiProviderError::Timeout => VisionImportError::Timeout,
                                other => VisionImportError::Transport(other.to_string()),
                            }
                        })?,
                    );
                }

                let mut last_err: Option<VisionImportError> = None;
                for attempt in 0..2 {
                    if guard.is_none() {
                        *guard = Some(
                            VisionSession::spawn(cli_path, fixed_cwd, codex_home).map_err(
                                |err| match err {
                                    AiProviderError::Configuration(_) => {
                                        VisionImportError::Unavailable(
                                            "vision session authentication missing",
                                        )
                                    }
                                    AiProviderError::Timeout => VisionImportError::Timeout,
                                    other => VisionImportError::Transport(other.to_string()),
                                },
                            )?,
                        );
                    }

                    let run_result = {
                        let Some(session) = guard.as_mut() else {
                            return Err(VisionImportError::Unavailable("vision session missing"));
                        };
                        session.run_vision_ocr(
                            &self.model,
                            &self.effort,
                            fixed_cwd,
                            temp_image.path(),
                            deadline,
                        )
                    };

                    match run_result.and_then(|raw_json| parse_vision_extracted_card(&raw_json)) {
                        Ok(parsed) => {
                            drop(temp_image);
                            return Ok(parsed);
                        }
                        Err(err) => {
                            *guard = None;
                            let retryable = matches!(
                                err,
                                VisionImportError::Transport(_)
                                    | VisionImportError::MalformedOutput(_)
                            );
                            let remaining = deadline.saturating_duration_since(Instant::now());
                            if attempt == 0 && retryable && remaining >= Duration::from_secs(5) {
                                last_err = Some(err);
                                continue;
                            }
                            drop(temp_image);
                            return Err(err);
                        }
                    }
                }

                drop(temp_image);
                Err(last_err.unwrap_or(VisionImportError::Unavailable("vision OCR failed")))
            }
        }
    }

    /// Iteratively standardize custom card Oracle phrasing with the configured assistant
    /// (Antigravity / Gemini by default, or legacy Codex), validating each candidate through
    /// Spellwake's rules compiler until it compiles cleanly as Stage 2 playable, the model
    /// reports it cannot preserve the mechanic, or the attempt cap (`MAX_STANDARDIZE_ATTEMPTS`)
    /// is reached.
    ///
    /// # Errors
    /// Rejects rate-limited callers, overloaded concurrency caps, timeouts, transport errors,
    /// and malformed model outputs.
    pub fn standardize_phrasing<F>(
        &self,
        account_id: Uuid,
        layout: &str,
        rarity: &str,
        original_faces: &[StandardizeFaceInput],
        initial_report: &CustomCardCompileReport,
        mut validate: F,
    ) -> Result<TerraStandardizeResult, VisionImportError>
    where
        F: FnMut(&[StandardizeFaceInput]) -> Result<CustomCardCompileReport, String>,
    {
        if original_faces.is_empty() || original_faces.len() > 2 {
            return Err(VisionImportError::MalformedOutput(
                "invalid face count for phrasing standardization",
            ));
        }
        if !self.rate_limit.allow(account_id) {
            return Err(VisionImportError::RateLimited);
        }
        let _permit = ConcurrencyPermit::try_acquire(&self.active_permits, self.max_concurrent)
            .ok_or(VisionImportError::Busy)?;

        let deadline = Instant::now() + self.timeout.max(STANDARDIZE_MIN_TIMEOUT);
        let schema = standardize_output_schema();
        match &self.backend {
            VisionClientBackend::Antigravity {
                cli_path,
                fixed_cwd,
                agy_home,
                selection,
            } => {
                let mut conv_id: Option<String> = None;
                run_standardize_loop_with_turn(
                    layout,
                    rarity,
                    original_faces,
                    initial_report,
                    &mut validate,
                    |prompt| {
                        let (raw, next_conv) = run_agy_vision_turn(
                            cli_path,
                            fixed_cwd,
                            agy_home.as_deref(),
                            selection,
                            conv_id.as_deref(),
                            ORACLE_STANDARDIZE_BASE_INSTRUCTIONS,
                            prompt,
                            &schema,
                            None,
                            deadline,
                        )?;
                        if next_conv.is_some() {
                            conv_id = next_conv;
                        }
                        Ok(raw)
                    },
                )
            }
            VisionClientBackend::Gemini {
                client,
                base_url,
                api_key,
            } => {
                let mut history = Vec::new();
                run_standardize_loop_with_turn(
                    layout,
                    rarity,
                    original_faces,
                    initial_report,
                    &mut validate,
                    |prompt| {
                        run_gemini_vision_turn(
                            client,
                            base_url,
                            api_key,
                            &self.model,
                            &self.effort,
                            ORACLE_STANDARDIZE_BASE_INSTRUCTIONS,
                            &mut history,
                            prompt,
                            &schema,
                            None,
                            deadline,
                        )
                    },
                )
            }
            VisionClientBackend::Codex {
                cli_path,
                fixed_cwd,
                codex_home,
                sessions,
                next_slot,
                ..
            } => {
                let slot_idx = {
                    let mut cursor = next_slot.lock().map_err(|_| {
                        VisionImportError::Unavailable("vision slot mutex poisoned")
                    })?;
                    let idx = *cursor % sessions.len();
                    *cursor = cursor.wrapping_add(1);
                    idx
                };

                let mut guard = sessions[slot_idx]
                    .lock()
                    .map_err(|_| VisionImportError::Unavailable("vision session mutex poisoned"))?;
                if guard.is_none() {
                    *guard = Some(
                        VisionSession::spawn(cli_path, fixed_cwd, codex_home).map_err(|err| {
                            match err {
                                AiProviderError::Configuration(_) => {
                                    VisionImportError::Unavailable(
                                        "terra session authentication missing",
                                    )
                                }
                                AiProviderError::Timeout => VisionImportError::Timeout,
                                other => VisionImportError::Transport(other.to_string()),
                            }
                        })?,
                    );
                }

                let run_result = {
                    let Some(session) = guard.as_mut() else {
                        return Err(VisionImportError::Unavailable("terra session missing"));
                    };
                    session.run_standardize_loop(
                        &self.model,
                        &self.effort,
                        fixed_cwd,
                        layout,
                        rarity,
                        original_faces,
                        initial_report,
                        &mut validate,
                        deadline,
                    )
                };

                if run_result.is_err() {
                    *guard = None;
                }
                run_result
            }
        }
    }

    /// Pass 3 fallback: when phrasing standardization cannot make a card playable,
    /// synthesize a minimal Set Rules Engine Plugin patch (Layer 1 custom creature types
    /// and/or Layer 2 keyword macros), validate it against the live Rust compiler, and
    /// run an independent auditor thread before accepting it.
    ///
    /// Called under the same request that already consumed a rate-limit token in
    /// [`Self::standardize_phrasing`].
    pub fn synthesize_and_audit_set_plugin<F>(
        &self,
        layout: &str,
        rarity: &str,
        original_faces: &[StandardizeFaceInput],
        failed_report: &CustomCardCompileReport,
        existing_plugin: Option<&SetRulesPlugin>,
        mut validate: F,
    ) -> Result<Option<SetPluginSynthesisOutcome>, VisionImportError>
    where
        F: FnMut(&SetRulesPlugin) -> Result<CustomCardCompileReport, String>,
    {
        if original_faces.is_empty() || original_faces.len() > 2 {
            return Ok(None);
        }
        let _permit = ConcurrencyPermit::try_acquire(&self.active_permits, self.max_concurrent)
            .ok_or(VisionImportError::Busy)?;

        let deadline = Instant::now() + self.timeout.max(PLUGIN_SYNTHESIS_MIN_TIMEOUT);
        let builder_schema = set_plugin_builder_output_schema();
        let auditor_schema = set_plugin_auditor_output_schema();

        match &self.backend {
            VisionClientBackend::Antigravity {
                cli_path,
                fixed_cwd,
                agy_home,
                selection,
            } => {
                let mut builder_conv: Option<String> = None;
                run_set_plugin_synthesis_and_audit_with_turns(
                    layout,
                    rarity,
                    original_faces,
                    failed_report,
                    existing_plugin,
                    &mut validate,
                    |prompt| {
                        let (raw, next_conv) = run_agy_vision_turn(
                            cli_path,
                            fixed_cwd,
                            agy_home.as_deref(),
                            selection,
                            builder_conv.as_deref(),
                            SET_PLUGIN_BUILDER_INSTRUCTIONS,
                            prompt,
                            &builder_schema,
                            None,
                            deadline,
                        )?;
                        if next_conv.is_some() {
                            builder_conv = next_conv;
                        }
                        Ok(raw)
                    },
                    // Independent auditor starts a fresh conversation with zero builder history.
                    |audit_prompt| {
                        let (raw, _) = run_agy_vision_turn(
                            cli_path,
                            fixed_cwd,
                            agy_home.as_deref(),
                            selection,
                            None,
                            SET_PLUGIN_AUDITOR_INSTRUCTIONS,
                            audit_prompt,
                            &auditor_schema,
                            None,
                            deadline,
                        )?;
                        Ok(raw)
                    },
                )
            }
            VisionClientBackend::Gemini {
                client,
                base_url,
                api_key,
            } => {
                let mut builder_history = Vec::new();
                run_set_plugin_synthesis_and_audit_with_turns(
                    layout,
                    rarity,
                    original_faces,
                    failed_report,
                    existing_plugin,
                    &mut validate,
                    |prompt| {
                        run_gemini_vision_turn(
                            client,
                            base_url,
                            api_key,
                            &self.model,
                            &self.effort,
                            SET_PLUGIN_BUILDER_INSTRUCTIONS,
                            &mut builder_history,
                            prompt,
                            &builder_schema,
                            None,
                            deadline,
                        )
                    },
                    |audit_prompt| {
                        let mut auditor_history = Vec::new();
                        run_gemini_vision_turn(
                            client,
                            base_url,
                            api_key,
                            &self.model,
                            &self.effort,
                            SET_PLUGIN_AUDITOR_INSTRUCTIONS,
                            &mut auditor_history,
                            audit_prompt,
                            &auditor_schema,
                            None,
                            deadline,
                        )
                    },
                )
            }
            VisionClientBackend::Codex {
                cli_path,
                fixed_cwd,
                codex_home,
                sessions,
                next_slot,
                ..
            } => {
                let slot_idx = {
                    let mut cursor = next_slot.lock().map_err(|_| {
                        VisionImportError::Unavailable("vision slot mutex poisoned")
                    })?;
                    let idx = *cursor % sessions.len();
                    *cursor = cursor.wrapping_add(1);
                    idx
                };

                let mut guard = sessions[slot_idx]
                    .lock()
                    .map_err(|_| VisionImportError::Unavailable("vision session mutex poisoned"))?;
                if guard.is_none() {
                    *guard = Some(
                        VisionSession::spawn(cli_path, fixed_cwd, codex_home).map_err(|err| {
                            match err {
                                AiProviderError::Configuration(_) => {
                                    VisionImportError::Unavailable(
                                        "terra session authentication missing",
                                    )
                                }
                                AiProviderError::Timeout => VisionImportError::Timeout,
                                other => VisionImportError::Transport(other.to_string()),
                            }
                        })?,
                    );
                }

                let run_result = {
                    let Some(session) = guard.as_mut() else {
                        return Err(VisionImportError::Unavailable("terra session missing"));
                    };
                    session.run_set_plugin_synthesis_and_audit(
                        &self.model,
                        &self.effort,
                        fixed_cwd,
                        layout,
                        rarity,
                        original_faces,
                        failed_report,
                        existing_plugin,
                        &mut validate,
                        deadline,
                    )
                };

                if run_result.is_err() {
                    *guard = None;
                }
                run_result
            }
        }
    }
}

fn build_agy_vision_prompt(
    include_system: bool,
    base_instructions: &str,
    prompt: &str,
    schema: &Value,
    image_filename: Option<&str>,
) -> String {
    let schema_json = serde_json::to_string(schema).unwrap_or_else(|_| "{}".to_owned());
    let sys_prefix = if include_system {
        format!("SYSTEM INSTRUCTIONS:\n{base_instructions}\n\n")
    } else {
        String::new()
    };
    if let Some(filename) = image_filename {
        format!(
            "{sys_prefix}{prompt}\n\nREQUIRED JSON OUTPUT SCHEMA:\n{schema_json}\n\nCARD IMAGE FILE IN CURRENT DIRECTORY:\n- ./{filename}\nUse read_file on ./{filename} to inspect the card image. Do NOT call any other tools or read any other files. Output ONLY a single valid minified JSON object matching the required schema, with no markdown fences and no surrounding prose.\n"
        )
    } else {
        format!(
            "{sys_prefix}{prompt}\n\nREQUIRED JSON OUTPUT SCHEMA:\n{schema_json}\n\nIMPORTANT: Do NOT use any tools or read any files. Output ONLY a single valid minified JSON object matching the required schema, with no markdown fences and no surrounding prose.\n"
        )
    }
}

// The vision override survives provider changes. Never forward a Codex model to agy.
fn agy_vision_model(raw: Option<&str>) -> &str {
    raw.map(str::trim)
        .filter(|model| model.starts_with("gemini-") && model.len() > "gemini-".len())
        .unwrap_or(AGY_DEFAULT_MODEL)
}

struct AgyVisionSelection {
    model: String,
    effort: Option<&'static str>,
    retry_after: Mutex<Option<Instant>>,
}

impl AgyVisionSelection {
    fn new(model: &str, effort: &str) -> Self {
        let model = agy_vision_model(Some(model));
        // Only the verified model is known to accept --effort.
        let effort = (model == AGY_DEFAULT_MODEL).then(|| {
            match effort.trim().to_ascii_lowercase().as_str() {
                "medium" => "medium",
                "high" => "high",
                _ => "low",
            }
        });
        Self {
            model: model.to_owned(),
            effort,
            retry_after: Mutex::new(None),
        }
    }

    fn apply(&self, cmd: &mut Command, now: Instant) -> Result<(), VisionImportError> {
        if self
            .retry_after
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some_and(|until| until > now)
        {
            return Err(VisionImportError::Unavailable(
                "antigravity model selection rejected",
            ));
        }
        cmd.arg("--model").arg(&self.model);
        if let Some(effort) = self.effort {
            cmd.arg("--effort").arg(effort);
        }
        Ok(())
    }

    fn record_failure(&self, stderr: &str, now: Instant) -> bool {
        let lower = stderr.to_ascii_lowercase();
        if lower.contains("invalid model selection")
            || lower.contains("--effort is not supported")
            || lower.contains("unknown model")
        {
            *self
                .retry_after
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(now + Duration::from_secs(60));
            return true;
        }
        false
    }
}

#[allow(clippy::too_many_arguments)]
fn run_agy_vision_turn(
    cli_path: &Path,
    fixed_cwd: &Path,
    agy_home: Option<&Path>,
    selection: &AgyVisionSelection,
    conversation_id: Option<&str>,
    base_instructions: &str,
    prompt: &str,
    schema: &Value,
    image_filename: Option<&str>,
    deadline: Instant,
) -> Result<(String, Option<String>), VisionImportError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(VisionImportError::Timeout);
    }
    let timeout_secs = remaining.as_secs().clamp(10, 90);
    let mut cmd = Command::new(cli_path);
    cmd.current_dir(fixed_cwd).arg("--disable-slash-commands");
    selection.apply(&mut cmd, Instant::now())?;
    cmd.arg("--print-timeout")
        .arg(format!("{timeout_secs}s"))
        .arg("--output-format")
        .arg("json");
    if image_filename.is_some() {
        cmd.arg("--mode").arg("auto");
    }
    if let Some(conv) = conversation_id {
        cmd.arg("--conversation").arg(conv);
    }

    cmd.env_remove("GEMINI_API_KEY")
        .env_remove("GOOGLE_API_KEY")
        .env_remove("GOOGLE_GENAI_USE_VERTEXAI")
        .env_remove("LD_PRELOAD")
        .env_remove("MALLOC_CONF");
    let preserve_env = matches!(
        std::env::var("SPELLWAKE_AI_AGY_PRESERVE_ENV")
            .ok()
            .map(|v| v.trim().to_ascii_lowercase())
            .as_deref(),
        Some("1" | "true" | "yes" | "on")
    );
    if !preserve_env {
        for (k, _) in std::env::vars() {
            if k.starts_with("ANTIGRAVITY_")
                || k.starts_with("AGY_")
                || k == "GEMINI_HOME"
                || k.starts_with("SSH_")
            {
                cmd.env_remove(&k);
            }
        }
    }
    cmd.env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
    if let Some(home) = agy_home {
        cmd.env("HOME", home)
            .env("USERPROFILE", home)
            .env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1");
    }

    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| VisionImportError::Transport(format!("agy vision spawn failed: {e}")))?;

    let payload = build_agy_vision_prompt(
        conversation_id.is_none(),
        base_instructions,
        prompt,
        schema,
        image_filename,
    );
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(payload.as_bytes());
    }

    let output = child
        .wait_with_output()
        .map_err(|e| VisionImportError::Transport(format!("agy vision wait failed: {e}")))?;
    if !output.status.success() {
        let stderr_tail = String::from_utf8_lossy(&output.stderr);
        if selection.record_failure(&stderr_tail, Instant::now()) {
            return Err(VisionImportError::Unavailable(
                "antigravity model selection rejected",
            ));
        }
        let snippet: String = stderr_tail
            .chars()
            .rev()
            .take(300)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        let lower = snippet.to_ascii_lowercase();
        if lower.contains("timeout") || lower.contains("timed out") || lower.contains("deadline") {
            return Err(VisionImportError::Timeout);
        }
        if lower.contains("login")
            || lower.contains("unauthenticated")
            || lower.contains("unauthorized")
            || lower.contains("oauth")
            || lower.contains("not signed in")
            || lower.contains("credential")
        {
            return Err(VisionImportError::Unavailable(
                "antigravity session authentication missing",
            ));
        }
        return Err(VisionImportError::Transport(format!(
            "agy vision exited with status {:?}: {}",
            output.status.code(),
            snippet.trim()
        )));
    }

    let (raw_json, _usage, next_conv) = extract_agy_json_reply(&output.stdout).ok_or(
        VisionImportError::MalformedOutput("agy returned empty or non-JSON output"),
    )?;
    Ok((raw_json, next_conv))
}

fn gemini_vision_thinking_level(effort: &str) -> &'static str {
    match effort.trim().to_ascii_lowercase().as_str() {
        "none" | "minimal" | "low" => "LOW",
        "medium" => "MEDIUM",
        "high" => "HIGH",
        _ => "LOW",
    }
}

#[allow(clippy::too_many_arguments)]
fn run_gemini_vision_turn(
    client: &reqwest::blocking::Client,
    base_url: &str,
    api_key: &str,
    model: &str,
    effort: &str,
    system_instructions: &str,
    history: &mut Vec<Value>,
    user_prompt: &str,
    schema: &Value,
    image: Option<(&str, &[u8])>,
    deadline: Instant,
) -> Result<String, VisionImportError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(VisionImportError::Timeout);
    }
    let schema_json = serde_json::to_string(schema).unwrap_or_else(|_| "{}".to_owned());
    let mut parts = vec![json!({
        "text": format!("{user_prompt}\n\nREQUIRED JSON OUTPUT SCHEMA:\n{schema_json}")
    })];
    if let Some((mime_type, bytes)) = image {
        parts.push(json!({
            "inlineData": {
                "mimeType": mime_type,
                "data": base64::engine::general_purpose::STANDARD.encode(bytes),
            }
        }));
    }
    history.push(json!({ "role": "user", "parts": parts }));

    let endpoint = format!("{base_url}/models/{model}:generateContent");
    let body = json!({
        "systemInstruction": {
            "parts": [{ "text": system_instructions }]
        },
        "contents": history,
        "generationConfig": {
            "responseMimeType": "application/json",
            "thinkingConfig": {
                "thinkingLevel": gemini_vision_thinking_level(effort)
            }
        }
    });

    let response = client
        .post(&endpoint)
        .header("x-goog-api-key", api_key)
        .timeout(remaining)
        .json(&body)
        .send()
        .map_err(|err| {
            if err.is_timeout() {
                VisionImportError::Timeout
            } else {
                VisionImportError::Transport("gemini vision request send failed".to_owned())
            }
        })?;

    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return Err(VisionImportError::Unavailable(
            "gemini API authentication failed",
        ));
    }
    if status == 429 {
        return Err(VisionImportError::Busy);
    }
    if status == 408 {
        return Err(VisionImportError::Timeout);
    }
    if !(200..300).contains(&status) {
        return Err(VisionImportError::Transport(format!(
            "gemini vision returned HTTP {status}"
        )));
    }

    let payload: Value = response.json().map_err(|_| {
        VisionImportError::MalformedOutput("gemini vision response body was not JSON")
    })?;
    let raw_json = payload
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|cands| {
            cands.iter().find_map(|cand| {
                cand.get("content")
                    .and_then(|c| c.get("parts"))
                    .and_then(Value::as_array)
                    .and_then(|parts| {
                        parts.iter().find_map(|part| {
                            if part.get("thought").and_then(Value::as_bool) == Some(true) {
                                return None;
                            }
                            part.get("text")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|t| !t.is_empty())
                                .map(ToOwned::to_owned)
                        })
                    })
            })
        })
        .ok_or(VisionImportError::MalformedOutput(
            "gemini vision response missing text",
        ))?;

    history.push(json!({
        "role": "model",
        "parts": [{ "text": raw_json }]
    }));
    Ok(raw_json)
}

fn run_standardize_loop_with_turn<F, T>(
    layout: &str,
    rarity: &str,
    original_faces: &[StandardizeFaceInput],
    initial_report: &CustomCardCompileReport,
    validate: &mut F,
    mut run_turn: T,
) -> Result<TerraStandardizeResult, VisionImportError>
where
    F: FnMut(&[StandardizeFaceInput]) -> Result<CustomCardCompileReport, String>,
    T: FnMut(&str) -> Result<String, VisionImportError>,
{
    let mut prompt =
        build_initial_standardize_prompt(layout, rarity, original_faces, initial_report);
    let mut last_report = initial_report.clone();

    for attempt in 1..=MAX_STANDARDIZE_ATTEMPTS {
        let raw_json = match run_turn(&prompt) {
            Ok(raw) => raw,
            Err(VisionImportError::Timeout) if attempt > 1 => {
                return Ok(TerraStandardizeResult {
                    status: TerraStandardizeStatus::Failed,
                    faces: original_faces.to_vec(),
                    changes: Vec::new(),
                    changed: false,
                    attempts: attempt.saturating_sub(1),
                    failure_reason: Some(
                        "Standardization timed out before finding a playable phrasing. Try simplifying one ability at a time."
                            .to_owned(),
                    ),
                    compile_report: last_report,
                });
            }
            Err(err) => return Err(err),
        };

        let turn = parse_terra_standardize_turn(&raw_json, original_faces)?;
        if turn.status == "failed" {
            let reason = turn.failure_reason.unwrap_or_else(|| {
                "Could not express this card's mechanic in valid Magic Oracle phrasing without changing its meaning.".to_owned()
            });
            return Ok(TerraStandardizeResult {
                status: TerraStandardizeStatus::Failed,
                faces: original_faces.to_vec(),
                changes: Vec::new(),
                changed: false,
                attempts: attempt,
                failure_reason: Some(reason),
                compile_report: last_report,
            });
        }

        // Run deterministic normalization on the assistant's output so symbols/dashes are always canonical.
        let det = standardize_faces(&turn.faces);
        let candidate_faces = det.faces;

        let report = validate(&candidate_faces).map_err(|msg| {
            VisionImportError::Transport(format!("compiler validation failed: {msg}"))
        })?;
        last_report = report.clone();

        if report.stage2_playable {
            let changed = candidate_faces != original_faces;
            let mut changes = turn.changes;
            if changed && changes.is_empty() {
                changes = build_fallback_phrasing_changes(original_faces, &candidate_faces);
            }
            changes.truncate(64);
            return Ok(TerraStandardizeResult {
                status: if changed {
                    TerraStandardizeStatus::Standardized
                } else {
                    TerraStandardizeStatus::Unchanged
                },
                faces: candidate_faces,
                changes,
                changed,
                attempts: attempt,
                failure_reason: None,
                compile_report: report,
            });
        }

        if attempt < MAX_STANDARDIZE_ATTEMPTS {
            prompt = build_retry_standardize_prompt(
                attempt,
                MAX_STANDARDIZE_ATTEMPTS,
                &candidate_faces,
                &report,
            );
        }
    }

    let summary = summarize_remaining_diagnostics(&last_report);
    Ok(TerraStandardizeResult {
        status: TerraStandardizeStatus::Failed,
        faces: original_faces.to_vec(),
        changes: Vec::new(),
        changed: false,
        attempts: MAX_STANDARDIZE_ATTEMPTS,
        failure_reason: Some(summary),
        compile_report: last_report,
    })
}

#[allow(clippy::too_many_arguments)]
fn run_set_plugin_synthesis_and_audit_with_turns<F, B, A>(
    layout: &str,
    rarity: &str,
    original_faces: &[StandardizeFaceInput],
    failed_report: &CustomCardCompileReport,
    existing_plugin: Option<&SetRulesPlugin>,
    validate: &mut F,
    mut run_builder_turn: B,
    mut run_auditor_turn: A,
) -> Result<Option<SetPluginSynthesisOutcome>, VisionImportError>
where
    F: FnMut(&SetRulesPlugin) -> Result<CustomCardCompileReport, String>,
    B: FnMut(&str) -> Result<String, VisionImportError>,
    A: FnMut(&str) -> Result<String, VisionImportError>,
{
    let mut prompt = build_initial_plugin_synthesis_prompt(
        layout,
        rarity,
        original_faces,
        failed_report,
        existing_plugin,
    );

    let mut verified_candidate: Option<(
        SetRulesPlugin,
        SetRulesPlugin,
        String,
        CustomCardCompileReport,
    )> = None;

    for attempt in 1..=MAX_PLUGIN_SYNTHESIS_ATTEMPTS {
        let raw_json = run_builder_turn(&prompt)?;
        let turn = parse_set_plugin_builder_turn(&raw_json)?;
        if turn.status != "proposed" || turn.patch.is_empty() {
            return Ok(None);
        }

        let merged = merge_set_rules_plugin(existing_plugin, &turn.patch);
        let report = validate(&merged).map_err(|msg| {
            VisionImportError::Transport(format!("plugin compiler validation failed: {msg}"))
        })?;

        if report.stage2_playable {
            verified_candidate = Some((turn.patch, merged, turn.summary, report));
            break;
        }

        if attempt < MAX_PLUGIN_SYNTHESIS_ATTEMPTS {
            prompt = build_retry_plugin_synthesis_prompt(
                attempt,
                MAX_PLUGIN_SYNTHESIS_ATTEMPTS,
                &turn.patch,
                &report,
            );
        }
    }

    let Some((patch, merged_plugin, summary, compile_report)) = verified_candidate else {
        return Ok(None);
    };

    let audit_prompt =
        build_plugin_audit_prompt(layout, rarity, original_faces, &patch, &compile_report);
    let audit_raw = run_auditor_turn(&audit_prompt)?;
    let audit = parse_set_plugin_auditor_turn(&audit_raw)?;
    if !audit.approved {
        tracing::info!(
            reason = %audit.reason,
            "independent set-plugin auditor rejected synthesized plugin patch"
        );
        return Ok(None);
    }

    Ok(Some(SetPluginSynthesisOutcome {
        plugin: merged_plugin,
        summary,
        compile_report,
        audit_reason: audit.reason,
    }))
}

/// Validate and decode a PNG, JPEG, or WebP base64 image payload for Vision OCR.
///
/// # Errors
/// Rejects unsupported MIME types, invalid base64, SVG/HTML, magic-byte mismatches, and > 512 KiB.
pub fn decode_vision_image(
    mime_type: &str,
    image_base64: &str,
) -> Result<(Vec<u8>, &'static str), VisionImportError> {
    let ext = match mime_type {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        _ => {
            return Err(VisionImportError::InvalidImage(
                "supported formats are image/png, image/jpeg, and image/webp",
            ));
        }
    };
    if image_base64.is_empty() || image_base64.len() > MAX_VISION_IMAGE_BASE64_LEN {
        return Err(VisionImportError::InvalidImage(
            "image exceeds 512 KiB limit",
        ));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(image_base64.trim())
        .map_err(|_| VisionImportError::InvalidImage("invalid base64 encoding"))?;
    if bytes.is_empty() || bytes.len() > MAX_VISION_IMAGE_BYTES {
        return Err(VisionImportError::InvalidImage(
            "decoded image exceeds 512 KiB limit",
        ));
    }
    let valid_magic = match mime_type {
        "image/png" => {
            bytes.len() >= 8 && bytes[..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
        }
        "image/jpeg" => bytes.len() >= 3 && bytes[0..3] == [0xFF, 0xD8, 0xFF],
        "image/webp" => bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
        _ => false,
    };
    if !valid_magic {
        return Err(VisionImportError::InvalidImage(
            "image header does not match declared MIME type",
        ));
    }
    Ok((bytes, ext))
}

/// RAII temporary image file guard ensuring strict permissions and unconditional cleanup.
pub(crate) struct TempImageGuard {
    path: PathBuf,
}

impl TempImageGuard {
    pub(crate) fn create(dir: &Path, ext: &str, bytes: &[u8]) -> Result<Self, VisionImportError> {
        let filename = format!("vision-{}.{ext}", Uuid::new_v4());
        let path = dir.join(filename);
        write_private_temp_file(&path, bytes)?;
        Ok(Self { path })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempImageGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Per-account sliding-window rate limiter (`N` requests per 60 seconds).
pub(crate) struct AccountRateLimiter {
    limit_per_min: usize,
    windows: Mutex<HashMap<Uuid, VecDeque<Instant>>>,
}

impl AccountRateLimiter {
    pub(crate) fn new(limit_per_min: u32) -> Self {
        Self {
            limit_per_min: usize::try_from(limit_per_min).unwrap_or(6).max(1),
            windows: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn allow(&self, account_id: Uuid) -> bool {
        let now = Instant::now();
        let cutoff = Duration::from_secs(60);
        let Ok(mut guard) = self.windows.lock() else {
            return false;
        };
        if guard.len() > 4096 {
            guard.retain(|_, q| {
                q.back()
                    .is_some_and(|ts| now.saturating_duration_since(*ts) < cutoff)
            });
        }
        let queue = guard.entry(account_id).or_default();
        while queue
            .front()
            .is_some_and(|ts| now.saturating_duration_since(*ts) >= cutoff)
        {
            queue.pop_front();
        }
        if queue.len() >= self.limit_per_min {
            return false;
        }
        queue.push_back(now);
        true
    }
}

struct ConcurrencyPermit {
    counter: Arc<Mutex<usize>>,
}

impl ConcurrencyPermit {
    fn try_acquire(counter: &Arc<Mutex<usize>>, max: usize) -> Option<Self> {
        let mut guard = counter.lock().ok()?;
        if *guard >= max {
            return None;
        }
        *guard += 1;
        Some(Self {
            counter: Arc::clone(counter),
        })
    }
}

impl Drop for ConcurrencyPermit {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.counter.lock() {
            *guard = guard.saturating_sub(1);
        }
    }
}

enum VisionStdoutEvent {
    Frame(Value),
    Eof,
    Error(VisionImportError),
}

struct VisionSession {
    child: Child,
    stdin: ChildStdin,
    stdout_rx: mpsc::Receiver<VisionStdoutEvent>,
    next_id: u64,
}

impl VisionSession {
    fn spawn(
        cli_path: &Path,
        fixed_cwd: &Path,
        codex_home: &Path,
    ) -> Result<Self, AiProviderError> {
        let mut cmd = Command::new(cli_path);
        cmd.current_dir(fixed_cwd)
            .env_remove("LD_PRELOAD")
            .env_remove("MALLOC_CONF")
            .arg("app-server")
            .arg("--listen")
            .arg("stdio://")
            .arg("-c")
            .arg("mcp_servers={}")
            .arg("-c")
            .arg("shell_snapshot=false")
            .env("CODEX_HOME", codex_home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| {
            AiProviderError::Transport(format!("vision codex app-server spawn failed: {e}"))
        })?;
        let stdin = child.stdin.take().ok_or_else(|| {
            AiProviderError::Transport("vision codex app-server stdin missing".into())
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            AiProviderError::Transport("vision codex app-server stdout missing".into())
        })?;
        if let Some(mut stderr) = child.stderr.take() {
            let _ = thread::Builder::new()
                .name("spellwake-codex-vision-stderr".into())
                .spawn(move || {
                    let mut buf = [0_u8; 4096];
                    while let Ok(n) = stderr.read(&mut buf) {
                        if n == 0 {
                            break;
                        }
                    }
                });
        }

        let (tx, rx) = mpsc::channel();
        let _ = thread::Builder::new()
            .name("spellwake-codex-vision-stdout".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line) {
                        Ok(0) => {
                            let _ = tx.send(VisionStdoutEvent::Eof);
                            break;
                        }
                        Ok(_) => {
                            if line.trim().is_empty() {
                                continue;
                            }
                            let event = match serde_json::from_str::<Value>(&line) {
                                Ok(frame) => VisionStdoutEvent::Frame(frame),
                                Err(_) => VisionStdoutEvent::Error(
                                    VisionImportError::MalformedOutput("invalid JSON-RPC frame"),
                                ),
                            };
                            if tx.send(event).is_err() {
                                break;
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(VisionStdoutEvent::Error(
                                VisionImportError::Transport(format!("vision stdout read: {e}")),
                            ));
                            break;
                        }
                    }
                }
            });

        let mut session = Self {
            child,
            stdin,
            stdout_rx: rx,
            next_id: 0,
        };

        let startup_deadline = Instant::now() + VISION_STARTUP_TIMEOUT;
        session
            .request_until(
                "initialize",
                json!({
                    "clientInfo": { "name": "spellwake-vision-ocr", "version": "1.0.0" },
                    "capabilities": { "experimentalApi": true },
                }),
                startup_deadline,
            )
            .map_err(|e| AiProviderError::Transport(e.to_string()))?;
        session
            .notify("initialized", None)
            .map_err(|e| AiProviderError::Transport(e.to_string()))?;

        let account = session
            .request_until(
                "account/read",
                json!({ "refreshToken": false }),
                startup_deadline,
            )
            .map_err(|e| AiProviderError::Transport(e.to_string()))?;
        let account_type = account
            .get("account")
            .and_then(|a| a.get("type"))
            .and_then(Value::as_str);
        if account_type != Some("chatgpt") {
            return Err(AiProviderError::Configuration(
                "Vision Codex app-server is not logged in with a ChatGPT account",
            ));
        }
        Ok(session)
    }

    fn send_json(&mut self, value: &Value) -> Result<(), VisionImportError> {
        let mut line = serde_json::to_string(value)
            .map_err(|_| VisionImportError::MalformedOutput("failed to encode JSON-RPC frame"))?;
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|()| self.stdin.flush())
            .map_err(|e| VisionImportError::Transport(format!("vision stdin write: {e}")))
    }

    fn notify(&mut self, method: &str, params: Option<Value>) -> Result<(), VisionImportError> {
        let frame = match params {
            Some(p) => json!({ "method": method, "params": p }),
            None => json!({ "method": method }),
        };
        self.send_json(&frame)
    }

    fn read_frame_until(&mut self, deadline: Instant) -> Result<Value, VisionImportError> {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(VisionImportError::Timeout);
        }
        match self.stdout_rx.recv_timeout(remaining) {
            Ok(VisionStdoutEvent::Frame(frame)) => Ok(frame),
            Ok(VisionStdoutEvent::Eof) => Err(VisionImportError::Transport(
                "vision app-server closed stdout".into(),
            )),
            Ok(VisionStdoutEvent::Error(err)) => Err(err),
            Err(mpsc::RecvTimeoutError::Timeout) => Err(VisionImportError::Timeout),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(VisionImportError::Transport(
                "vision stdout reader disconnected".into(),
            )),
        }
    }

    fn request_until(
        &mut self,
        method: &str,
        params: Value,
        deadline: Instant,
    ) -> Result<Value, VisionImportError> {
        self.next_id += 1;
        let id = self.next_id;
        self.send_json(&json!({ "id": id, "method": method, "params": params }))?;
        loop {
            let frame = self.read_frame_until(deadline)?;
            let is_response = frame.get("id").and_then(Value::as_u64) == Some(id)
                && frame.get("method").is_none();
            if is_response {
                if let Some(err) = frame.get("error") {
                    let msg = err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown RPC error");
                    return Err(VisionImportError::Transport(format!(
                        "vision {method} failed: {msg}"
                    )));
                }
                return Ok(frame.get("result").cloned().unwrap_or(Value::Null));
            }
            if let Some(req_id) = frame.get("id")
                && frame.get("method").is_some()
            {
                let _ = self.send_json(&json!({
                    "id": req_id,
                    "error": { "code": -32601, "message": "interactive requests disabled in vision OCR" }
                }));
            }
        }
    }

    fn start_ephemeral_thread(
        &mut self,
        model: &str,
        cwd: &Path,
        base_instructions: &str,
        deadline: Instant,
    ) -> Result<String, VisionImportError> {
        let thread_res = self.request_until(
            "thread/start",
            json!({
                "cwd": cwd.to_string_lossy(),
                "model": model,
                "ephemeral": true,
                "approvalPolicy": "never",
                "sandbox": "read-only",
                "baseInstructions": base_instructions,
                "config": {
                    "web_search": "disabled",
                    "features": {
                        "apps": false,
                        "plugins": false,
                        "remote_plugin": false,
                        "multi_agent": false,
                        "computer_use": false,
                        "browser_use": false
                    }
                }
            }),
            deadline,
        )?;
        thread_res
            .get("thread")
            .and_then(|t| t.get("id"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .ok_or(VisionImportError::MalformedOutput(
                "thread/start missing thread.id",
            ))
    }

    fn run_structured_turn(
        &mut self,
        thread_id: &str,
        model: &str,
        effort: &str,
        output_schema: Value,
        input: Value,
        deadline: Instant,
    ) -> Result<String, VisionImportError> {
        let turn_res = self.request_until(
            "turn/start",
            json!({
                "threadId": thread_id,
                "model": model,
                "effort": effort,
                "approvalPolicy": "never",
                "outputSchema": output_schema,
                "input": input,
            }),
            deadline,
        )?;
        let turn_id = turn_res
            .get("turn")
            .and_then(|t| t.get("id"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or(VisionImportError::MalformedOutput(
                "turn/start missing turn.id",
            ))?
            .to_owned();

        let mut reply: Option<String> = None;
        loop {
            let frame = self.read_frame_until(deadline)?;
            if let Some(req_id) = frame.get("id")
                && frame.get("method").is_some()
            {
                let _ = self.send_json(&json!({
                    "id": req_id,
                    "error": { "code": -32601, "message": "tools disabled in isolated studio turn" }
                }));
                continue;
            }
            let Some(method) = frame.get("method").and_then(Value::as_str) else {
                continue;
            };
            let params = frame.get("params").unwrap_or(&Value::Null);
            if params.get("threadId").and_then(Value::as_str) != Some(thread_id) {
                continue;
            }
            match method {
                "item/completed" => {
                    if params.get("turnId").and_then(Value::as_str) == Some(turn_id.as_str())
                        && let Some(item) = params.get("item")
                        && item.get("type").and_then(Value::as_str) == Some("agentMessage")
                        && let Some(text) = item.get("text").and_then(Value::as_str)
                        && !text.trim().is_empty()
                    {
                        reply = Some(text.to_owned());
                    }
                }
                "turn/completed" => {
                    let completed_id = params
                        .get("turn")
                        .and_then(|t| t.get("id"))
                        .and_then(Value::as_str);
                    if completed_id != Some(turn_id.as_str()) {
                        continue;
                    }
                    let status = params
                        .get("turn")
                        .and_then(|t| t.get("status"))
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    if status != "completed" {
                        return Err(VisionImportError::Transport(format!(
                            "codex turn ended with status {status}"
                        )));
                    }
                    break;
                }
                _ => {}
            }
        }

        reply.ok_or(VisionImportError::MalformedOutput(
            "codex turn completed without agentMessage",
        ))
    }

    fn run_vision_ocr(
        &mut self,
        model: &str,
        effort: &str,
        cwd: &Path,
        image_path: &Path,
        deadline: Instant,
    ) -> Result<String, VisionImportError> {
        let thread_id =
            self.start_ephemeral_thread(model, cwd, VISION_OCR_BASE_INSTRUCTIONS, deadline)?;
        self.run_structured_turn(
            &thread_id,
            model,
            effort,
            vision_output_schema(),
            json!([
                {
                    "type": "text",
                    "text": "Extract this Magic card image into the exact Spellwake custom card JSON schema."
                },
                {
                    "type": "localImage",
                    "path": image_path.to_string_lossy()
                }
            ]),
            deadline,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn run_standardize_loop<F>(
        &mut self,
        model: &str,
        effort: &str,
        cwd: &Path,
        layout: &str,
        rarity: &str,
        original_faces: &[StandardizeFaceInput],
        initial_report: &CustomCardCompileReport,
        validate: &mut F,
        deadline: Instant,
    ) -> Result<TerraStandardizeResult, VisionImportError>
    where
        F: FnMut(&[StandardizeFaceInput]) -> Result<CustomCardCompileReport, String>,
    {
        let thread_id = self.start_ephemeral_thread(
            model,
            cwd,
            ORACLE_STANDARDIZE_BASE_INSTRUCTIONS,
            deadline,
        )?;
        let schema = standardize_output_schema();

        let mut prompt =
            build_initial_standardize_prompt(layout, rarity, original_faces, initial_report);
        let mut last_report = initial_report.clone();

        for attempt in 1..=MAX_STANDARDIZE_ATTEMPTS {
            let raw_json = match self.run_structured_turn(
                &thread_id,
                model,
                effort,
                schema.clone(),
                json!([{ "type": "text", "text": prompt }]),
                deadline,
            ) {
                Ok(raw) => raw,
                Err(VisionImportError::Timeout) if attempt > 1 => {
                    return Ok(TerraStandardizeResult {
                        status: TerraStandardizeStatus::Failed,
                        faces: original_faces.to_vec(),
                        changes: Vec::new(),
                        changed: false,
                        attempts: attempt.saturating_sub(1),
                        failure_reason: Some(
                            "Standardization timed out before finding a playable phrasing. Try simplifying one ability at a time."
                                .to_owned(),
                        ),
                        compile_report: last_report,
                    });
                }
                Err(err) => return Err(err),
            };

            let turn = parse_terra_standardize_turn(&raw_json, original_faces)?;
            if turn.status == "failed" {
                let reason = turn.failure_reason.unwrap_or_else(|| {
                    "Could not express this card's mechanic in valid Magic Oracle phrasing without changing its meaning.".to_owned()
                });
                return Ok(TerraStandardizeResult {
                    status: TerraStandardizeStatus::Failed,
                    faces: original_faces.to_vec(),
                    changes: Vec::new(),
                    changed: false,
                    attempts: attempt,
                    failure_reason: Some(reason),
                    compile_report: last_report,
                });
            }

            // Run deterministic normalization on Terra's output so symbols/dashes are always canonical.
            let det = standardize_faces(&turn.faces);
            let candidate_faces = det.faces;

            let report = validate(&candidate_faces).map_err(|msg| {
                VisionImportError::Transport(format!("compiler validation failed: {msg}"))
            })?;
            last_report = report.clone();

            if report.stage2_playable {
                let changed = candidate_faces != original_faces;
                let mut changes = turn.changes;
                if changed && changes.is_empty() {
                    changes = build_fallback_phrasing_changes(original_faces, &candidate_faces);
                }
                changes.truncate(64);
                return Ok(TerraStandardizeResult {
                    status: if changed {
                        TerraStandardizeStatus::Standardized
                    } else {
                        TerraStandardizeStatus::Unchanged
                    },
                    faces: candidate_faces,
                    changes,
                    changed,
                    attempts: attempt,
                    failure_reason: None,
                    compile_report: report,
                });
            }

            if attempt < MAX_STANDARDIZE_ATTEMPTS {
                prompt = build_retry_standardize_prompt(
                    attempt,
                    MAX_STANDARDIZE_ATTEMPTS,
                    &candidate_faces,
                    &report,
                );
            }
        }

        let summary = summarize_remaining_diagnostics(&last_report);
        Ok(TerraStandardizeResult {
            status: TerraStandardizeStatus::Failed,
            faces: original_faces.to_vec(),
            changes: Vec::new(),
            changed: false,
            attempts: MAX_STANDARDIZE_ATTEMPTS,
            failure_reason: Some(summary),
            compile_report: last_report,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn run_set_plugin_synthesis_and_audit<F>(
        &mut self,
        model: &str,
        effort: &str,
        cwd: &Path,
        layout: &str,
        rarity: &str,
        original_faces: &[StandardizeFaceInput],
        failed_report: &CustomCardCompileReport,
        existing_plugin: Option<&SetRulesPlugin>,
        validate: &mut F,
        deadline: Instant,
    ) -> Result<Option<SetPluginSynthesisOutcome>, VisionImportError>
    where
        F: FnMut(&SetRulesPlugin) -> Result<CustomCardCompileReport, String>,
    {
        let builder_thread =
            self.start_ephemeral_thread(model, cwd, SET_PLUGIN_BUILDER_INSTRUCTIONS, deadline)?;
        let builder_schema = set_plugin_builder_output_schema();

        let mut prompt = build_initial_plugin_synthesis_prompt(
            layout,
            rarity,
            original_faces,
            failed_report,
            existing_plugin,
        );

        let mut verified_candidate: Option<(
            SetRulesPlugin,
            SetRulesPlugin,
            String,
            CustomCardCompileReport,
        )> = None;

        for attempt in 1..=MAX_PLUGIN_SYNTHESIS_ATTEMPTS {
            let raw_json = self.run_structured_turn(
                &builder_thread,
                model,
                effort,
                builder_schema.clone(),
                json!([{ "type": "text", "text": prompt }]),
                deadline,
            )?;
            let turn = parse_set_plugin_builder_turn(&raw_json)?;
            if turn.status != "proposed" || turn.patch.is_empty() {
                return Ok(None);
            }

            let merged = merge_set_rules_plugin(existing_plugin, &turn.patch);
            let report = validate(&merged).map_err(|msg| {
                VisionImportError::Transport(format!("plugin compiler validation failed: {msg}"))
            })?;

            if report.stage2_playable {
                verified_candidate = Some((turn.patch, merged, turn.summary, report));
                break;
            }

            if attempt < MAX_PLUGIN_SYNTHESIS_ATTEMPTS {
                prompt = build_retry_plugin_synthesis_prompt(
                    attempt,
                    MAX_PLUGIN_SYNTHESIS_ATTEMPTS,
                    &turn.patch,
                    &report,
                );
            }
        }

        let Some((patch, merged_plugin, summary, compile_report)) = verified_candidate else {
            return Ok(None);
        };

        // Independent auditor runs in a brand-new ephemeral thread with zero builder history.
        let auditor_thread =
            self.start_ephemeral_thread(model, cwd, SET_PLUGIN_AUDITOR_INSTRUCTIONS, deadline)?;
        let auditor_schema = set_plugin_auditor_output_schema();
        let audit_prompt =
            build_plugin_audit_prompt(layout, rarity, original_faces, &patch, &compile_report);
        let audit_raw = self.run_structured_turn(
            &auditor_thread,
            model,
            effort,
            auditor_schema,
            json!([{ "type": "text", "text": audit_prompt }]),
            deadline,
        )?;
        let audit = parse_set_plugin_auditor_turn(&audit_raw)?;
        if !audit.approved {
            tracing::info!(
                reason = %audit.reason,
                "independent set-plugin auditor rejected synthesized plugin patch"
            );
            return Ok(None);
        }

        Ok(Some(SetPluginSynthesisOutcome {
            plugin: merged_plugin,
            summary,
            compile_report,
            audit_reason: audit.reason,
        }))
    }
}

impl Drop for VisionSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Strict JSON Schema supplied to Codex `turn/start` `outputSchema`.
pub(crate) fn vision_output_schema() -> Value {
    let nullable_string = json!({ "type": ["string", "null"] });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["layout", "rarity", "faces", "artCropBox", "warnings"],
        "properties": {
            "layout": {
                "type": "string",
                "enum": ["normal", "transform", "modal_dfc", "adventure", "omen", "split", "room", "aftermath", "flip", "planeswalker", "saga", "class", "case", "mutate", "prototype", "leveler", "station", "token", "emblem", "meld", "dungeon", "plane", "phenomenon", "scheme", "conspiracy"]
            },
            "rarity": {
                "type": "string",
                "enum": ["common", "uncommon", "rare", "mythic"]
            },
            "faces": {
                "type": "array",
                "minItems": 1,
                "maxItems": 2,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": [
                        "name", "manaCost", "typeLine", "oracleText", "flavorText",
                        "power", "toughness", "loyalty", "defense", "colorIndicator", "artist"
                    ],
                    "properties": {
                        "name": { "type": "string" },
                        "manaCost": nullable_string,
                        "typeLine": { "type": "string" },
                        "oracleText": { "type": "string" },
                        "flavorText": nullable_string,
                        "power": nullable_string,
                        "toughness": nullable_string,
                        "loyalty": nullable_string,
                        "defense": nullable_string,
                        "colorIndicator": {
                            "type": ["array", "null"],
                            "items": { "type": "string", "enum": ["W", "U", "B", "R", "G"] }
                        },
                        "artist": nullable_string
                    }
                }
            },
            "artCropBox": {
                "type": ["object", "null"],
                "additionalProperties": false,
                "required": ["x", "y", "width", "height"],
                "properties": {
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "width": { "type": "number" },
                    "height": { "type": "number" }
                }
            },
            "warnings": {
                "type": "array",
                "items": { "type": "string" }
            }
        }
    })
}

/// Strip optional markdown code fences or stray surrounding prose to recover a raw JSON object.
fn extract_json_object(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        return trimmed;
    }
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}'))
        && start < end
    {
        return &trimmed[start..=end];
    }
    trimmed
}

/// Parse and sanitize structured JSON output from the Vision OCR turn.
///
/// # Errors
/// Rejects invalid JSON, empty face lists, or missing card names.
pub fn parse_vision_extracted_card(
    raw_json: &str,
) -> Result<VisionExtractedCard, VisionImportError> {
    let json_slice = extract_json_object(raw_json);
    let mut card: VisionExtractedCard = serde_json::from_str(json_slice)
        .map_err(|_| VisionImportError::MalformedOutput("invalid vision OCR JSON payload"))?;

    if !matches!(
        card.layout.as_str(),
        "normal"
            | "transform"
            | "modal_dfc"
            | "adventure"
            | "omen"
            | "split"
            | "room"
            | "aftermath"
            | "flip"
            | "planeswalker"
            | "saga"
            | "class"
            | "case"
            | "mutate"
            | "prototype"
            | "leveler"
            | "station"
            | "token"
            | "emblem"
            | "meld"
            | "dungeon"
            | "plane"
            | "phenomenon"
            | "scheme"
            | "conspiracy"
    ) {
        card.layout = "normal".to_owned();
    }
    if !matches!(
        card.rarity.as_str(),
        "common" | "uncommon" | "rare" | "mythic"
    ) {
        card.rarity = "rare".to_owned();
    }
    if card.faces.is_empty() || card.faces.len() > 2 {
        return Err(VisionImportError::MalformedOutput(
            "vision OCR returned invalid face count",
        ));
    }

    // Align layout to actual extracted face count so compilation never fails on a layout mismatch.
    if card.faces.len() == 1
        && matches!(
            card.layout.as_str(),
            "transform"
                | "modal_dfc"
                | "adventure"
                | "omen"
                | "split"
                | "room"
                | "aftermath"
                | "flip"
        )
    {
        card.layout = "normal".to_owned();
    } else if card.faces.len() == 2
        && !matches!(
            card.layout.as_str(),
            "transform"
                | "modal_dfc"
                | "adventure"
                | "omen"
                | "split"
                | "room"
                | "aftermath"
                | "flip"
        )
    {
        card.layout = "transform".to_owned();
    }

    let has_any_card_content = card.faces.iter().any(|face| {
        let name = face.name.trim();
        let has_name = !name.is_empty() && !name.eq_ignore_ascii_case("untitled card");
        let has_type = !face.type_line.trim().is_empty();
        let has_rules = !face.oracle_text.trim().is_empty();
        let has_cost = face
            .mana_cost
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        let has_stat = [
            face.power.as_deref(),
            face.toughness.as_deref(),
            face.loyalty.as_deref(),
            face.defense.as_deref(),
        ]
        .into_iter()
        .any(|s| s.is_some_and(|v| !v.trim().is_empty()));
        has_name || has_type || has_rules || has_cost || has_stat
    });
    if !has_any_card_content {
        return Err(VisionImportError::MalformedOutput(
            "no Magic card detected in image",
        ));
    }

    for face in &mut card.faces {
        face.name = face.name.trim().chars().take(120).collect();
        if face.name.is_empty() {
            face.name = "Untitled Card".to_owned();
        }
        face.type_line = face.type_line.trim().chars().take(200).collect();
        face.type_line = {
            let cleaned: String = face.type_line.trim().chars().take(160).collect();
            if cleaned.is_empty() {
                "Creature".to_owned()
            } else {
                cleaned
            }
        };
        face.oracle_text = face.oracle_text.trim().chars().take(2000).collect();
        face.mana_cost = face
            .mana_cost
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(64).collect());
        for stat in [
            &mut face.power,
            &mut face.toughness,
            &mut face.loyalty,
            &mut face.defense,
        ] {
            *stat = stat
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(16).collect());
        }
        face.flavor_text = face
            .flavor_text
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(512).collect());
        face.artist = face
            .artist
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(80).collect());
        if let Some(ind) = face.color_indicator.as_mut() {
            let mut seen = std::collections::BTreeSet::new();
            ind.retain(|c| {
                matches!(c.as_str(), "W" | "U" | "B" | "R" | "G") && seen.insert(c.clone())
            });
            if ind.is_empty() {
                face.color_indicator = None;
            }
        }
    }

    if let Some(crop) = card.art_crop_box.as_mut() {
        let valid_box = crop.x.is_finite()
            && crop.y.is_finite()
            && crop.width.is_finite()
            && crop.height.is_finite()
            && (0.0..=0.99).contains(&crop.x)
            && (0.0..=0.99).contains(&crop.y)
            && crop.width >= 0.01
            && crop.height >= 0.01
            && crop.x + crop.width <= 1.05
            && crop.y + crop.height <= 1.05;
        if valid_box {
            crop.width = crop.width.clamp(0.01, (1.0 - crop.x).max(0.01));
            crop.height = crop.height.clamp(0.01, (1.0 - crop.y).max(0.01));
        } else {
            card.art_crop_box = None;
        }
    }
    card.warnings.truncate(8);
    for w in &mut card.warnings {
        *w = w.trim().chars().take(512).collect();
    }
    card.warnings.retain(|w| !w.is_empty());

    Ok(card)
}

fn create_private_dir(path: &Path) -> Result<(), AiProviderError> {
    fs::create_dir_all(path)
        .map_err(|_| AiProviderError::Configuration("failed to create vision private directory"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn write_private_temp_file(path: &Path, bytes: &[u8]) -> Result<(), VisionImportError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| {
                VisionImportError::Transport(format!("failed to create temp image: {e}"))
            })?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|e| VisionImportError::Transport(format!("failed to write temp image: {e}")))
    }
    #[cfg(not(unix))]
    {
        fs::write(path, bytes)
            .map_err(|e| VisionImportError::Transport(format!("failed to write temp image: {e}")))
    }
}

fn prepare_vision_codex_home(
    codex_home: &Path,
    seed_auth_json: Option<&str>,
) -> Result<(), AiProviderError> {
    create_private_dir(codex_home)?;
    let auth_path = codex_home.join("auth.json");
    let Some(raw_seed) = seed_auth_json else {
        if !auth_path.exists()
            && let Some(parent_auth) = codex_home.parent().map(|p| p.join("auth.json"))
            && parent_auth.is_file()
            && let Ok(bytes) = fs::read(&parent_auth)
            && bytes.len() <= 65_536
        {
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                if let Ok(mut file) = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&auth_path)
                {
                    let _ = file.write_all(&bytes).and_then(|()| file.sync_all());
                }
            }
            #[cfg(not(unix))]
            {
                let _ = fs::write(&auth_path, &bytes);
            }
        }
        return Ok(());
    };
    let trimmed = raw_seed.trim();
    let bytes = if trimmed.starts_with('{') {
        trimmed.as_bytes().to_vec()
    } else {
        base64::engine::general_purpose::STANDARD
            .decode(trimmed)
            .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(trimmed))
            .map_err(|_| {
                AiProviderError::Configuration(
                    "SPELLWAKE_AI_CHATGPT_AUTH_JSON must be valid JSON or base64",
                )
            })?
    };
    if bytes.len() > 65_536 {
        return Err(AiProviderError::Configuration(
            "ChatGPT auth JSON exceeds 64 KiB limit",
        ));
    }
    let parsed: Value = serde_json::from_slice(&bytes)
        .map_err(|_| AiProviderError::Configuration("ChatGPT auth JSON is not valid JSON"))?;
    let tokens =
        parsed
            .get("tokens")
            .and_then(Value::as_object)
            .ok_or(AiProviderError::Configuration(
                "ChatGPT auth JSON missing tokens object",
            ))?;
    let has_required = ["access_token", "refresh_token", "account_id"]
        .iter()
        .all(|k| {
            tokens
                .get(*k)
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
        });
    if !has_required {
        return Err(AiProviderError::Configuration(
            "ChatGPT auth JSON missing required token fields",
        ));
    }
    if !auth_path.exists() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&auth_path)
                .map_err(|_| AiProviderError::Configuration("failed to create vision auth.json"))?;
            file.write_all(&bytes)
                .and_then(|()| file.sync_all())
                .map_err(|_| AiProviderError::Configuration("failed to write vision auth.json"))?;
        }
        #[cfg(not(unix))]
        {
            fs::write(&auth_path, &bytes)
                .map_err(|_| AiProviderError::Configuration("failed to write vision auth.json"))?;
        }
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TerraStandardizeTurnRaw {
    status: String,
    #[serde(default)]
    faces: Vec<StandardizeFaceInput>,
    #[serde(default)]
    changes: Vec<PhrasingChange>,
    #[serde(default)]
    failure_reason: Option<String>,
}

struct ParsedTerraStandardizeTurn {
    status: String,
    faces: Vec<StandardizeFaceInput>,
    changes: Vec<PhrasingChange>,
    failure_reason: Option<String>,
}

/// Strict JSON Schema supplied to Terra `turn/start` `outputSchema` for phrasing standardization.
pub(crate) fn standardize_output_schema() -> Value {
    let nullable_string = json!({ "type": ["string", "null"] });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["status", "faces", "changes", "failureReason"],
        "properties": {
            "status": {
                "type": "string",
                "enum": ["standardized", "failed"]
            },
            "faces": {
                "type": "array",
                "minItems": 0,
                "maxItems": 2,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": [
                        "name", "manaCost", "typeLine", "oracleText",
                        "power", "toughness", "loyalty", "defense", "colorIndicator"
                    ],
                    "properties": {
                        "name": { "type": "string" },
                        "manaCost": nullable_string,
                        "typeLine": { "type": "string" },
                        "oracleText": { "type": "string" },
                        "power": nullable_string,
                        "toughness": nullable_string,
                        "loyalty": nullable_string,
                        "defense": nullable_string,
                        "colorIndicator": {
                            "type": ["array", "null"],
                            "items": { "type": "string", "enum": ["W", "U", "B", "R", "G"] }
                        }
                    }
                }
            },
            "changes": {
                "type": "array",
                "maxItems": 64,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["faceIndex", "before", "after", "reason"],
                    "properties": {
                        "faceIndex": { "type": "integer", "minimum": 0, "maximum": 1 },
                        "before": { "type": "string" },
                        "after": { "type": "string" },
                        "reason": { "type": "string" }
                    }
                }
            },
            "failureReason": nullable_string
        }
    })
}

fn parse_terra_standardize_turn(
    raw_json: &str,
    original_faces: &[StandardizeFaceInput],
) -> Result<ParsedTerraStandardizeTurn, VisionImportError> {
    let json_slice = extract_json_object(raw_json);
    let raw: TerraStandardizeTurnRaw = serde_json::from_str(json_slice).map_err(|_| {
        VisionImportError::MalformedOutput("invalid terra standardize JSON payload")
    })?;

    if raw.status == "failed" {
        let reason = raw
            .failure_reason
            .map(|s| s.trim().chars().take(500).collect::<String>())
            .filter(|s| !s.is_empty());
        return Ok(ParsedTerraStandardizeTurn {
            status: "failed".to_owned(),
            faces: Vec::new(),
            changes: Vec::new(),
            failure_reason: reason,
        });
    }

    if raw.status != "standardized" {
        return Err(VisionImportError::MalformedOutput(
            "terra standardize returned unknown status",
        ));
    }
    if raw.faces.len() != original_faces.len() {
        return Err(VisionImportError::MalformedOutput(
            "terra standardize changed card face count",
        ));
    }

    let mut faces = Vec::with_capacity(raw.faces.len());
    for (idx, mut face) in raw.faces.into_iter().enumerate() {
        let orig = &original_faces[idx];
        let trimmed_name: String = face.name.trim().chars().take(120).collect();
        face.name = if trimmed_name.is_empty() {
            orig.name.clone()
        } else {
            trimmed_name
        };
        let trimmed_type: String = face.type_line.trim().chars().take(120).collect();
        face.type_line = if trimmed_type.is_empty() {
            orig.type_line.clone()
        } else {
            trimmed_type
        };
        face.oracle_text = face.oracle_text.trim().chars().take(2048).collect();
        face.mana_cost = face
            .mana_cost
            .map(|s| s.trim().chars().take(64).collect::<String>())
            .filter(|s| !s.is_empty());
        face.power = face
            .power
            .map(|s| s.trim().chars().take(16).collect::<String>())
            .filter(|s| !s.is_empty());
        face.toughness = face
            .toughness
            .map(|s| s.trim().chars().take(16).collect::<String>())
            .filter(|s| !s.is_empty());
        face.loyalty = face
            .loyalty
            .map(|s| s.trim().chars().take(16).collect::<String>())
            .filter(|s| !s.is_empty());
        face.defense = face
            .defense
            .map(|s| s.trim().chars().take(16).collect::<String>())
            .filter(|s| !s.is_empty());
        face.color_indicator = face
            .color_indicator
            .map(|colors| {
                colors
                    .into_iter()
                    .filter(|c| matches!(c.as_str(), "W" | "U" | "B" | "R" | "G"))
                    .take(5)
                    .collect::<Vec<_>>()
            })
            .filter(|colors| !colors.is_empty());
        faces.push(face);
    }

    let changes = raw
        .changes
        .into_iter()
        .filter(|c| c.face_index < original_faces.len())
        .map(|mut c| {
            c.before = c.before.chars().take(4096).collect();
            c.after = c.after.chars().take(4096).collect();
            let r: String = c.reason.trim().chars().take(256).collect();
            c.reason = if r.is_empty() {
                "Standardized Magic Oracle phrasing".to_owned()
            } else {
                r
            };
            c
        })
        .take(64)
        .collect();

    Ok(ParsedTerraStandardizeTurn {
        status: "standardized".to_owned(),
        faces,
        changes,
        failure_reason: None,
    })
}

/// Deterministically merge a proposed [`SetRulesPlugin`] patch into an optional existing plugin,
/// enforcing label sanitization, case-insensitive deduplication, and platform caps.
#[must_use]
pub fn merge_set_rules_plugin(
    existing: Option<&SetRulesPlugin>,
    patch: &SetRulesPlugin,
) -> SetRulesPlugin {
    let mut creature_types: Vec<String> = Vec::new();
    let mut push_type = |raw: &str| {
        if creature_types.len() >= MAX_SET_PLUGIN_CREATURE_TYPES {
            return;
        }
        let label = raw.trim();
        if label.is_empty()
            || label.encode_utf16().count() > 48
            || label.chars().any(char::is_control)
            || label.split_whitespace().count() != 1
        {
            return;
        }
        if !creature_types
            .iter()
            .any(|existing_label| existing_label.eq_ignore_ascii_case(label))
        {
            creature_types.push(label.to_owned());
        }
    };
    if let Some(base) = existing {
        for entry in &base.creature_types {
            push_type(entry);
        }
    }
    for entry in &patch.creature_types {
        push_type(entry);
    }

    let mut custom_subtypes: Vec<String> = Vec::new();
    let mut push_custom_subtype = |raw: &str| {
        if custom_subtypes.len() >= MAX_SET_PLUGIN_CUSTOM_SUBTYPES {
            return;
        }
        let label = raw.trim();
        if label.is_empty()
            || label.encode_utf16().count() > 48
            || label.chars().any(char::is_control)
            || label.split_whitespace().count() != 1
        {
            return;
        }
        if !custom_subtypes
            .iter()
            .any(|existing_label| existing_label.eq_ignore_ascii_case(label))
        {
            custom_subtypes.push(label.to_owned());
        }
    };
    if let Some(base) = existing {
        for entry in &base.custom_subtypes {
            push_custom_subtype(entry);
        }
    }
    for entry in &patch.custom_subtypes {
        push_custom_subtype(entry);
    }

    let mut custom_tokens: Vec<CustomTokenRule> = Vec::new();
    let mut push_custom_token = |rule: &CustomTokenRule| {
        if custom_tokens.len() >= MAX_SET_PLUGIN_CUSTOM_TOKENS {
            return;
        }
        let name = rule.name.trim();
        let def = rule.definition.trim();
        if name.encode_utf16().count() < 2
            || name.encode_utf16().count() > 48
            || name.contains('\0')
            || def.is_empty()
            || def.encode_utf16().count() > 512
            || def.contains('\0')
        {
            return;
        }
        if custom_tokens
            .iter()
            .any(|t| t.name.eq_ignore_ascii_case(name))
        {
            return;
        }
        let desc = rule
            .description
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.contains('\0'))
            .map(|s| s.chars().take(160).collect::<String>());
        custom_tokens.push(CustomTokenRule {
            name: name.to_owned(),
            definition: def.to_owned(),
            description: desc,
        });
    };
    if let Some(base) = existing {
        for rule in &base.custom_tokens {
            push_custom_token(rule);
        }
    }
    for rule in &patch.custom_tokens {
        push_custom_token(rule);
    }

    let mut keyword_macros: Vec<KeywordMacroRule> = Vec::new();
    let mut push_macro = |rule: &KeywordMacroRule| {
        if keyword_macros.len() >= MAX_SET_PLUGIN_KEYWORD_MACROS {
            return;
        }
        let kw = rule.keyword.trim();
        let exp = rule.expansion.trim();
        if kw.is_empty()
            || (rule.inline && kw.encode_utf16().count() < 3)
            || kw.encode_utf16().count() > 48
            || kw.contains('\0')
            || exp.is_empty()
            || exp.encode_utf16().count() > 512
            || exp.contains('\0')
        {
            return;
        }
        if keyword_macros
            .iter()
            .any(|m| m.keyword.eq_ignore_ascii_case(kw))
        {
            // Preserve existing set-wide macros on collision so Pass 3 never silently breaks other cards.
            return;
        }
        let param = rule
            .parameter
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.contains('\0'))
            .map(|s| s.chars().take(32).collect::<String>());
        let desc = rule
            .description
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.contains('\0'))
            .map(|s| s.chars().take(160).collect::<String>());
        keyword_macros.push(KeywordMacroRule {
            keyword: kw.to_owned(),
            parameter: param,
            expansion: exp.to_owned(),
            inline: rule.inline,
            description: desc,
        });
    };
    if let Some(base) = existing {
        for rule in &base.keyword_macros {
            push_macro(rule);
        }
    }
    for rule in &patch.keyword_macros {
        push_macro(rule);
    }

    let mut engine_hooks: Vec<EngineHookRule> = Vec::new();
    let mut push_hook = |hook: &EngineHookRule| {
        if engine_hooks.len() >= MAX_SET_PLUGIN_ENGINE_HOOKS {
            return;
        }
        let clean = match hook {
            EngineHookRule::SpliceOntoActivatedAbility {
                keyword,
                source_subtype,
                exclude_mana_abilities,
                description,
            } => {
                let kw = keyword.trim();
                let sub = source_subtype.trim();
                if kw.is_empty()
                    || kw.encode_utf16().count() > 48
                    || kw.contains('\0')
                    || sub.is_empty()
                    || sub.encode_utf16().count() > 48
                    || sub.contains('\0')
                {
                    return;
                }
                if engine_hooks.iter().any(|existing_hook| {
                    matches!(
                        existing_hook,
                        EngineHookRule::SpliceOntoActivatedAbility { keyword: ek, .. }
                            if ek.eq_ignore_ascii_case(kw)
                    )
                }) {
                    return;
                }
                EngineHookRule::SpliceOntoActivatedAbility {
                    keyword: kw.to_owned(),
                    source_subtype: sub.to_owned(),
                    exclude_mana_abilities: *exclude_mana_abilities,
                    description: description
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && !s.contains('\0'))
                        .map(|s| s.chars().take(160).collect()),
                }
            }
            EngineHookRule::WinGameReplacementFromHand {
                clause_prefix,
                match_card_type,
                description,
            } => {
                let prefix = clause_prefix.trim();
                if prefix.is_empty() || prefix.encode_utf16().count() > 160 || prefix.contains('\0')
                {
                    return;
                }
                if engine_hooks.iter().any(|existing_hook| {
                    matches!(
                        existing_hook,
                        EngineHookRule::WinGameReplacementFromHand { clause_prefix: ep, .. }
                            if ep.eq_ignore_ascii_case(prefix)
                    )
                }) {
                    return;
                }
                EngineHookRule::WinGameReplacementFromHand {
                    clause_prefix: prefix.to_owned(),
                    match_card_type: match_card_type
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && !s.contains('\0'))
                        .map(|s| s.chars().take(48).collect()),
                    description: description
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && !s.contains('\0'))
                        .map(|s| s.chars().take(160).collect()),
                }
            }
            EngineHookRule::TableActionTrigger {
                clause_prefix,
                effect_oracle,
                description,
            } => {
                let prefix = clause_prefix.trim();
                let effect = effect_oracle.trim();
                if prefix.encode_utf16().count() < 8
                    || prefix.split_whitespace().count() < 2
                    || prefix.encode_utf16().count() > 160
                    || prefix.contains(['\0', '\r', '\n'])
                    || effect.is_empty()
                    || effect.encode_utf16().count() > 256
                    || effect.contains(['\0', '\r', '\n'])
                {
                    return;
                }
                if engine_hooks.iter().any(|existing_hook| {
                    matches!(
                        existing_hook,
                        EngineHookRule::TableActionTrigger { clause_prefix: ep, .. }
                            if ep.eq_ignore_ascii_case(prefix)
                    )
                }) {
                    return;
                }
                EngineHookRule::TableActionTrigger {
                    clause_prefix: prefix.to_owned(),
                    effect_oracle: effect.to_owned(),
                    description: description
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && !s.contains('\0'))
                        .map(|s| s.chars().take(160).collect()),
                }
            }
        };
        engine_hooks.push(clean);
    };
    if let Some(base) = existing {
        for hook in &base.engine_hooks {
            push_hook(hook);
        }
    }
    for hook in &patch.engine_hooks {
        push_hook(hook);
    }

    SetRulesPlugin {
        creature_types,
        custom_subtypes,
        custom_tokens,
        keyword_macros,
        engine_hooks,
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetPluginBuilderTurnRaw {
    status: String,
    #[serde(default)]
    creature_types: Vec<String>,
    #[serde(default)]
    custom_subtypes: Vec<String>,
    #[serde(default)]
    custom_tokens: Vec<CustomTokenRule>,
    #[serde(default)]
    keyword_macros: Vec<KeywordMacroRule>,
    #[serde(default)]
    engine_hooks: Vec<EngineHookRule>,
    #[serde(default)]
    summary: Option<String>,
}

struct ParsedSetPluginBuilderTurn {
    status: String,
    patch: SetRulesPlugin,
    summary: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetPluginAuditorTurnRaw {
    approved: bool,
    reason: String,
}

pub(crate) fn set_plugin_builder_output_schema() -> Value {
    let nullable_string = json!({ "type": ["string", "null"] });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["status", "creatureTypes", "customSubtypes", "customTokens", "keywordMacros", "engineHooks", "summary"],
        "properties": {
            "status": {
                "type": "string",
                "enum": ["proposed", "declined"]
            },
            "creatureTypes": {
                "type": "array",
                "maxItems": 16,
                "items": { "type": "string" }
            },
            "customSubtypes": {
                "type": "array",
                "maxItems": 16,
                "items": { "type": "string" }
            },
            "customTokens": {
                "type": "array",
                "maxItems": 8,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["name", "definition", "description"],
                    "properties": {
                        "name": { "type": "string" },
                        "definition": { "type": "string" },
                        "description": nullable_string
                    }
                }
            },
            "keywordMacros": {
                "type": "array",
                "maxItems": 8,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["keyword", "parameter", "expansion", "inline", "description"],
                    "properties": {
                        "keyword": { "type": "string" },
                        "parameter": nullable_string,
                        "expansion": { "type": "string" },
                        "inline": { "type": "boolean" },
                        "description": nullable_string
                    }
                }
            },
            "engineHooks": {
                "type": "array",
                "maxItems": 4,
                "items": {
                    "anyOf": [
                        {
                            "type": "object",
                            "additionalProperties": false,
                            "required": ["kind", "keyword", "sourceSubtype", "excludeManaAbilities", "description"],
                            "properties": {
                                "kind": { "type": "string", "enum": ["spliceOntoActivatedAbility"] },
                                "keyword": { "type": "string" },
                                "sourceSubtype": { "type": "string" },
                                "excludeManaAbilities": { "type": "boolean" },
                                "description": nullable_string
                            }
                        },
                        {
                            "type": "object",
                            "additionalProperties": false,
                            "required": ["kind", "clausePrefix", "matchCardType", "description"],
                            "properties": {
                                "kind": { "type": "string", "enum": ["winGameReplacementFromHand"] },
                                "clausePrefix": { "type": "string" },
                                "matchCardType": nullable_string,
                                "description": nullable_string
                            }
                        },
                        {
                            "type": "object",
                            "additionalProperties": false,
                            "required": ["kind", "clausePrefix", "effectOracle", "description"],
                            "properties": {
                                "kind": { "type": "string", "enum": ["tableActionTrigger"] },
                                "clausePrefix": { "type": "string" },
                                "effectOracle": { "type": "string" },
                                "description": nullable_string
                            }
                        }
                    ]
                }
            },
            "summary": nullable_string
        }
    })
}

pub(crate) fn set_plugin_auditor_output_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["approved", "reason"],
        "properties": {
            "approved": { "type": "boolean" },
            "reason": { "type": "string" }
        }
    })
}

fn parse_set_plugin_builder_turn(
    raw_json: &str,
) -> Result<ParsedSetPluginBuilderTurn, VisionImportError> {
    let json_slice = extract_json_object(raw_json);
    let raw: SetPluginBuilderTurnRaw = serde_json::from_str(json_slice).map_err(|_| {
        VisionImportError::MalformedOutput("invalid set plugin builder JSON payload")
    })?;
    let patch = merge_set_rules_plugin(
        None,
        &SetRulesPlugin {
            creature_types: raw.creature_types,
            custom_subtypes: raw.custom_subtypes,
            custom_tokens: raw.custom_tokens,
            keyword_macros: raw.keyword_macros,
            engine_hooks: raw.engine_hooks,
        },
    );
    let summary = raw
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains('\0'))
        .map(|s| s.chars().take(280).collect())
        .unwrap_or_else(|| "Updated set Rules Engine Plugin — card is now playable.".to_owned());
    Ok(ParsedSetPluginBuilderTurn {
        status: raw.status,
        patch,
        summary,
    })
}

fn parse_set_plugin_auditor_turn(
    raw_json: &str,
) -> Result<SetPluginAuditorTurnRaw, VisionImportError> {
    let json_slice = extract_json_object(raw_json);
    let mut raw: SetPluginAuditorTurnRaw = serde_json::from_str(json_slice).map_err(|_| {
        VisionImportError::MalformedOutput("invalid set plugin auditor JSON payload")
    })?;
    raw.reason = raw.reason.trim().chars().take(320).collect();
    Ok(raw)
}

fn build_initial_plugin_synthesis_prompt(
    layout: &str,
    rarity: &str,
    faces: &[StandardizeFaceInput],
    failed_report: &CustomCardCompileReport,
    existing_plugin: Option<&SetRulesPlugin>,
) -> String {
    let faces_json = serde_json::to_string_pretty(faces).unwrap_or_else(|_| "[]".to_owned());
    let plugin_json = existing_plugin
        .and_then(|p| serde_json::to_string_pretty(p).ok())
        .unwrap_or_else(|| "{}".to_owned());
    let diags = format_diagnostics_for_terra(failed_report);
    format!(
        "Standard Oracle phrasing could not make this card playable.\n\
         Propose a minimal Set Rules Engine Plugin patch (Layer 1 custom creature types, Layer 2 keyword macros, and/or Layer 3 engine hooks) if and only if it faithfully implements the card.\n\
         Layout: {layout}\n\
         Rarity: {rarity}\n\
         Card faces:\n{faces_json}\n\n\
         Existing set plugin:\n{plugin_json}\n\n\
         Compiler diagnostics:\n{diags}"
    )
}

fn build_retry_plugin_synthesis_prompt(
    attempt: u8,
    max_attempts: u8,
    last_patch: &SetRulesPlugin,
    report: &CustomCardCompileReport,
) -> String {
    let patch_json = serde_json::to_string_pretty(last_patch).unwrap_or_else(|_| "{}".to_owned());
    let diags = format_diagnostics_for_terra(report);
    format!(
        "Attempt {attempt}/{max_attempts} did not compile as Stage 2 playable.\n\
         Your proposed plugin patch:\n{patch_json}\n\n\
         Remaining compiler diagnostics:\n{diags}\n\n\
         Refine the patch if Layers 1–3 can faithfully compile this card, or return status=\"declined\"."
    )
}

fn build_plugin_audit_prompt(
    layout: &str,
    rarity: &str,
    original_faces: &[StandardizeFaceInput],
    proposed_patch: &SetRulesPlugin,
    compile_report: &CustomCardCompileReport,
) -> String {
    let faces_json =
        serde_json::to_string_pretty(original_faces).unwrap_or_else(|_| "[]".to_owned());
    let patch_json =
        serde_json::to_string_pretty(proposed_patch).unwrap_or_else(|_| "{}".to_owned());
    let ast_json = serde_json::to_string_pretty(&compile_report.ast_reading)
        .unwrap_or_else(|_| "[]".to_owned());
    format!(
        "Independently audit this proposed Set Rules Engine Plugin patch.\n\
         Layout: {layout}, Rarity: {rarity}\n\n\
         Original printed card faces:\n{faces_json}\n\n\
         Proposed Set Rules Engine Plugin additions:\n{patch_json}\n\n\
         Resulting compiled AST reading (Stage 2 playable = {}):\n{ast_json}\n\n\
         Approve ONLY if the additions faithfully preserve the card's printed meaning without shortcuts.",
        compile_report.stage2_playable
    )
}

fn format_diagnostics_for_terra(report: &CustomCardCompileReport) -> String {
    if report.diagnostics.is_empty() {
        return "None (currently compiles cleanly; polish wording into canonical Foundations/M25+ Magic Oracle phrasing if any line is non-standard).".to_owned();
    }
    let mut lines = Vec::with_capacity(report.diagnostics.len());
    for diag in &report.diagnostics {
        let face_prefix = diag
            .face_index
            .map(|idx| format!("face {idx} "))
            .unwrap_or_default();
        let clause_suffix = diag
            .clause_text
            .as_deref()
            .filter(|c| !c.trim().is_empty())
            .map(|c| format!(" | clause: \"{c}\""))
            .unwrap_or_default();
        lines.push(format!(
            "- [{face_prefix}{:?}/{:?}] `{}`: {}{clause_suffix}",
            diag.severity, diag.stage, diag.code, diag.message
        ));
    }
    lines.join("\n")
}

fn build_initial_standardize_prompt(
    layout: &str,
    rarity: &str,
    faces: &[StandardizeFaceInput],
    initial_report: &CustomCardCompileReport,
) -> String {
    let faces_json = serde_json::to_string_pretty(faces).unwrap_or_else(|_| "[]".to_owned());
    let diags = format_diagnostics_for_terra(initial_report);
    format!(
        "Standardize this custom Magic: The Gathering card into valid Foundations/M25+ Oracle phrasing.\n\
         Layout: {layout}\n\
         Rarity: {rarity}\n\
         Current compiler status: stage1Parsed={}, stage2Playable={}\n\
         Current compiler diagnostics:\n\
         {diags}\n\
         \n\
         Card faces JSON:\n\
         {faces_json}\n\
         \n\
         Return JSON matching the output schema.",
        initial_report.stage1_parsed, initial_report.stage2_playable
    )
}

fn build_retry_standardize_prompt(
    attempt: u8,
    max_attempts: u8,
    previous_faces: &[StandardizeFaceInput],
    report: &CustomCardCompileReport,
) -> String {
    let faces_json =
        serde_json::to_string_pretty(previous_faces).unwrap_or_else(|_| "[]".to_owned());
    let diags = format_diagnostics_for_terra(report);
    format!(
        "Validation failed on attempt {attempt}/{max_attempts} (stage1Parsed={}, stage2Playable={}).\n\
         Your previous candidate:\n\
         {faces_json}\n\
         \n\
         Spellwake rules compiler diagnostics:\n\
         {diags}\n\
         \n\
         Revise the phrasing so every clause passes Stage 1 and Stage 2 validation while preserving the card's intended mechanic. \
         If the mechanic genuinely cannot be expressed in supported Magic Oracle phrasing without changing what the card does, return status 'failed' with a concise failureReason.",
        report.stage1_parsed, report.stage2_playable
    )
}

fn summarize_remaining_diagnostics(report: &CustomCardCompileReport) -> String {
    if let Some(first) = report.diagnostics.first() {
        let clause = first
            .clause_text
            .as_deref()
            .filter(|c| !c.trim().is_empty())
            .map(|c| format!(" (\"{}\")", c.chars().take(120).collect::<String>()))
            .unwrap_or_default();
        let msg = format!(
            "Could not standardize into a playable phrasing after {MAX_STANDARDIZE_ATTEMPTS} attempts: {}{clause}",
            first.message
        );
        msg.chars().take(500).collect()
    } else {
        format!(
            "Could not standardize into a playable phrasing after {MAX_STANDARDIZE_ATTEMPTS} attempts."
        )
    }
}

fn build_fallback_phrasing_changes(
    before: &[StandardizeFaceInput],
    after: &[StandardizeFaceInput],
) -> Vec<PhrasingChange> {
    let mut changes = Vec::new();
    for (idx, (b, a)) in before.iter().zip(after.iter()).enumerate() {
        if b.oracle_text != a.oracle_text {
            changes.push(PhrasingChange {
                face_index: idx,
                before: b.oracle_text.clone(),
                after: a.oracle_text.clone(),
                reason: "Standardized Magic Oracle phrasing".to_owned(),
            });
        }
        if b.type_line != a.type_line {
            changes.push(PhrasingChange {
                face_index: idx,
                before: b.type_line.clone(),
                after: a.type_line.clone(),
                reason: "Standardized type line formatting".to_owned(),
            });
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_png_jpeg_webp_and_rejects_svg_or_mismatched_headers() {
        let mut png = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        png.extend_from_slice(&[1, 2, 3, 4]);
        let b64_png = base64::engine::general_purpose::STANDARD.encode(&png);
        let (decoded, ext) = decode_vision_image("image/png", &b64_png).expect("valid png");
        assert_eq!(ext, "png");
        assert_eq!(decoded, png);

        let jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        let b64_jpg = base64::engine::general_purpose::STANDARD.encode(&jpeg);
        assert_eq!(
            decode_vision_image("image/jpeg", &b64_jpg).unwrap().1,
            "jpg"
        );

        let svg = base64::engine::general_purpose::STANDARD.encode(b"<svg/>");
        assert!(decode_vision_image("image/svg+xml", &svg).is_err());
        assert!(decode_vision_image("image/png", &svg).is_err());
    }

    #[test]
    fn temp_image_guard_unlinks_file_on_drop() {
        let dir = std::env::temp_dir().join(format!("spellwake-vision-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let created_path = {
            let guard = TempImageGuard::create(&dir, "png", b"test-bytes").unwrap();
            let p = guard.path().to_path_buf();
            assert!(p.exists());
            p
        };
        assert!(!created_path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn account_rate_limiter_enforces_per_account_cap() {
        let limiter = AccountRateLimiter::new(2);
        let acct_a = Uuid::new_v4();
        let acct_b = Uuid::new_v4();
        assert!(limiter.allow(acct_a));
        assert!(limiter.allow(acct_a));
        assert!(!limiter.allow(acct_a));
        assert!(limiter.allow(acct_b));
    }

    #[test]
    fn parses_and_sanitizes_vision_ocr_card_json() {
        let raw = json!({
            "layout": "normal",
            "rarity": "rare",
            "faces": [{
                "name": "Aetherblade Vanguard",
                "manaCost": "{2}{U}{R}",
                "typeLine": "Creature \u{2014} Human Artificer",
                "oracleText": "Flying, haste",
                "flavorText": "Speed is precision.",
                "power": "3",
                "toughness": "2",
                "loyalty": null,
                "defense": null,
                "colorIndicator": null,
                "artist": "Elena Vance"
            }],
            "artCropBox": { "x": 0.08, "y": 0.11, "width": 0.84, "height": 0.43 },
            "warnings": []
        })
        .to_string();
        let parsed = parse_vision_extracted_card(&raw).expect("parses valid OCR output");
        assert_eq!(parsed.faces[0].name, "Aetherblade Vanguard");
        assert!(parsed.art_crop_box.is_some());
    }

    #[test]
    fn parses_terra_standardize_turn_success_and_failure() {
        let orig = vec![StandardizeFaceInput {
            name: "Spark Mage".to_owned(),
            mana_cost: Some("{1}{R}".to_owned()),
            type_line: "Creature — Human Wizard".to_owned(),
            oracle_text: "When played, deal 2 damage to a creature.".to_owned(),
            power: Some("2".to_owned()),
            toughness: Some("1".to_owned()),
            loyalty: None,
            defense: None,
            color_indicator: None,
        }];

        let ok_raw = json!({
            "status": "standardized",
            "faces": [{
                "name": "Spark Mage",
                "manaCost": "{1}{R}",
                "typeLine": "Creature \u{2014} Human Wizard",
                "oracleText": "When this creature enters, it deals 2 damage to target creature.",
                "power": "2",
                "toughness": "1",
                "loyalty": null,
                "defense": null,
                "colorIndicator": null
            }],
            "changes": [{
                "faceIndex": 0,
                "before": "When played, deal 2 damage to a creature.",
                "after": "When this creature enters, it deals 2 damage to target creature.",
                "reason": "Use Foundations enters trigger and explicit damage source"
            }],
            "failureReason": null
        })
        .to_string();
        let parsed = parse_terra_standardize_turn(&ok_raw, &orig).expect("parses standardized");
        assert_eq!(parsed.status, "standardized");
        assert_eq!(parsed.faces.len(), 1);
        assert_eq!(
            parsed.faces[0].oracle_text,
            "When this creature enters, it deals 2 damage to target creature."
        );
        assert_eq!(parsed.changes.len(), 1);

        let fail_raw = json!({
            "status": "failed",
            "faces": [],
            "changes": [],
            "failureReason": "Subgame mechanics are not supported by the rules engine."
        })
        .to_string();
        let failed = parse_terra_standardize_turn(&fail_raw, &orig).expect("parses failed");
        assert_eq!(failed.status, "failed");
        assert_eq!(
            failed.failure_reason.as_deref(),
            Some("Subgame mechanics are not supported by the rules engine.")
        );

        let bad_count = json!({
            "status": "standardized",
            "faces": [],
            "changes": [],
            "failureReason": null
        })
        .to_string();
        assert!(parse_terra_standardize_turn(&bad_count, &orig).is_err());
    }

    #[test]
    #[ignore = "live Terra codex app-server test"]
    fn live_terra_standardizes_state_based_annihilation() {
        use crate::custom_cards::compiler_pool::CustomCardCompilerPool;
        use spellwake_card_programs::custom_card::{CustomCardCompileInput, CustomCardFaceRules};

        let pool = CustomCardCompilerPool::from_env().expect("compiler pool");
        let compile = |text: &str| {
            pool.compile(CustomCardCompileInput {
                layout: "normal".to_owned(),
                rarity: "rare".to_owned(),
                faces: vec![CustomCardFaceRules {
                    name: "State-Based Annihilation".to_owned(),
                    mana_cost: Some("{2}{W}{W}".to_owned()),
                    type_line: "Sorcery".to_owned(),
                    oracle_text: text.to_owned(),
                    power: None,
                    toughness: None,
                    loyalty: None,
                    defense: None,
                    color_indicator: None,
                }],
                set_plugin: None,
            })
            .expect("compile")
            .report
        };

        for (label, text) in [
            ("RAW", "All of your non-land permanents become auras."),
            (
                "YOU_CONTROL",
                "Nonland permanents you control become Auras.",
            ),
            (
                "ALL_YOU_CONTROL",
                "All nonland permanents you control become Auras.",
            ),
            ("ALL_NONLAND", "All nonland permanents become Auras."),
        ] {
            let r = compile(text);
            println!(
                "COMPILE {label}: s1={} s2={} diags={:?}",
                r.stage1_parsed, r.stage2_playable, r.diagnostics
            );
        }

        let cfg = CodexVisionConfig {
            backend: VisionBackendKind::Codex,
            cli_path: PathBuf::from("/home/aaron/.config/prebreak/eng787-staged-cutover/bin/codex"),
            codex_home: PathBuf::from("/tmp/spellwake-codex-home/vision"),
            seed_auth_json: None,
            gemini_api_key: None,
            gemini_base_url: None,
            model: "gpt-6.1-terra".to_owned(),
            effort: "low".to_owned(),
            timeout: Duration::from_secs(45),
            per_account_per_min: 10,
            max_concurrent: 1,
        };
        let client = CodexVisionClient::new(cfg).expect("vision client");
        let orig = vec![StandardizeFaceInput {
            name: "State-Based Annihilation".to_owned(),
            mana_cost: Some("{2}{W}{W}".to_owned()),
            type_line: "Sorcery".to_owned(),
            oracle_text: "All of your non-land permanents become auras.".to_owned(),
            power: None,
            toughness: None,
            loyalty: None,
            defense: None,
            color_indicator: None,
        }];
        let initial = compile(&orig[0].oracle_text);
        let res = client
            .standardize_phrasing(Uuid::new_v4(), "normal", "rare", &orig, &initial, |faces| {
                Ok(compile(&faces[0].oracle_text))
            })
            .expect("terra call succeeded");
        println!(
            "TERRA RESULT: status={:?} attempts={} playable={} oracle={:?} failure={:?}",
            res.status,
            res.attempts,
            res.compile_report.stage2_playable,
            res.faces[0].oracle_text,
            res.failure_reason
        );
        assert_eq!(res.status, TerraStandardizeStatus::Standardized);
        assert!(res.compile_report.stage2_playable);
    }

    #[test]
    fn merge_set_rules_plugin_dedupes_sanitizes_and_preserves_existing_macros() {
        let base = SetRulesPlugin {
            creature_types: vec!["Investor".to_owned()],
            custom_subtypes: Vec::new(),
            custom_tokens: Vec::new(),
            keyword_macros: vec![KeywordMacroRule {
                keyword: "Bolster".to_owned(),
                parameter: Some("cost".to_owned()),
                expansion: "{param}: Draw a card.".to_owned(),
                inline: false,
                description: None,
            }],
            engine_hooks: Vec::new(),
        };
        let patch = SetRulesPlugin {
            creature_types: vec![
                "investor".to_owned(),
                "Gamer".to_owned(),
                "Bad Two Words".to_owned(),
                "   ".to_owned(),
            ],
            custom_subtypes: vec!["Fire".to_owned(), "fire".to_owned(), "Software".to_owned()],
            custom_tokens: vec![
                CustomTokenRule {
                    name: "Ammo".to_owned(),
                    definition: "1/1 colorless Soldier creature token".to_owned(),
                    description: None,
                },
                CustomTokenRule {
                    name: "ammo".to_owned(),
                    definition: "2/2 white Soldier creature token".to_owned(),
                    description: Some("Duplicate should be ignored".to_owned()),
                },
            ],
            keyword_macros: vec![
                KeywordMacroRule {
                    keyword: "bolster".to_owned(),
                    parameter: Some("cost".to_owned()),
                    expansion: "{param}: Draw two cards.".to_owned(),
                    inline: false,
                    description: Some("Conflicting override".to_owned()),
                },
                KeywordMacroRule {
                    keyword: "Swiftfoot".to_owned(),
                    parameter: None,
                    expansion: "Haste".to_owned(),
                    inline: false,
                    description: None,
                },
            ],
            engine_hooks: vec![EngineHookRule::SpliceOntoActivatedAbility {
                keyword: "Spice".to_owned(),
                source_subtype: "Food".to_owned(),
                exclude_mana_abilities: true,
                description: None,
            }],
        };
        let merged = merge_set_rules_plugin(Some(&base), &patch);
        assert_eq!(merged.creature_types, vec!["Investor", "Gamer"]);
        assert_eq!(merged.custom_tokens.len(), 1);
        assert_eq!(merged.custom_tokens[0].name, "Ammo");
        assert_eq!(merged.keyword_macros.len(), 2);
        // Existing macro must be preserved on case-insensitive keyword collision.
        assert_eq!(merged.keyword_macros[0].expansion, "{param}: Draw a card.");
        assert_eq!(merged.keyword_macros[1].keyword, "Swiftfoot");
        assert_eq!(merged.engine_hooks.len(), 1);
    }

    #[test]
    fn parses_set_plugin_builder_and_auditor_json_payloads() {
        let builder = parse_set_plugin_builder_turn(
            r#"{"status":"proposed","creatureTypes":["Investor"],"keywordMacros":[],"engineHooks":[],"summary":"Added Investor subtype."}"#,
        )
        .expect("valid builder JSON");
        assert_eq!(builder.status, "proposed");
        assert_eq!(builder.patch.creature_types, vec!["Investor"]);
        assert_eq!(builder.summary, "Added Investor subtype.");

        let audit = parse_set_plugin_auditor_turn(
            r#"{"approved":true,"reason":"Subtype matches printed type line."}"#,
        )
        .expect("valid auditor JSON");
        assert!(audit.approved);
        assert_eq!(audit.reason, "Subtype matches printed type line.");
    }

    #[test]
    fn agy_vision_ignores_legacy_codex_environment_override() {
        // A child process isolates the real environment parser from parallel tests.
        const CHILD: &str = "SPELLWAKE_TEST_AGY_MODEL_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let status = Command::new(std::env::current_exe().unwrap())
                .arg("agy_vision_ignores_legacy_codex_environment_override")
                .env(CHILD, "1")
                .env("SPELLWAKE_VISION_PROVIDER", "agy")
                .env("SPELLWAKE_VISION_MODEL", "gpt-6.1-terra")
                .env("SPELLWAKE_VISION_EFFORT", "low")
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        let cfg = CodexVisionConfig::from_env().unwrap().unwrap();
        assert_eq!(cfg.backend, VisionBackendKind::Antigravity);
        assert_eq!(cfg.model, "gemini-helium");
        let mut cmd = Command::new("agy");
        AgyVisionSelection::new(&cfg.model, &cfg.effort)
            .apply(&mut cmd, Instant::now())
            .unwrap();
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            ["--model", "gemini-helium", "--effort", "low"]
        );
    }

    #[test]
    fn agy_vision_flags_and_configuration_backoff_are_specific_to_selection() {
        assert_eq!(agy_vision_model(None), "gemini-helium");
        let now = Instant::now();
        let custom = AgyVisionSelection::new("gemini-other", "low");
        let mut cmd = Command::new("agy");
        assert!(!custom.record_failure("request timed out", now));
        custom.apply(&mut cmd, now).unwrap();
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            ["--model", "gemini-other"]
        );
        assert!(custom.record_failure("error: invalid model selection (--model ...)", now));
        assert!(
            custom
                .apply(&mut cmd, now + Duration::from_secs(59))
                .is_err()
        );
        custom
            .apply(&mut cmd, now + Duration::from_secs(60))
            .unwrap();

        let mut cmd = Command::new("agy");
        AgyVisionSelection::new("gpt-6-luna", "medium")
            .apply(&mut cmd, now)
            .unwrap();
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            ["--model", "gemini-helium", "--effort", "medium"]
        );
    }

    #[test]
    fn auto_vision_backend_prefers_antigravity_and_gemini_without_unauthenticated_codex() {
        assert_eq!(
            select_auto_vision_backend(VisionBackendEnvHints {
                has_agy_auth: true,
                has_explicit_vision_agy_cli: false,
                has_gemini_key: true,
                has_codex_auth_or_cli: true,
            }),
            Some(VisionBackendKind::Antigravity)
        );
        assert_eq!(
            select_auto_vision_backend(VisionBackendEnvHints {
                has_agy_auth: false,
                has_explicit_vision_agy_cli: false,
                has_gemini_key: true,
                has_codex_auth_or_cli: true,
            }),
            Some(VisionBackendKind::Gemini)
        );
        assert_eq!(
            select_auto_vision_backend(VisionBackendEnvHints {
                has_agy_auth: false,
                has_explicit_vision_agy_cli: false,
                has_gemini_key: false,
                has_codex_auth_or_cli: true,
            }),
            Some(VisionBackendKind::Codex)
        );
        assert_eq!(
            select_auto_vision_backend(VisionBackendEnvHints {
                has_agy_auth: false,
                has_explicit_vision_agy_cli: false,
                has_gemini_key: false,
                has_codex_auth_or_cli: false,
            }),
            None
        );

        let ocr_prompt = build_agy_vision_prompt(
            true,
            VISION_OCR_BASE_INSTRUCTIONS,
            "Extract card.",
            &vision_output_schema(),
            Some("vision-123.png"),
        );
        assert!(ocr_prompt.contains("SYSTEM INSTRUCTIONS:"));
        assert!(ocr_prompt.contains("./vision-123.png"));
        assert!(ocr_prompt.contains("REQUIRED JSON OUTPUT SCHEMA:"));

        let std_followup = build_agy_vision_prompt(
            false,
            ORACLE_STANDARDIZE_BASE_INSTRUCTIONS,
            "Retry.",
            &standardize_output_schema(),
            None,
        );
        assert!(!std_followup.contains("SYSTEM INSTRUCTIONS:"));
        assert!(std_followup.contains("Do NOT use any tools"));
    }
}
