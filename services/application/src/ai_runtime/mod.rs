//! Native Rust AI gameplay runtime supporting Normal AI (unlimited) and
//! Advanced AI (daily-quota-metered) tiers over `compact_v1` prompts,
//! scheduled pass delegation, atomic `cast-batch` execution, and pluggable
//! LLM providers (persistent ChatGPT-login Codex app-server, direct OpenAI
//! Responses API, and one-shot Codex CLI).
pub mod affordances;
pub mod chat_guard;
pub mod codex_app_server;
pub mod codex_vision;
pub mod compact;
pub mod driver;
pub mod knowledge;
pub mod langfuse;
pub mod lifecycle;
pub mod limited_driver;
mod opening;
pub mod provider;
pub mod quota;
pub mod scheduler;
pub mod screenshot;
pub mod triage;
pub mod worker_provider;

pub use affordances::{
    CastableSpell, ManaSourceInfo, ParsedManaCost, PriorityAffordances, auto_tap_plan,
    diagnose_rejection, fallback_command, order_mana_sources_preserving_instants,
    probe_priority_affordances,
};
pub use chat_guard::{
    ChatGuard, ChatThreatCategory, DEFAULT_CHAT_MIN_CLEAN_CONFIDENCE, DEFAULT_CHAT_SANITIZER_MODEL,
    JevChatVerdict, Layer0Hygiene, LegitimateProposalKind, MAX_MATCH_CHAT_ENTRIES,
    MAX_RAW_CHAT_CHARS, MAX_SANITIZED_GIST_CHARS, MAX_SENDER_HISTORY_WINDOW, MatchChatInbox,
    RawTableChatMessage, SanitizedChatEntry, build_chat_sanitizer_request, build_jev_chat_request,
    layer0_hygiene,
};
pub use codex_app_server::{CodexAppServerConfig, CodexAppServerProvider, HOSTED_CODEX_EXECUTABLE};
pub use codex_vision::{
    CodexVisionClient, CodexVisionConfig, TerraStandardizeResult, TerraStandardizeStatus,
    VisionArtCropBox, VisionExtractedCard, VisionExtractedFace, VisionImportError,
    merge_set_rules_plugin,
};
pub use driver::{AiRuntimeConfig, AiRuntimeService};
pub use knowledge::{
    HistoricalRevealView, KnowledgeSource, KnownOpponentHandCard, RevealStatusView,
    SeatKnowledgeLedger, SeatKnowledgeView, VisibleLibraryCard, VisibleLibraryPosition,
};
pub use langfuse::{
    AiFallbackRecord, AiGenerationRecord, LangfuseConfig, LangfuseLevel, LangfuseRecorder,
};
pub use lifecycle::AiControllerRegistry;
pub use limited_driver::{
    AiBetweenGameWorkItem, AiDeckbuildWorkItem, AiDraftPackCard, AiDraftWorkItem, AiPoolCard,
    DeckAllocationEntry, ValidatedDraftPick, ValidatedLimitedDeck, ValidatedSideboardPlan,
    build_draft_pick_request, build_limited_deckbuild_request, build_sideboard_request,
    decide_draft_pick, decide_limited_deckbuild, decide_sideboarding,
};
pub use provider::{
    AiDecisionProvider, AiModelRequest, AiModelResponse, AiProviderError, AiProviderKind,
    AiTierCatalog, AiTierModelConfig, AiUsage, AntigravityCliProvider, CodexCliProvider,
    GeminiResponsesProvider, HOSTED_AGY_EXECUTABLE, HybridTierProvider, OpenAiResponsesProvider,
    ReasoningEffort, StaticScriptedProvider, provider_from_env,
};
pub use quota::{AiQuotaStatus, AiTier, SetAiTierRequest};
pub use scheduler::{AiScheduler, PassGrant, ScheduleDecision, WakeCondition, WakeReason};
pub use triage::{
    DEFAULT_JEV_MIN_PASS_CONFIDENCE, DEFAULT_JEV_MODEL, DEFAULT_JEV_SYSTEMONE_URL,
    DecisionComplexity, JevEvalOutcome, JevSystemOneConfig, JevTriageConfig, JevTriageGate,
    TriageDecision, classify_boundary_complexity, dynamic_effort_enabled, effort_for_complexity,
};
pub use worker_provider::{
    AI_WORKER_DECIDE_PATH, AI_WORKER_GAME_SEAT_HEADER, AI_WORKER_PROBE_PATH,
    AI_WORKER_PROTOCOL_HEADER, AI_WORKER_PROTOCOL_VERSION, AI_WORKER_SCREENSHOT_PATH,
    AiWorkerBoundary, AiWorkerDecisionContext, AiWorkerDecisionRequest, AiWorkerDecisionResponse,
    AiWorkerProbeRequest, AiWorkerProbeResponse, AiWorkerProbeResult, AiWorkerPrompt,
    AiWorkerScheduling, AiWorkerScreenshotRequest, AiWorkerScreenshotResponse,
    AiWorkerScreenshotView, AiWorkerTelemetry, WorkerDecisionProvider, WorkerProviderConfig,
};

#[cfg(test)]
mod knowledge_tests;
#[cfg(test)]
mod tests;
