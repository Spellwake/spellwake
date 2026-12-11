//! Strictly-typed CR 702 keyword ability parser for `v2`.
//!
//! Handles evergreen, deciduous, and named MTG keyword abilities plus their typed parameters
//! (costs, numbers, filters, color masks, and `everything`).

use crate::ast::{CardTypeMask, ColorMask, CompareOp, ControllerRelation, StatKind, SupertypeMask};
use crate::v2::cost::parse_cost_list;
use crate::v2::filter::{parse_object_filter, parse_subject_ref};
use crate::v2::ir::{
    AnaphoraRef, CraftMaterialSpec, FilterPredicate, KeywordKind, KeywordParam, KeywordSpec,
    ObjectFilter, SharedProperty, StatBound, SubjectRef, ValueExpr,
};
use crate::v2::lexer::TokenKind;
use crate::v2::parser::{PResult, TokenStream, opt, try_parse};
use crate::vocab::{lookup_card_type, lookup_color, lookup_supertype};

/// Parse a typed [`KeywordKind`] (multi-word and single-word CR 702 keywords).
pub fn parse_keyword_kind(ts: &mut TokenStream<'_>) -> PResult<KeywordKind> {
    const MULTI_WORD_KEYWORDS: &[(&[&str], KeywordKind)] = &[
        (&["land", "casualty"], KeywordKind::LandCasualty),
        (&["first", "strike"], KeywordKind::FirstStrike),
        (&["double", "strike"], KeywordKind::DoubleStrike),
        (&["double", "team"], KeywordKind::DoubleTeam),
        (&["starting", "intensity"], KeywordKind::Intensity),
        (&["split", "second"], KeywordKind::SplitSecond),
        (&["cumulative", "upkeep"], KeywordKind::CumulativeUpkeep),
        (&["basic", "landcycling"], KeywordKind::BasicLandcycling),
        (&["battle", "cry"], KeywordKind::BattleCry),
        (&["living", "weapon"], KeywordKind::LivingWeapon),
        (&["umbra", "armor"], KeywordKind::UmbraArmor),
        (&["totem", "armor"], KeywordKind::UmbraArmor),
        (&["level", "up"], KeywordKind::LevelUp),
        (&["aura", "swap"], KeywordKind::AuraSwap),
        (&["hidden", "agenda"], KeywordKind::HiddenAgenda),
        (&["double", "agenda"], KeywordKind::DoubleAgenda),
        (&["read", "ahead"], KeywordKind::ReadAhead),
        (&["commander", "ninjutsu"], KeywordKind::NinjutsuCommander),
        (
            &["choose", "a", "background"],
            KeywordKind::ChooseABackground,
        ),
        (&["doctor's", "companion"], KeywordKind::DoctorsCompanion),
        (&["friends", "forever"], KeywordKind::FriendsForever),
        (&["job", "select"], KeywordKind::JobSelect),
        (
            &["more", "than", "meets", "the", "eye"],
            KeywordKind::MoreThanMeetsTheEye,
        ),
        (&["beam", "me", "up"], KeywordKind::BeamMeUp),
        (&["living", "metal"], KeywordKind::LivingMetal),
        (&["sticker", "kicker"], KeywordKind::StickerKicker),
        (&["space", "sculptor"], KeywordKind::SpaceSculptor),
        (&["bands", "with", "other"], KeywordKind::BandsWithOther),
        (&["triple", "strike"], KeywordKind::TripleStrike),
        (&["firstest", "strike"], KeywordKind::FirstestStrike),
        (&["last", "strike"], KeywordKind::LastStrike),
        (&["alpha", "strike"], KeywordKind::AlphaStrike),
        (&["super", "haste"], KeywordKind::SuperHaste),
        (&["art", "menace"], KeywordKind::ArtMenace),
        (&["art", "rampage"], KeywordKind::ArtRampage),
        (&["bedtime", "story"], KeywordKind::BedtimeStory),
        (&["grazing", "type"], KeywordKind::GrazingType),
        (&["best", "in", "show"], KeywordKind::BestInShow),
        (&["just", "a", "second"], KeywordKind::JustASecond),
        (&["library", "ninjutsu"], KeywordKind::LibraryNinjutsu),
        (&["reverse", "miracle"], KeywordKind::ReverseMiracle),
        (&["equipment", "swap"], KeywordKind::EquipmentSwap),
        (&["assist", "kicker"], KeywordKind::AssistKicker),
        (&["buddy", "list"], KeywordKind::BuddyList),
        (
            &["landwalk", "of", "your", "choice"],
            KeywordKind::LandwalkOfChoice,
        ),
        (
            &["protection", "from", "a", "color", "of", "your", "choice"],
            KeywordKind::ProtectionFromColorOfChoice,
        ),
    ];
    const BANG_KEYWORDS: &[(&[&str], KeywordKind)] = &[
        (&["for", "mirrodin"], KeywordKind::ForMirrodin),
        (&["start", "your", "engines"], KeywordKind::StartYourEngines),
    ];
    // Multi-word keywords first (longest match)
    for &(phrase, kind) in MULTI_WORD_KEYWORDS {
        if ts.eat_phrase(phrase) {
            return Ok(kind);
        }
    }
    for &(phrase, kind) in BANG_KEYWORDS {
        if ts.eat_phrase(phrase) {
            if matches!(ts.peek().map(|t| &t.kind), Some(TokenKind::Bang)) {
                ts.next_tok();
            }
            return Ok(kind);
        }
    }
    // Multi-word `<type/supertype> <type>cycling` (`artifact landcycling`, `legendary landcycling`, etc.)
    {
        let tc2_cp = ts.checkpoint();
        if let Some(w1) = ts.peek_word() {
            let low1 = w1.to_ascii_lowercase();
            let is_mod = lookup_card_type(&low1).is_some()
                || (low1 != "basic" && lookup_supertype(&low1).is_some());
            if is_mod {
                ts.next_word();
                if let Some(w2) = ts.peek_word() {
                    let low2 = w2.to_ascii_lowercase();
                    if low2.ends_with("cycling")
                        && low2.len() > "cycling".len()
                        && parse_typecycling_prefix(&low2[..low2.len() - "cycling".len()], ts.vocab)
                            .is_some()
                    {
                        ts.next_word();
                        return Ok(KeywordKind::Typecycling);
                    }
                }
            }
        }
        ts.restore(tc2_cp);
    }
    // Multi-word landwalk variants (`snow forestwalk`, `snow swampwalk`, `snow landwalk`,
    // `nonbasic landwalk`, `legendary landwalk`, `artifact landwalk`, `basic landwalk`)
    {
        let lw_cp = ts.checkpoint();
        if ts.eat_any_word(&[
            "snow",
            "snow-covered",
            "nonbasic",
            "legendary",
            "artifact",
            "basic",
        ]) && let Some(nw) = ts.peek_word()
            && nw.to_ascii_lowercase().ends_with("walk")
            && nw.len() > "walk".len()
        {
            ts.next_word();
            return Ok(KeywordKind::Landwalk);
        }
        ts.restore(lw_cp);
    }

    let cp = ts.checkpoint();
    let Some(w) = ts.next_word() else {
        return Err(ts.err("expected keyword"));
    };
    let low = w.to_ascii_lowercase();
    let kind = if let Some(kw) = lookup_single_word_keyword(&low) {
        kw
    } else {
        match low.as_str() {
            _ if (ts.vocab.lookup_subtype(&low).is_some() || lookup_card_type(&low).is_some())
                && ts.eat_word("offering") =>
            {
                KeywordKind::Offering
            }
            other
                if other.ends_with("cycling")
                    && other.len() > "cycling".len()
                    && parse_typecycling_prefix(
                        &other[..other.len() - "cycling".len()],
                        ts.vocab,
                    )
                    .is_some() =>
            {
                KeywordKind::Typecycling
            }
            other
                if other.ends_with("walk")
                    && other.len() > "walk".len()
                    && parse_landwalk_prefix(
                        None,
                        &other[..other.len() - "walk".len()],
                        ts.vocab,
                    )
                    .is_some() =>
            {
                KeywordKind::Landwalk
            }
            _ => {
                ts.restore(cp);
                return Err(ts.err("expected known MTG keyword"));
            }
        }
    };
    Ok(kind)
}

