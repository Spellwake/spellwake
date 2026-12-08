//! Automated Collection Play Event Calendar and deterministic occurrence materializer.
//!
//! Boundary:
//! - Collection Play uses an automated, server-scheduled daily/weekly/quarterly cadence
//!   (plus on-demand 8-player Draft queues) to concentrate player liquidity and prevent
//!   private win-trading prize pools.
//! - Open Play intentionally has NO automated calendar: players freely schedule and host
//!   any Draft, Sealed, Prerelease, Cube, Swiss, or custom-card event with friends anytime.

use serde::{Deserialize, Serialize};

/// UTC weekday index (`0 = Monday` .. `6 = Sunday`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalendarWeekday {
    Monday = 0,
    Tuesday = 1,
    Wednesday = 2,
    Thursday = 3,
    Friday = 4,
    Saturday = 5,
    Sunday = 6,
}

impl CalendarWeekday {
    /// Convert Unix day number (`unix_seconds / 86_400`, where 1970-01-01 = Thursday = 3)
    /// into a deterministic `CalendarWeekday`.
    #[must_use]
    pub const fn from_unix_day(unix_day: i64) -> Self {
        let idx = (unix_day + 3).rem_euclid(7);
        match idx {
            0 => Self::Monday,
            1 => Self::Tuesday,
            2 => Self::Wednesday,
            3 => Self::Thursday,
            4 => Self::Friday,
            5 => Self::Saturday,
            _ => Self::Sunday,
        }
    }
}

/// Canonical automated Collection Play event templates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduledEventKind {
    WeeklySwiss,
    SpotlightFlashbackDraft,
    FridayNightDraft,
    WeekendMajorSwiss,
    CommanderBracketShowcase,
    SealedChallenge,
    PhantomPreviewConstructed,
    PhantomPreviewDraft,
    ChaosDraft,
    WildcardFlashbackDraft,
    QuarterlyPrereleaseSealed,
    QuarterlyPrereleaseDraft,
    QuarterlyPrereleaseTwoHeadedGiant,
}

/// Every system-run event opens its table at `starts_at_unix_seconds` and stays
/// open for 30 minutes (matching player-hosted table infrastructure). No two
/// system-run events may occupy overlapping 30-minute open windows.
pub const SYSTEM_EVENT_OPEN_WINDOW_SECONDS: i64 = 30 * 60;

/// Weekly Monday 00:00 UTC publish lead time: generates the full week 1 week out.
pub const SYSTEM_EVENT_PUBLISH_LEAD_DAYS: i64 = 7;

/// Minimum and maximum bonus/wildcard events injected into open slots each week.
pub const SYSTEM_EVENT_MIN_BONUS_PER_WEEK: usize = 3;
pub const SYSTEM_EVENT_MAX_BONUS_PER_WEEK: usize = 5;

/// Default basis-points probability (40%) that a scheduled Chaos Draft allows
/// players to bring their own packs (60% system-provided packs).
pub const DEFAULT_CHAOS_BYOP_WEIGHT_BPS: u16 = 4_000;

/// Whether a Chaos Draft allows players to bring their own packs to subsidize
/// entry and draft from those packs, or uses system-provided packs only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChaosDraftPackMode {
    /// System supplies the chaos packs; players cannot bring their own packs.
    SystemProvided,
    /// Players may bring their own packs (or opt out) and draft the packs they bring.
    BringYourOwnPacks,
}

/// Historical eras of Magic used by the scheduler to pick themed flashback drafts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MagicEra {
    /// 1993-1997 (Alpha through Tempest).
    Classic1993To1997,
    /// 1998-2003 (Urza's Saga through Scourge).
    UrzaToOnslaught1998To2003,
    /// 2003-2009 (Mirrodin, Ravnica, Time Spiral, Lorwyn, Alara).
    ModernBorder2003To2009,
    /// 2010-2014 (Zendikar, Innistrad, Return to Ravnica, Khans).
    NewWorldOrder2010To2014,
    /// 2015-2019 (Origins, Kaladesh, Dominaria, War of the Spark).
    PioneerEra2015To2019,
    /// 2020+ (Modern Play Booster / recent Standard & Horizons era).
    ModernPlay2020Plus,
}

impl MagicEra {
    /// Classify a set's release year into its historical `MagicEra`.
    #[must_use]
    pub const fn from_release_year(year: u16) -> Self {
        match year {
            0..=1997 => Self::Classic1993To1997,
            1998..=2002 => Self::UrzaToOnslaught1998To2003,
            2003..=2009 => Self::ModernBorder2003To2009,
            2010..=2014 => Self::NewWorldOrder2010To2014,
            2015..=2019 => Self::PioneerEra2015To2019,
            _ => Self::ModernPlay2020Plus,
        }
    }
}

/// Canonical set code for Chaos Draft slots.
pub const CHAOS_DRAFT_SET_CODE: &str = "CHAOS";

/// Returns `true` when two system-run event open windows (`[start, start + 30m)`) overlap.
#[must_use]
pub const fn open_windows_overlap(starts_at_a: i64, starts_at_b: i64) -> bool {
    starts_at_a.abs_diff(starts_at_b) < SYSTEM_EVENT_OPEN_WINDOW_SECONDS as u64
}

/// Snap any UTC `unix_day` back to the Monday (`00:00 UTC`) of its ISO week.
#[must_use]
pub const fn monday_of_unix_day(unix_day: i64) -> i64 {
    unix_day - (unix_day + 3).rem_euclid(7)
}

/// Compute the Monday `unix_day` of the target week published on `publish_monday_unix_day`
/// (2 weeks ahead).
#[must_use]
pub const fn target_publish_week_monday(publish_monday_unix_day: i64) -> i64 {
    monday_of_unix_day(publish_monday_unix_day) + SYSTEM_EVENT_PUBLISH_LEAD_DAYS
}

/// Lead time in whole days before official global paper release (`release_date - 8 days`,
/// i.e. Pre-Prerelease Thursday 00:00 UTC: a full day before Friday midnight LGS prerelease
/// and 5 full days before MTG Arena).
pub const PRE_PRERELEASE_LEAD_DAYS: i64 = 8;

/// Automated release input snapshot evaluated from Scryfall + MTGJSON watchers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingReleaseScheduleInput {
    pub set_code: String,
    pub set_name: String,
    /// Official global paper release UTC day (`unix_seconds / 86_400`).
    pub global_release_unix_day: i64,
    pub spoiled_card_count: u32,
    pub expected_set_size: u32,
    pub has_verified_collation_sheets: bool,
}

/// Automated release phase derived deterministically from Scryfall spoilers, collation readiness, and clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomatedReleasePhase {
    Announced,
    SpoilerOpenPlayOnly,
    SpoilerPhantomPreview,
    AwaitingCollationVerification,
    PrePrereleaseLive,
}

/// Minimum Scryfall spoiled card count that auto-schedules Phantom Preview Constructed events.
#[must_use]
pub const fn spoiler_preview_threshold(expected_set_size: u32) -> u32 {
    let safe_size = if expected_set_size < 15 {
        15
    } else {
        expected_set_size
    };
    let quarter = safe_size.div_ceil(4);
    if quarter < 15 {
        15
    } else if quarter > 40 {
        40
    } else {
        quarter
    }
}

