//! Universal composable rules toolbox.
//!
//! Provides the orthogonal core primitives shared by spells, abilities,
//! triggers, replacements, and custom cards:
//! - [`env`]: typed resolution binding frame (`ExecEnv`) with LKI snapshots.
//! - [`tags`]: generic object metadata tags/partitions, state tracks, and side-decks.
//! - [`query`]: composable player and object selector algebra.
//! - [`expr`]: composable boolean condition algebra integrated with `ValueExpr`.
//! - [`zone_op`]: unified zone-move / reveal / look / destroy / sacrifice / discard / mill pipeline.
//! - [`mutate`]: unified draw and permanent/object state mutation primitives.
//! - [`continuous`]: unified continuous effect, restriction, replacement, and emblem applicator.
//! - [`choice`]: unified interactive choice engine, history, and `ChoiceMade` event metadata.

pub mod choice;
pub mod continuous;
pub mod env;
pub mod expr;
pub mod life_damage;
pub mod mutate;
pub mod query;
pub mod stack_op;
pub mod tags;
pub mod zone_op;

pub use choice::{
    ChoiceCategory, ChoiceRecord, PromptChoiceFrame, PromptChoiceReply, PromptChoiceSpec,
    PromptDomain, ResolvedPromptDomain, SubtypeChoiceKind, validate_prompt_domain_reply,
    validate_prompt_reply,
};
pub use continuous::{ApplyContinuousSpec, ContinuousPayload};
pub use env::{BindingId, ExecEnv, ExecValue, ObjectSnapshot};
pub use expr::ConditionExpr;
pub use life_damage::{
    AdjustLifeSpec, ConjureDestination, ConjureSpec, DamageSourceQuery, DamageTargetQuery,
    DealDamageSpec, ExileIfDiesMode, LibraryTopAction, LifeOp, MutatePlayerSpec,
    NoteCharacteristicAction, PlanarDeckOp, PlayerDesignationOp, PlayerGameOutcome,
    PlayerKeywordAction, PlayerMutation, RandomEventOp, SecretChoiceDomain, TurnControlScope,
    TurnFlowOp, VoteDomain,
};
pub use mutate::{
    AttachOp, ControlOp, CopyPtTransform, CounterOp, DrawCardsSpec, EachCounterKindOp,
    GraveyardGrantedKeyword, IntensityAdjustment, KeywordZoneOp, MutateObjectSpec, ObjectCombatOp,
    ObjectMutation, ObjectStateMarkerOp, OrientationOp, StickerKind, TapStateOp, TokenAttachOp,
    TokenCopyModification, TokenCopySpec,
};
pub use query::{
    NameExtremumKind, ObjectQuery, PlayerDesignation, PlayerExtremumStat, PlayerSelector,
    QuerySlice, QueryZone,
};
pub use stack_op::{
    CounterDestination, ImmediateCastSpec, NamedCardCopySpec, StackOpKind, StackOpSpec,
    StackTargetSelector,
};
pub use tags::{
    ObjectTagStore, SideDeck, SideDeckKind, SideDeckOpKind, SideDeckOpSpec, SideDeckStore,
    StateTrackKey, StateTrackKeySpec, StateTrackOp, StateTrackScope, StateTrackStore,
    StateTrackValue, TagKey, TagValue,
};
pub use zone_op::{
    DelayedZoneAction, GraveyardSemantics, LibraryOrderPos, PostExileGrant, SelectionConstraint,
    ZoneController, ZoneDest, ZoneOpSpec, ZoneSelection,
};