fn lookup_single_word_keyword(word: &str) -> Option<KeywordKind> {
    let kind = match word {
        "flying" => KeywordKind::Flying,
        "deathtouch" => KeywordKind::Deathtouch,
        "haste" => KeywordKind::Haste,
        "hexproof" => KeywordKind::Hexproof,
        "indestructible" => KeywordKind::Indestructible,
        "lifelink" => KeywordKind::Lifelink,
        "menace" => KeywordKind::Menace,
        "reach" => KeywordKind::Reach,
        "trample" => KeywordKind::Trample,
        "vigilance" => KeywordKind::Vigilance,
        "defender" => KeywordKind::Defender,
        "flash" => KeywordKind::Flash,
        "shroud" => KeywordKind::Shroud,
        "ward" => KeywordKind::Ward,
        "equip" => KeywordKind::Equip,
        "kicker" => KeywordKind::Kicker,
        "multikicker" => KeywordKind::Multikicker,
        "flashback" => KeywordKind::Flashback,
        "cycling" => KeywordKind::Cycling,
        "suspend" => KeywordKind::Suspend,
        "spree" => KeywordKind::Spree,
        "protection" => KeywordKind::Protection,
        "enchant" => KeywordKind::Enchant,
        "toxic" => KeywordKind::Toxic,
        "afflict" => KeywordKind::Afflict,
        "annihilator" => KeywordKind::Annihilator,
        "cascade" => KeywordKind::Cascade,
        "convoke" => KeywordKind::Convoke,
        "delve" => KeywordKind::Delve,
        "prowess" => KeywordKind::Prowess,
        "wither" => KeywordKind::Wither,
        "infect" => KeywordKind::Infect,
        "undying" => KeywordKind::Undying,
        "persist" => KeywordKind::Persist,
        "exalted" => KeywordKind::Exalted,
        "extort" => KeywordKind::Extort,
        "fear" => KeywordKind::Fear,
        "intimidate" => KeywordKind::Intimidate,
        "skulk" => KeywordKind::Skulk,
        "shadow" => KeywordKind::Shadow,
        "horsemanship" => KeywordKind::Horsemanship,
        "flanking" => KeywordKind::Flanking,
        "banding" => KeywordKind::Banding,
        "changeling" => KeywordKind::Changeling,
        "devoid" => KeywordKind::Devoid,
        "storm" => KeywordKind::Storm,
        "rebound" => KeywordKind::Rebound,
        "retrace" => KeywordKind::Retrace,
        "buyback" => KeywordKind::Buyback,
        "entwine" => KeywordKind::Entwine,
        "overload" => KeywordKind::Overload,
        "miracle" => KeywordKind::Miracle,
        "foretell" => KeywordKind::Foretell,
        "plot" => KeywordKind::Plot,
        "warp" => KeywordKind::Warp,
        "escape" => KeywordKind::Escape,
        "unearth" => KeywordKind::Unearth,
        "blitz" => KeywordKind::Blitz,
        "dash" => KeywordKind::Dash,
        "evoke" => KeywordKind::Evoke,
        "bestow" => KeywordKind::Bestow,
        "ninjutsu" => KeywordKind::Ninjutsu,
        "squirrellink" => KeywordKind::Squirrellink,
        "augment" => KeywordKind::Augment,
        "undeathtouch" => KeywordKind::Undeathtouch,
        "knightlifelink" => KeywordKind::Knightlifelink,
        "host" => KeywordKind::Host,
        "daunt" => KeywordKind::Daunt,
        "aggressive" => KeywordKind::Aggressive,
        "forbidden" => KeywordKind::Forbidden,
        "coststorm" => KeywordKind::Coststorm,
        "bank" => KeywordKind::Bank,
        "deworded" => KeywordKind::Deworded,
        "tasty" => KeywordKind::Tasty,
        "hope" => KeywordKind::Hope,
        "tantrum" => KeywordKind::Tantrum,
        "megalegendary" => KeywordKind::Megalegendary,
        "upgrade" => KeywordKind::Upgrade,
        "shackle" => KeywordKind::Shackle,
        "scrycast" => KeywordKind::Scrycast,
        "flashforward" => KeywordKind::Flashforward,
        "multicleave" => KeywordKind::Multicleave,
        "motivate" => KeywordKind::Motivate,
        "reflect" => KeywordKind::Reflect,
        "teach" => KeywordKind::Teach,
        "spellmorph" => KeywordKind::Spellmorph,
        "negamorph" => KeywordKind::Negamorph,
        "proliferatelink" => KeywordKind::Proliferatelink,
        "annihinfect" => KeywordKind::Annihinfect,
        "nimble" => KeywordKind::Nimble,
        "thoughtweft" => KeywordKind::Thoughtweft,
        "positioning" => KeywordKind::Positioning,
        "interplanar" => KeywordKind::Interplanar,
        "spark" => KeywordKind::Spark,
        "blurry" => KeywordKind::Blurry,
        "denimwalk" => KeywordKind::Denimwalk,
        "rangeling" => KeywordKind::Rangeling,
        "morph" => KeywordKind::Morph,
        "megamorph" => KeywordKind::Megamorph,
        "disguise" => KeywordKind::Disguise,
        "crew" => KeywordKind::Crew,
        "saddle" => KeywordKind::Saddle,
        "station" => KeywordKind::Station,
        "partner" => KeywordKind::Partner,
        "companion" => KeywordKind::Companion,
        "fuse" => KeywordKind::Fuse,
        "plainswalk" => KeywordKind::Plainswalk,
        "islandwalk" => KeywordKind::Islandwalk,
        "swampwalk" => KeywordKind::Swampwalk,
        "mountainwalk" => KeywordKind::Mountainwalk,
        "forestwalk" => KeywordKind::Forestwalk,
        "landwalk" => KeywordKind::Landwalk,
        "affinity" => KeywordKind::Affinity,
        "madness" => KeywordKind::Madness,
        "echo" => KeywordKind::Echo,
        "vanishing" => KeywordKind::Vanishing,
        "fading" => KeywordKind::Fading,
        "soulbond" => KeywordKind::Soulbond,
        "evolve" => KeywordKind::Evolve,
        "outlast" => KeywordKind::Outlast,
        "exploit" => KeywordKind::Exploit,
        "renown" => KeywordKind::Renown,
        "awaken" => KeywordKind::Awaken,
        "surge" => KeywordKind::Surge,
        "emerge" => KeywordKind::Emerge,
        "escalate" => KeywordKind::Escalate,
        "fabricate" => KeywordKind::Fabricate,
        "improvise" => KeywordKind::Improvise,
        "aftermath" => KeywordKind::Aftermath,
        "embalm" => KeywordKind::Embalm,
        "eternalize" => KeywordKind::Eternalize,
        "ascend" => KeywordKind::Ascend,
        "assist" => KeywordKind::Assist,
        "jump-start" => KeywordKind::JumpStart,
        "mentor" => KeywordKind::Mentor,
        "riot" => KeywordKind::Riot,
        "spectacle" => KeywordKind::Spectacle,
        "afterlife" => KeywordKind::Afterlife,
        "mutate" => KeywordKind::Mutate,
        "encore" => KeywordKind::Encore,
        "boast" => KeywordKind::Boast,
        "disturb" => KeywordKind::Disturb,
        "decayed" => KeywordKind::Decayed,
        "daybound" => KeywordKind::Daybound,
        "nightbound" => KeywordKind::Nightbound,
        "cleave" => KeywordKind::Cleave,
        "training" => KeywordKind::Training,
        "reconfigure" => KeywordKind::Reconfigure,
        "compleated" => KeywordKind::Compleated,
        "casualty" => KeywordKind::Casualty,
        "myriad" => KeywordKind::Myriad,
        "enlist" => KeywordKind::Enlist,
        "squad" => KeywordKind::Squad,
        "prototype" => KeywordKind::Prototype,
        "backup" => KeywordKind::Backup,
        "bargain" => KeywordKind::Bargain,
        "craft" => KeywordKind::Craft,
        "offspring" => KeywordKind::Offspring,
        "impending" => KeywordKind::Impending,
        "harmonize" => KeywordKind::Harmonize,
        "mobilize" => KeywordKind::Mobilize,
        "phasing" => KeywordKind::Phasing,
        "rampage" => KeywordKind::Rampage,
        "bushido" => KeywordKind::Bushido,
        "modular" => KeywordKind::Modular,
        "sunburst" => KeywordKind::Sunburst,
        "dredge" => KeywordKind::Dredge,
        "bloodthirst" => KeywordKind::Bloodthirst,
        "graft" => KeywordKind::Graft,
        "ripple" => KeywordKind::Ripple,
        "recover" => KeywordKind::Recover,
        "frenzy" => KeywordKind::Frenzy,
        "absorb" => KeywordKind::Absorb,
        "fortify" => KeywordKind::Fortify,
        "gravestorm" => KeywordKind::Gravestorm,
        "poisonous" => KeywordKind::Poisonous,
        "transfigure" => KeywordKind::Transfigure,
        "champion" => KeywordKind::Champion,
        "hideaway" => KeywordKind::Hideaway,
        "prowl" => KeywordKind::Prowl,
        "reinforce" => KeywordKind::Reinforce,
        "conspire" => KeywordKind::Conspire,
        "planet" => KeywordKind::Planet,
        "spaceship" => KeywordKind::Spaceship,
        "four-faced" => KeywordKind::FourFaced,
        "legacy" => KeywordKind::Legacy,
        "devour" => KeywordKind::Devour,
        "scavenge" => KeywordKind::Scavenge,
        "unleash" => KeywordKind::Unleash,
        "cipher" => KeywordKind::Cipher,
        "tribute" => KeywordKind::Tribute,
        "dethrone" => KeywordKind::Dethrone,
        "melee" => KeywordKind::Melee,
        "undaunted" => KeywordKind::Undaunted,
        "ingest" => KeywordKind::Ingest,
        "meld" => KeywordKind::Meld,
        "ravenous" => KeywordKind::Ravenous,
        "demonstrate" => KeywordKind::Demonstrate,
        "freerunning" => KeywordKind::Freerunning,
        "splice" => KeywordKind::Splice,
        "soulshift" => KeywordKind::Soulshift,
        "firebending" => KeywordKind::Firebending,
        "epic" => KeywordKind::Epic,
        "replicate" => KeywordKind::Replicate,
        "sneak" => KeywordKind::Sneak,
        "teamwork" => KeywordKind::Teamwork,
        "mayhem" => KeywordKind::Mayhem,
        "amplify" => KeywordKind::Amplify,
        "gift" => KeywordKind::Gift,
        "provoke" => KeywordKind::Provoke,
        "transmute" => KeywordKind::Transmute,
        "increment" => KeywordKind::Increment,
        "paradigm" => KeywordKind::Paradigm,
        "haunt" => KeywordKind::Haunt,
        "storied" => KeywordKind::Storied,
        "tiered" => KeywordKind::Tiered,
        "web-slinging" => KeywordKind::WebSlinging,
        "intensity" => KeywordKind::Intensity,
        "specialize" => KeywordKind::Specialize,
        _ => return None,
    };
    Some(kind)
}