/// Evaluate the automated release phase for an upcoming Magic set at `now_unix_day`.
#[must_use]
pub const fn evaluate_automated_release_phase(
    input: &IncomingReleaseScheduleInput,
    now_unix_day: i64,
) -> AutomatedReleasePhase {
    let pre_prerelease_day = input.global_release_unix_day - PRE_PRERELEASE_LEAD_DAYS;
    let threshold = spoiler_preview_threshold(input.expected_set_size);
    let full_ready = input.has_verified_collation_sheets
        && input.spoiled_card_count >= input.expected_set_size
        && input.expected_set_size > 0;

    if now_unix_day >= pre_prerelease_day {
        if full_ready {
            AutomatedReleasePhase::PrePrereleaseLive
        } else {
            AutomatedReleasePhase::AwaitingCollationVerification
        }
    } else if input.spoiled_card_count >= threshold {
        AutomatedReleasePhase::SpoilerPhantomPreview
    } else if input.spoiled_card_count > 0 {
        AutomatedReleasePhase::SpoilerOpenPlayOnly
    } else {
        AutomatedReleasePhase::Announced
    }
}

/// Entry requirement shape for a scheduled Collection Play event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledEventEntry {
    pub entry_coins: u64,
    pub burn_coins: u64,
    pub house_bonus_coins: u64,
    pub required_sealed_product_kind: Option<String>,
    pub required_sealed_product_qty: u32,
}

/// Recurring weekly Collection Play schedule slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeeklyCalendarSlot {
    pub slot_key: String,
    pub weekday: CalendarWeekday,
    pub utc_hour: u8,
    pub flight_label: Option<String>,
    pub kind: ScheduledEventKind,
    pub title: String,
    pub format_key: String,
    pub commander_bracket: Option<u8>,
    pub rotation_formats: Option<Vec<String>>,
    pub rotation_titles: Option<Vec<String>>,
    pub entry: ScheduledEventEntry,
    pub min_players: u16,
    pub max_players: u16,
    pub trophy_title: String,
}

/// Quarterly Supply Drop Prerelease window that automatically injects Prerelease Sealed
/// and Two-Headed Giant Prerelease events onto the Collection Play calendar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuarterlyPrereleaseWindow {
    pub set_code: String,
    pub set_name: String,
    pub start_unix_day: i64,
    /// Duration in whole days (typically 3 days for a Friday-Sunday launch weekend).
    pub duration_days: u32,
}

/// Concrete idempotent scheduled occurrence produced by the calendar runner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledCollectionOccurrence {
    pub idempotency_key: String,
    pub unix_day: i64,
    pub starts_at_unix_seconds: i64,
    pub flight_label: Option<String>,
    pub kind: ScheduledEventKind,
    pub title: String,
    pub format_key: String,
    pub commander_bracket: Option<u8>,
    pub set_code: Option<String>,
    /// Populated for Chaos Drafts: whether players may bring their own packs (`BringYourOwnPacks`)
    /// or must draft system-provided packs (`SystemProvided`).
    #[serde(default)]
    pub chaos_pack_mode: Option<ChaosDraftPackMode>,
    /// Historical Magic era when the occurrence was selected via era-based flashback scheduling.
    #[serde(default)]
    pub magic_era: Option<MagicEra>,
    pub entry: ScheduledEventEntry,
    pub min_players: u16,
    pub max_players: u16,
    pub trophy_title: String,
}

/// Global weekday flights covering Americas Prime (`01:00` UTC = 8 PM EST / 5 PM PST),
/// Americas Late (`03:00` UTC = 10 PM EST / 7 PM PST), West Coast Night (`06:00` UTC = 1 AM EST / 10 PM PST),
/// APAC Prime (`09:00` UTC = 6 PM JST / 4 AM EST), and Europe Prime (`17:00` UTC = 6 PM CET / 12 PM EST).
pub const WEEKDAY_FLIGHT_HOURS: &[(&str, u8, &str)] = &[
    ("na", 1, "Americas Prime"),
    ("na-late", 3, "Americas Late"),
    ("west", 6, "West Coast Night"),
    ("apac", 9, "APAC Prime"),
    ("eu", 17, "Europe Prime"),
];

/// Format rotation for Saturday Weekend Major Swiss events (cycles cleanly every 4 weeks).
pub const SATURDAY_MAJOR_FORMAT_ROTATION: &[(&str, &str)] = &[
    ("legacy", "Legacy Major"),
    ("pioneer", "Pioneer Major"),
    ("premodern", "Premodern Major"),
    ("vintage", "Vintage Major"),
];

// Helper constructs three recurring UTC flight slots with shared static metadata.
#[allow(clippy::too_many_arguments)]
fn push_weekday_flights(
    slots: &mut Vec<WeeklyCalendarSlot>,
    prefix: &str,
    weekday: CalendarWeekday,
    kind: ScheduledEventKind,
    title: &str,
    format_key: &str,
    entry: &ScheduledEventEntry,
    min_players: u16,
    max_players: u16,
    trophy_title: &str,
) {
    for &(suffix, utc_hour, label) in WEEKDAY_FLIGHT_HOURS {
        slots.push(WeeklyCalendarSlot {
            slot_key: format!("{prefix}-{suffix}"),
            weekday,
            utc_hour,
            flight_label: Some(label.to_owned()),
            kind,
            title: title.to_owned(),
            format_key: format_key.to_owned(),
            commander_bracket: None,
            rotation_formats: None,
            rotation_titles: None,
            entry: entry.clone(),
            min_players,
            max_players,
            trophy_title: trophy_title.to_owned(),
        });
    }
}

