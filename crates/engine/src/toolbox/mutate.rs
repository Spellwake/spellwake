//! Universal composable `DrawCards` and `MutateObject` primitives.
//!
//! Replaces dozens of legacy draw, tap/untap, phase-out, transform, face-down/up,
//! regenerate, goad, exert, attach/unattach, counter manipulation, and control
//! macros with two orthogonal, query-driven primitives.

use crate::{
    characteristics::{Color, KeywordAbility, ResolvedDuration},
    effects::CounterKind,
    object_identity::ObjectId,
    program::{
        CardType, CombatTriggerKeyword, CounterKeyword, DefinitionError, GrowthKeyword, SplitHalf,
        TransferKeyword, ValueExpr,
    },
    toolbox::{
        env::BindingId,
        query::{ObjectQuery, PlayerSelector},
        zone_op::ZoneSelection,
    },
};
use spellwake_contracts::{
    RulesInteger,
    creature_types::{CreatureTypeId, CreatureTypeVocabulary},
};
use std::collections::BTreeSet;

/// Dynamic P/T transform for a created token copy (CR 707.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyPtTransform {
    /// Half of the copied object's power and toughness, rounded up each time.
    HalfRoundUp,
    /// Half of the copied object's power and toughness, rounded down each time.
    HalfRoundDown,
    /// Total power and total toughness of all objects currently in the given binding (e.g., Benthic Anomaly).
    TotalOfBinding(crate::toolbox::BindingId),
}

/// Compositional copy-exception modifications applied to a created token copy (CR 707.9).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenCopyModification {
    /// A name chosen during this resolution denotes a catalogue card, not an
    /// object with a matching name in any player's zones.
    pub named_donor: Option<crate::toolbox::BindingId>,
    /// Additional artifact subtypes granted by the copy exception (e.g., Food).
    pub extra_artifact_subtypes: BTreeSet<crate::program::ArtifactSubtype>,
    /// Additional enchantment subtypes granted by the copy exception (e.g., Aura, Saga).
    pub extra_enchantment_subtypes: BTreeSet<crate::program::EnchantmentSubtype>,
    /// Keywords stripped by the copy exception.
    pub remove_keywords: BTreeSet<KeywordAbility>,
    /// Non-static keyword tags stripped by the copy exception (e.g., Soulbond).
    pub remove_keyword_tags: BTreeSet<crate::program::KeywordTag>,
    /// Specific triggered ability IDs stripped by the copy exception (e.g., Reflect).
    pub remove_triggered: BTreeSet<crate::program::TriggeredAbilityId>,
    /// Copiable starting loyalty override (e.g., Jace, Mirror Mage).
    pub override_starting_loyalty: Option<RulesInteger>,
    /// Optional dynamic P/T transform relative to the copied object's P/T (e.g., Saw in Half).
    pub pt_transform: Option<CopyPtTransform>,
    /// True when this token copy was created by an embalm ability (CR 702.128a).
    pub from_embalm: bool,
    /// When true (e.g. inside `Instruction::ForEach`), append created tokens to
    /// `cursor.last_created_tokens` instead of overwriting across iterations.
    pub append_created_tokens: bool,
}

/// Configuration for creating token copies of selected object(s).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenCopySpec {
    pub count: ValueExpr,
    pub recipients: crate::token::TokenRecipients,
    pub enters_tapped: bool,
    pub enters_attacking: bool,
    pub haste: bool,
    pub sacrifice_at_end_step: bool,
    pub exile_at_end_step: bool,
    pub nonlegendary: bool,
    pub extra_types: BTreeSet<CardType>,
    pub extra_subtypes: BTreeSet<CreatureTypeId>,
    pub extra_keywords: BTreeSet<KeywordAbility>,
    pub override_pt: Option<(RulesInteger, RulesInteger)>,
    pub extra_colors: BTreeSet<Color>,
    pub override_colors: Option<BTreeSet<Color>>,
    pub strip_mana_cost: bool,
    pub defender_scope: crate::token::AttackingDefenderScope,
    pub extra_activated: Vec<crate::activated::ActivatedAbility>,
    pub extra_triggered: Vec<crate::program::TriggeredAbility>,
    pub extra_static: Vec<crate::characteristics::StaticContinuousAbility>,
    pub extra_mana: Vec<crate::mana::ManaAbility>,
    pub extra_counters: Vec<(crate::effects::CounterKind, u8)>,
    pub keep_name: bool,
    pub replace_subtypes: bool,
    pub replace_types: bool,
    pub extra_supertypes: BTreeSet<crate::program::Supertype>,
    pub override_name: Option<Box<str>>,
    pub attach_to: Option<Box<ObjectQuery>>,
    pub mod_ext: TokenCopyModification,
}

/// Universal card-draw specification (`players` each draw `amount` cards).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawCardsSpec {
    pub players: PlayerSelector,
    pub amount: ValueExpr,
    /// Optional library owner whose library the card(s) are drawn from (defaults to each drawing
    /// player's own library when `None`; used for e.g. `Spy Eye` and `Very Cryptic Command`).
    pub library_owner: Option<PlayerSelector>,
    /// Optional binding receiving the drawn object IDs in [`crate::toolbox::ExecEnv`].
    pub bind_drawn: Option<BindingId>,
}

impl DrawCardsSpec {
    /// Construct a plain draw spec for `players` drawing `amount` cards.
    #[must_use]
    pub fn simple(players: PlayerSelector, amount: ValueExpr) -> Self {
        Self {
            players,
            amount,
            library_owner: None,
            bind_drawn: None,
        }
    }

    #[must_use]
    pub fn uses_target(&self) -> bool {
        self.players.uses_target()
            || self.amount.uses_target()
            || self
                .library_owner
                .as_ref()
                .is_some_and(PlayerSelector::uses_target)
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        self.players.validate_vocabulary(vocabulary)?;
        if let Some(owner) = &self.library_owner {
            owner.validate_vocabulary(vocabulary)?;
        }
        self.amount
            .validate_vocabulary(vocabulary)
            .map_err(|_| DefinitionError::InvalidInstruction)
    }
}

/// Tap, untap, and exert mutations executed by [`ObjectMutation::TapState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapStateOp {
    /// Tap (`true`) or untap (`false`) each selected permanent.
    Set(bool),
    /// Flip tapped status of each selected permanent (tap if untapped, untap if tapped).
    Toggle,
    /// Mark each selected permanent not to untap during its controller's next untap step.
    SkipNextUntap,
    /// Exert each selected permanent (skips next untap step + emits Exert occurrence).
    Exert,
}

/// Phase, transform, and face-up/down mutations executed by [`ObjectMutation::Orientation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrientationOp {
    /// Phase out each selected permanent (CR 702.26).
    PhaseOut,
    /// Phase in each selected phased-out permanent (CR 702.26).
    PhaseIn,
    /// Phase out each selected permanent until the ability's source leaves the battlefield (CR 702.26o).
    PhaseOutUntilSourceLeaves {
        tap_on_phase_in: bool,
    },
    /// Phase out each selected permanent until `player` rolls `max_roll` or less while rolling to visit
    /// their Attractions (CR 702.26o / Unfinity, e.g. Ferris Wheel).
    PhaseOutUntilAttractionRollAtMost {
        player: crate::program::ResolvingPlayer,
        max_roll: u8,
    },
    /// Transform each selected double-faced permanent (CR 701.28).
    /// Phase out selected permanents until a player planeswalks (CR 702.26 / CR 901.14; e.g. Unyaro).
    PhaseOutUntilPlaneswalk,
    Transform,
    /// Turn each selected face-down permanent face up (CR 708).
    TurnFaceUp,
    /// Turn each selected face-up permanent face down as a 2/2 creature (CR 708).
    TurnFaceDown,
    /// Unstable (`Very Cryptic Command`): turn over each selected nontoken permanent (transform
    /// if double-faced, else toggle between face-up and face-down).
    TurnOver,
    /// Exile a valid meld pair and return them melded onto the battlefield (CR 701.37).
    Meld {
        enters_tapped: bool,
        enters_attacking: bool,
    },
    /// Unstable Augment: combine the source augment card from hand with the targeted host creature.
    Augment,
}

