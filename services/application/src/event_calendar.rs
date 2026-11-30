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
    pub kind: ScheduledEventKind,
    pub title: String,
    pub format_key: String,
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
    pub kind: ScheduledEventKind,
    pub title: String,
    pub format_key: String,
    pub set_code: Option<String>,
    pub entry: ScheduledEventEntry,
    pub min_players: u16,
    pub max_players: u16,
    pub trophy_title: String,
}

/// Format rotation for Saturday Weekend Major Swiss events (cycles cleanly every 4 weeks).
pub const SATURDAY_MAJOR_FORMAT_ROTATION: &[(&str, &str)] = &[
    ("legacy", "Saturday Legacy Major"),
    ("pioneer", "Saturday Pioneer Major"),
    ("canadian-highlander", "Saturday Canadian Highlander Major"),
    ("vintage", "Saturday Vintage Major"),
];

/// Canonical default Collection Play weekly calendar.
#[must_use]
pub fn default_collection_weekly_calendar() -> Vec<WeeklyCalendarSlot> {
    vec![
        WeeklyCalendarSlot {
            slot_key: "mon-pauper-swiss".to_owned(),
            weekday: CalendarWeekday::Monday,
            utc_hour: 23,
            kind: ScheduledEventKind::WeeklySwiss,
            title: "Monday Pauper Weekly Swiss".to_owned(),
            format_key: "pauper".to_owned(),
            entry: ScheduledEventEntry {
                entry_coins: 500,
                burn_coins: 75,
                required_sealed_product_kind: None,
                required_sealed_product_qty: 0,
            },
            min_players: 8,
            max_players: 64,
            trophy_title: "Monday Pauper Champion".to_owned(),
        },
        WeeklyCalendarSlot {
            slot_key: "tue-standard-swiss".to_owned(),
            weekday: CalendarWeekday::Tuesday,
            utc_hour: 23,
            kind: ScheduledEventKind::WeeklySwiss,
            title: "Tuesday Standard Weekly Swiss".to_owned(),
            format_key: "standard".to_owned(),
            entry: ScheduledEventEntry {
                entry_coins: 500,
                burn_coins: 75,
                required_sealed_product_kind: None,
                required_sealed_product_qty: 0,
            },
            min_players: 8,
            max_players: 64,
            trophy_title: "Tuesday Standard Champion".to_owned(),
        },
        WeeklyCalendarSlot {
            slot_key: "wed-flashback-draft".to_owned(),
            weekday: CalendarWeekday::Wednesday,
            utc_hour: 23,
            kind: ScheduledEventKind::SpotlightFlashbackDraft,
            title: "Wednesday Spotlight Flashback Draft".to_owned(),
            format_key: "draft".to_owned(),
            entry: ScheduledEventEntry {
                entry_coins: 600,
                burn_coins: 200,
                required_sealed_product_kind: Some("draft_booster".to_owned()),
                required_sealed_product_qty: 3,
            },
            min_players: 8,
            max_players: 8,
            trophy_title: "Flashback Draft 3-0 Trophy".to_owned(),
        },
        WeeklyCalendarSlot {
            slot_key: "thu-modern-swiss".to_owned(),
            weekday: CalendarWeekday::Thursday,
            utc_hour: 23,
            kind: ScheduledEventKind::WeeklySwiss,
            title: "Thursday Modern Weekly Swiss".to_owned(),
            format_key: "modern".to_owned(),
            entry: ScheduledEventEntry {
                entry_coins: 500,
                burn_coins: 75,
                required_sealed_product_kind: None,
                required_sealed_product_qty: 0,
            },
            min_players: 8,
            max_players: 64,
            trophy_title: "Thursday Modern Champion".to_owned(),
        },
        WeeklyCalendarSlot {
            slot_key: "fri-fnm-draft".to_owned(),
            weekday: CalendarWeekday::Friday,
            utc_hour: 23,
            kind: ScheduledEventKind::FridayNightDraft,
            title: "Friday Night Keeper Draft".to_owned(),
            format_key: "draft".to_owned(),
            entry: ScheduledEventEntry {
                entry_coins: 600,
                burn_coins: 200,
                required_sealed_product_kind: Some("play_booster".to_owned()),
                required_sealed_product_qty: 3,
            },
            min_players: 8,
            max_players: 8,
            trophy_title: "FNM Draft 3-0 Trophy".to_owned(),
        },
        WeeklyCalendarSlot {
            slot_key: "sat-weekend-major".to_owned(),
            weekday: CalendarWeekday::Saturday,
            utc_hour: 18,
            kind: ScheduledEventKind::WeekendMajorSwiss,
            title: "Saturday Weekend Major Swiss".to_owned(),
            format_key: "legacy".to_owned(),
            entry: ScheduledEventEntry {
                entry_coins: 500,
                burn_coins: 75,
                required_sealed_product_kind: None,
                required_sealed_product_qty: 0,
            },
            min_players: 8,
            max_players: 128,
            trophy_title: "Weekend Major Champion".to_owned(),
        },
        WeeklyCalendarSlot {
            slot_key: "sun-sealed-challenge".to_owned(),
            weekday: CalendarWeekday::Sunday,
            utc_hour: 18,
            kind: ScheduledEventKind::SealedChallenge,
            title: "Sunday Keeper Sealed Challenge".to_owned(),
            format_key: "sealed".to_owned(),
            entry: ScheduledEventEntry {
                entry_coins: 600,
                burn_coins: 200,
                required_sealed_product_kind: Some("play_booster".to_owned()),
                required_sealed_product_qty: 6,
            },
            min_players: 8,
            max_players: 64,
            trophy_title: "Sunday Sealed Champion".to_owned(),
        },
    ]
}