/// Canonical default Collection Play weekly calendar.
///
/// Weekdays run 5 global flights (`01:00`, `03:00`, `06:00`, `09:00`, `17:00` UTC) so East Coast
/// evening (10 PM EST), West Coast late night (10 PM PST), APAC, and Europe all have prime slots.
/// Weekends run Friday-night Americas FNM drafts, rotating Saturday Majors + Flashback Draft
/// (including Americas night + West Coast late flights), and Sunday Commander Day (Brackets 3, 4, 5)
/// + EU-prime Canadian Highlander + Keeper Sealed.
#[must_use]
pub fn default_collection_weekly_calendar() -> Vec<WeeklyCalendarSlot> {
    let swiss_entry = ScheduledEventEntry {
        entry_coins: 500,
        burn_coins: 0,
        house_bonus_coins: 150,
        required_sealed_product_kind: None,
        required_sealed_product_qty: 0,
    };
    let keeper_draft_entry = ScheduledEventEntry {
        entry_coins: 600,
        burn_coins: 0,
        house_bonus_coins: 200,
        required_sealed_product_kind: Some("play_booster".to_owned()),
        required_sealed_product_qty: 3,
    };
    let flashback_draft_entry = ScheduledEventEntry {
        entry_coins: 600,
        burn_coins: 0,
        house_bonus_coins: 200,
        required_sealed_product_kind: Some("draft_booster".to_owned()),
        required_sealed_product_qty: 3,
    };
    let sealed_entry = ScheduledEventEntry {
        entry_coins: 600,
        burn_coins: 0,
        house_bonus_coins: 250,
        required_sealed_product_kind: Some("play_booster".to_owned()),
        required_sealed_product_qty: 6,
    };
    let major_formats: Vec<String> = SATURDAY_MAJOR_FORMAT_ROTATION
        .iter()
        .map(|(fmt, _)| (*fmt).to_owned())
        .collect();
    let major_titles: Vec<String> = SATURDAY_MAJOR_FORMAT_ROTATION
        .iter()
        .map(|(_, title)| (*title).to_owned())
        .collect();

    let mut slots = Vec::with_capacity(39);
    push_weekday_flights(
        &mut slots,
        "mon-pauper",
        CalendarWeekday::Monday,
        ScheduledEventKind::WeeklySwiss,
        "Pauper Weekly Swiss",
        "pauper",
        &swiss_entry,
        8,
        64,
        "Pauper Champion",
    );
    push_weekday_flights(
        &mut slots,
        "tue-standard",
        CalendarWeekday::Tuesday,
        ScheduledEventKind::WeeklySwiss,
        "Standard Weekly Swiss",
        "standard",
        &swiss_entry,
        8,
        64,
        "Standard Champion",
    );
    push_weekday_flights(
        &mut slots,
        "wed-premodern",
        CalendarWeekday::Wednesday,
        ScheduledEventKind::WeeklySwiss,
        "Premodern Weekly Swiss",
        "premodern",
        &swiss_entry,
        8,
        64,
        "Premodern Champion",
    );
    push_weekday_flights(
        &mut slots,
        "thu-modern",
        CalendarWeekday::Thursday,
        ScheduledEventKind::WeeklySwiss,
        "Modern Weekly Swiss",
        "modern",
        &swiss_entry,
        8,
        64,
        "Modern Champion",
    );
    push_weekday_flights(
        &mut slots,
        "fri-draft",
        CalendarWeekday::Friday,
        ScheduledEventKind::FridayNightDraft,
        "Keeper Draft",
        "draft",
        &keeper_draft_entry,
        8,
        64,
        "FNM Draft 3-0 Trophy",
    );

    // Saturday: Friday-night Americas FNM Keeper Drafts (01:00, 03:00, 06:00 UTC) + Weekend Majors + Flashback Draft
    slots.push(WeeklyCalendarSlot {
        slot_key: "sat-fnm-na".to_owned(),
        weekday: CalendarWeekday::Saturday,
        utc_hour: 1,
        flight_label: Some("Americas Prime".to_owned()),
        kind: ScheduledEventKind::FridayNightDraft,
        title: "Keeper Draft".to_owned(),
        format_key: "draft".to_owned(),
        commander_bracket: None,
        rotation_formats: None,
        rotation_titles: None,
        entry: keeper_draft_entry.clone(),
        min_players: 8,
        max_players: 64,
        trophy_title: "FNM Draft 3-0 Trophy".to_owned(),
    });
    slots.push(WeeklyCalendarSlot {
        slot_key: "sat-fnm-na-late".to_owned(),
        weekday: CalendarWeekday::Saturday,
        utc_hour: 3,
        flight_label: Some("Americas Late".to_owned()),
        kind: ScheduledEventKind::FridayNightDraft,
        title: "Keeper Draft".to_owned(),
        format_key: "draft".to_owned(),
        commander_bracket: None,
        rotation_formats: None,
        rotation_titles: None,
        entry: keeper_draft_entry.clone(),
        min_players: 8,
        max_players: 64,
        trophy_title: "FNM Draft 3-0 Trophy".to_owned(),
    });
    slots.push(WeeklyCalendarSlot {
        slot_key: "sat-fnm-west".to_owned(),
        weekday: CalendarWeekday::Saturday,
        utc_hour: 6,
        flight_label: Some("West Coast Night".to_owned()),
        kind: ScheduledEventKind::FridayNightDraft,
        title: "Keeper Draft".to_owned(),
        format_key: "draft".to_owned(),
        commander_bracket: None,
        rotation_formats: None,
        rotation_titles: None,
        entry: keeper_draft_entry,
        min_players: 8,
        max_players: 64,
        trophy_title: "FNM Draft 3-0 Trophy".to_owned(),
    });
    slots.push(WeeklyCalendarSlot {
        slot_key: "sat-major-early".to_owned(),
        weekday: CalendarWeekday::Saturday,
        utc_hour: 16,
        flight_label: Some("Weekend Early".to_owned()),
        kind: ScheduledEventKind::WeekendMajorSwiss,
        title: "Weekend Major Swiss".to_owned(),
        format_key: "legacy".to_owned(),
        commander_bracket: None,
        rotation_formats: Some(major_formats.clone()),
        rotation_titles: Some(major_titles.clone()),
        entry: swiss_entry.clone(),
        min_players: 8,
        max_players: 128,
        trophy_title: "Weekend Major Champion".to_owned(),
    });
    slots.push(WeeklyCalendarSlot {
        slot_key: "sat-flashback-draft".to_owned(),
        weekday: CalendarWeekday::Saturday,
        utc_hour: 18,
        flight_label: Some("Weekend Prime".to_owned()),
        kind: ScheduledEventKind::SpotlightFlashbackDraft,
        title: "Spotlight Flashback Draft".to_owned(),
        format_key: "draft".to_owned(),
        commander_bracket: None,
        rotation_formats: None,
        rotation_titles: None,
        entry: flashback_draft_entry.clone(),
        min_players: 8,
        max_players: 64,
        trophy_title: "Flashback Draft 3-0 Trophy".to_owned(),
    });
    slots.push(WeeklyCalendarSlot {
        slot_key: "sat-major-late".to_owned(),
        weekday: CalendarWeekday::Saturday,
        utc_hour: 21,
        flight_label: Some("Weekend Americas".to_owned()),
        kind: ScheduledEventKind::WeekendMajorSwiss,
        title: "Weekend Major Swiss".to_owned(),
        format_key: "legacy".to_owned(),
        commander_bracket: None,
        rotation_formats: Some(major_formats.clone()),
        rotation_titles: Some(major_titles.clone()),
        entry: swiss_entry.clone(),
        min_players: 8,
        max_players: 128,
        trophy_title: "Weekend Major Champion".to_owned(),
    });

    // Sunday: Saturday-night Americas Weekend Major (03:00 UTC) + West Coast Flashback Draft (06:00 UTC)
    // + Commander Day (Brackets 3, 4, 5) + EU-prime Canadian Highlander + Keeper Sealed
    slots.push(WeeklyCalendarSlot {
        slot_key: "sun-major-night".to_owned(),
        weekday: CalendarWeekday::Sunday,
        utc_hour: 3,
        flight_label: Some("Americas Late".to_owned()),
        kind: ScheduledEventKind::WeekendMajorSwiss,
        title: "Weekend Major Swiss".to_owned(),
        format_key: "legacy".to_owned(),
        commander_bracket: None,
        rotation_formats: Some(major_formats),
        rotation_titles: Some(major_titles),
        entry: swiss_entry.clone(),
        min_players: 8,
        max_players: 128,
        trophy_title: "Weekend Major Champion".to_owned(),
    });
    slots.push(WeeklyCalendarSlot {
        slot_key: "sun-flashback-west".to_owned(),
        weekday: CalendarWeekday::Sunday,
        utc_hour: 6,
        flight_label: Some("West Coast Night".to_owned()),
        kind: ScheduledEventKind::SpotlightFlashbackDraft,
        title: "Spotlight Flashback Draft".to_owned(),
        format_key: "draft".to_owned(),
        commander_bracket: None,
        rotation_formats: None,
        rotation_titles: None,
        entry: flashback_draft_entry,
        min_players: 8,
        max_players: 64,
        trophy_title: "Flashback Draft 3-0 Trophy".to_owned(),
    });
    slots.push(WeeklyCalendarSlot {
        slot_key: "sun-commander-b3".to_owned(),
        weekday: CalendarWeekday::Sunday,
        utc_hour: 16,
        flight_label: Some("Bracket 3".to_owned()),
        kind: ScheduledEventKind::CommanderBracketShowcase,
        title: "Commander Bracket 3".to_owned(),
        format_key: "commander".to_owned(),
        commander_bracket: Some(3),
        rotation_formats: None,
        rotation_titles: None,
        entry: swiss_entry.clone(),
        min_players: 8,
        max_players: 64,
        trophy_title: "Commander Bracket 3 Champion".to_owned(),
    });
    slots.push(WeeklyCalendarSlot {
        slot_key: "sun-sealed-challenge".to_owned(),
        weekday: CalendarWeekday::Sunday,
        utc_hour: 17,
        flight_label: Some("Weekend Prime".to_owned()),
        kind: ScheduledEventKind::SealedChallenge,
        title: "Keeper Sealed Challenge".to_owned(),
        format_key: "sealed".to_owned(),
        commander_bracket: None,
        rotation_formats: None,
        rotation_titles: None,
        entry: sealed_entry,
        min_players: 8,
        max_players: 64,
        trophy_title: "Sealed Champion".to_owned(),
    });
    slots.push(WeeklyCalendarSlot {
        slot_key: "sun-canlander-eu".to_owned(),
        weekday: CalendarWeekday::Sunday,
        utc_hour: 18,
        flight_label: Some("Europe Prime".to_owned()),
        kind: ScheduledEventKind::WeeklySwiss,
        title: "Canadian Highlander Weekly".to_owned(),
        format_key: "canadian-highlander".to_owned(),
        commander_bracket: None,
        rotation_formats: None,
        rotation_titles: None,
        entry: swiss_entry.clone(),
        min_players: 8,
        max_players: 64,
        trophy_title: "Canadian Highlander Champion".to_owned(),
    });
    slots.push(WeeklyCalendarSlot {
        slot_key: "sun-commander-b4".to_owned(),
        weekday: CalendarWeekday::Sunday,
        utc_hour: 19,
        flight_label: Some("Bracket 4".to_owned()),
        kind: ScheduledEventKind::CommanderBracketShowcase,
        title: "Commander Bracket 4".to_owned(),
        format_key: "commander".to_owned(),
        commander_bracket: Some(4),
        rotation_formats: None,
        rotation_titles: None,
        entry: swiss_entry.clone(),
        min_players: 8,
        max_players: 64,
        trophy_title: "Commander Bracket 4 Champion".to_owned(),
    });
    slots.push(WeeklyCalendarSlot {
        slot_key: "sun-tlr-pm".to_owned(),
        weekday: CalendarWeekday::Sunday,
        utc_hour: 21,
        flight_label: Some("Weekend Prime".to_owned()),
        kind: ScheduledEventKind::WeeklySwiss,
        title: "Tiny Leaders Reborn".to_owned(),
        format_key: "tlr".to_owned(),
        commander_bracket: None,
        rotation_formats: None,
        rotation_titles: None,
        entry: swiss_entry.clone(),
        min_players: 8,
        max_players: 64,
        trophy_title: "Tiny Leaders Reborn Champion".to_owned(),
    });
    slots.push(WeeklyCalendarSlot {
        slot_key: "sun-commander-b5".to_owned(),
        weekday: CalendarWeekday::Sunday,
        utc_hour: 22,
        flight_label: Some("Bracket 5 · cEDH".to_owned()),
        kind: ScheduledEventKind::CommanderBracketShowcase,
        title: "cEDH (Bracket 5)".to_owned(),
        format_key: "commander".to_owned(),
        commander_bracket: Some(5),
        rotation_formats: None,
        rotation_titles: None,
        entry: swiss_entry,
        min_players: 8,
        max_players: 64,
        trophy_title: "cEDH Bracket 5 Champion".to_owned(),
    });

    slots
}