/// Attachment mutations executed by [`ObjectMutation::Attach`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachOp {
    /// Attach each selected attachment (Aura/Equipment/Fortification) to the first object in `host`.
    /// When `ability` is `Some`, enforces sorcery-speed Equip/Fortify/Reconfigure rules.
    ToObject {
        host: Box<ObjectQuery>,
        ability: Option<crate::attachment::AttachAbility>,
    },
    /// Attach each selected attachment to the first player in `player`.
    ToPlayer { player: PlayerSelector },
    /// Unattach each selected attachment from whatever it is attached to.
    Unattach,
    /// Unattach each selected attachment and bind the previously attached host permanent(s) into
    /// `bind_mutated` for follow-up clauses referring to that host (CR 701.3; e.g. Akiri, Fearless Voyager).
    UnattachFromHost,
    /// Licid ability: lose creature types, become an Aura attached to target, with `end_cost` to unattach.
    Licid { end_cost: crate::mana::ManaCost },
}

/// Control-changing mutations executed by [`ObjectMutation::Control`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlOp {
    /// Change controller of each selected permanent to `controller` for `duration`.
    Gain {
        controller: PlayerSelector,
        duration: ResolvedDuration,
    },
    /// Exchange control of each selected permanent with the first permanent in `other` (CR 701.10a).
    Exchange { other: Box<ObjectQuery> },
    /// CR 407.3: Permanently change ownership of each selected card/object to `new_owner`.
    ChangeOwnership { new_owner: PlayerSelector },
    /// CR 407.3: Permanently exchange ownership of each selected card/object with the first object in `other`.
    ExchangeOwnership { other: Box<ObjectQuery> },
}

/// Compositional per-counter-kind operation executed by [`CounterOp::EachKind`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EachCounterKindOp {
    /// For each counter kind present on each selected permanent, add one more or remove one.
    AddOrRemoveOne,
    /// Copy (or move when `move_from_source` is true) one counter of each distinct counter kind
    /// present on objects matching `from` onto each selected permanent.
    FromObjects {
        from: Box<ObjectQuery>,
        missing_only: bool,
        move_from_source: bool,
    },
    /// For each distinct counter kind present on objects matching `from`, prompt the controller
    /// to choose one of the candidate permanents and put a counter of that kind on it.
    ChooseRecipientFromObjects { from: Box<ObjectQuery> },
    /// Put one additional counter of a chosen counter kind already present on each selected permanent.
    AddOneChosenPresent,
    /// Copy the counter kind and count recorded on the triggering `CounterDelta` event
    /// onto each selected permanent.
    CopyFromTriggerEvent,
}

/// Counter mutations executed by [`ObjectMutation::Counters`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CounterOp {
    /// Put `amount` counters of `kind` on each selected object.
    Add {
        kind: CounterKind,
        amount: ValueExpr,
    },
    /// Put `amount` counters of the `CounterKind` bound at `kind_binding` in [`crate::toolbox::ExecEnv`]
    /// on each selected object (no-op if `kind_binding` is unbound).
    AddBoundKind {
        kind_binding: BindingId,
        amount: ValueExpr,
    },
    /// Remove up to `amount` counters of `kind` (or any kind if `None`) from each selected object.
    Remove {
        kind: Option<CounterKind>,
        amount: ValueExpr,
    },
    /// Atomically remove exactly `amount` total counters of `kind` (or any kind if `None`)
    /// from among the selected objects; fails with `last_action_succeeded = false` if fewer exist.
    RemoveExact {
        kind: Option<CounterKind>,
        amount: ValueExpr,
    },
    /// Remove all counters of `kind` (or all counters if `None`) from each selected object.
    Clear { kind: Option<CounterKind> },
    /// Double all counters of `kind` (or every counter kind if `None`) on each selected object.
    Double { kind: Option<CounterKind> },
    /// Move counters from selected object(s) to the first object resolved by `to`.
    Move {
        to: ObjectQuery,
        kind: Option<CounterKind>,
        amount: Option<ValueExpr>,
    },
    /// Put one additional counter of each kind already on each selected object.
    AddOneOfEach,
    /// Parameterized per-counter-kind operation (`EachCounterKindOp`).
    EachKind(EachCounterKindOp),
    /// Copy all counters recorded on the triggering LKI snapshot onto each selected permanent.
    TransferFromTriggeringLki,
    /// Distribute `total` (or up to `total` when `up_to` is true) counters of `kind`
    /// among the selected object(s) (announced targets or a non-target query).
    Distribute {
        kind: CounterKind,
        total: ValueExpr,
        up_to: bool,
    },
    /// Put a chip counter on the evaluated mana value `1..=9` of each selected B-I-N-G-O grid permanent.
    MarkBingoManaValue { value: ValueExpr },
}

/// Combat and pairing mutations executed by [`ObjectMutation::Combat`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectCombatOp {
    /// Remove each selected permanent from combat (CR 506.4).
    RemoveFromCombat,
    /// Reselect the defending player/planeswalker of the resolving attacking permanent.
    ReselectAttackDefender,
    /// Enlist (CR 702.154): optionally tap an untapped non-attacking creature to pump attacker.
    Enlist,
    /// Soulbond pairing (`entrant_only` distinguishes entrant vs existing trigger).
    SoulbondPair { entrant_only: bool },
    /// Force selected creatures (or all creatures controlled by `attacker_controller`) to attack
    /// the resolved player or planeswalker if able for `duration` (CR 508.1d).
    MustAttackTarget {
        defender_player: Option<PlayerSelector>,
        defender_object: Option<Box<ObjectQuery>>,
        attacker_controller: Option<PlayerSelector>,
        duration: crate::characteristics::ResolvedDuration,
    },
    /// Put selected battlefield creatures into combat attacking the resolved player or
    /// planeswalker if currently in a combat phase (CR 508.4).
    PutAttackingTarget {
        defender_player: Option<PlayerSelector>,
        defender_object: Option<Box<ObjectQuery>>,
    },
    /// Redirect selected attacking creatures so they are now attacking the resolved player.
    ChangeAttackDefender(PlayerSelector),
    /// Put selected battlefield creatures into combat blocking the resolved attacking creature
    /// (CR 509.1 / 509.5, e.g. False Orders, Balduvian Warlord).
    PutBlockingTarget(Box<ObjectQuery>),
    /// For two selected blocking creatures `[a, b]`, have each block all attacking creatures the
    /// other is/was blocking (e.g. Sorrow's Path).
    ExchangeBlockerAssignments,
    /// For two resolved attacking creatures `[a, b]`, each selected blocker currently blocking
    /// exactly one of `[a, b]` stops blocking it and blocks the other (e.g. General Jarkeld).
    SwapBlockersBetweenAttackers { attackers: Box<ObjectQuery> },
}

/// Graveyard-activated keyword ability granted until end of turn with cost equal to the card's
/// printed mana cost (CR 702.128 Embalm, CR 702.141 Encore).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraveyardGrantedKeyword {
    /// Encore (CR 702.141).
    Encore,
    /// Embalm (CR 702.128), carrying the `Zombie` creature subtype id for the token copy.
    Embalm { zombie_type: CreatureTypeId },
}