fn parse_typecycling_prefix(
    prefix: &str,
    vocab: &crate::vocab::Vocabulary,
) -> Option<ObjectFilter> {
    if let Some(ct) = lookup_card_type(prefix) {
        return Some(ObjectFilter {
            any_types: ct,
            ..Default::default()
        });
    }
    if let Some(st) = lookup_supertype(prefix) {
        return Some(ObjectFilter {
            required_supertypes: st,
            ..Default::default()
        });
    }
    if let Some(sub) = vocab.lookup_subtype(prefix) {
        return Some(ObjectFilter {
            subtypes: vec![sub.to_string()],
            ..Default::default()
        });
    }
    if let Some(kw) = lookup_single_word_keyword(prefix) {
        return Some(ObjectFilter {
            required_keywords: vec![kw],
            ..Default::default()
        });
    }
    None
}

fn parse_landwalk_prefix(
    mod_word: Option<&str>,
    walk_stem: &str,
    vocab: &crate::vocab::Vocabulary,
) -> Option<ObjectFilter> {
    let mut flt = ObjectFilter::default();
    match walk_stem {
        "land" => {
            flt.any_types = CardTypeMask::LAND;
        }
        other => {
            if let Some(ct) = lookup_card_type(other) {
                flt.any_types = ct;
            } else {
                let sub = vocab.lookup_subtype(other)?;
                flt.subtypes.push(sub.to_string());
            }
        }
    }
    if let Some(m) = mod_word {
        match m {
            "nonbasic" => {
                flt.forbidden_supertypes = flt.forbidden_supertypes.union(SupertypeMask::BASIC);
            }
            "basic" => {
                flt.required_supertypes = flt.required_supertypes.union(SupertypeMask::BASIC);
            }
            "legendary" => {
                flt.required_supertypes = flt.required_supertypes.union(SupertypeMask::LEGENDARY);
            }
            "snow" | "snow-covered" => {
                flt.required_supertypes = flt.required_supertypes.union(SupertypeMask::SNOW);
            }
            "artifact" => {
                flt.all_types = CardTypeMask::ARTIFACT.union(flt.any_types);
                flt.any_types = CardTypeMask::EMPTY;
            }
            _ => return None,
        }
    }
    Some(flt)
}

/// Parse a keyword specification including optional typed parameter.
pub fn parse_keyword_spec(ts: &mut TokenStream<'_>) -> PResult<KeywordSpec> {
    parse_keyword_spec_inner(ts, true)
}

/// Parse a keyword specification without deferring trailing `. Activate only ...` clauses.
pub(crate) fn parse_keyword_spec_unrestricted(ts: &mut TokenStream<'_>) -> PResult<KeywordSpec> {
    parse_keyword_spec_inner(ts, false)
}