/// Format a UTC `unix_day` (`unix_seconds / 86_400`) as canonical `YYYY-MM-DD`
/// using Howard Hinnant's civil-from-days formula so Rust, TypeScript, and Postgres
/// produce identical `idempotency_key` values.
#[must_use]
pub fn format_unix_day_iso(unix_day: i64) -> String {
    let z = unix_day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    format!("{y:04}-{m:02}-{d:02}")
}

fn has_open_window_overlap(
    existing: &[ScheduledCollectionOccurrence],
    starts_at_unix_seconds: i64,
) -> bool {
    existing
        .iter()
        .any(|ev| open_windows_overlap(ev.starts_at_unix_seconds, starts_at_unix_seconds))
}

fn try_push_non_overlapping(
    out: &mut Vec<ScheduledCollectionOccurrence>,
    occurrence: ScheduledCollectionOccurrence,
) -> bool {
    if has_open_window_overlap(out, occurrence.starts_at_unix_seconds) {
        return false;
    }
    out.push(occurrence);
    true
}

/// Supply-backed set candidate considered by the Monday System Event Scheduler.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetSupplyCandidate {
    pub set_code: String,
    pub set_name: String,
    /// Sealed product kind required for entry (e.g. `"play_booster"` or `"draft_booster"`).
    pub product_kind: String,
    /// Active booster supply in the economy; drives supply-weighted selection probability.
    pub available_supply: u64,
    /// True for historical / flashback sets (vintage and mid-2000s draft environments).
    pub is_historical: bool,
    /// Optional release year (e.g. `1998` for Urza's Saga, `2003` for Mirrodin) used to
    /// group sets into `MagicEra` buckets for era-based flashback drafts.
    #[serde(default)]
    pub release_year: Option<u16>,
}

/// Spoiler preview candidate eligible for a bonus Phantom Preview Draft once enough cards are spoiled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpoilerPreviewDraftCandidate {
    pub set_code: String,
    pub set_name: String,
    pub spoiled_card_count: u32,
    pub expected_set_size: u32,
}

impl SpoilerPreviewDraftCandidate {
    /// Returns `true` when enough cards are spoiled to support a playable Phantom Draft
    /// (at least 120 cards, or at least half of the expected set size when known).
    #[must_use]
    pub const fn is_draftable(&self) -> bool {
        if self.spoiled_card_count >= 120 {
            return true;
        }
        self.expected_set_size > 0
            && self.spoiled_card_count.saturating_mul(2) >= self.expected_set_size
    }
}

/// Input snapshot for the Monday 00:00 UTC System Event Scheduler run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeeklySchedulerInput {
    /// UTC `unix_day` of the Monday publish run; schedules the full week 1 week out.
    pub publish_monday_unix_day: i64,
    /// Deterministic PRNG seed so reruns for the same target week remain idempotent.
    pub seed: u64,
    /// Active booster supply pool used for supply-weighted set selection.
    pub supply_pool: Vec<SetSupplyCandidate>,
    /// Basis points (0..=10_000) probability of rolling a Chaos Draft on a Limited slot.
    pub chaos_draft_weight_bps: u16,
    /// Basis points (0..=10_000) probability that a scheduled Chaos Draft allows
    /// bringing your own packs (defaults to `4_000` = 40% BYOP / 60% system-provided).
    #[serde(default = "default_chaos_byop_weight_bps")]
    pub chaos_byop_weight_bps: u16,
    /// Optional Quarterly Supply Drop Prerelease window overlapping the target week.
    pub active_prerelease: Option<QuarterlyPrereleaseWindow>,
    /// Optional unreleased spoiler set eligible for a bonus Phantom Preview Draft.
    pub spoiler_preview: Option<SpoilerPreviewDraftCandidate>,
}

const fn default_chaos_byop_weight_bps() -> u16 {
    DEFAULT_CHAOS_BYOP_WEIGHT_BPS
}

/// Minimal deterministic SplitMix64 generator for reproducible weekly schedule rolls.
struct SplitMix64(u64);

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, upper_exclusive: usize) -> usize {
        if upper_exclusive <= 1 {
            return 0;
        }
        let bound = u64::try_from(upper_exclusive).unwrap_or(u64::MAX);
        usize::try_from(self.next_u64() % bound).unwrap_or(0)
    }
}

#[derive(Debug, Clone)]
struct PickedLimitedSet {
    set_code: String,
    set_name: String,
    product_kind: String,
    chaos_pack_mode: Option<ChaosDraftPackMode>,
    magic_era: Option<MagicEra>,
}

fn roll_chaos_pack_mode(rng: &mut SplitMix64, byop_weight_bps: u16) -> ChaosDraftPackMode {
    let clamped = u64::from(byop_weight_bps.min(10_000));
    if clamped > 0 && (rng.next_u64() % 10_000) < clamped {
        ChaosDraftPackMode::BringYourOwnPacks
    } else {
        ChaosDraftPackMode::SystemProvided
    }
}