/// Object state-marker mutations executed by [`ObjectMutation::StateMarker`].
/// Operation applied to an object's persistent Alchemy intensity value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntensityAdjustment {
    Increase,
    Decrease,
    Set,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectStateMarkerOp {
    /// Grant flashback (equal to mana cost) until end of turn to each selected graveyard instant/sorcery.
    GrantFlashback,
    /// Grant flashback with an explicit mana cost until end of turn to each selected graveyard instant/sorcery.
    GrantFlashbackCost(crate::mana::ManaCost),
    /// Grant encore or embalm (with cost equal to printed mana cost) until end of turn to each
    /// selected graveyard creature card (CR 702.128, CR 702.141).
    GrantGraveyardKeyword(GraveyardGrantedKeyword),
    /// Grant suspend to each selected exiled card that does not already have suspend (CR 702.62a).
    GrantSuspend,
    /// Mark each selected exiled card as foretold by its owner on the current turn (CR 702.143).
    MarkForetold,
    /// Mark each selected exiled card as plotted by its owner on the current turn (CR 702.170).
    MarkPlotted,
    /// Mark the resolving Case permanent solved (CR 719.3).
    SolveCase,
    /// Mark the resolving permanent prepared.
    SetPrepared,
    /// Mark each selected battlefield permanent harnessed (CR 701.64).
    Harness,
    /// Mark each selected battlefield permanent motivated (`Lazier Goblin`).
    Motivate,
    /// Perpetually adjust (increase, decrease, or set) each selected object's Alchemy intensity,
    /// clamped at 0. Persists across zone changes by physical card identity.
    AdjustIntensity {
        op: IntensityAdjustment,
        amount: Box<ValueExpr>,
    },
    /// Mark each selected permanent saddled until cleanup (CR 702.171).
    BecomeSaddled,
    /// Clear the prepared state on each selected permanent.
    ClearPrepared,
    /// Clear all goad designations on each selected permanent.
    ClearGoaded,
    /// Abandon each selected active ongoing scheme, putting it on the bottom of its owner's
    /// scheme deck (CR 701.26). Non-ongoing or inactive objects are unaffected.
    Abandon,
    /// Monstrosity N on the resolving permanent (CR 701.31).
    BecomeMonstrous { amount: ValueExpr },
    /// Unlock (or lock when `allow_lock` is true) a Room door on each selected permanent (CR 709.5).
    UnlockDoor {
        door: Option<SplitHalf>,
        allow_lock: bool,
    },
    /// Advance Class enchantment level to `u8` (CR 716.2a).
    AdvanceClassLevel(u8),
    /// Remember the targeted permanent in resolution cursor state for later instructions.
    RememberPermanentTarget,
    /// Put a sticker of `kind` onto each selected permanent (CR 701.51).
    PutSticker {
        kind: StickerKind,
        optional: bool,
        free: bool,
        max_ticket_cost: Option<Box<ValueExpr>>,
    },
    /// Change a permanent's artist credit (Unhinged: Brushstroke Paintermage).
    SetArtist {
        artist_binding: Option<BindingId>,
        fixed_artist: Option<String>,
        until_end_of_turn: bool,
    },
    /// Selected spell or permanent becomes a copy of the named card (Playtest: Transcantation).
    BecomeCopyOfNamedCard { card_name: String },
    /// Selected permanent becomes `player`'s commander, replacing any previous commanders (Playtest: You're in Command).
    BecomeCommander { player: Box<super::PlayerSelector> },
    /// Selected creatures jump in a log together until end of turn (Unfinity: Log Flume).
    JumpInALog,
    /// Selected creature also attacks the same player or planeswalker as `reference` (Playtest: Interplanar Brushwagg).
    AlsoAttackSameTargetAs { reference: Box<ObjectQuery> },
    /// Host selected creature(s) at the resolving Realm source (Playtest: Immersturm Battlefield).
    HostAtRealm,
    /// Combine multiple selected permanents into one combined creature on the battlefield (Unstable: Grusilda, Monster Masher).
    CombineIntoOne,
    /// Grant the keyword ability named by the text bound in `BindingId` (Unstable: Modular Monstrosity).
    GrantKeywordFromTextBinding(BindingId),
    /// Advance a Four-faced permanent to the next stage (1 -> 2 -> 3 -> 4 -> 1) (Playtest: Loopy Lobster).
    AdvanceFourFacedStage,
    /// Exchange this Equipment on the battlefield with an Equipment card in its controller's hand (Playtest: Arcanum Things).
    EquipmentSwap,
    /// Exile selected object(s) haunting the first object in `target` (Playtest: Kaya, Ghost Haunter).
    ExileHaunting { target: Box<ObjectQuery> },
    /// Store/install the most recent die roll result on selected object(s), or clear all stored results when `clear_first && !install_latest`.
    StoreDieResult {
        clear_first: bool,
        install_latest: bool,
    },
    /// Store up to `count` chosen die roll results from the most recent roll onto selected object(s)
    /// (Unfinity: `Souvenir T-Shirt`). When `choice_binding` holds 1-based comma/space-separated
    /// indices into the rolled results, those exact results are stored in the player's chosen order.
    StoreChosenDieResults {
        count: u8,
        choice_binding: Option<BindingId>,
    },
    /// Selected card/permanent becomes a copy of the card named in `name_binding` (Unfinity: `Standard Procedure`).
    BecomeChosenCard {
        name_binding: BindingId,
        until_end_of_turn: bool,
    },
    /// Change a permanent's expansion symbol to the text bound in `symbol_binding` (Unhinged: `Greater Morphling`).
    SetExpansionSymbol {
        symbol_binding: BindingId,
        until_end_of_turn: bool,
    },
    /// Atomically switch a selected hand card with the first permanent in `battlefield_object` (Unstable: Mary O'Kill).
    SwitchHandWithBattlefield {
        battlefield_object: Box<ObjectQuery>,
    },
    /// Choose `count` random decimal digits (0..=9) and record them uncrossed on each selected object (Playtest: Duelists' Convocation International).
    ChooseRandomDigits { count: u32 },
    /// Cross out one uncrossed chosen digit on each selected object matching the triggering spell/land's mana value.
    CrossOutMatchingDigit,
    /// Combine an augment card resolved by `augment` onto the selected host permanent (Unstable: Augment/Host).
    CombineWithHost { augment: Box<ObjectQuery> },
    /// Exchange selected hand card (source) with the object chosen by `chosen` (battlefield permanent or stack spell) (Playtest: Red Herring).
    ExchangeFromHandWithPermanentOrSpell {
        chosen: Box<ObjectQuery>,
        bind_exchanged: BindingId,
    },
    /// Retarget any stack spell or ability targeting the previously exchanged object to the new self object (Playtest: Red Herring).
    RetargetPriorExchangeTargetToSelf,
    /// Permanently (or for `duration`) steal the text box, flavor text, and watermarks of `victim` onto each selected thief permanent (Unstable: Phoebe, Head of S.N.E.A.K.).
    StealTextBox {
        victim: Box<ObjectQuery>,
        duration: crate::characteristics::ResolvedDuration,
    },
    /// Choose an active "until end of turn" continuous effect and prevent it from ending while each selected permanent remains tapped (Unfinity: Grand Marshal Macie).
    SuspendTurnDurationEffectWhileTapped,
    /// Combine two looked-at cards from `cards` into a single Modal Double-Faced Card with front chosen by `front_first_binding`, binding the resulting card into `bind_result` (Playtest: Blurry Visionary).
    CombineIntoModalDoubleFacedCard {
        cards: Box<ObjectQuery>,
        front_first_binding: BindingId,
        bind_result: BindingId,
    },
    /// Validate the word bound in `word_binding` against the multiset of first letters of permanents controlled by `controller` (and optionally game-wide uniqueness), binding its letter count into `bind_length` (Unfinity: Goblin Cruciverbalist).
    ValidateSpelledWordFromInitials {
        controller: Box<super::PlayerSelector>,
        word_binding: BindingId,
        unused_this_game: bool,
        bind_length: BindingId,
    },
    /// Convert the counter most recently moved onto a permanent (`Everythingamajig`, `Giant Fan`).
    /// When `to` is `None`, converts to the counter kind referenced in the recipient's rules text
    /// (falling back to `+1/+1` if none can be resolved).
    ConvertLastMovedCounter { to: Option<CounterKind> },
    /// Cover one unmarked checklist card type matching the triggering spell on selected permanent(s) (`Bucket List`).
    CoverChecklistTypeFromTrigger,
    /// Combine an augment card with the first host permanent in `host` (`Zombified`).
    CombineAugmentOntoHost { host: Box<ObjectQuery> },
    /// Force a triggered ability of each selected permanent to trigger under `controller`'s control (`Trigger Happy`).
    /// When `ability_index` is bound to a 1-based integer, triggers that chosen ability; otherwise index 0.
    TriggerChosenAbility {
        controller: PlayerSelector,
        ability_index: Option<BindingId>,
    },
    /// Graft the exiled card resolved by `source` as the dynamic back face of selected permanent(s) (`Werewhat`).
    SetBackFaceFromExiled {
        source: Box<ObjectQuery>,
        grant_nightbound: bool,
    },
    /// Record a secretly noted word from `text_binding` on each selected object (`Hangman`).
    RecordNotedWord { text_binding: BindingId },
    /// Evaluate a word/letter guess in `guess_binding` by `guesser` against each selected object's
    /// noted word, binding `ExecValue::Bool(correct)` into `result_binding` and emitting
    /// `RulesOccurrence::NotedWordGuessed` when the word or all its letters have been guessed.
    EvaluateNotedWordGuess {
        guess_binding: BindingId,
        guesser: Box<super::PlayerSelector>,
        result_binding: BindingId,
    },
    /// Assign each selected creature to the left (`side_binding` option 0) or right (`side_binding`
    /// option 1) of the resolving source permanent (`Problematic Volcano`).
    AssignBattlefieldSide { side_binding: BindingId },
    /// Mark checklist objective `objective_index` completed on each selected permanent and emit
    /// `RulesOccurrence::ChecklistObjectiveCompleted` if newly completed (`Map to Lorthos's Temple`).
    CompleteChecklistObjective { objective_index: u8 },
    /// Sync the checked-off objective count state track on each selected permanent from its
    /// distinct completed objectives (`Map to Lorthos's Temple`).
    CheckOffCompletedObjective,
    /// Permanently remove each selected card from the match (moving to Exile and recording its
    /// `CardId` in `removed_from_match` so outside-the-game queries exclude it) (`Jester's Sombrero`).
    RemoveFromMatch,
    /// Combine the augment card(s) resolved by `augment_query` with each selected host permanent,
    /// marking the host combined and applying the augment's power/toughness, subtypes, keywords,
    /// and abilities (`Teacher's Pet`).
    CombineWithHostQuery { augment_query: Box<ObjectQuery> },
    /// Delete the first letter of each selected permanent's name until end of turn (`Stet, Draconic Proofreader`).
    DeleteFirstLetterOfName,
    /// Move each selected object to the battlefield and mark it as simultaneously occupying
    /// `extra_zones` for `duration` (`Masterful Ninja`).
    EnterSimultaneousZones {
        extra_zones: Vec<crate::program::ZoneKind>,
        duration: crate::characteristics::ResolvedDuration,
    },
    /// Record an active text-number adjustment on each selected object until end of turn (`Truss, Chief Engineer`).
    RecordTextNumberAdjustment {
        delta: Box<ValueExpr>,
        subtract_binding: BindingId,
        label_binding: BindingId,
        min_value: u32,
    },
}