fn parse_keyword_spec_inner(
    ts: &mut TokenStream<'_>,
    defer_activate_only: bool,
) -> PResult<KeywordSpec> {
    let spec_start_cp = ts.checkpoint();
    // Capture multi-word `<type/supertype> <type>cycling <cost>` (e.g. `Artifact landcycling {2}`)
    // losslessly into `KeywordParam::FilterAndCost`.
    {
        let tc2_cp = ts.checkpoint();
        if let Some(w1) = ts.peek_word() {
            let low1 = w1.to_ascii_lowercase();
            let mod_ct = lookup_card_type(&low1);
            let mod_st = if low1 != "basic" {
                lookup_supertype(&low1)
            } else {
                None
            };
            if mod_ct.is_some() || mod_st.is_some() {
                ts.next_word();
                if let Some(w2) = ts.peek_word() {
                    let low2 = w2.to_ascii_lowercase();
                    if low2.ends_with("cycling")
                        && low2.len() > "cycling".len()
                        && let Some(mut flt) = parse_typecycling_prefix(
                            &low2[..low2.len() - "cycling".len()],
                            ts.vocab,
                        )
                    {
                        ts.next_word();
                        if let Some(ct) = mod_ct {
                            flt.all_types = flt.all_types.union(ct).union(flt.any_types);
                            flt.any_types = CardTypeMask::EMPTY;
                        }
                        if let Some(st) = mod_st {
                            flt.required_supertypes = flt.required_supertypes.union(st);
                        }
                        let _ = ts.eat_em_dash();
                        let param = opt(ts, parse_cost_list)
                            .map(|costs| KeywordParam::FilterAndCost(Box::new(flt.clone()), costs))
                            .or_else(|| Some(KeywordParam::Filter(Box::new(flt))));
                        return Ok(KeywordSpec {
                            kind: KeywordKind::Typecycling,
                            param,
                        });
                    }
                }
            }
        }
        ts.restore(tc2_cp);
    }
    // Capture `<type>cycling <cost>` prefix losslessly into `KeywordParam::FilterAndCost`.
    {
        let tc_cp = ts.checkpoint();
        if let Some(w) = ts.peek_word() {
            let low = w.to_ascii_lowercase();
            if low.ends_with("cycling")
                && low.len() > "cycling".len()
                && let Some(flt) =
                    parse_typecycling_prefix(&low[..low.len() - "cycling".len()], ts.vocab)
            {
                ts.next_word();
                let _ = ts.eat_em_dash();
                let param = opt(ts, parse_cost_list)
                    .map(|costs| KeywordParam::FilterAndCost(Box::new(flt.clone()), costs))
                    .or_else(|| Some(KeywordParam::Filter(Box::new(flt))));
                return Ok(KeywordSpec {
                    kind: KeywordKind::Typecycling,
                    param,
                });
            }
        }
        ts.restore(tc_cp);
    }
    // Capture typed non-basic landwalk variants (`Desertwalk`, `Nonbasic landwalk`, `Snow forestwalk`,
    // `Snow swampwalk`, `Snow landwalk`, `Legendary landwalk`, `Artifact landwalk`) losslessly.
    {
        let lw_cp = ts.checkpoint();
        if let Some(w1) = ts.peek_word() {
            let low1 = w1.to_ascii_lowercase();
            if matches!(
                low1.as_str(),
                "snow" | "snow-covered" | "nonbasic" | "legendary" | "artifact" | "basic"
            ) {
                ts.next_word();
                if let Some(w2) = ts.peek_word() {
                    let low2 = w2.to_ascii_lowercase();
                    if low2.ends_with("walk")
                        && low2.len() > "walk".len()
                        && let Some(flt) = parse_landwalk_prefix(
                            Some(&low1),
                            &low2[..low2.len() - "walk".len()],
                            ts.vocab,
                        )
                    {
                        ts.next_word();
                        return Ok(KeywordSpec {
                            kind: KeywordKind::Landwalk,
                            param: Some(KeywordParam::Filter(Box::new(flt))),
                        });
                    }
                }
            } else if low1.ends_with("walk")
                && low1.len() > "walk".len()
                && !matches!(
                    low1.as_str(),
                    "plainswalk"
                        | "islandwalk"
                        | "swampwalk"
                        | "mountainwalk"
                        | "forestwalk"
                        | "landwalk"
                )
                && let Some(flt) =
                    parse_landwalk_prefix(None, &low1[..low1.len() - "walk".len()], ts.vocab)
            {
                ts.next_word();
                return Ok(KeywordSpec {
                    kind: KeywordKind::Landwalk,
                    param: Some(KeywordParam::Filter(Box::new(flt))),
                });
            }
        }
        ts.restore(lw_cp);
    }
    // Capture `<subtype/card-type> offering` losslessly into `KeywordParam::Filter`.
    {
        let off_cp = ts.checkpoint();
        if let Some(w) = ts.peek_word() {
            let low = w.to_ascii_lowercase();
            let flt_opt = if let Some(ct) = lookup_card_type(&low) {
                Some(ObjectFilter {
                    all_types: ct,
                    ..Default::default()
                })
            } else {
                ts.vocab.lookup_subtype(&low).map(|sub| ObjectFilter {
                    subtypes: vec![sub.to_string()],
                    ..Default::default()
                })
            };
            if let Some(flt) = flt_opt {
                ts.next_word();
                if ts.eat_word("offering") {
                    return Ok(KeywordSpec {
                        kind: KeywordKind::Offering,
                        param: Some(KeywordParam::Filter(Box::new(flt))),
                    });
                }
            }
        }
        ts.restore(off_cp);
    }
    let kind = parse_keyword_kind(ts)?;
    let param = match kind {
        KeywordKind::Equip => {
            // `Equip {2}`, `Equip Soldier {1}`, `Equip legendary creature {2}`, `Equip worthy {1}`
            let _ = ts.eat_em_dash();
            let eq_param = if let Ok(costs) = try_parse(ts, parse_cost_list) {
                Some(KeywordParam::Cost(costs))
            } else if ts.eat_word("worthy")
                && let Ok(costs) = try_parse(ts, parse_cost_list)
            {
                // CR `worthy` creature batch: legendary non-Villain creature that's red and/or white.
                let worthy = ObjectFilter {
                    any_types: CardTypeMask::CREATURE,
                    required_supertypes: SupertypeMask::LEGENDARY,
                    forbidden_subtypes: vec!["Villain".to_string()],
                    any_colors: ColorMask::RED.union(ColorMask::WHITE),
                    ..Default::default()
                };
                Some(KeywordParam::FilterAndCost(Box::new(worthy), costs))
            } else if let Ok(flt) = try_parse(ts, parse_object_filter)
                && let Ok(costs) = try_parse(ts, parse_cost_list)
            {
                Some(KeywordParam::FilterAndCost(Box::new(flt), costs))
            } else {
                None
            };
            // Defer `Equip <cost>. Activate only ...` to `StaticAbility::EquipWithRestriction`.
            if defer_activate_only && eq_param.is_some() {
                let act_cp = ts.checkpoint();
                if ts.eat_period() && ts.eat_phrase(&["activate", "only"]) {
                    ts.restore(spec_start_cp);
                    return Err(
                        ts.err("equip with activation restriction deferred to static parser")
                    );
                }
                ts.restore(act_cp);
            }
            eq_param
        }
        KeywordKind::Suspend
        | KeywordKind::Awaken
        | KeywordKind::Impending
        | KeywordKind::Reinforce => {
            // `Suspend 3 - {1}{R}`, `Suspend X - {X}{W}{W}`, `Awaken 4 - {4}{W}{W}`, `Reinforce X - {X}{G}{G}`
            if let Some(n) = ts.next_number(false).and_then(|v| u16::try_from(v).ok()) {
                let _ = ts.eat_em_dash();
                if let Ok(costs) = try_parse(ts, parse_cost_list) {
                    Some(KeywordParam::NumberAndCost(n, costs))
                } else {
                    Some(KeywordParam::Number(n))
                }
            } else if ts.eat_word("x") {
                let _ = ts.eat_em_dash();
                if let Ok(costs) = try_parse(ts, parse_cost_list) {
                    Some(KeywordParam::Cost(costs))
                } else {
                    Some(KeywordParam::VariableX)
                }
            } else {
                None
            }
        }
        KeywordKind::Trample => {
            // `Trample over planeswalkers`
            if ts.eat_phrase(&["over", "planeswalkers"]) {
                Some(KeywordParam::Filter(Box::new(ObjectFilter {
                    any_types: CardTypeMask::PLANESWALKER,
                    ..Default::default()
                })))
            } else {
                None
            }
        }
        KeywordKind::Landwalk => {
            // `landwalk of the chosen type`, `landwalk of that type`,
            // `landwalk of each of the land types of the sacrificed land`
            if ts.eat_phrase(&["of", "the", "chosen", "type"])
                || ts.eat_phrase(&["of", "that", "type"])
            {
                Some(KeywordParam::Filter(Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::OfChosenCreatureType],
                    ..Default::default()
                })))
            } else if ts.eat_phrase(&["of", "each", "of", "the", "land", "types", "of"])
                && let Ok(subj) = try_parse(ts, parse_subject_ref)
            {
                Some(KeywordParam::Filter(Box::new(ObjectFilter {
                    predicates: vec![FilterPredicate::SharesPropertyWith {
                        property: SharedProperty::LandType,
                        reference: Box::new(subj),
                        negated: false,
                    }],
                    ..Default::default()
                })))
            } else {
                None
            }
        }
        KeywordKind::Emerge => {
            // `Emerge {5}{U}{U}` OR `Emerge from artifact {5}{B}{B}`
            let ecp = ts.checkpoint();
            if ts.eat_word("from")
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && let Ok(costs) = try_parse(ts, parse_cost_list)
            {
                Some(KeywordParam::FilterAndCost(Box::new(flt), costs))
            } else {
                ts.restore(ecp);
                let _ = ts.eat_em_dash();
                opt(ts, parse_cost_list).map(KeywordParam::Cost)
            }
        }
        KeywordKind::Modular => {
            // `Modular 2`, `Modular X`
            if ts.eat_word("x") {
                Some(KeywordParam::VariableX)
            } else {
                ts.next_number(false)
                    .and_then(|n| u16::try_from(n).ok())
                    .map(KeywordParam::Number)
            }
        }
        KeywordKind::Intensity => ts
            .next_number(false)
            .and_then(|n| u16::try_from(n).ok())
            .map(KeywordParam::Number),
        KeywordKind::Devour => parse_x_bound_or_number(ts).or_else(|| {
            // `Devour <filter> <N|X>` (e.g. `Devour artifact 1`)
            let dcp = ts.checkpoint();
            if let Ok(flt) = try_parse(ts, parse_object_filter) {
                let amount = if ts.eat_word("x") {
                    Some(ValueExpr::Var(crate::v2::ir::VarName::X))
                } else {
                    ts.next_number(false).map(ValueExpr::Const)
                };
                if let Some(amount) = amount {
                    return Some(KeywordParam::FilterAndNumber(Box::new(flt), amount));
                }
            }
            ts.restore(dcp);
            None
        }),
        KeywordKind::CumulativeUpkeep => {
            let had_em_dash = ts.eat_em_dash();
            let p = opt(ts, parse_cost_list).map(KeywordParam::Cost);
            if had_em_dash && p.is_none() && !ts.is_eof() {
                ts.restore(spec_start_cp);
                return Err(ts.err("cumulative upkeep action deferred to static parser"));
            }
            p
        }
        KeywordKind::Ward
        | KeywordKind::Kicker
        | KeywordKind::Flashback
        | KeywordKind::Multikicker
        | KeywordKind::Cycling
        | KeywordKind::Typecycling
        | KeywordKind::BasicLandcycling
        | KeywordKind::Foretell
        | KeywordKind::Plot
        | KeywordKind::Warp
        | KeywordKind::Escape
        | KeywordKind::Unearth
        | KeywordKind::Blitz
        | KeywordKind::Dash
        | KeywordKind::Evoke
        | KeywordKind::Bestow
        | KeywordKind::Ninjutsu
        | KeywordKind::NinjutsuCommander
        | KeywordKind::Augment
        | KeywordKind::Undeathtouch
        | KeywordKind::Host
        | KeywordKind::Morph
        | KeywordKind::Megamorph
        | KeywordKind::Disguise
        | KeywordKind::Buyback
        | KeywordKind::Entwine
        | KeywordKind::Overload
        | KeywordKind::Miracle
        | KeywordKind::Madness
        | KeywordKind::Echo
        | KeywordKind::Outlast
        | KeywordKind::Surge
        | KeywordKind::Escalate
        | KeywordKind::Embalm
        | KeywordKind::Eternalize
        | KeywordKind::Spectacle
        | KeywordKind::Mutate
        | KeywordKind::Encore
        | KeywordKind::Disturb
        | KeywordKind::Cleave
        | KeywordKind::Reconfigure
        | KeywordKind::Squad
        | KeywordKind::Offspring
        | KeywordKind::Harmonize
        | KeywordKind::Recover
        | KeywordKind::AuraSwap
        | KeywordKind::Fortify
        | KeywordKind::Transfigure
        | KeywordKind::Prowl
        | KeywordKind::LevelUp
        | KeywordKind::Scavenge
        | KeywordKind::Freerunning
        | KeywordKind::Specialize
        | KeywordKind::MoreThanMeetsTheEye
        | KeywordKind::Replicate
        | KeywordKind::Sneak
        | KeywordKind::Mayhem
        | KeywordKind::Transmute
        | KeywordKind::WebSlinging
        | KeywordKind::BeamMeUp
        | KeywordKind::StickerKicker
        | KeywordKind::Shackle
        | KeywordKind::Scrycast
        | KeywordKind::Flashforward
        | KeywordKind::Multicleave
        | KeywordKind::Motivate
        | KeywordKind::Reflect
        | KeywordKind::LibraryNinjutsu
        | KeywordKind::Teach
        | KeywordKind::Spellmorph
        | KeywordKind::ReverseMiracle
        | KeywordKind::EquipmentSwap
        | KeywordKind::Negamorph
        | KeywordKind::AssistKicker => {
            let _ = ts.eat_em_dash();
            opt(ts, parse_cost_list).map(KeywordParam::Cost)
        }
        KeywordKind::Gift => {
            use crate::v2::ir::GiftKind;
            const GIFT_PHRASES: &[(&[&str], GiftKind)] = &[
                (&["a", "card"], GiftKind::Card),
                (&["a", "treasure"], GiftKind::Treasure),
                (&["a", "food"], GiftKind::Food),
                (&["a", "tapped", "fish"], GiftKind::TappedFish),
                (&["an", "octopus"], GiftKind::Octopus),
                (&["an", "extra", "turn"], GiftKind::ExtraTurn),
                (&["the", "monarchy"], GiftKind::Monarchy),
            ];
            GIFT_PHRASES
                .iter()
                .find_map(|&(p, g)| ts.eat_phrase(p).then_some(KeywordParam::Gift(g)))
        }
        KeywordKind::Prototype => {
            // `Prototype {1}{B} - 1/1`
            let costs = opt(ts, parse_cost_list).unwrap_or_default();
            let _ = ts.eat_em_dash();
            if let Some((p, t)) = ts.next_base_pt() {
                Some(KeywordParam::CostAndBasePt(costs, p, t))
            } else if !costs.is_empty() {
                Some(KeywordParam::Cost(costs))
            } else {
                None
            }
        }
        KeywordKind::Craft => {
            // `Craft with [one or more | two | four or more | six] [<filter>, ...] {cost}`
            if ts.eat_word("with") {
                let parse_craft_count = |ts: &mut TokenStream<'_>| -> (u8, Option<u8>) {
                    let count_cp = ts.checkpoint();
                    if let Some(n) = ts.next_number(false)
                        && let Ok(n_u8) = u8::try_from(n.max(1))
                    {
                        let or_more = ts.eat_phrase(&["or", "more"]);
                        (n_u8, (!or_more).then_some(n_u8))
                    } else {
                        ts.restore(count_cp);
                        (1u8, Some(1u8))
                    }
                };
                let (min_count, max_count) = parse_craft_count(ts);
                let first_flt = if ts.eat_phrase(&["that", "share", "a", "card", "type"]) {
                    ObjectFilter {
                        predicates: vec![FilterPredicate::SharesPropertyWith {
                            property: SharedProperty::CardType,
                            reference: Box::new(SubjectRef::Each(Box::default())),
                            negated: false,
                        }],
                        ..Default::default()
                    }
                } else {
                    opt(ts, parse_object_filter).unwrap_or_default()
                };
                let mut materials = vec![CraftMaterialSpec {
                    min_count,
                    max_count,
                    filter: first_flt,
                }];
                loop {
                    let ccp = ts.checkpoint();
                    let had_comma = ts.eat_comma();
                    let had_and = ts.eat_word("and");
                    if had_comma || had_and {
                        let (next_min, next_max) = parse_craft_count(ts);
                        if let Ok(next_flt) = try_parse(ts, parse_object_filter) {
                            materials.push(CraftMaterialSpec {
                                min_count: next_min,
                                max_count: next_max,
                                filter: next_flt,
                            });
                            continue;
                        }
                    }
                    ts.restore(ccp);
                    break;
                }
                let costs = opt(ts, parse_cost_list).unwrap_or_default();
                Some(KeywordParam::Craft {
                    cost: costs,
                    materials,
                })
            } else {
                None
            }
        }
        KeywordKind::Casualty
        | KeywordKind::LandCasualty
        | KeywordKind::Crew
        | KeywordKind::Saddle
        | KeywordKind::Toxic
        | KeywordKind::Afflict
        | KeywordKind::Annihilator
        | KeywordKind::Station
        | KeywordKind::Vanishing
        | KeywordKind::Fading
        | KeywordKind::Renown
        | KeywordKind::Fabricate
        | KeywordKind::Afterlife
        | KeywordKind::Backup
        | KeywordKind::Mobilize
        | KeywordKind::Rampage
        | KeywordKind::Bushido
        | KeywordKind::Dredge
        | KeywordKind::Bloodthirst
        | KeywordKind::Graft
        | KeywordKind::Ripple
        | KeywordKind::Frenzy
        | KeywordKind::Absorb
        | KeywordKind::Poisonous
        | KeywordKind::Hideaway
        | KeywordKind::Tribute
        | KeywordKind::Soulshift
        | KeywordKind::Firebending
        | KeywordKind::Teamwork
        | KeywordKind::Amplify
        | KeywordKind::ArtRampage
        | KeywordKind::Spaceship => parse_x_bound_or_number(ts),
        KeywordKind::Splice => {
            if ts.eat_word("onto")
                && let Ok(flt) = try_parse(ts, parse_object_filter)
                && let Ok(costs) = try_parse(ts, parse_cost_list)
            {
                Some(KeywordParam::FilterAndCost(Box::new(flt), costs))
            } else {
                None
            }
        }
        KeywordKind::Affinity => {
            if ts.eat_word("for") {
                opt(ts, parse_object_filter).map(|f| KeywordParam::Filter(Box::new(f)))
            } else {
                None
            }
        }
        KeywordKind::Protection | KeywordKind::Hexproof => parse_from_clause(ts),
        KeywordKind::Enchant => {
            if ts.eat_any_word(&["player", "opponent"]) {
                None
            } else if ts.eat_word("zone") {
                Some(KeywordParam::EnchantAnyZone)
            } else if let Some(z) = opt(ts, crate::v2::filter::parse_zone_ref) {
                Some(KeywordParam::EnchantZone(z))
            } else {
                let mult_cp = ts.checkpoint();
                if let Some(n) = ts
                    .next_number(false)
                    .and_then(|v| u8::try_from(v).ok())
                    .filter(|&v| v >= 2)
                    && let Ok(flt) = try_parse(ts, parse_object_filter)
                {
                    Some(KeywordParam::EnchantMultiple {
                        count: n,
                        filter: Box::new(flt),
                    })
                } else {
                    ts.restore(mult_cp);
                    opt(ts, parse_object_filter).map(|mut f| {
                        if ts.eat_phrase(&["on", "the", "stack"]) {
                            f.zones.push(crate::v2::ir::ZoneRef {
                                zone: crate::v2::ir::ZoneKind::Stack,
                                owner: crate::v2::ir::ZoneOwner::Any,
                            });
                        }
                        KeywordParam::Filter(Box::new(f))
                    })
                }
            }
        }
        KeywordKind::Champion => {
            let _ = ts.eat_any_word(&["a", "an"]);
            opt(ts, parse_object_filter).map(|f| KeywordParam::Filter(Box::new(f)))
        }
        KeywordKind::BandsWithOther => {
            opt(ts, parse_object_filter).map(|f| KeywordParam::Filter(Box::new(f)))
        }
        KeywordKind::Partner => {
            let allow_commas = if ts.eat_em_dash() {
                Some(false)
            } else if ts.eat_word("with") {
                Some(true)
            } else {
                None
            };
            allow_commas.and_then(|commas| {
                let start = ts.peek()?.span.start;
                let mut end = start;
                let mut consumed = false;
                while let Some(tok) = ts.peek() {
                    let ok = match tok.kind {
                        TokenKind::Word(_) | TokenKind::Number(_) => true,
                        TokenKind::Comma if commas => matches!(
                            ts.peek_n(1).map(|next| &next.kind),
                            Some(TokenKind::Word(_) | TokenKind::Number(_))
                        ),
                        _ => false,
                    };
                    if !ok {
                        break;
                    }
                    end = tok.span.end;
                    consumed = true;
                    ts.next_tok();
                }
                consumed
                    .then(|| ts.source.get(start..end).map(str::trim))
                    .flatten()
                    .filter(|s| !s.is_empty())
                    .map(|s| KeywordParam::PartnerName(s.to_string()))
            })
        }
        _ => None,
    };
    if defer_activate_only {
        let act_cp = ts.checkpoint();
        if ts.eat_period() && ts.eat_phrase(&["activate", "only"]) {
            ts.restore(spec_start_cp);
            return Err(ts.err("keyword with activation restriction deferred to static parser"));
        }
        ts.restore(act_cp);
    }
    Ok(KeywordSpec { kind, param })
}

