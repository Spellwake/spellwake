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
    QuarterlyPrereleaseSealed,
    QuarterlyPrereleaseDraft,
    QuarterlyPrereleaseTwoHeadedGiant,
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
    pub entry: ScheduledEventEntry,
    pub min_players: u16,
    pub max_players: u16,
    pub trophy_title: String,
}

/// Evenly spaced 8-hour global weekday flights (`01:00`, `09:00`, `17:00` UTC).
pub const WEEKDAY_FLIGHT_HOURS: &[(&str, u8, &str)] = &[
    ("na", 1, "Americas Prime"),
    ("apac", 9, "APAC Prime"),
    ("eu", 17, "Europe Prime"),
];

/// Format rotation for Saturday Weekend Major Swiss events (cycles cleanly every 4 weeks).
pub const SATURDAY_MAJOR_FORMAT_ROTATION: &[(&str, &str)] = &[
    ("legacy", "Saturday Legacy Major"),
    ("pioneer", "Saturday Pioneer Major"),
    ("premodern", "Saturday Premodern Major"),
    ("vintage", "Saturday Vintage Major"),
];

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
/// Weekdays run 3 evenly spaced 8-hour global flights (`01:00`, `09:00`, `17:00` UTC).
/// Weekends run a distinct schedule featuring rotating Saturday Majors + Flashback Draft
/// and Sunday Commander Day (Brackets 3, 4, 5) + EU-prime Canadian Highlander + Keeper Sealed.
#[must_use]
pub fn default_collection_weekly_calendar() -> Vec<WeeklyCalendarSlot> {
    let swiss_entry = ScheduledEventEntry {
        entry_coins: 500,
        burn_coins: 75,
        required_sealed_product_kind: None,
        required_sealed_product_qty: 0,
    };
    let keeper_draft_entry = ScheduledEventEntry {
        entry_coins: 600,
        burn_coins: 200,
        required_sealed_product_kind: Some("play_booster".to_owned()),
        required_sealed_product_qty: 3,
    };
    let flashback_draft_entry = ScheduledEventEntry {
        entry_coins: 600,
        burn_coins: 200,
        required_sealed_product_kind: Some("draft_booster".to_owned()),
        required_sealed_product_qty: 3,
    };
    let sealed_entry = ScheduledEventEntry {
        entry_coins: 600,
        burn_coins: 200,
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

    let mut slots = Vec::with_capacity(23);
    push_weekday_flights(
        &mut slots,
        "mon-pauper",
        CalendarWeekday::Monday,
        ScheduledEventKind::WeeklySwiss,
        "Monday Pauper Weekly Swiss",
        "pauper",
        &swiss_entry,
        8,
        64,
        "Monday Pauper Champion",
    );
    push_weekday_flights(
        &mut slots,
        "tue-standard",
        CalendarWeekday::Tuesday,
        ScheduledEventKind::WeeklySwiss,
        "Tuesday Standard Weekly Swiss",
        "standard",
        &swiss_entry,
        8,
        64,
        "Tuesday Standard Champion",
    );
    push_weekday_flights(
        &mut slots,
        "wed-premodern",
        CalendarWeekday::Wednesday,
        ScheduledEventKind::WeeklySwiss,
        "Wednesday Premodern Weekly Swiss",
        "premodern",
        &swiss_entry,
        8,
        64,
        "Wednesday Premodern Champion",
    );
    push_weekday_flights(
        &mut slots,
        "thu-modern",
        CalendarWeekday::Thursday,
        ScheduledEventKind::WeeklySwiss,
        "Thursday Modern Weekly Swiss",
        "modern",
        &swiss_entry,
        8,
        64,
        "Thursday Modern Champion",
    );
    push_weekday_flights(
        &mut slots,
        "fri-draft",
        CalendarWeekday::Friday,
        ScheduledEventKind::FridayNightDraft,
        "Friday Night Keeper Draft",
        "draft",
        &keeper_draft_entry,
        8,
        64,
        "FNM Draft 3-0 Trophy",
    );

    // Saturday: Weekend Majors (2 flights) + Spotlight Flashback Draft
    slots.push(WeeklyCalendarSlot {
        slot_key: "sat-major-early".to_owned(),
        weekday: CalendarWeekday::Saturday,
        utc_hour: 16,
        flight_label: Some("Weekend Early".to_owned()),
        kind: ScheduledEventKind::WeekendMajorSwiss,
        title: "Saturday Weekend Major Swiss".to_owned(),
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
        title: "Saturday Spotlight Flashback Draft".to_owned(),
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
        slot_key: "sat-major-late".to_owned(),
        weekday: CalendarWeekday::Saturday,
        utc_hour: 21,
        flight_label: Some("Weekend Americas".to_owned()),
        kind: ScheduledEventKind::WeekendMajorSwiss,
        title: "Saturday Weekend Major Swiss".to_owned(),
        format_key: "legacy".to_owned(),
        commander_bracket: None,
        rotation_formats: Some(major_formats),
        rotation_titles: Some(major_titles),
        entry: swiss_entry.clone(),
        min_players: 8,
        max_players: 128,
        trophy_title: "Weekend Major Champion".to_owned(),
    });

    // Sunday: Commander Day (Brackets 3, 4, 5) + EU-prime Canadian Highlander + Keeper Sealed
    slots.push(WeeklyCalendarSlot {
        slot_key: "sun-commander-b3".to_owned(),
        weekday: CalendarWeekday::Sunday,
        utc_hour: 16,
        flight_label: Some("Bracket 3".to_owned()),
        kind: ScheduledEventKind::CommanderBracketShowcase,
        title: "Sunday Commander Bracket 3 Tournament".to_owned(),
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
        title: "Sunday Keeper Sealed Challenge".to_owned(),
        format_key: "sealed".to_owned(),
        commander_bracket: None,
        rotation_formats: None,
        rotation_titles: None,
        entry: sealed_entry,
        min_players: 8,
        max_players: 64,
        trophy_title: "Sunday Sealed Champion".to_owned(),
    });
    slots.push(WeeklyCalendarSlot {
        slot_key: "sun-canlander-eu".to_owned(),
        weekday: CalendarWeekday::Sunday,
        utc_hour: 18,
        flight_label: Some("Europe Prime".to_owned()),
        kind: ScheduledEventKind::WeeklySwiss,
        title: "Sunday Canadian Highlander Weekly".to_owned(),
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
        title: "Sunday Commander Bracket 4 Tournament".to_owned(),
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
        slot_key: "sun-commander-b5".to_owned(),
        weekday: CalendarWeekday::Sunday,
        utc_hour: 22,
        flight_label: Some("Bracket 5 · cEDH".to_owned()),
        kind: ScheduledEventKind::CommanderBracketShowcase,
        title: "Sunday cEDH (Bracket 5) Tournament".to_owned(),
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

/// Materialize deterministic, idempotent Collection Play occurrences for `[start_unix_day, start_unix_day + day_count)`.
///
/// Automatically evaluates data-driven slot rotations and injects Quarterly Supply Drop
/// Prerelease Sealed, Draft, and Two-Headed Giant Prerelease events on every day inside
/// `active_prerelease`, matching `app.materialize_collection_calendar_horizon`.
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
            out.push(ScheduledCollectionOccurrence {
                idempotency_key: format!("{}:{date_iso}", slot.slot_key),
                unix_day,
                starts_at_unix_seconds,
                flight_label: slot.flight_label.clone(),
                kind: slot.kind,
                title,
                format_key,
                commander_bracket: slot.commander_bracket,
                set_code: None,
                entry: slot.entry.clone(),
                min_players: slot.min_players,
                max_players: slot.max_players,
                trophy_title: slot.trophy_title.clone(),
            });
        }

        if let Some(pre) = active_prerelease {
            let end_exclusive = pre.start_unix_day + i64::from(pre.duration_days);
            if unix_day >= pre.start_unix_day && unix_day < end_exclusive {
                let set_upper = pre.set_code.trim().to_ascii_uppercase();
                let set_lower = pre.set_code.trim().to_ascii_lowercase();
                // Solo Prerelease Sealed (uses 1 authentic Prerelease Pack + 600 coins / 200 burn).
                out.push(ScheduledCollectionOccurrence {
                    idempotency_key: format!("prerelease-sealed:{set_lower}:{date_iso}"),
                    unix_day,
                    starts_at_unix_seconds: unix_day * 86_400 + 18 * 3_600,
                    flight_label: Some("Prerelease".to_owned()),
                    kind: ScheduledEventKind::QuarterlyPrereleaseSealed,
                    title: format!("{} Pre-Prerelease Sealed", pre.set_name),
                    format_key: "sealed".to_owned(),
                    commander_bracket: None,
                    set_code: Some(set_upper.clone()),
                    entry: ScheduledEventEntry {
                        entry_coins: 600,
                        burn_coins: 200,
                        required_sealed_product_kind: Some("prerelease_pack".to_owned()),
                        required_sealed_product_qty: 1,
                    },
                    min_players: 8,
                    max_players: 64,
                    trophy_title: format!("{set_upper} Prerelease Champion"),
                });
                // Pre-Prerelease Draft (3 Play Boosters + 600 coins / 200 burn).
                out.push(ScheduledCollectionOccurrence {
                    idempotency_key: format!("prerelease-draft:{set_lower}:{date_iso}"),
                    unix_day,
                    starts_at_unix_seconds: unix_day * 86_400 + 21 * 3_600,
                    flight_label: Some("Prerelease".to_owned()),
                    kind: ScheduledEventKind::QuarterlyPrereleaseDraft,
                    title: format!("{} Pre-Prerelease Draft", pre.set_name),
                    format_key: "draft".to_owned(),
                    commander_bracket: None,
                    set_code: Some(set_upper.clone()),
                    entry: ScheduledEventEntry {
                        entry_coins: 600,
                        burn_coins: 200,
                        required_sealed_product_kind: Some("play_booster".to_owned()),
                        required_sealed_product_qty: 3,
                    },
                    min_players: 8,
                    max_players: 64,
                    trophy_title: format!("{set_upper} Pre-Prerelease Draft Trophy"),
                });
                // Two-Headed Giant Prerelease Sealed (1 Prerelease Pack per player).
                out.push(ScheduledCollectionOccurrence {
                    idempotency_key: format!("prerelease-2hg:{set_lower}:{date_iso}"),
                    unix_day,
                    starts_at_unix_seconds: unix_day * 86_400 + 20 * 3_600,
                    flight_label: Some("Prerelease 2HG".to_owned()),
                    kind: ScheduledEventKind::QuarterlyPrereleaseTwoHeadedGiant,
                    title: format!("{} Pre-Prerelease 2HG", pre.set_name),
                    format_key: "sealed".to_owned(),
                    commander_bracket: None,
                    set_code: Some(set_upper.clone()),
                    entry: ScheduledEventEntry {
                        entry_coins: 600,
                        burn_coins: 200,
                        required_sealed_product_kind: Some("prerelease_pack".to_owned()),
                        required_sealed_product_qty: 1,
                    },
                    min_players: 4,
                    max_players: 32,
                    trophy_title: format!("{set_upper} 2HG Prerelease Champion"),
                });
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
        // 4 weeks * 23 weekly slots (92) + 3 days * 3 prerelease events (9) = 101 occurrences.
        assert_eq!(events.len(), 101);
        assert_eq!(format_unix_day_iso(monday_day), "2026-11-30");

        // Every idempotency key is globally unique.
        let unique_keys: BTreeSet<&str> =
            events.iter().map(|e| e.idempotency_key.as_str()).collect();
        assert_eq!(unique_keys.len(), events.len());

        // Weekdays (e.g. Wednesday Premodern) have 3 evenly spaced 8h flights: 01:00, 09:00, 17:00 UTC.
        let wed_premodern_hours: Vec<i64> = events
            .iter()
            .filter(|e| e.unix_day == monday_day + 2 && e.format_key == "premodern")
            .map(|e| (e.starts_at_unix_seconds - e.unix_day * 86_400) / 3_600)
            .collect();
        assert_eq!(wed_premodern_hours, vec![1, 9, 17]);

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

        // Prerelease events require 1 authentic prerelease_pack product + 600 coins / 200 burn.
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
        assert_eq!(prereleases.len(), 6);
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
}