/// Category of sticker placed on an object (CR 123 / 701.51).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StickerKind {
    Any,
    Name,
    Art,
    Ability,
    PowerToughness,
}

/// Keyword zone-transition actions executed by [`ObjectMutation::KeywordZoneAction`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeywordZoneOp {
    /// Sacrifice the resolving evoked permanent if it was cast for its evoke cost.
    SacrificeEvoked,
    /// Sacrifice the resolving source of a state-triggered ability.
    SacrificeStateTriggerSource,
    /// Exile a defeated Siege battle before casting it transformed.
    ExileDefeatedSiege,
    /// Exile an unearthed permanent at end of turn or when leaving.
    ExileUnearthed(ObjectId),
    /// Schedule delayed artifact return at next end step.
    ScheduleArtifactReturn(ObjectId),
    /// Return an earthbent card from graveyard or exile to battlefield tapped.
    ReturnEarthbentCard,
    /// Exile the haunting source card from its graveyard haunting the targeted creature (CR 702.55a).
    ExileHauntingTarget,
    /// Exchange this Aura on the battlefield with an Aura card in its controller's hand (CR 702.65).
    AuraSwap,
}

/// Token creation, copy, and attachment actions executed by [`ObjectMutation::TokenAttach`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenAttachOp {
    /// Create an Aura token attached to selected host(s).
    CreateAuraAttached {
        definition: Box<crate::token::TokenDefinition>,
        up_to_one: bool,
    },
    /// Create an Aura token attached to a player selected by `player` (e.g. Curse tokens).
    CreateAuraAttachedToPlayer {
        player: Box<super::PlayerSelector>,
        definition: Box<crate::token::TokenDefinition>,
    },
    /// Create a token and attach the resolving source (e.g. Living Weapon, For Mirrodin!, Job Select).
    CreateAndAttach {
        definition: Box<crate::token::TokenDefinition>,
    },
    /// Create token copies of selected object(s) using `TokenCopySpec`.
    CreateCopy(Box<TokenCopySpec>),
}

/// Orthogonal permanent/object state mutation executed by [`MutateObjectSpec`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectMutation {
    /// Tap, untap, skip-next-untap, or exert each selected permanent.
    TapState(TapStateOp),
    /// Phase out, transform, or turn face up/down each selected permanent.
    Orientation(OrientationOp),
    /// Create a regeneration shield on each selected permanent (CR 701.15).
    Regenerate,
    /// Remove all marked damage (and deathtouch damage flags) from each selected permanent.
    RemoveAllMarkedDamage,
    /// Goad each selected creature under the first player resolved by `by` for `duration` (CR 701.38).
    Goad {
        by: PlayerSelector,
        duration: crate::characteristics::ResolvedDuration,
    },
    /// Attach or unattach each selected attachment.
    Attach(AttachOp),
    /// Gain or exchange control of each selected permanent.
    Control(ControlOp),
    /// Add, remove, clear, double, move, transfer, or distribute counters.
    Counters(CounterOp),
    /// Combat removal, defender reselection, enlist, or soulbond pairing.
    Combat(ObjectCombatOp),
    /// Flashback grant, Case solve, prepared, monstrosity, Room door, Class level, or remembered target.
    StateMarker(ObjectStateMarkerOp),
    /// Earthbend N on a chosen controlled land.
    Earthbend { amount: ValueExpr },
    /// Explore (CR 701.40) on each selected permanent.
    Explore,
    /// Connive N (`Some(count)`) or finalize a connive discard (`None`) (CR 701.47).
    Connive { count: Option<ValueExpr> },
    /// Resolve a counter-based keyword trigger (modular, graft, bloodthirst, etc.).
    ResolveCounterKeyword(CounterKeyword),
    /// Resolve a growth keyword trigger (evolve, bolster-like growth, mentor, training, etc.).
    ResolveGrowth(GrowthKeyword),
    /// Resolve a transfer keyword trigger (soulshift, recover, etc.).
    ResolveTransfer(TransferKeyword),
    /// Resolve a combat trigger keyword (battle cry, exalted, mobilize, melee, etc.).
    ResolveKeywordTrigger(CombatTriggerKeyword),
    /// Resolve a power-related activated ability (crew, saddle, station, etc.).
    ResolvePowerAbility(crate::activated::PowerAbility),
    /// Execute a keyword zone-transition action (evoke, state-trigger sacrifice, siege, unearth, earthbend).
    KeywordZoneAction(KeywordZoneOp),
    /// Myriad trigger (CR 702.116): create attacking tapped token copies for each other opponent.
    Myriad,
    /// Unearth activation (CR 702.84): return source from graveyard with haste and exile delayed trigger.
    Unearth,
    /// Ninjutsu activation (CR 702.49): put source from hand onto battlefield tapped and attacking.
    Ninjutsu,
    /// Create attached Aura tokens, Living Weapon/Job Select tokens, or token copies.
    TokenAttach(TokenAttachOp),
}

