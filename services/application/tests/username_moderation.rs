use spellwake_application::alerts::AlertSeverity;
use spellwake_application::ops_health::{IncidentTransition, build_lifecycle_alert};
use spellwake_application::username_moderation::{
    JEV_MODERATION_COMPONENT_KEY, build_moderation_failure_alert, passes_local_filter,
};

#[test]
fn pass1_allows_clean_fantasy_and_player_handles() {
    for clean in [
        "Quzzar",
        "Planeswalker",
        "Serra_Angel",
        "BlackLotus99",
        "Knight_of_Dawn",
        "Urza_Prime",
        "JaceBeleren",
        "ManaVault",
    ] {
        assert!(
            passes_local_filter(clean),
            "expected Pass 1 to allow `{clean}`"
        );
    }
}

#[test]
fn pass1_rejects_profanity_leetspeak_and_underscore_obfuscation() {
    for bad in ["fuckyou", "f_u_c_k", "sh1thead", "bitch_lord", "cunt99"] {
        assert!(
            !passes_local_filter(bad),
            "expected Pass 1 to reject `{bad}`"
        );
    }
}

#[test]
fn failure_alert_uses_hourly_fingerprint_and_safe_summary() {
    let alert = build_moderation_failure_alert(
        "2026-12-03-19",
        "Jev username moderation returned HTTP 503",
    );
    assert_eq!(
        alert.fingerprint,
        "username-moderation-jev-failure:2026-12-03-19"
    );
    assert_eq!(alert.severity, AlertSeverity::Warning);
    assert!(alert.title.contains("[Spellwake ALERT]"));
    assert!(alert.body_markdown.contains("TYPESAFE_API_KEY"));
}

#[test]
fn ops_health_lifecycle_subjects_match_castable_and_stopdot() {
    let base = IncidentTransition {
        action: "alert".to_owned(),
        fingerprint: "ops:username_moderation_jev:alert:2026-12-03T19:00:00Z".to_owned(),
        component_key: JEV_MODERATION_COMPONENT_KEY.to_owned(),
        severity: "warning".to_owned(),
        title: "Username Jev moderation failed".to_owned(),
        error: Some("Jev username moderation returned HTTP 503".to_owned()),
        consecutive_failures: 1,
        opened_at: Some("2026-12-03T19:00:00Z".to_owned()),
    };
    assert_eq!(
        build_lifecycle_alert(&base).title,
        "[Spellwake ALERT] Username Jev moderation failed"
    );

    let reminder = IncidentTransition {
        action: "reminder".to_owned(),
        ..base.clone()
    };
    assert_eq!(
        build_lifecycle_alert(&reminder).title,
        "[Spellwake STILL FAILING] Username Jev moderation failed"
    );

    let recovered = IncidentTransition {
        action: "recovered".to_owned(),
        error: None,
        consecutive_failures: 0,
        ..base
    };
    assert_eq!(
        build_lifecycle_alert(&recovered).title,
        "[Spellwake RECOVERED] Username Jev moderation failed"
    );
}