fn pick_supply_weighted_set(
    rng: &mut SplitMix64,
    pool: &[SetSupplyCandidate],
    prefer_historical_era: bool,
    chaos_weight_bps: u16,
    chaos_byop_weight_bps: u16,
) -> PickedLimitedSet {
    let clamped_chaos = u64::from(chaos_weight_bps.min(10_000));
    if clamped_chaos > 0 && (rng.next_u64() % 10_000) < clamped_chaos {
        return PickedLimitedSet {
            set_code: CHAOS_DRAFT_SET_CODE.to_owned(),
            set_name: "Chaos Draft".to_owned(),
            product_kind: "play_booster".to_owned(),
            chaos_pack_mode: Some(roll_chaos_pack_mode(rng, chaos_byop_weight_bps)),
            magic_era: None,
        };
    }

    let historical: Vec<&SetSupplyCandidate> = pool.iter().filter(|c| c.is_historical).collect();
    let base_pool: Vec<&SetSupplyCandidate> = if prefer_historical_era && !historical.is_empty() {
        historical
    } else {
        pool.iter().collect()
    };

    // When picking a flashback/era draft, first pick a MagicEra represented in the pool,
    // then select a supply-weighted set from within that era.
    let mut chosen_era: Option<MagicEra> = None;
    let eligible: Vec<&SetSupplyCandidate> = if prefer_historical_era {
        let mut eras: Vec<MagicEra> = base_pool
            .iter()
            .filter_map(|c| c.release_year.map(MagicEra::from_release_year))
            .collect();
        eras.sort();
        eras.dedup();
        if let Some(&era) = eras.get(rng.next_usize(eras.len())) {
            chosen_era = Some(era);
            base_pool
                .iter()
                .copied()
                .filter(|c| c.release_year.map(MagicEra::from_release_year) == Some(era))
                .collect()
        } else {
            base_pool
        }
    } else {
        base_pool
    };

    if eligible.is_empty() {
        return PickedLimitedSet {
            set_code: "FDN".to_owned(),
            set_name: "Foundations".to_owned(),
            product_kind: "play_booster".to_owned(),
            chaos_pack_mode: None,
            magic_era: Some(MagicEra::ModernPlay2020Plus),
        };
    }

    let total_weight: u128 = eligible
        .iter()
        .map(|c| u128::from(c.available_supply.max(1)))
        .sum();
    let mut ticket = u128::from(rng.next_u64()) % total_weight.max(1);
    for candidate in &eligible {
        let w = u128::from(candidate.available_supply.max(1));
        if ticket < w {
            return PickedLimitedSet {
                set_code: candidate.set_code.trim().to_ascii_uppercase(),
                set_name: candidate.set_name.clone(),
                product_kind: candidate.product_kind.clone(),
                chaos_pack_mode: None,
                magic_era: chosen_era
                    .or_else(|| candidate.release_year.map(MagicEra::from_release_year)),
            };
        }
        ticket -= w;
    }

    let fallback = eligible[0];
    PickedLimitedSet {
        set_code: fallback.set_code.trim().to_ascii_uppercase(),
        set_name: fallback.set_name.clone(),
        product_kind: fallback.product_kind.clone(),
        chaos_pack_mode: None,
        magic_era: chosen_era.or_else(|| fallback.release_year.map(MagicEra::from_release_year)),
    }
}