impl ObjectMutation {
    #[must_use]
    pub fn uses_target(&self) -> bool {
        match self {
            Self::Goad { by, .. } => by.uses_target(),
            Self::Attach(AttachOp::ToObject { host, ability }) => {
                ability.is_some() || host.uses_target()
            }
            Self::Attach(AttachOp::ToPlayer { player }) => player.uses_target(),
            Self::Attach(
                AttachOp::Unattach | AttachOp::UnattachFromHost | AttachOp::Licid { .. },
            ) => false,
            Self::StateMarker(ObjectStateMarkerOp::PutSticker {
                max_ticket_cost: Some(expr),
                ..
            })
            | Self::StateMarker(ObjectStateMarkerOp::AdjustIntensity { amount: expr, .. }) => {
                expr.uses_target()
            }
            Self::StateMarker(ObjectStateMarkerOp::PutSticker {
                max_ticket_cost: None,
                ..
            })
            | Self::StateMarker(
                ObjectStateMarkerOp::SetArtist { .. }
                | ObjectStateMarkerOp::BecomeCopyOfNamedCard { .. }
                | ObjectStateMarkerOp::JumpInALog
                | ObjectStateMarkerOp::HostAtRealm
                | ObjectStateMarkerOp::CombineIntoOne
                | ObjectStateMarkerOp::GrantKeywordFromTextBinding(_)
                | ObjectStateMarkerOp::AdvanceFourFacedStage
                | ObjectStateMarkerOp::EquipmentSwap
                | ObjectStateMarkerOp::StoreChosenDieResults { .. }
                | ObjectStateMarkerOp::BecomeChosenCard { .. }
                | ObjectStateMarkerOp::SetExpansionSymbol { .. },
            ) => false,
            Self::StateMarker(ObjectStateMarkerOp::BecomeCommander { player }) => {
                player.uses_target()
            }
            Self::StateMarker(ObjectStateMarkerOp::AlsoAttackSameTargetAs { reference }) => {
                reference.uses_target()
            }
            Self::StateMarker(ObjectStateMarkerOp::ExileHaunting { target }) => {
                target.uses_target()
            }
            Self::StateMarker(ObjectStateMarkerOp::SwitchHandWithBattlefield {
                battlefield_object,
            }) => battlefield_object.uses_target(),
            Self::StateMarker(ObjectStateMarkerOp::CombineWithHost { augment }) => {
                augment.uses_target()
            }
            Self::StateMarker(ObjectStateMarkerOp::StealTextBox { victim, .. }) => {
                victim.uses_target()
            }
            Self::StateMarker(ObjectStateMarkerOp::CombineIntoModalDoubleFacedCard {
                cards,
                ..
            }) => cards.uses_target(),
            Self::StateMarker(ObjectStateMarkerOp::ValidateSpelledWordFromInitials {
                controller,
                ..
            }) => controller.uses_target(),
            Self::StateMarker(ObjectStateMarkerOp::ExchangeFromHandWithPermanentOrSpell {
                chosen,
                ..
            }) => chosen.uses_target(),
            Self::StateMarker(ObjectStateMarkerOp::CombineAugmentOntoHost { host }) => {
                host.uses_target()
            }
            Self::StateMarker(ObjectStateMarkerOp::TriggerChosenAbility { controller, .. }) => {
                controller.uses_target()
            }
            Self::StateMarker(ObjectStateMarkerOp::SetBackFaceFromExiled { source, .. }) => {
                source.uses_target()
            }
            Self::StateMarker(ObjectStateMarkerOp::EvaluateNotedWordGuess { guesser, .. }) => {
                guesser.uses_target()
            }
            Self::StateMarker(ObjectStateMarkerOp::CombineWithHostQuery { augment_query }) => {
                augment_query.uses_target()
            }
            Self::StateMarker(ObjectStateMarkerOp::RecordTextNumberAdjustment {
                delta, ..
            }) => delta.uses_target(),
            Self::StateMarker(
                ObjectStateMarkerOp::StoreDieResult { .. }
                | ObjectStateMarkerOp::ChooseRandomDigits { .. }
                | ObjectStateMarkerOp::CrossOutMatchingDigit
                | ObjectStateMarkerOp::RetargetPriorExchangeTargetToSelf
                | ObjectStateMarkerOp::SuspendTurnDurationEffectWhileTapped
                | ObjectStateMarkerOp::ConvertLastMovedCounter { .. }
                | ObjectStateMarkerOp::CoverChecklistTypeFromTrigger
                | ObjectStateMarkerOp::RecordNotedWord { .. }
                | ObjectStateMarkerOp::AssignBattlefieldSide { .. }
                | ObjectStateMarkerOp::CompleteChecklistObjective { .. }
                | ObjectStateMarkerOp::CheckOffCompletedObjective
                | ObjectStateMarkerOp::RemoveFromMatch
                | ObjectStateMarkerOp::DeleteFirstLetterOfName
                | ObjectStateMarkerOp::EnterSimultaneousZones { .. },
            ) => false,
            Self::Control(ControlOp::Gain { controller, .. }) => controller.uses_target(),
            Self::Control(
                ControlOp::Exchange { other } | ControlOp::ExchangeOwnership { other },
            ) => other.uses_target(),
            Self::Control(ControlOp::ChangeOwnership { new_owner }) => new_owner.uses_target(),
            Self::Counters(
                CounterOp::Add { amount, .. }
                | CounterOp::AddBoundKind { amount, .. }
                | CounterOp::Remove { amount, .. }
                | CounterOp::RemoveExact { amount, .. }
                | CounterOp::Distribute { total: amount, .. }
                | CounterOp::MarkBingoManaValue { value: amount },
            )
            | Self::StateMarker(ObjectStateMarkerOp::BecomeMonstrous { amount })
            | Self::Earthbend { amount } => amount.uses_target(),
            Self::Counters(CounterOp::EachKind(each_op)) => match each_op {
                EachCounterKindOp::FromObjects { from, .. }
                | EachCounterKindOp::ChooseRecipientFromObjects { from } => from.uses_target(),
                EachCounterKindOp::AddOrRemoveOne
                | EachCounterKindOp::AddOneChosenPresent
                | EachCounterKindOp::CopyFromTriggerEvent => false,
            },
            Self::Combat(ObjectCombatOp::MustAttackTarget {
                defender_player,
                defender_object,
                attacker_controller,
                ..
            }) => {
                defender_player
                    .as_ref()
                    .is_some_and(PlayerSelector::uses_target)
                    || defender_object
                        .as_deref()
                        .is_some_and(ObjectQuery::uses_target)
                    || attacker_controller
                        .as_ref()
                        .is_some_and(PlayerSelector::uses_target)
            }
            Self::Combat(ObjectCombatOp::PutAttackingTarget {
                defender_player,
                defender_object,
            }) => {
                defender_player
                    .as_ref()
                    .is_some_and(PlayerSelector::uses_target)
                    || defender_object
                        .as_deref()
                        .is_some_and(ObjectQuery::uses_target)
            }
            Self::Combat(ObjectCombatOp::ChangeAttackDefender(defender)) => defender.uses_target(),
            Self::Combat(ObjectCombatOp::PutBlockingTarget(attacker)) => attacker.uses_target(),
            Self::Combat(ObjectCombatOp::SwapBlockersBetweenAttackers { attackers }) => {
                attackers.uses_target()
            }
            Self::StateMarker(ObjectStateMarkerOp::RememberPermanentTarget) => true,
            Self::Counters(CounterOp::Move { to, amount, .. }) => {
                to.uses_target() || amount.as_ref().is_some_and(ValueExpr::uses_target)
            }
            Self::Connive { count } => count.as_ref().is_some_and(ValueExpr::uses_target),
            Self::TokenAttach(TokenAttachOp::CreateCopy(copy)) => {
                copy.count.uses_target()
                    || matches!(
                        copy.recipients,
                        crate::token::TokenRecipients::Player(p)
                            if PlayerSelector::Resolving(p).uses_target()
                    )
                    || matches!(
                        copy.defender_scope,
                        crate::token::AttackingDefenderScope::Player(p)
                            | crate::token::AttackingDefenderScope::PlayerOrTheirPlaneswalker(p)
                            if PlayerSelector::Resolving(p).uses_target()
                    )
            }
            Self::Orientation(OrientationOp::PhaseOutUntilAttractionRollAtMost {
                player, ..
            }) => PlayerSelector::Resolving(*player).uses_target(),
            Self::TapState(_)
            | Self::Orientation(_)
            | Self::Regenerate
            | Self::RemoveAllMarkedDamage
            | Self::Counters(
                CounterOp::Clear { .. }
                | CounterOp::Double { .. }
                | CounterOp::AddOneOfEach
                | CounterOp::TransferFromTriggeringLki,
            )
            | Self::Combat(
                ObjectCombatOp::RemoveFromCombat
                | ObjectCombatOp::ReselectAttackDefender
                | ObjectCombatOp::Enlist
                | ObjectCombatOp::SoulbondPair { .. }
                | ObjectCombatOp::ExchangeBlockerAssignments,
            )
            | Self::StateMarker(
                ObjectStateMarkerOp::GrantFlashback
                | ObjectStateMarkerOp::GrantFlashbackCost(_)
                | ObjectStateMarkerOp::GrantGraveyardKeyword(_)
                | ObjectStateMarkerOp::GrantSuspend
                | ObjectStateMarkerOp::MarkForetold
                | ObjectStateMarkerOp::MarkPlotted
                | ObjectStateMarkerOp::SolveCase
                | ObjectStateMarkerOp::SetPrepared
                | ObjectStateMarkerOp::Harness
                | ObjectStateMarkerOp::Motivate
                | ObjectStateMarkerOp::BecomeSaddled
                | ObjectStateMarkerOp::ClearPrepared
                | ObjectStateMarkerOp::ClearGoaded
                | ObjectStateMarkerOp::Abandon
                | ObjectStateMarkerOp::UnlockDoor { .. }
                | ObjectStateMarkerOp::AdvanceClassLevel(_),
            )
            | Self::Explore
            | Self::ResolveCounterKeyword(_)
            | Self::ResolveGrowth(_)
            | Self::ResolveTransfer(_)
            | Self::ResolveKeywordTrigger(_)
            | Self::ResolvePowerAbility(_)
            | Self::KeywordZoneAction(_)
            | Self::Myriad
            | Self::Unearth
            | Self::Ninjutsu
            | Self::TokenAttach(
                TokenAttachOp::CreateAuraAttached { .. }
                | TokenAttachOp::CreateAuraAttachedToPlayer { .. }
                | TokenAttachOp::CreateAndAttach { .. },
            ) => false,
        }
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Goad { by, .. } => by.validate_vocabulary(vocabulary),
            Self::Attach(AttachOp::ToObject { host, .. }) => host.validate_vocabulary(vocabulary),
            Self::Attach(AttachOp::ToPlayer { player }) => player.validate_vocabulary(vocabulary),
            Self::Attach(
                AttachOp::Unattach | AttachOp::UnattachFromHost | AttachOp::Licid { .. },
            ) => Ok(()),
            Self::StateMarker(ObjectStateMarkerOp::PutSticker {
                max_ticket_cost: Some(expr),
                ..
            }) => expr.validate_vocabulary(vocabulary),
            Self::StateMarker(ObjectStateMarkerOp::PutSticker {
                max_ticket_cost: None,
                ..
            })
            | Self::StateMarker(
                ObjectStateMarkerOp::SetArtist { .. }
                | ObjectStateMarkerOp::BecomeCopyOfNamedCard { .. }
                | ObjectStateMarkerOp::JumpInALog
                | ObjectStateMarkerOp::HostAtRealm
                | ObjectStateMarkerOp::CombineIntoOne
                | ObjectStateMarkerOp::GrantKeywordFromTextBinding(_)
                | ObjectStateMarkerOp::AdvanceFourFacedStage
                | ObjectStateMarkerOp::EquipmentSwap
                | ObjectStateMarkerOp::StoreChosenDieResults { .. }
                | ObjectStateMarkerOp::BecomeChosenCard { .. }
                | ObjectStateMarkerOp::SetExpansionSymbol { .. },
            ) => Ok(()),
            Self::StateMarker(ObjectStateMarkerOp::BecomeCommander { player }) => {
                player.validate_vocabulary(vocabulary)
            }
            Self::StateMarker(ObjectStateMarkerOp::AlsoAttackSameTargetAs { reference }) => {
                reference.validate_vocabulary(vocabulary)
            }
            Self::StateMarker(ObjectStateMarkerOp::EvaluateNotedWordGuess { guesser, .. }) => {
                guesser.validate_vocabulary(vocabulary)
            }
            Self::StateMarker(ObjectStateMarkerOp::CombineWithHostQuery { augment_query }) => {
                augment_query.validate_vocabulary(vocabulary)
            }
            Self::StateMarker(ObjectStateMarkerOp::RecordTextNumberAdjustment {
                delta, ..
            }) => delta.validate_vocabulary(vocabulary),
            Self::StateMarker(
                ObjectStateMarkerOp::RecordNotedWord { .. }
                | ObjectStateMarkerOp::AssignBattlefieldSide { .. }
                | ObjectStateMarkerOp::CompleteChecklistObjective { .. }
                | ObjectStateMarkerOp::CheckOffCompletedObjective
                | ObjectStateMarkerOp::RemoveFromMatch
                | ObjectStateMarkerOp::DeleteFirstLetterOfName
                | ObjectStateMarkerOp::EnterSimultaneousZones { .. },
            ) => Ok(()),
            Self::Control(ControlOp::Gain { controller, .. }) => {
                controller.validate_vocabulary(vocabulary)
            }
            Self::Control(
                ControlOp::Exchange { other } | ControlOp::ExchangeOwnership { other },
            ) => other.validate_vocabulary(vocabulary),
            Self::Control(ControlOp::ChangeOwnership { new_owner }) => {
                new_owner.validate_vocabulary(vocabulary)
            }
            Self::Counters(
                CounterOp::Add { amount, .. }
                | CounterOp::AddBoundKind { amount, .. }
                | CounterOp::Remove { amount, .. }
                | CounterOp::RemoveExact { amount, .. }
                | CounterOp::Distribute { total: amount, .. }
                | CounterOp::MarkBingoManaValue { value: amount },
            )
            | Self::StateMarker(ObjectStateMarkerOp::BecomeMonstrous { amount })
            | Self::Earthbend { amount } => amount
                .validate_vocabulary(vocabulary)
                .map_err(|_| DefinitionError::InvalidInstruction),
            Self::Counters(CounterOp::EachKind(
                EachCounterKindOp::FromObjects { from, .. }
                | EachCounterKindOp::ChooseRecipientFromObjects { from },
            )) => from.validate_vocabulary(vocabulary),
            Self::Counters(CounterOp::Move { to, amount, .. }) => {
                to.validate_vocabulary(vocabulary)?;
                if let Some(expr) = amount {
                    expr.validate_vocabulary(vocabulary)
                        .map_err(|_| DefinitionError::InvalidInstruction)?;
                }
                Ok(())
            }
            Self::Connive { count } => {
                if let Some(expr) = count {
                    expr.validate_vocabulary(vocabulary)
                        .map_err(|_| DefinitionError::InvalidInstruction)?;
                }
                Ok(())
            }
            Self::TokenAttach(
                TokenAttachOp::CreateAuraAttached { definition, .. }
                | TokenAttachOp::CreateAndAttach { definition },
            ) => definition
                .validate(vocabulary)
                .map_err(|_| DefinitionError::TokenDefinition),
            Self::TokenAttach(TokenAttachOp::CreateAuraAttachedToPlayer { player, definition }) => {
                player.validate_vocabulary(vocabulary)?;
                definition
                    .validate(vocabulary)
                    .map_err(|_| DefinitionError::TokenDefinition)
            }
            Self::TokenAttach(TokenAttachOp::CreateCopy(copy)) => {
                copy.count
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                if copy
                    .extra_subtypes
                    .iter()
                    .any(|s| vocabulary.label(*s).is_none())
                {
                    return Err(DefinitionError::ForeignCreatureType);
                }
                for (kind, _) in &copy.extra_counters {
                    if !kind.is_permanent() {
                        return Err(DefinitionError::InvalidInstruction);
                    }
                }
                for ability in &copy.extra_activated {
                    if !ability.mana_cost.valid() {
                        return Err(DefinitionError::InvalidInstruction);
                    }
                    ability
                        .body
                        .validate_in(vocabulary, crate::program::BodyContext::ACTIVATED)?;
                }
                for trigger in &copy.extra_triggered {
                    trigger.validate_body(vocabulary)?;
                }
                for stat in &copy.extra_static {
                    stat.validate(vocabulary)
                        .map_err(|_| DefinitionError::ContinuousEffect)?;
                }
                for mana in &copy.extra_mana {
                    if !mana.output.valid(vocabulary) {
                        return Err(DefinitionError::InvalidInstruction);
                    }
                }
                Ok(())
            }
            Self::StateMarker(ObjectStateMarkerOp::GrantFlashbackCost(cost)) => {
                if !cost.valid() {
                    return Err(DefinitionError::InvalidInstruction);
                }
                Ok(())
            }
            Self::Orientation(OrientationOp::PhaseOutUntilAttractionRollAtMost {
                player, ..
            }) => {
                let _ = player;
                Ok(())
            }
            Self::TapState(_)
            | Self::Orientation(_)
            | Self::Regenerate
            | Self::RemoveAllMarkedDamage
            | Self::Counters(
                CounterOp::Clear { .. }
                | CounterOp::Double { .. }
                | CounterOp::AddOneOfEach
                | CounterOp::TransferFromTriggeringLki
                | CounterOp::EachKind(
                    EachCounterKindOp::AddOrRemoveOne
                    | EachCounterKindOp::AddOneChosenPresent
                    | EachCounterKindOp::CopyFromTriggerEvent,
                ),
            )
            | Self::Combat(_)
            | Self::StateMarker(
                ObjectStateMarkerOp::GrantFlashback
                | ObjectStateMarkerOp::GrantGraveyardKeyword(_)
                | ObjectStateMarkerOp::GrantSuspend
                | ObjectStateMarkerOp::MarkForetold
                | ObjectStateMarkerOp::MarkPlotted
                | ObjectStateMarkerOp::SolveCase
                | ObjectStateMarkerOp::SetPrepared
                | ObjectStateMarkerOp::Harness
                | ObjectStateMarkerOp::Motivate
                | ObjectStateMarkerOp::BecomeSaddled
                | ObjectStateMarkerOp::ClearPrepared
                | ObjectStateMarkerOp::ClearGoaded
                | ObjectStateMarkerOp::Abandon
                | ObjectStateMarkerOp::UnlockDoor { .. }
                | ObjectStateMarkerOp::AdvanceClassLevel(_)
                | ObjectStateMarkerOp::RememberPermanentTarget
                | ObjectStateMarkerOp::StoreDieResult { .. }
                | ObjectStateMarkerOp::ConvertLastMovedCounter { .. }
                | ObjectStateMarkerOp::CoverChecklistTypeFromTrigger
                | ObjectStateMarkerOp::TriggerChosenAbility { .. },
            ) => Ok(()),
            Self::StateMarker(ObjectStateMarkerOp::ExileHaunting { target }) => {
                target.validate_vocabulary(vocabulary)
            }
            Self::StateMarker(ObjectStateMarkerOp::AdjustIntensity { amount, .. }) => {
                amount.validate_vocabulary(vocabulary)
            }
            Self::StateMarker(ObjectStateMarkerOp::SwitchHandWithBattlefield {
                battlefield_object,
            }) => battlefield_object.validate_vocabulary(vocabulary),
            Self::StateMarker(ObjectStateMarkerOp::CombineWithHost { augment }) => {
                augment.validate_vocabulary(vocabulary)
            }
            Self::StateMarker(ObjectStateMarkerOp::StealTextBox { victim, .. }) => {
                victim.validate_vocabulary(vocabulary)
            }
            Self::StateMarker(ObjectStateMarkerOp::CombineIntoModalDoubleFacedCard {
                cards,
                ..
            }) => cards.validate_vocabulary(vocabulary),
            Self::StateMarker(ObjectStateMarkerOp::ExchangeFromHandWithPermanentOrSpell {
                chosen,
                ..
            }) => chosen.validate_vocabulary(vocabulary),
            Self::StateMarker(ObjectStateMarkerOp::ValidateSpelledWordFromInitials {
                controller,
                ..
            }) => controller.validate_vocabulary(vocabulary),
            Self::StateMarker(ObjectStateMarkerOp::CombineAugmentOntoHost { host }) => {
                host.validate_vocabulary(vocabulary)
            }
            Self::StateMarker(ObjectStateMarkerOp::SetBackFaceFromExiled { source, .. }) => {
                source.validate_vocabulary(vocabulary)
            }
            Self::StateMarker(
                ObjectStateMarkerOp::ChooseRandomDigits { .. }
                | ObjectStateMarkerOp::CrossOutMatchingDigit
                | ObjectStateMarkerOp::RetargetPriorExchangeTargetToSelf
                | ObjectStateMarkerOp::SuspendTurnDurationEffectWhileTapped,
            ) => Ok(()),
            Self::Explore
            | Self::ResolveCounterKeyword(_)
            | Self::ResolveGrowth(_)
            | Self::ResolveTransfer(_)
            | Self::ResolveKeywordTrigger(_)
            | Self::ResolvePowerAbility(_)
            | Self::KeywordZoneAction(_)
            | Self::Myriad
            | Self::Unearth
            | Self::Ninjutsu => Ok(()),
        }
    }
}