/// Materialize deterministic, idempotent Collection Play occurrences for `[start_unix_day, start_unix_day + day_count)`.
///
/// Automatically rotates Saturday Majors every week and injects Quarterly Supply Drop
/// Prerelease Sealed + 2HG Prerelease events (requiring an authentic Prerelease Pack product)
/// on every day inside `active_prerelease`.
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
        let weekday = CalendarWeekday::from_unix_day(unix_day);
        let week_index = usize::try_from(
            (unix_day + 3)
                .div_euclid(7)
                .rem_euclid(i64::try_from(SATURDAY_MAJOR_FORMAT_ROTATION.len()).unwrap_or(1)),
        )
        .unwrap_or(0);

        for slot in &slots {
            if slot.weekday != weekday {
                continue;
            }
            let (format_key, title) = if slot.kind == ScheduledEventKind::WeekendMajorSwiss {
                let (rot_fmt, rot_title) = SATURDAY_MAJOR_FORMAT_ROTATION[week_index];
                (rot_fmt.to_owned(), rot_title.to_owned())
            } else {
                (slot.format_key.clone(), slot.title.clone())
            };
            let starts_at_unix_seconds = unix_day * 86_400 + i64::from(slot.utc_hour) * 3_600;
            out.push(ScheduledCollectionOccurrence {
                idempotency_key: format!("calendar:{}:{unix_day}:{format_key}", slot.slot_key),
                unix_day,
                starts_at_unix_seconds,
                kind: slot.kind,
                title,
                format_key,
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
                    idempotency_key: format!("calendar:prerelease-sealed:{unix_day}:{set_lower}"),
                    unix_day,
                    starts_at_unix_seconds: unix_day * 86_400 + 19 * 3_600,
                    kind: ScheduledEventKind::QuarterlyPrereleaseSealed,
                    title: format!("{} Prerelease Sealed", pre.set_name),
                    format_key: "sealed".to_owned(),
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
                // Two-Headed Giant Prerelease Sealed (1 Prerelease Pack per player).
                out.push(ScheduledCollectionOccurrence {
                    idempotency_key: format!("calendar:prerelease-2hg:{unix_day}:{set_lower}"),
                    unix_day,
                    starts_at_unix_seconds: unix_day * 86_400 + 22 * 3_600,
                    kind: ScheduledEventKind::QuarterlyPrereleaseTwoHeadedGiant,
                    title: format!("{} Two-Headed Giant Prerelease", pre.set_name),
                    format_key: "sealed".to_owned(),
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
    fn calendar_materializes_all_7_days_rotates_majors_and_injects_prerelease_weekend() {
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
        // 28 regular daily events + 3 days * 2 prerelease events = 34 occurrences.
        assert_eq!(events.len(), 34);

        // Every idempotency key is globally unique.
        let unique_keys: BTreeSet<&str> =
            events.iter().map(|e| e.idempotency_key.as_str()).collect();
        assert_eq!(unique_keys.len(), events.len());

        // Over 4 Saturdays, all 4 Major formats appear once.
        let major_formats: BTreeSet<&str> = events
            .iter()
            .filter(|e| e.kind == ScheduledEventKind::WeekendMajorSwiss)
            .map(|e| e.format_key.as_str())
            .collect();
        assert_eq!(major_formats.len(), 4);
        assert!(major_formats.contains("canadian-highlander"));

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