fn parse_x_bound_or_number(ts: &mut TokenStream<'_>) -> Option<KeywordParam> {
    if ts.eat_word("x") {
        let wcp = ts.checkpoint();
        if ts.eat_comma()
            && ts.eat_phrase(&["where", "x", "is"])
            && let Ok(expr) = try_parse(ts, crate::v2::value::parse_value_expr)
        {
            Some(KeywordParam::VariableXBound(Box::new(expr)))
        } else {
            ts.restore(wcp);
            Some(KeywordParam::VariableX)
        }
    } else {
        ts.next_number(false)
            .and_then(|n| u16::try_from(n).ok())
            .map(KeywordParam::Number)
    }
}

fn all_colors() -> ColorMask {
    ColorMask::WHITE
        .union(ColorMask::BLUE)
        .union(ColorMask::BLACK)
        .union(ColorMask::RED)
        .union(ColorMask::GREEN)
}

fn mana_value_filter_param(op: CompareOp, value: ValueExpr) -> KeywordParam {
    KeywordParam::Filter(Box::new(ObjectFilter {
        stat_bounds: vec![StatBound {
            stat: StatKind::ManaValue,
            op,
            value: Box::new(value),
            total: false,
            base: false,
        }],
        ..Default::default()
    }))
}

fn eat_sticker_kind_kw(ts: &mut TokenStream<'_>) -> Option<crate::v2::ir::StickerKind> {
    if ts.eat_phrase(&["name", "sticker"]) {
        Some(crate::v2::ir::StickerKind::Name)
    } else if ts.eat_phrase(&["art", "sticker"]) {
        Some(crate::v2::ir::StickerKind::Art)
    } else if ts.eat_phrase(&["ability", "sticker"]) {
        Some(crate::v2::ir::StickerKind::Ability)
    } else {
        None
    }
}