/// Complete universal object-mutation specification (`Source -> Select -> Mutate -> Bind`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutateObjectSpec {
    pub source: ObjectQuery,
    pub selection: ZoneSelection,
    pub op: ObjectMutation,
    pub bind_mutated: Option<BindingId>,
    pub bind_succeeded: Option<BindingId>,
    /// When `true` (cost payments such as Ward/Echo/Recover/inline `PayCost`), the mutation is
    /// all-or-nothing: fewer than `min` eligible candidates or actual state changes leaves zero
    /// objects mutated and `succeeded = false` (CR 118.3). Ordinary mandatory effects leave this
    /// `false` so partial execution follows CR 609.3 / 701.26a–b.
    pub require_exact_min: bool,
}

impl MutateObjectSpec {
    /// Construct a `MutateObjectSpec` applying `op` to every object returned by `source`.
    #[must_use]
    pub fn all(source: ObjectQuery, op: ObjectMutation) -> Self {
        Self {
            source,
            selection: ZoneSelection::All,
            op,
            bind_mutated: None,
            bind_succeeded: None,
            require_exact_min: false,
        }
    }

    /// Construct a `MutateObjectSpec` with an explicit [`ZoneSelection`].
    #[must_use]
    pub fn with_selection(
        source: ObjectQuery,
        selection: ZoneSelection,
        op: ObjectMutation,
    ) -> Self {
        Self {
            source,
            selection,
            op,
            bind_mutated: None,
            bind_succeeded: None,
            require_exact_min: false,
        }
    }

