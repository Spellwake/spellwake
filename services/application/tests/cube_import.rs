use spellwake_application::{
    cubes::link_import::{CubeLinkError, CubeLinkProvider, CubeLinkSource, parse_cubecobra_json},
    limited::parse_cubecobra_list,
};

#[test]
fn cubecobra_link_validation_accepts_public_cube_urls_and_rejects_unsafe_ones() {
    assert_eq!(
        CubeLinkSource::parse(
            "https://cubecobra.com/cube/list/5b73c9bb-4928-4d6a-9580-30d5a718d925"
        )
        .unwrap(),
        CubeLinkSource::Cubecobra {
            cube_id: "5b73c9bb-4928-4d6a-9580-30d5a718d925".to_owned(),
        }
    );
    assert_eq!(
        CubeLinkSource::parse("https://www.cubecobra.com/c/modovintage/").unwrap(),
        CubeLinkSource::Cubecobra {
            cube_id: "modovintage".to_owned(),
        }
    );
    assert_eq!(
        CubeLinkSource::parse("https://cubecobra.com/cube/overview/modovintage?view=spoiler")
            .unwrap()
            .upstream_url(),
        "https://cubecobra.com/cube/api/cubeJSON/modovintage"
    );

    for bad in [
        "http://cubecobra.com/c/modovintage",
        "https://user:pass@cubecobra.com/c/modovintage",
        "https://cubecobra.com:8443/c/modovintage",
        "https://cubecobra.com/cube/api/cubeJSON/modovintage",
        "https://moxfield.com/decks/abc123",
    ] {
        assert_eq!(
            CubeLinkSource::parse(bad),
            Err(CubeLinkError::UnsupportedUrl)
        );
    }
}

#[test]
fn cubecobra_json_normalization_preserves_printings_tags_duplicates_and_maybeboard() {
    let payload = br#"{
        "name": "Foundations Student Cube",
        "cards": {
            "mainboard": [
                {
                    "name": "Healer's Hawk",
                    "collector_number": "142",
                    "tags": ["lifegain", "flyers"],
                    "details": { "name": "Healer's Hawk", "set": "fdn", "collector_number": "142" }
                },
                {
                    "name": "Healer's Hawk",
                    "collector_number": "142",
                    "tags": ["flyers", "lifegain"],
                    "details": { "name": "Healer's Hawk", "set": "fdn", "collector_number": "142" }
                }
            ],
            "maybeboard": [
                {
                    "name": "Time Vault",
                    "tags": ["combo"],
                    "details": { "name": "Time Vault", "set": "vma", "collector_number": "287" }
                }
            ]
        }
    }"#;

    let resolved = parse_cubecobra_json(payload).unwrap();
    assert_eq!(resolved.provider, CubeLinkProvider::Cubecobra);
    assert_eq!(resolved.name.as_deref(), Some("Foundations Student Cube"));
    assert_eq!(
        resolved.text,
        "Main\n2 Healer's Hawk (FDN) 142 [flyers, lifegain]\n\nConsidering\n1 Time Vault (VMA) 287 [combo]"
    );
}

#[test]
fn limited_cubecobra_parser_handles_forge_dck_and_xmage_formats() {
    let mut lines = vec![
        "[metadata]".to_owned(),
        "name=Foundations Student Cube".to_owned(),
        "[Main]".to_owned(),
        "1 Healer's Hawk|FDN".to_owned(),
        "1 [FDN:730] Hinterland Sanctifier".to_owned(),
    ];
    for i in 0..178 {
        lines.push(format!("1 Sample Card {i}|FDN|1"));
    }
    lines.push("[Maybeboard]".to_owned());
    lines.push("1 Skipped Card|FDN".to_owned());

    let parsed = parse_cubecobra_list(&lines.join("\n")).unwrap();
    assert_eq!(parsed.card_names.len(), 180);
    assert_eq!(parsed.card_names[0], "Healer's Hawk");
    assert_eq!(parsed.card_names[1], "Hinterland Sanctifier");
    assert!(!parsed.card_names.iter().any(|n| n == "Skipped Card"));
}