fn parse_small_word_count(s: &str) -> Option<u8> {
    match s {
        "one" | "1" => Some(1),
        "two" | "2" => Some(2),
        "three" | "3" => Some(3),
        "four" | "4" => Some(4),
        "five" | "5" => Some(5),
        _ => s.parse::<u8>().ok().filter(|&n| n > 0),
    }
}

fn parse_from_clause(ts: &mut TokenStream<'_>) -> Option<KeywordParam> {
    if !ts.eat_word("from") {
        return None;
    }
    if ts.eat_word("everything") {
        return Some(KeywordParam::Everything);
    }
    if ts.eat_phrase(&["the", "artist", "of", "your", "choice"]) {
        return Some(KeywordParam::ArtistOfYourChoice);
    }
    if ts.eat_word("watermarks") {
        return Some(KeywordParam::Watermarks);
    }
    if ts.eat_phrase(&["die", "rolls"]) {
        return Some(KeywordParam::DieRolls);
    }
    if ts.eat_phrase(&["enemy-colored", "multicolored"]) {
        return Some(KeywordParam::EnemyColoredMulticolored);
    }
    if ts.eat_phrase(&["black", "borders"]) {
        return Some(KeywordParam::BlackBorders);
    }
    {
        let ncp = ts.checkpoint();
        if ts.eat_phrase(&["names", "that", "start", "with"])
            && ts.eat_phrase(&["the", "same", "letter", "as"])
            && ts.eat_any_word(&["a", "an"])
            && let Some(crate::v2::ir::StickerKind::Name) = eat_sticker_kind_kw(ts)
            && ts.eat_word("on")
            && matches!(
                try_parse(ts, crate::v2::filter::parse_subject_ref),
                Ok(crate::v2::ir::SubjectRef::Anaphora(
                    crate::v2::ir::AnaphoraRef::It
                ))
            )
        {
            return Some(KeywordParam::NamesStartingWithStickerLetter);
        }
        ts.restore(ncp);
    }
    if ts.eat_phrase(&["even", "collector", "numbers"]) {
        return Some(KeywordParam::CollectorNumberParity { even: true });
    }
    if ts.eat_phrase(&["odd", "collector", "numbers"]) {
        return Some(KeywordParam::CollectorNumberParity { even: false });
    }
    // `from two-word names` / `<N>-word names`
    {
        let wcp = ts.checkpoint();
        if let Some(w) = ts.peek_word()
            && let Some(prefix) = w.to_ascii_lowercase().strip_suffix("-word")
            && let Some(n) = parse_small_word_count(prefix)
        {
            ts.next_tok();
            if ts.eat_word("names") {
                return Some(KeywordParam::WordCountInName(n));
            }
        }
        ts.restore(wcp);
    }
    // `from each color among <flt>` / `from each color` (defer relative clauses like `each color that's not ...`)
    {
        let ec_cp = ts.checkpoint();
        if ts.eat_phrase(&["each", "color"]) {
            if ts
                .peek_word()
                .is_some_and(|w| w.eq_ignore_ascii_case("that's") || w.eq_ignore_ascii_case("that"))
            {
                ts.restore(ec_cp);
                return None;
            }
            if ts.eat_word("among")
                && let Ok(flt) = try_parse(ts, parse_object_filter)
            {
                return Some(KeywordParam::ColorsAmong(Box::new(flt)));
            }
            return Some(KeywordParam::Color(all_colors()));
        }
    }
    if ts.eat_any_phrase(&[&["all", "colors"], &["any", "color"]]) {
        return Some(KeywordParam::Color(all_colors()));
    }
    if ts.eat_any_phrase(&[
        &["the", "color", "of", "your", "choice"],
        &["a", "color", "of", "your", "choice"],
        &["the", "color", "of", "its", "controller's", "choice"],
        &["a", "color", "of", "its", "controller's", "choice"],
        &["the", "last", "chosen", "color"],
        &["the", "chosen", "color"],
        &["that", "color"],
    ]) {
        return Some(KeywordParam::ChosenColor);
    }
    if ts.eat_any_phrase(&[
        &["the", "chosen", "player"],
        &["that", "player"],
        &["that", "opponent"],
        &["target", "player"],
        &["target", "opponent"],
    ]) {
        return Some(KeywordParam::ChosenPlayer);
    }
    if ts.eat_any_phrase(&[
        &["the", "chosen", "card", "name"],
        &["the", "chosen", "name"],
    ]) {
        return Some(KeywordParam::ChosenCardName);
    }
    if ts.eat_any_phrase(&[
        &["the", "chosen", "card", "type"],
        &["the", "chosen", "creature", "type"],
        &["the", "chosen", "type"],
    ]) {
        return Some(KeywordParam::Filter(Box::new(ObjectFilter {
            predicates: vec![FilterPredicate::OfChosenCreatureType],
            ..Default::default()
        })));
    }
    // `from each of your opponents`
    if ts.eat_any_phrase(&[&["each", "of", "your", "opponents"], &["each", "opponent"]]) {
        return Some(KeywordParam::Filter(Box::new(ObjectFilter {
            controller: Some(ControllerRelation::Opponents),
            ..Default::default()
        })));
    }
    // `from each of its colors` / `from each of that creature's colors` / `from each of the exiled card's card types`
    {
        let ecp = ts.checkpoint();
        if ts.eat_phrase(&["each", "of"]) {
            const EACH_OF_ANAPHORA: &[(&[&str], AnaphoraRef)] = &[
                (&["that", "creature's"], AnaphoraRef::ThatCreature),
                (&["that", "permanent's"], AnaphoraRef::ThatPermanent),
                (&["that", "spell's"], AnaphoraRef::ThatSpell),
                (&["the", "exiled", "card's"], AnaphoraRef::TheExiledCard),
                (&["that", "card's"], AnaphoraRef::TheExiledCard),
            ];
            let subj_opt = if ts.eat_any_word(&["its", "their"]) {
                Some(SubjectRef::SelfObject)
            } else {
                EACH_OF_ANAPHORA
                    .iter()
                    .find_map(|&(p, a)| ts.eat_phrase(p).then_some(SubjectRef::Anaphora(a)))
            };
            if let Some(reference) = subj_opt {
                let property = if ts.eat_any_word(&["colors", "color"]) {
                    Some(SharedProperty::Color)
                } else if ts.eat_any_phrase(&[&["card", "types"], &["card", "type"]]) {
                    Some(SharedProperty::CardType)
                } else {
                    None
                };
                if let Some(property) = property {
                    return Some(KeywordParam::Filter(Box::new(ObjectFilter {
                        predicates: vec![FilterPredicate::SharesPropertyWith {
                            property,
                            reference: Box::new(reference),
                            negated: false,
                        }],
                        ..Default::default()
                    })));
                }
            }
        }
        ts.restore(ecp);
    }
    // `from each mana value among <flt>`
    {
        let mv_cp = ts.checkpoint();
        if ts.eat_phrase(&["each", "mana", "value", "among"])
            && let Ok(flt) = try_parse(ts, parse_object_filter)
        {
            return Some(KeywordParam::Filter(Box::new(flt)));
        }
        ts.restore(mv_cp);
    }
    // `from even/odd mana value(s)`
    {
        let parity_cp = ts.checkpoint();
        let odd_opt = if ts.eat_word("odd") {
            Some(true)
        } else if ts.eat_word("even") {
            Some(false)
        } else {
            None
        };
        if let Some(odd) = odd_opt
            && ts.eat_word("mana")
            && ts.eat_any_word(&["values", "value"])
        {
            return Some(KeywordParam::Filter(Box::new(ObjectFilter {
                predicates: vec![FilterPredicate::ManaValueParity { odd }],
                ..Default::default()
            })));
        }
        ts.restore(parity_cp);
    }
    // `from mana value <N> or less|greater`
    {
        let mv_cp = ts.checkpoint();
        if ts.eat_phrase(&["mana", "value"])
            && let Ok(val) = try_parse(ts, crate::v2::value::parse_value_expr)
        {
            let op = if ts.eat_phrase(&["or", "less"]) {
                CompareOp::Le
            } else if ts.eat_phrase(&["or", "greater"]) {
                CompareOp::Ge
            } else {
                CompareOp::Eq
            };
            return Some(mana_value_filter_param(op, val));
        }
        ts.restore(mv_cp);
    }
    let mut colors = ColorMask::EMPTY;
    let cp = ts.checkpoint();
    while let Some(w) = ts.peek_word() {
        if let Some(c) = lookup_color(&w.to_ascii_lowercase()) {
            ts.next_word();
            colors = colors.union(c);
            let sep_cp = ts.checkpoint();
            let had_comma = ts.eat_comma();
            let had_sep = ts.eat_any_phrase(&[&["and", "from"], &["from"], &["and"]]);
            if (had_comma || had_sep)
                && ts
                    .peek_word()
                    .is_some_and(|nw| lookup_color(&nw.to_ascii_lowercase()).is_some())
            {
                continue;
            }
            ts.restore(sep_cp);
            break;
        }
        break;
    }
    if !colors.is_empty() {
        // Support mixed `from <color> and from <filter>`
        let mix_cp = ts.checkpoint();
        let _ = ts.eat_comma();
        if ts.eat_any_phrase(&[&["and", "from"], &["from"]])
            && let Ok(mut next_f) = try_parse(ts, parse_object_filter)
        {
            attach_protection_filter_tails(ts, &mut next_f);
            let mut filters = vec![
                ObjectFilter {
                    any_colors: colors,
                    ..Default::default()
                },
                next_f,
            ];
            collect_more_protection_from_filters(ts, &mut filters);
            return Some(KeywordParam::Filter(Box::new(ObjectFilter {
                predicates: vec![FilterPredicate::AnyOf(filters)],
                ..Default::default()
            })));
        }
        ts.restore(mix_cp);
        return Some(KeywordParam::Color(colors));
    }
    ts.restore(cp);
    if ts.eat_phrase(&["loose", "lips"]) {
        return Some(KeywordParam::Filter(Box::new(ObjectFilter {
            predicates: vec![FilterPredicate::HasArtFeature(
                crate::v2::ir::ArtFeature::OpenMouthLooseLips,
            )],
            ..Default::default()
        })));
    }
    let mut first = opt(ts, parse_object_filter)?;
    attach_protection_filter_tails(ts, &mut first);
    let mut filters = vec![first];
    collect_more_protection_from_filters(ts, &mut filters);
    if filters.len() == 1 {
        Some(KeywordParam::Filter(Box::new(filters.remove(0))))
    } else {
        Some(KeywordParam::Filter(Box::new(ObjectFilter {
            predicates: vec![FilterPredicate::AnyOf(filters)],
            ..Default::default()
        })))
    }
}