/// Schedule the complete 7-day Monday-through-Sunday week 1 week out from
/// `input.publish_monday_unix_day`.
///
/// Guarantees:
/// - Every Limited slot receives a concrete set (supply-weighted, with historical
///   flashback and Chaos Draft support).
/// - Injects 3 to 5 bonus/wildcard events (including Spoiler Phantom Preview Drafts
///   when enough cards are spoiled) into open time slots.
/// - No two scheduled events have overlapping 30-minute open windows.
#[must_use]
pub fn schedule_system_event_week(
    input: &WeeklySchedulerInput,
) -> Vec<ScheduledCollectionOccurrence> {
    let target_monday = target_publish_week_monday(input.publish_monday_unix_day);
    let mut rng = SplitMix64::new(input.seed ^ target_monday.cast_unsigned());
    let slots = default_collection_weekly_calendar();
    let mut out = Vec::new();

    // 1. Recurring weekly baseline with supply-weighted concrete sets on Limited slots.
    for offset in 0..7_i64 {
        let unix_day = target_monday + offset;
        let date_iso = format_unix_day_iso(unix_day);
        let weekday = CalendarWeekday::from_unix_day(unix_day);
        let raw_week_index = (unix_day + 3).div_euclid(7);

        for slot in &slots {
            if slot.weekday != weekday {
                continue;
            }
            let (format_key, mut title) = match &slot.rotation_formats {
                Some(formats) if !formats.is_empty() => {
                    let rot_len = i64::try_from(formats.len()).unwrap_or(1);
                    let rot_idx = usize::try_from(raw_week_index.rem_euclid(rot_len)).unwrap_or(0);
                    let rot_fmt = formats[rot_idx].clone();
                    let rot_title = slot
                        .rotation_titles
                        .as_ref()
                        .and_then(|titles| titles.get(rot_idx))
                        .cloned()
                        .unwrap_or_else(|| slot.title.clone());
                    (rot_fmt, rot_title)
                }
                _ => (slot.format_key.clone(), slot.title.clone()),
            };

            let mut kind = slot.kind;
            let mut entry = slot.entry.clone();
            let mut chaos_pack_mode = None;
            let mut magic_era = None;
            let set_code = match slot.kind {
                ScheduledEventKind::FridayNightDraft
                | ScheduledEventKind::SealedChallenge
                | ScheduledEventKind::SpotlightFlashbackDraft => {
                    let prefer_historical =
                        slot.kind == ScheduledEventKind::SpotlightFlashbackDraft;
                    let chaos_bps = if slot.kind == ScheduledEventKind::SealedChallenge {
                        0
                    } else {
                        input.chaos_draft_weight_bps
                    };
                    let picked = pick_supply_weighted_set(
                        &mut rng,
                        &input.supply_pool,
                        prefer_historical,
                        chaos_bps,
                        input.chaos_byop_weight_bps,
                    );
                    if let Some(mode) = picked.chaos_pack_mode {
                        kind = ScheduledEventKind::ChaosDraft;
                        chaos_pack_mode = Some(mode);
                        title = match mode {
                            ChaosDraftPackMode::BringYourOwnPacks => {
                                "Chaos Draft (Bring Your Own Packs)".to_owned()
                            }
                            ChaosDraftPackMode::SystemProvided => "Chaos Draft".to_owned(),
                        };
                        if mode == ChaosDraftPackMode::SystemProvided {
                            entry.required_sealed_product_kind = None;
                            entry.required_sealed_product_qty = 0;
                        } else {
                            entry.required_sealed_product_kind = Some(picked.product_kind);
                        }
                    } else {
                        if prefer_historical {
                            title = format!("{} Flashback Draft", picked.set_name);
                        }
                        magic_era = picked.magic_era;
                        entry.required_sealed_product_kind = Some(picked.product_kind);
                    }
                    Some(picked.set_code)
                }
                _ => None,
            };

            let starts_at_unix_seconds = unix_day * 86_400 + i64::from(slot.utc_hour) * 3_600;
            let idempotency_key = match &set_code {
                Some(code) => format!("{}:{}:{date_iso}", slot.slot_key, code.to_ascii_lowercase()),
                None => format!("{}:{date_iso}", slot.slot_key),
            };
            try_push_non_overlapping(
                &mut out,
                ScheduledCollectionOccurrence {
                    idempotency_key,
                    unix_day,
                    starts_at_unix_seconds,
                    flight_label: slot.flight_label.clone(),
                    kind,
                    title,
                    format_key,
                    commander_bracket: slot.commander_bracket,
                    set_code,
                    chaos_pack_mode,
                    magic_era,
                    entry,
                    min_players: slot.min_players,
                    max_players: slot.max_players,
                    trophy_title: slot.trophy_title.clone(),
                },
            );
        }

        // 2. Active Quarterly Supply Drop Prerelease overlay (never overlapping open windows).
        if let Some(pre) = &input.active_prerelease {
            let end_exclusive = pre.start_unix_day + i64::from(pre.duration_days);
            if unix_day >= pre.start_unix_day && unix_day < end_exclusive {
                push_prerelease_day(&mut out, unix_day, &date_iso, pre);
            }
        }
    }

    // 3. Inject 3 to 5 bonus/wildcard events into open, non-overlapping time slots.
    let bonus_span = SYSTEM_EVENT_MAX_BONUS_PER_WEEK - SYSTEM_EVENT_MIN_BONUS_PER_WEEK + 1;
    let bonus_count = SYSTEM_EVENT_MIN_BONUS_PER_WEEK + rng.next_usize(bonus_span);

    let mut candidate_slots: Vec<(i64, u8)> = Vec::new();
    for offset in 0..7_i64 {
        let unix_day = target_monday + offset;
        // Prefer playable global hours (03:00..23:00 UTC) that do not collide with any open window.
        for utc_hour in [3_u8, 6, 12, 14, 15, 19, 20, 23] {
            let starts_at = unix_day * 86_400 + i64::from(utc_hour) * 3_600;
            if !has_open_window_overlap(&out, starts_at) {
                candidate_slots.push((unix_day, utc_hour));
            }
        }
    }

    // Fisher-Yates shuffle over open candidate slots.
    for i in (1..candidate_slots.len()).rev() {
        let j = rng.next_usize(i + 1);
        candidate_slots.swap(i, j);
    }

    let preview_ready = input.spoiler_preview.as_ref().filter(|p| p.is_draftable());
    let mut placed_bonus = 0_usize;

    for (unix_day, utc_hour) in candidate_slots {
        if placed_bonus >= bonus_count {
            break;
        }
        let starts_at_unix_seconds = unix_day * 86_400 + i64::from(utc_hour) * 3_600;
        if has_open_window_overlap(&out, starts_at_unix_seconds) {
            continue;
        }
        let date_iso = format_unix_day_iso(unix_day);

        let occurrence = if placed_bonus == 0
            && let Some(preview) = preview_ready
        {
            let set_upper = preview.set_code.trim().to_ascii_uppercase();
            let set_lower = preview.set_code.trim().to_ascii_lowercase();
            ScheduledCollectionOccurrence {
                idempotency_key: format!(
                    "bonus-preview-draft:{set_lower}:{date_iso}:{utc_hour:02}"
                ),
                unix_day,
                starts_at_unix_seconds,
                flight_label: None,
                kind: ScheduledEventKind::PhantomPreviewDraft,
                title: format!("{} Phantom Preview Draft", preview.set_name),
                format_key: "draft".to_owned(),
                commander_bracket: None,
                set_code: Some(set_upper.clone()),
                chaos_pack_mode: None,
                magic_era: Some(MagicEra::ModernPlay2020Plus),
                entry: ScheduledEventEntry {
                    entry_coins: 400,
                    burn_coins: 0,
                    house_bonus_coins: 150,
                    required_sealed_product_kind: None,
                    required_sealed_product_qty: 0,
                },
                min_players: 8,
                max_players: 8,
                trophy_title: format!("{set_upper} Preview Draft Champion"),
            }
        } else {
            let picked = pick_supply_weighted_set(
                &mut rng,
                &input.supply_pool,
                true,
                input.chaos_draft_weight_bps.max(2_500),
                input.chaos_byop_weight_bps,
            );
            let set_lower = picked.set_code.to_ascii_lowercase();
            if let Some(mode) = picked.chaos_pack_mode {
                let (title, req_kind, req_qty) = match mode {
                    ChaosDraftPackMode::BringYourOwnPacks => (
                        "Bonus Chaos Draft (Bring Your Own Packs)".to_owned(),
                        Some("play_booster".to_owned()),
                        3,
                    ),
                    ChaosDraftPackMode::SystemProvided => ("Bonus Chaos Draft".to_owned(), None, 0),
                };
                ScheduledCollectionOccurrence {
                    idempotency_key: format!("bonus-chaos:{date_iso}:{utc_hour:02}"),
                    unix_day,
                    starts_at_unix_seconds,
                    flight_label: None,
                    kind: ScheduledEventKind::ChaosDraft,
                    title,
                    format_key: "draft".to_owned(),
                    commander_bracket: None,
                    set_code: Some(CHAOS_DRAFT_SET_CODE.to_owned()),
                    chaos_pack_mode: Some(mode),
                    magic_era: None,
                    entry: ScheduledEventEntry {
                        entry_coins: 600,
                        burn_coins: 0,
                        house_bonus_coins: 200,
                        required_sealed_product_kind: req_kind,
                        required_sealed_product_qty: req_qty,
                    },
                    min_players: 8,
                    max_players: 8,
                    trophy_title: "Chaos Draft Champion".to_owned(),
                }
            } else {
                ScheduledCollectionOccurrence {
                    idempotency_key: format!(
                        "bonus-flashback:{set_lower}:{date_iso}:{utc_hour:02}"
                    ),
                    unix_day,
                    starts_at_unix_seconds,
                    flight_label: None,
                    kind: ScheduledEventKind::WildcardFlashbackDraft,
                    title: format!("{} Flashback Draft", picked.set_name),
                    format_key: "draft".to_owned(),
                    commander_bracket: None,
                    set_code: Some(picked.set_code.clone()),
                    chaos_pack_mode: None,
                    magic_era: picked.magic_era,
                    entry: ScheduledEventEntry {
                        entry_coins: 600,
                        burn_coins: 0,
                        house_bonus_coins: 200,
                        required_sealed_product_kind: Some(picked.product_kind),
                        required_sealed_product_qty: 3,
                    },
                    min_players: 8,
                    max_players: 8,
                    trophy_title: format!("{} Flashback Champion", picked.set_code),
                }
            }
        };

        if try_push_non_overlapping(&mut out, occurrence) {
            placed_bonus += 1;
        }
    }

    out.sort_by(|a, b| {
        a.starts_at_unix_seconds
            .cmp(&b.starts_at_unix_seconds)
            .then_with(|| a.idempotency_key.cmp(&b.idempotency_key))
    });
    out
}