    #[must_use]
    pub fn is_pass_c_op(&self) -> bool {
        matches!(
            self.op,
            ObjectMutation::StateMarker(
                ObjectStateMarkerOp::BecomeMonstrous { .. }
                    | ObjectStateMarkerOp::UnlockDoor { .. }
            ) | ObjectMutation::Combat(ObjectCombatOp::Enlist)
        )
    }

    /// Goad each object returned by `source` under `by` until `by`'s next turn (CR 701.38).
    #[must_use]
    pub fn goad(source: ObjectQuery, by: PlayerSelector) -> Self {
        Self::all(
            source,
            ObjectMutation::Goad {
                by,
                duration: crate::characteristics::ResolvedDuration::UntilControllerNextTurn,
            },
        )
    }

    /// Goad each object returned by `source` under `by` for the rest of the game (CR 701.38).
    #[must_use]
    pub fn goad_permanently(source: ObjectQuery, by: PlayerSelector) -> Self {
        Self::all(
            source,
            ObjectMutation::Goad {
                by,
                duration: crate::characteristics::ResolvedDuration::NoStatedDuration,
            },
        )
    }

    #[must_use]
    pub fn solve_case() -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::StateMarker(ObjectStateMarkerOp::SolveCase),
        )
    }

    #[must_use]
    pub fn set_prepared() -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::StateMarker(ObjectStateMarkerOp::SetPrepared),
        )
    }

    #[must_use]
    pub fn monstrosity(amount: ValueExpr) -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::StateMarker(ObjectStateMarkerOp::BecomeMonstrous { amount }),
        )
    }

    #[must_use]
    pub fn unlock_door(source: ObjectQuery, door: Option<SplitHalf>, allow_lock: bool) -> Self {
        Self::all(
            source,
            ObjectMutation::StateMarker(ObjectStateMarkerOp::UnlockDoor { door, allow_lock }),
        )
    }

    #[must_use]
    pub fn earthbend(amount: ValueExpr) -> Self {
        Self::all(ObjectQuery::Targets, ObjectMutation::Earthbend { amount })
    }

    #[must_use]
    pub fn distribute_counters(kind: CounterKind, total: u16) -> Self {
        Self::distribute_counters_among(
            ObjectQuery::Targets,
            kind,
            ValueExpr::literal(RulesInteger::from(i64::from(total))),
            false,
        )
    }

    #[must_use]
    pub fn distribute_counters_among(
        source: ObjectQuery,
        kind: CounterKind,
        total: ValueExpr,
        up_to: bool,
    ) -> Self {
        Self::all(
            source,
            ObjectMutation::Counters(CounterOp::Distribute { kind, total, up_to }),
        )
    }

    #[must_use]
    pub fn enlist() -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::Combat(ObjectCombatOp::Enlist),
        )
    }

    #[must_use]
    pub fn advance_class_level(level: u8) -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::StateMarker(ObjectStateMarkerOp::AdvanceClassLevel(level)),
        )
    }

    #[must_use]
    pub fn reselect_attack_defender() -> Self {
        Self::all(
            ObjectQuery::Targets,
            ObjectMutation::Combat(ObjectCombatOp::ReselectAttackDefender),
        )
    }

    #[must_use]
    pub fn soulbond_pair(entrant_only: bool) -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::Combat(ObjectCombatOp::SoulbondPair { entrant_only }),
        )
    }

    #[must_use]
    pub fn explore(source: ObjectQuery) -> Self {
        Self::all(source, ObjectMutation::Explore)
    }

    #[must_use]
    pub fn is_progress_or_choice_op(&self) -> bool {
        self.is_pass_c_op()
            || matches!(
                self.op,
                ObjectMutation::Connive { .. }
                    | ObjectMutation::ResolveCounterKeyword(_)
                    | ObjectMutation::ResolveGrowth(_)
                    | ObjectMutation::ResolveTransfer(_)
                    | ObjectMutation::ResolveKeywordTrigger(_)
                    | ObjectMutation::ResolvePowerAbility(_)
                    | ObjectMutation::KeywordZoneAction(_)
                    | ObjectMutation::Myriad
                    | ObjectMutation::Unearth
                    | ObjectMutation::Ninjutsu
                    | ObjectMutation::TokenAttach(_)
                    | ObjectMutation::StateMarker(ObjectStateMarkerOp::RememberPermanentTarget)
            )
    }

    #[must_use]
    pub fn connive(source: ObjectQuery, count: ValueExpr) -> Self {
        Self::all(source, ObjectMutation::Connive { count: Some(count) })
    }

    #[must_use]
    pub fn connive_finalize(source: ObjectQuery) -> Self {
        Self::all(source, ObjectMutation::Connive { count: None })
    }

    #[must_use]
    pub fn resolve_counter_keyword(kw: CounterKeyword) -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::ResolveCounterKeyword(kw),
        )
    }

    #[must_use]
    pub fn resolve_growth(kw: GrowthKeyword) -> Self {
        Self::all(ObjectQuery::Source, ObjectMutation::ResolveGrowth(kw))
    }

    #[must_use]
    pub fn resolve_transfer(kw: TransferKeyword) -> Self {
        Self::all(ObjectQuery::Source, ObjectMutation::ResolveTransfer(kw))
    }

    #[must_use]
    pub fn resolve_keyword_trigger(kw: CombatTriggerKeyword) -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::ResolveKeywordTrigger(kw),
        )
    }

    #[must_use]
    pub fn resolve_power_ability(ability: crate::activated::PowerAbility) -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::ResolvePowerAbility(ability),
        )
    }

    #[must_use]
    pub fn sacrifice_evoked() -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::KeywordZoneAction(KeywordZoneOp::SacrificeEvoked),
        )
    }

    #[must_use]
    pub fn sacrifice_state_trigger_source() -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::KeywordZoneAction(KeywordZoneOp::SacrificeStateTriggerSource),
        )
    }

    #[must_use]
    pub fn myriad() -> Self {
        Self::all(ObjectQuery::Source, ObjectMutation::Myriad)
    }

    #[must_use]
    pub fn unearth() -> Self {
        Self::all(ObjectQuery::Source, ObjectMutation::Unearth)
    }

    #[must_use]
    pub fn ninjutsu() -> Self {
        Self::all(ObjectQuery::Source, ObjectMutation::Ninjutsu)
    }

    #[must_use]
    pub fn exile_defeated_siege() -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::KeywordZoneAction(KeywordZoneOp::ExileDefeatedSiege),
        )
    }

    #[must_use]
    pub fn exile_unearthed(object: ObjectId) -> Self {
        Self::all(
            ObjectQuery::Fixed(vec![object]),
            ObjectMutation::KeywordZoneAction(KeywordZoneOp::ExileUnearthed(object)),
        )
    }

    #[must_use]
    pub fn schedule_artifact_return(object: ObjectId) -> Self {
        Self::all(
            ObjectQuery::Fixed(vec![object]),
            ObjectMutation::KeywordZoneAction(KeywordZoneOp::ScheduleArtifactReturn(object)),
        )
    }

    #[must_use]
    pub fn return_earthbent_card() -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::KeywordZoneAction(KeywordZoneOp::ReturnEarthbentCard),
        )
    }

    #[must_use]
    pub fn aura_swap() -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::KeywordZoneAction(KeywordZoneOp::AuraSwap),
        )
    }

    #[must_use]
    pub fn create_aura_token_attached(
        host: ObjectQuery,
        definition: Box<crate::token::TokenDefinition>,
        up_to_one: bool,
    ) -> Self {
        Self::all(
            host,
            ObjectMutation::TokenAttach(TokenAttachOp::CreateAuraAttached {
                definition,
                up_to_one,
            }),
        )
    }

    #[must_use]
    pub fn create_aura_token_attached_to_player(
        player: super::PlayerSelector,
        definition: Box<crate::token::TokenDefinition>,
    ) -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::TokenAttach(TokenAttachOp::CreateAuraAttachedToPlayer {
                player: Box::new(player),
                definition,
            }),
        )
    }

    #[must_use]
    pub fn create_token_and_attach(definition: Box<crate::token::TokenDefinition>) -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::TokenAttach(TokenAttachOp::CreateAndAttach { definition }),
        )
    }

    #[must_use]
    pub fn create_token_copy(source: ObjectQuery, copy: Box<TokenCopySpec>) -> Self {
        Self::all(
            source,
            ObjectMutation::TokenAttach(TokenAttachOp::CreateCopy(copy)),
        )
    }

    #[must_use]
    pub fn remember_permanent_target() -> Self {
        Self::all(
            ObjectQuery::Targets,
            ObjectMutation::StateMarker(ObjectStateMarkerOp::RememberPermanentTarget),
        )
    }

    /// Attach the resolving source using an Equip, Fortify, or Reconfigure ability.
    #[must_use]
    pub fn attach_ability(ability: crate::attachment::AttachAbility) -> Self {
        Self::all(
            ObjectQuery::Source,
            ObjectMutation::Attach(AttachOp::ToObject {
                host: Box::new(ObjectQuery::Targets),
                ability: Some(ability),
            }),
        )
    }

    /// Exchange control of two battlefield permanents (CR 701.10a).
    #[must_use]
    pub fn exchange_control(first: ObjectQuery, second: ObjectQuery) -> Self {
        Self::all(
            first,
            ObjectMutation::Control(ControlOp::Exchange {
                other: Box::new(second),
            }),
        )
    }

    #[must_use]
    pub fn uses_target(&self) -> bool {
        self.source.uses_target() || self.selection.uses_target() || self.op.uses_target()
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        self.source.validate_vocabulary(vocabulary)?;
        self.selection.validate_vocabulary(vocabulary)?;
        self.op.validate_vocabulary(vocabulary)
    }
}