fn attach_protection_filter_tails(ts: &mut TokenStream<'_>, flt: &mut ObjectFilter) {
    loop {
        let cp = ts.checkpoint();
        if ts.eat_word("with") {
            let odd_opt = if ts.eat_word("odd") {
                Some(true)
            } else if ts.eat_word("even") {
                Some(false)
            } else {
                None
            };
            if let Some(odd) = odd_opt
                && ts.eat_word("mana")
                && ts.eat_any_word(&["values", "value"])
            {
                flt.predicates
                    .push(FilterPredicate::ManaValueParity { odd });
                continue;
            }
            ts.restore(cp);
            if ts.eat_word("with")
                && let Some(n) = ts.next_number(false).and_then(|v| u8::try_from(v).ok())
                && ts.eat_phrase(&["or", "more"])
            {
                if ts.eat_phrase(&["creature", "types"]) {
                    flt.predicates.push(FilterPredicate::MinCreatureTypes(n));
                    continue;
                }
                if ts.eat_phrase(&["card", "types"]) {
                    flt.predicates.push(FilterPredicate::MinCardTypes(n));
                    continue;
                }
            }
        }
        ts.restore(cp);
        if ts.eat_any_phrase(&[
            &["that", "were", "cast", "this", "turn"],
            &["that", "was", "cast", "this", "turn"],
        ]) {
            flt.predicates.push(FilterPredicate::CastThisTurn);
            continue;
        }
        ts.restore(cp);
        break;
    }
}