fn push_prerelease_day(
    out: &mut Vec<ScheduledCollectionOccurrence>,
    unix_day: i64,
    date_iso: &str,
    pre: &QuarterlyPrereleaseWindow,
) {
    let set_upper = pre.set_code.trim().to_ascii_uppercase();
    let set_lower = pre.set_code.trim().to_ascii_lowercase();
    try_push_non_overlapping(
        out,
        ScheduledCollectionOccurrence {
            idempotency_key: format!("prerelease-sealed:{set_lower}:{date_iso}"),
            unix_day,
            starts_at_unix_seconds: unix_day * 86_400 + 18 * 3_600,
            flight_label: Some("Prerelease".to_owned()),
            kind: ScheduledEventKind::QuarterlyPrereleaseSealed,
            title: format!("{} Pre-Prerelease Sealed", pre.set_name),
            format_key: "sealed".to_owned(),
            commander_bracket: None,
            set_code: Some(set_upper.clone()),
            chaos_pack_mode: None,
            magic_era: Some(MagicEra::ModernPlay2020Plus),
            entry: ScheduledEventEntry {
                entry_coins: 600,
                burn_coins: 0,
                house_bonus_coins: 250,
                required_sealed_product_kind: Some("prerelease_pack".to_owned()),
                required_sealed_product_qty: 1,
            },
            min_players: 8,
            max_players: 64,
            trophy_title: format!("{set_upper} Prerelease Champion"),
        },
    );
    try_push_non_overlapping(
        out,
        ScheduledCollectionOccurrence {
            idempotency_key: format!("prerelease-draft:{set_lower}:{date_iso}"),
            unix_day,
            starts_at_unix_seconds: unix_day * 86_400 + 21 * 3_600,
            flight_label: Some("Prerelease".to_owned()),
            kind: ScheduledEventKind::QuarterlyPrereleaseDraft,
            title: format!("{} Pre-Prerelease Draft", pre.set_name),
            format_key: "draft".to_owned(),
            commander_bracket: None,
            set_code: Some(set_upper.clone()),
            chaos_pack_mode: None,
            magic_era: Some(MagicEra::ModernPlay2020Plus),
            entry: ScheduledEventEntry {
                entry_coins: 600,
                burn_coins: 0,
                house_bonus_coins: 200,
                required_sealed_product_kind: Some("play_booster".to_owned()),
                required_sealed_product_qty: 3,
            },
            min_players: 8,
            max_players: 64,
            trophy_title: format!("{set_upper} Pre-Prerelease Draft Trophy"),
        },
    );
    try_push_non_overlapping(
        out,
        ScheduledCollectionOccurrence {
            idempotency_key: format!("prerelease-2hg:{set_lower}:{date_iso}"),
            unix_day,
            starts_at_unix_seconds: unix_day * 86_400 + 20 * 3_600,
            flight_label: Some("Prerelease 2HG".to_owned()),
            kind: ScheduledEventKind::QuarterlyPrereleaseTwoHeadedGiant,
            title: format!("{} Pre-Prerelease 2HG", pre.set_name),
            format_key: "sealed".to_owned(),
            commander_bracket: None,
            set_code: Some(set_upper.clone()),
            chaos_pack_mode: None,
            magic_era: Some(MagicEra::ModernPlay2020Plus),
            entry: ScheduledEventEntry {
                entry_coins: 600,
                burn_coins: 0,
                house_bonus_coins: 250,
                required_sealed_product_kind: Some("prerelease_pack".to_owned()),
                required_sealed_product_qty: 1,
            },
            min_players: 4,
            max_players: 32,
            trophy_title: format!("{set_upper} 2HG Prerelease Champion"),
        },
    );
}