fn collect_more_protection_from_filters(ts: &mut TokenStream<'_>, filters: &mut Vec<ObjectFilter>) {
    loop {
        let fcp = ts.checkpoint();
        let _ = ts.eat_comma();
        if ts.eat_any_phrase(&[&["and", "from"], &["from"]]) {
            if ts.eat_any_phrase(&[&["each", "color"], &["all", "colors"]]) {
                filters.push(ObjectFilter {
                    any_colors: all_colors(),
                    ..Default::default()
                });
                continue;
            }
            if let Ok(mut next_f) = try_parse(ts, parse_object_filter) {
                attach_protection_filter_tails(ts, &mut next_f);
                filters.push(next_f);
                continue;
            }
            if let Some(w) = ts.peek_word()
                && let Some(c) = lookup_color(&w.to_ascii_lowercase())
            {
                ts.next_word();
                filters.push(ObjectFilter {
                    any_colors: c,
                    ..Default::default()
                });
                continue;
            }
        }
        ts.restore(fcp);
        break;
    }
}

/// Parse a comma/semicolon/`and`/`or`-separated list of keywords (`flying, deathtouch, or hexproof`).
pub fn parse_keyword_list(ts: &mut TokenStream<'_>) -> PResult<(Vec<KeywordSpec>, bool)> {
    // Special compound keyword: `Modular-Sunburst` (CR 702.43a + 702.44a, Arcbound Wanderer).
    // Emits `Modular(0)` (dies-transfer trigger only) paired with `Sunburst` (entry counters).
    let mut kws = Vec::new();
    let ms_cp = ts.checkpoint();
    if ts.eat_word("modular") && ts.eat_em_dash() && ts.eat_word("sunburst") {
        kws.push(KeywordSpec {
            kind: KeywordKind::Modular,
            param: Some(KeywordParam::Number(0)),
        });
        kws.push(KeywordSpec {
            kind: KeywordKind::Sunburst,
            param: None,
        });
    } else {
        ts.restore(ms_cp);
        kws.push(parse_keyword_spec(ts)?);
    }
    let mut is_or = false;
    loop {
        let cp = ts.checkpoint();
        let had_sep = ts.eat_comma() || ts.eat_semicolon();
        let had_or = ts.eat_word("or");
        let had_and = !had_or && ts.eat_word("and");
        if (had_sep || had_or || had_and)
            && let Ok(next_kw) = try_parse(ts, parse_keyword_spec)
        {
            if had_or {
                is_or = true;
            }
            kws.push(next_kw);
            continue;
        }
        ts.restore(cp);
        break;
    }
    Ok((kws, is_or))
}