/// Materialize deterministic, idempotent Collection Play occurrences for `[start_unix_day, start_unix_day + day_count)`.
///
/// Automatically evaluates data-driven slot rotations and injects Quarterly Supply Drop
/// Prerelease Sealed, Draft, and Two-Headed Giant Prerelease events on every day inside
/// `active_prerelease`, enforcing the 30-minute non-overlapping open-window invariant.
#[must_use]
pub fn materialize_collection_calendar_window(
    start_unix_day: i64,
    day_count: u32,
    active_prerelease: Option<&QuarterlyPrereleaseWindow>,
) -> Vec<ScheduledCollectionOccurrence> {
    let slots = default_collection_weekly_calendar();
    let mut out = Vec::new();

    for offset in 0..i64::from(day_count) {
        let unix_day = start_unix_day + offset;
        let date_iso = format_unix_day_iso(unix_day);
        let weekday = CalendarWeekday::from_unix_day(unix_day);
        let raw_week_index = (unix_day + 3).div_euclid(7);

        for slot in &slots {
            if slot.weekday != weekday {
                continue;
            }
            let (format_key, title) = match &slot.rotation_formats {
                Some(formats) if !formats.is_empty() => {
                    let rot_len = i64::try_from(formats.len()).unwrap_or(1);
                    let rot_idx = usize::try_from(raw_week_index.rem_euclid(rot_len)).unwrap_or(0);
                    let rot_fmt = formats[rot_idx].clone();
                    let rot_title = slot
                        .rotation_titles
                        .as_ref()
                        .and_then(|titles| titles.get(rot_idx))
                        .cloned()
                        .unwrap_or_else(|| slot.title.clone());
                    (rot_fmt, rot_title)
                }
                _ => (slot.format_key.clone(), slot.title.clone()),
            };
            let starts_at_unix_seconds = unix_day * 86_400 + i64::from(slot.utc_hour) * 3_600;
            try_push_non_overlapping(
                &mut out,
                ScheduledCollectionOccurrence {
                    idempotency_key: format!("{}:{date_iso}", slot.slot_key),
                    unix_day,
                    starts_at_unix_seconds,
                    flight_label: slot.flight_label.clone(),
                    kind: slot.kind,
                    title,
                    format_key,
                    commander_bracket: slot.commander_bracket,
                    set_code: None,
                    chaos_pack_mode: None,
                    magic_era: None,
                    entry: slot.entry.clone(),
                    min_players: slot.min_players,
                    max_players: slot.max_players,
                    trophy_title: slot.trophy_title.clone(),
                },
            );
        }

        if let Some(pre) = active_prerelease {
            let end_exclusive = pre.start_unix_day + i64::from(pre.duration_days);
            if unix_day >= pre.start_unix_day && unix_day < end_exclusive {
                push_prerelease_day(&mut out, unix_day, &date_iso, pre);
            }
        }
    }

    out.sort_by(|a, b| {
        a.starts_at_unix_seconds
            .cmp(&b.starts_at_unix_seconds)
            .then_with(|| a.idempotency_key.cmp(&b.idempotency_key))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn calendar_materializes_three_daily_flights_commander_brackets_premodern_and_prerelease() {
        // 2026-11-30 is a Monday (unix_day = 20787).
        let monday_day = 20_787;
        assert_eq!(
            CalendarWeekday::from_unix_day(monday_day),
            CalendarWeekday::Monday
        );

        let pre = QuarterlyPrereleaseWindow {
            set_code: "fdn".to_owned(),
            set_name: "Foundations".to_owned(),
            start_unix_day: monday_day + 4, // Friday
            duration_days: 3,               // Fri-Sun
        };

        let events = materialize_collection_calendar_window(monday_day, 28, Some(&pre));
        // 4 weeks * 39 weekly slots (156) + 9 prerelease - 4 overlapping weekend slots = 161.
        assert_eq!(events.len(), 161);
        assert_eq!(format_unix_day_iso(monday_day), "2026-11-30");

        // No two events may have overlapping 30-minute open windows.
        for pair in events.windows(2) {
            assert!(!open_windows_overlap(
                pair[0].starts_at_unix_seconds,
                pair[1].starts_at_unix_seconds
            ));
        }

        // Every idempotency key is globally unique.
        let unique_keys: BTreeSet<&str> =
            events.iter().map(|e| e.idempotency_key.as_str()).collect();
        assert_eq!(unique_keys.len(), events.len());

        // Weekdays (e.g. Wednesday Premodern) have 5 global flights: 01:00, 03:00, 06:00, 09:00, 17:00 UTC.
        let wed_premodern_hours: Vec<i64> = events
            .iter()
            .filter(|e| e.unix_day == monday_day + 2 && e.format_key == "premodern")
            .map(|e| (e.starts_at_unix_seconds - e.unix_day * 86_400) / 3_600)
            .collect();
        assert_eq!(wed_premodern_hours, vec![1, 3, 6, 9, 17]);

        // Over 4 Saturdays, all 4 Major formats appear cleanly.
        let major_formats: BTreeSet<&str> = events
            .iter()
            .filter(|e| e.kind == ScheduledEventKind::WeekendMajorSwiss)
            .map(|e| e.format_key.as_str())
            .collect();
        assert_eq!(major_formats.len(), 4);
        assert!(major_formats.contains("legacy"));
        assert!(major_formats.contains("pioneer"));
        assert!(major_formats.contains("premodern"));
        assert!(major_formats.contains("vintage"));

        // Sunday Commander Day includes Brackets 3, 4, and 5 (cEDH) plus EU-prime Canadian Highlander.
        let sunday_day = monday_day + 6;
        let commander_brackets: BTreeSet<u8> = events
            .iter()
            .filter(|e| {
                e.unix_day == sunday_day && e.kind == ScheduledEventKind::CommanderBracketShowcase
            })
            .filter_map(|e| e.commander_bracket)
            .collect();
        assert_eq!(commander_brackets, BTreeSet::from([3, 4, 5]));

        let canlander_eu = events
            .iter()
            .find(|e| e.unix_day == sunday_day && e.format_key == "canadian-highlander");
        assert!(canlander_eu.is_some());
        let canlander_hour =
            (canlander_eu.unwrap().starts_at_unix_seconds - sunday_day * 86_400) / 3_600;
        assert_eq!(canlander_hour, 18);

        let tlr_pm = events
            .iter()
            .find(|e| e.unix_day == sunday_day && e.format_key == "tlr");
        assert!(tlr_pm.is_some());
        let tlr_hour = (tlr_pm.unwrap().starts_at_unix_seconds - sunday_day * 86_400) / 3_600;
        assert_eq!(tlr_hour, 21);

        // Prerelease events that do not collide with occupied 30-min windows require 1 prerelease_pack.
        let prereleases: Vec<_> = events
            .iter()
            .filter(|e| {
                matches!(
                    e.kind,
                    ScheduledEventKind::QuarterlyPrereleaseSealed
                        | ScheduledEventKind::QuarterlyPrereleaseTwoHeadedGiant
                )
            })
            .collect();
        assert_eq!(prereleases.len(), 4);
        for ev in prereleases {
            assert_eq!(
                ev.entry.required_sealed_product_kind.as_deref(),
                Some("prerelease_pack")
            );
            assert_eq!(ev.entry.required_sealed_product_qty, 1);
            assert_eq!(ev.entry.entry_coins, 600);
            assert_eq!(ev.entry.burn_coins, 200);
        }
    }

    #[test]
    fn automated_release_phase_triggers_phantom_preview_and_pre_prerelease_thursday() {
        // Friday 2026-11-20 = unix_day 20_777 -> Pre-Prerelease Thursday = 20_769 (-8 days).
        let global_release_day = 20_777;
        assert_eq!(
            CalendarWeekday::from_unix_day(global_release_day - PRE_PRERELEASE_LEAD_DAYS),
            CalendarWeekday::Thursday
        );
        assert_eq!(spoiler_preview_threshold(270), 40);
        assert_eq!(spoiler_preview_threshold(80), 20);

        let mut input = IncomingReleaseScheduleInput {
            set_code: "ECL".to_owned(),
            set_name: "Lorwyn Eclipsed".to_owned(),
            global_release_unix_day: global_release_day,
            spoiled_card_count: 0,
            expected_set_size: 270,
            has_verified_collation_sheets: false,
        };
        assert_eq!(
            evaluate_automated_release_phase(&input, global_release_day - 20),
            AutomatedReleasePhase::Announced
        );
        input.spoiled_card_count = 10;
        assert_eq!(
            evaluate_automated_release_phase(&input, global_release_day - 16),
            AutomatedReleasePhase::SpoilerOpenPlayOnly
        );
        input.spoiled_card_count = 40;
        assert_eq!(
            evaluate_automated_release_phase(&input, global_release_day - 12),
            AutomatedReleasePhase::SpoilerPhantomPreview
        );
        // On Pre-Prerelease Thursday without verified collation sheets -> fail closed.
        input.spoiled_card_count = 270;
        assert_eq!(
            evaluate_automated_release_phase(&input, global_release_day - 8),
            AutomatedReleasePhase::AwaitingCollationVerification
        );
        // Once collation sheets land -> Pre-Prerelease Thursday live!
        input.has_verified_collation_sheets = true;
        assert_eq!(
            evaluate_automated_release_phase(&input, global_release_day - 8),
            AutomatedReleasePhase::PrePrereleaseLive
        );
    }

    #[test]
    fn monday_scheduler_publishes_one_week_out_with_supply_sets_wildcards_and_no_overlaps() {
        // 2026-11-30 is Monday (20_787) -> target week is Monday 2026-12-07 (20_794).
        let publish_monday = 20_787;
        assert_eq!(
            target_publish_week_monday(publish_monday),
            publish_monday + 7
        );

        let input = WeeklySchedulerInput {
            publish_monday_unix_day: publish_monday,
            seed: 0x5EED_2026,
            supply_pool: vec![
                SetSupplyCandidate {
                    set_code: "FDN".to_owned(),
                    set_name: "Foundations".to_owned(),
                    product_kind: "play_booster".to_owned(),
                    available_supply: 50_000,
                    is_historical: false,
                    release_year: Some(2024),
                },
                SetSupplyCandidate {
                    set_code: "USG".to_owned(),
                    set_name: "Urza's Saga".to_owned(),
                    product_kind: "draft_booster".to_owned(),
                    available_supply: 4_000,
                    is_historical: true,
                    release_year: Some(1998),
                },
                SetSupplyCandidate {
                    set_code: "MRD".to_owned(),
                    set_name: "Mirrodin".to_owned(),
                    product_kind: "draft_booster".to_owned(),
                    available_supply: 6_000,
                    is_historical: true,
                    release_year: Some(2003),
                },
                SetSupplyCandidate {
                    set_code: "ATQ".to_owned(),
                    set_name: "Antiquities".to_owned(),
                    product_kind: "draft_booster".to_owned(),
                    available_supply: 1_500,
                    is_historical: true,
                    release_year: Some(1994),
                },
            ],
            chaos_draft_weight_bps: 1_500,
            chaos_byop_weight_bps: DEFAULT_CHAOS_BYOP_WEIGHT_BPS,
            active_prerelease: None,
            spoiler_preview: Some(SpoilerPreviewDraftCandidate {
                set_code: "ECL".to_owned(),
                set_name: "Lorwyn Eclipsed".to_owned(),
                spoiled_card_count: 150,
                expected_set_size: 270,
            }),
        };

        let week = schedule_system_event_week(&input);
        // Deterministic rerun produces identical output.
        assert_eq!(week, schedule_system_event_week(&input));

        // Every event falls inside [target_monday, target_monday + 7).
        let target_monday = publish_monday + 7;
        for ev in &week {
            assert!(ev.unix_day >= target_monday && ev.unix_day < target_monday + 7);
        }

        // 38 recurring baseline + 3..=5 bonus wildcards = 41..=43 events.
        assert!((41..=43).contains(&week.len()));

        // Every Limited event has a concrete set code stamped.
        for ev in &week {
            if ev.format_key == "draft" || ev.format_key == "sealed" {
                assert!(
                    ev.set_code.is_some(),
                    "Limited event {} must have a concrete set_code",
                    ev.idempotency_key
                );
            }
        }

        // Draftable spoiler preview yields a bonus Phantom Preview Draft.
        assert!(
            week.iter()
                .any(|ev| ev.kind == ScheduledEventKind::PhantomPreviewDraft)
        );

        // 30-minute non-overlapping open-window invariant holds across every pair.
        for pair in week.windows(2) {
            assert!(!open_windows_overlap(
                pair[0].starts_at_unix_seconds,
                pair[1].starts_at_unix_seconds
            ));
        }
    }
}
