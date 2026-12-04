//! Strictly-typed, fail-closed `v2::ir -> spellwake_engine::program::Program` lowering layer.
//!
//! Translates compiled `spellwake_oracle_compiler::v2` ASTs directly into native Spellwake
//! Universal Rules Toolbox programs without string parsing, regex, or raw `oracle_text`
//! inspection outside `card_meta.rs` printed frame fields.

pub(crate) mod atoms;
pub(crate) mod card;
pub(crate) mod card_meta;
pub(crate) mod condition;
pub(crate) mod cost;
pub(crate) mod ctx;
pub(crate) mod effect;
pub(crate) mod error;
pub(crate) mod filter;
pub(crate) mod keywords;
pub(crate) mod mutation;
pub(crate) mod replacement;
pub(crate) mod static_ability;
pub(crate) mod token;
pub(crate) mod trigger;
pub(crate) mod value;
pub(crate) mod zone_op;

pub use card::{
    compile_v2, compile_v2_modal_dfc, compile_v2_planeswalker, compile_v2_transforming,
    compile_v2_with_inventory, compile_v2_with_reason,
};
pub use error::{LowerResult, LoweringError};

#[cfg(test)]
mod tests {
    use std::cmp::Reverse;
    use std::collections::BTreeMap;

    use spellwake_content::{CatalogFace, InventoryCard};
    use spellwake_contracts::creature_types::CreatureTypeVocabulary;
    use spellwake_engine::{
        attachment::AttachmentKind,
        characteristics::KeywordAbility,
        program::{Program, ProgramKind},
    };
    use spellwake_oracle_compiler::{
        CardInput, FaceInput,
        v2::{compile_card_v2, ir as v2},
    };

    use super::*;
    use crate::v2_lowering::{
        ctx::{LowerCtx, cached_oracle_vocab},
        static_ability::lower_static_into_program,
    };

    fn test_vocab() -> CreatureTypeVocabulary {
        let mut members = vec![
            "Beast".to_string(),
            "Druid".to_string(),
            "Elf".to_string(),
            "Goblin".to_string(),
            "Human".to_string(),
            "Phyrexian".to_string(),
            "Germ".to_string(),
            "Soldier".to_string(),
            "Spirit".to_string(),
            "Warrior".to_string(),
            "Zombie".to_string(),
        ];
        members.sort();
        CreatureTypeVocabulary::new("v2-lowering-test-vocab".to_string(), [0u8; 32], members)
            .expect("test vocab")
    }

    fn test_card(
        name: &str,
        type_line: &str,
        mana_cost: Option<&str>,
        pt: Option<(&str, &str)>,
        oracle_text: &str,
    ) -> InventoryCard {
        InventoryCard {
            scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
            oracle_id: Some("00000000-0000-0000-0000-000000000001".to_string()),
            name: name.to_string(),
            layout: "normal".to_string(),
            faces: vec![CatalogFace {
                name: name.to_string(),
                type_line: Some(type_line.to_string()),
                oracle_text: Some(oracle_text.to_string()),
                mana_cost: mana_cost.map(str::to_string),
                power: pt.map(|(p, _)| p.to_string()),
                toughness: pt.map(|(_, t)| t.to_string()),
            }],
            legalities: BTreeMap::new(),
            eligible_formats: Vec::new(),
            required_by_base_formats: true,
            program_evidence: "v2-unit-test",
        }
    }

    #[test]
    fn lowers_lightning_bolt() {
        let vocab = test_vocab();
        let card = test_card(
            "Lightning Bolt",
            "Instant",
            Some("{R}"),
            None,
            "Lightning Bolt deals 3 damage to any target.",
        );
        let program = compile_v2_with_reason(&card, &vocab).expect("Lightning Bolt");
        assert!(matches!(program.kind, ProgramKind::Spell(_)));
        assert!(program.validate(&vocab).is_ok());
    }

    #[test]
    fn lowers_elvish_visionary() {
        let vocab = test_vocab();
        let card = test_card(
            "Elvish Visionary",
            "Creature \u{2014} Elf",
            Some("{1}{G}"),
            Some(("1", "1")),
            "When Elvish Visionary enters, draw a card.",
        );
        let program = compile_v2_with_reason(&card, &vocab).expect("Elvish Visionary");
        assert!(matches!(program.kind, ProgramKind::Permanent(_)));
        assert_eq!(program.triggered.len(), 1);
        assert!(program.validate(&vocab).is_ok());
    }

    #[test]
    fn lowers_llanowar_elves_as_pure_mana_ability() {
        let vocab = test_vocab();
        let card = test_card(
            "Llanowar Elves",
            "Creature \u{2014} Elf Druid",
            Some("{G}"),
            Some(("1", "1")),
            "{T}: Add {G}.",
        );
        let program = compile_v2_with_reason(&card, &vocab).expect("Llanowar Elves");
        assert_eq!(program.mana.len(), 1);
        assert!(program.activated.is_empty());
        assert!(program.validate(&vocab).is_ok());
    }

    #[test]
    fn lowers_counterspell() {
        let vocab = test_vocab();
        let card = test_card(
            "Counterspell",
            "Instant",
            Some("{U}{U}"),
            None,
            "Counter target spell.",
        );
        let program = compile_v2_with_reason(&card, &vocab).expect("Counterspell");
        assert!(matches!(program.kind, ProgramKind::Spell(_)));
        assert!(program.validate(&vocab).is_ok());
    }

    #[test]
    fn lowers_wrath_of_god() {
        let vocab = test_vocab();
        let card = test_card(
            "Wrath of God",
            "Sorcery",
            Some("{2}{W}{W}"),
            None,
            "Destroy all creatures. They can't be regenerated.",
        );
        let program = compile_v2_with_reason(&card, &vocab).expect("Wrath of God");
        assert!(matches!(program.kind, ProgramKind::Spell(_)));
        assert!(program.validate(&vocab).is_ok());
    }

    #[test]
    fn lowers_swords_to_plowshares() {
        let vocab = test_vocab();
        let card = test_card(
            "Swords to Plowshares",
            "Instant",
            Some("{W}"),
            None,
            "Exile target creature. Its controller gains life equal to its power.",
        );
        let program = compile_v2_with_reason(&card, &vocab).expect("Swords to Plowshares");
        assert!(matches!(program.kind, ProgramKind::Spell(_)));
        assert!(program.validate(&vocab).is_ok());
    }

    #[test]
    fn lowers_custom_cards_keywords_aura_equipment_and_mana_rock() {
        let vocab = test_vocab();

        // Keyword creature
        let angel = test_card(
            "Serra Vanguard",
            "Creature \u{2014} Human Soldier",
            Some("{2}{W}{W}"),
            Some(("3", "3")),
            "Flying, vigilance, lifelink",
        );
        let p = compile_v2_with_reason(&angel, &vocab).expect("keyword creature");
        assert!(p.printed_keywords.contains(&KeywordAbility::Flying));
        assert!(p.printed_keywords.contains(&KeywordAbility::Vigilance));
        assert!(p.printed_keywords.contains(&KeywordAbility::Lifelink));

        // Mana rock
        let rock = test_card(
            "Emerald Relic",
            "Artifact",
            Some("{2}"),
            None,
            "{T}: Add {G}.",
        );
        let p = compile_v2_with_reason(&rock, &vocab).expect("mana rock");
        assert_eq!(p.mana.len(), 1);

        // Aura with Enchant creature
        let aura = test_card(
            "Radiant Mantle",
            "Enchantment \u{2014} Aura",
            Some("{1}{W}"),
            None,
            "Enchant creature\nEnchanted creature gets +2/+2 and has flying.",
        );
        let p = compile_v2_with_reason(&aura, &vocab).expect("aura");
        assert!(matches!(
            p.permanent().and_then(|d| d.attachment),
            Some(AttachmentKind::Aura(_))
        ));

        // Equipment with Equip {2}
        let sword = test_card(
            "Soldier's Blade",
            "Artifact \u{2014} Equipment",
            Some("{1}"),
            None,
            "Equipped creature gets +2/+0.\nEquip {2}",
        );
        let p = compile_v2_with_reason(&sword, &vocab).expect("equipment");
        assert_eq!(p.activated.len(), 1);
        assert!(matches!(
            p.permanent().and_then(|d| d.attachment),
            Some(AttachmentKind::Equipment)
        ));
    }

    #[test]
    fn fails_closed_on_cost_reduction_rule_and_unparsed_prose() {
        let vocab = test_vocab();

        // Direct IR check: CostReductionRule must fail closed instead of silently no-oping.
        let mut prog = Program::artifact(None, Vec::new());
        let mut ctx = LowerCtx::new(&vocab, "Test Reducer", "Test Reducer");
        let err = lower_static_into_program(
            &v2::StaticAbility::GlobalFlag(v2::StaticFlagKind::CostReductionRule),
            &mut prog,
            &mut ctx,
        )
        .expect_err("CostReductionRule must fail closed");
        assert!(matches!(err, LoweringError::Unsupported(_)));

        // Unparseable oracle text must fail closed with ParseIncomplete.
        let bad = test_card(
            "Nonsense Card",
            "Creature \u{2014} Human",
            Some("{1}{U}"),
            Some(("2", "2")),
            "Flying\nFlibbertigibbet the multiverse twice.",
        );
        assert_eq!(
            compile_v2_with_reason(&bad, &vocab),
            Err(LoweringError::ParseIncomplete)
        );
    }

    #[test]
    fn c3_unbound_anaphora_fails_closed() {
        let vocab = test_vocab();
        let destroy_that = test_card(
            "Dangling Anaphora Creature",
            "Sorcery",
            Some("{1}{B}"),
            None,
            "Destroy that creature.",
        );
        let err = compile_v2_with_reason(&destroy_that, &vocab)
            .expect_err("unbound 'that creature' must fail closed");
        assert_eq!(err.reason_code(), "v2:subject:unbound-anaphora");

        let exile_that = test_card(
            "Dangling Anaphora Permanent",
            "Sorcery",
            Some("{1}{W}"),
            None,
            "Exile that permanent.",
        );
        let err2 = compile_v2_with_reason(&exile_that, &vocab)
            .expect_err("unbound 'that permanent' must fail closed");
        assert_eq!(err2.reason_code(), "v2:subject:unbound-anaphora");
    }

    #[test]
    fn c3_unbound_object_controller_and_owner_fail_closed() {
        let vocab = test_vocab();
        let unbound_ctrl = test_card(
            "Dangling Controller",
            "Sorcery",
            Some("{B}"),
            None,
            "Its controller loses 2 life.",
        );
        let err = compile_v2_with_reason(&unbound_ctrl, &vocab)
            .expect_err("unbound 'its controller' must fail closed");
        assert_eq!(err.reason_code(), "v2:player:unbound-object-controller");

        // Even when a non-targeted ZoneOp populates `last_moved_binding`, `lower_resolving_player`
        // cannot express an arbitrary binding id and must fail closed instead of falling back to
        // `ResolvingPlayer::Controller` or `ResolvingPlayer::SourceOwner`.
        let mut ctx = LowerCtx::new(&vocab, "Unbound ResolvingPlayer", "Unbound ResolvingPlayer");
        ctx.last_moved_binding = Some(ctx.alloc_binding().expect("alloc binding"));
        let mut acc = crate::v2_lowering::ctx::BodyAcc::new();
        let err_rp_ctrl = crate::v2_lowering::atoms::lower_resolving_player(
            v2::PlayerRef::ItsController,
            &mut acc,
            &ctx,
        )
        .expect_err(
            "lower_resolving_player(ItsController) with only last_moved_binding must fail closed",
        );
        assert_eq!(
            err_rp_ctrl.reason_code(),
            "v2:player:unbound-object-controller"
        );

        let err_rp_owner = crate::v2_lowering::atoms::lower_resolving_player(
            v2::PlayerRef::ItsOwner,
            &mut acc,
            &ctx,
        )
        .expect_err(
            "lower_resolving_player(ItsOwner) with only last_moved_binding must fail closed",
        );
        assert_eq!(err_rp_owner.reason_code(), "v2:player:unbound-object-owner");

        let unbound_owner = test_card(
            "Dangling Owner",
            "Sorcery",
            Some("{W}"),
            None,
            "Its owner gains 3 life.",
        );
        let err_owner = compile_v2_with_reason(&unbound_owner, &vocab)
            .expect_err("unbound 'its owner' must fail closed");
        assert_eq!(err_owner.reason_code(), "v2:player:unbound-object-owner");
    }

    #[test]
    fn c3_zone_op_permissive_subject_wildcards_fail_closed() {
        let vocab = test_vocab();
        let mut ctx = LowerCtx::new(&vocab, "ZoneOp Guard Test", "ZoneOp Guard Test");
        let mut acc = crate::v2_lowering::ctx::BodyAcc::new();

        let creature_filter = v2::ObjectFilter {
            all_types: spellwake_oracle_compiler::ast::CardTypeMask::CREATURE,
            ..v2::ObjectFilter::default()
        };
        let counted_creatures = v2::SubjectRef::Counted {
            filter: Box::new(creature_filter),
            count: v2::CountSpec {
                count: v2::ValueExpr::Const(2),
                up_to: false,
                any_number: false,
            },
        };
        let one = v2::CountSpec {
            count: v2::ValueExpr::Const(1),
            up_to: false,
            any_number: false,
        };
        let mods = v2::EntryModifiers::default();

        // Discard: unexpected subject fails closed.
        let err_discard = crate::v2_lowering::zone_op::lower_zone_op(
            v2::PlayerRef::You,
            &v2::ZoneOpKind::Discard {
                hand: false,
                random: false,
            },
            &v2::SubjectRef::AnyTarget,
            &[],
            None,
            &mods,
            None,
            Some(&one),
            &mut acc,
            &mut ctx,
        )
        .expect_err("discard with unexpected AnyTarget subject must fail closed");
        assert_eq!(err_discard.reason_code(), "v2:discard-unsupported-subject");

        // Draw: filtered Counted subject and unexpected SelfObject fail closed.
        let err_draw_filtered = crate::v2_lowering::zone_op::lower_zone_op(
            v2::PlayerRef::You,
            &v2::ZoneOpKind::Draw,
            &counted_creatures,
            &[],
            None,
            &mods,
            None,
            None,
            &mut acc,
            &mut ctx,
        )
        .expect_err("draw with filtered Counted subject must fail closed");
        assert_eq!(
            err_draw_filtered.reason_code(),
            "v2:draw-unsupported-subject"
        );

        let err_draw_self = crate::v2_lowering::zone_op::lower_zone_op(
            v2::PlayerRef::You,
            &v2::ZoneOpKind::Draw,
            &v2::SubjectRef::SelfObject,
            &[],
            None,
            &mods,
            None,
            None,
            &mut acc,
            &mut ctx,
        )
        .expect_err("draw with SelfObject subject must fail closed");
        assert_eq!(err_draw_self.reason_code(), "v2:draw-unsupported-subject");

        // Mill: unexpected SelfObject fails closed.
        let err_mill = crate::v2_lowering::zone_op::lower_zone_op(
            v2::PlayerRef::You,
            &v2::ZoneOpKind::Mill,
            &v2::SubjectRef::SelfObject,
            &[],
            None,
            &mods,
            None,
            None,
            &mut acc,
            &mut ctx,
        )
        .expect_err("mill with SelfObject subject must fail closed");
        assert_eq!(err_mill.reason_code(), "v2:mill-unsupported-subject");

        // LookTop: filtered Counted subject fails closed.
        let err_look = crate::v2_lowering::zone_op::lower_zone_op(
            v2::PlayerRef::You,
            &v2::ZoneOpKind::LookTop { reveal: false },
            &counted_creatures,
            &[],
            None,
            &mods,
            None,
            None,
            &mut acc,
            &mut ctx,
        )
        .expect_err("look_top with filtered Counted subject must fail closed");
        assert_eq!(err_look.reason_code(), "v2:look-top-unsupported-subject");

        // ExileUntilReveal: unexpected SelfObject fails closed.
        let err_exile_until = crate::v2_lowering::zone_op::lower_zone_op(
            v2::PlayerRef::You,
            &v2::ZoneOpKind::ExileUntilReveal {
                filter: Box::new(v2::ObjectFilter {
                    all_types: spellwake_oracle_compiler::ast::CardTypeMask::LAND,
                    ..v2::ObjectFilter::default()
                }),
            },
            &v2::SubjectRef::SelfObject,
            &[],
            None,
            &mods,
            None,
            None,
            &mut acc,
            &mut ctx,
        )
        .expect_err("exile_until_reveal with SelfObject subject must fail closed");
        assert_eq!(
            err_exile_until.reason_code(),
            "v2:exile-until-reveal-unsupported-subject"
        );
    }

    #[test]
    fn c3_custom_card_report_surfaces_v2_reason_and_cost_reuses_counter_lookup() {
        let vocab = test_vocab();
        let input = crate::custom_card::CustomCardCompileInput {
            layout: "normal".to_string(),
            rarity: "uncommon".to_string(),
            faces: vec![crate::custom_card::CustomCardFaceRules {
                name: "Unbound Diagnostic Spell".to_string(),
                mana_cost: Some("{1}{B}".to_string()),
                type_line: "Sorcery".to_string(),
                oracle_text: "Destroy that creature.".to_string(),
                power: None,
                toughness: None,
                loyalty: None,
                defense: None,
                color_indicator: None,
            }],
        };
        let compiled_custom = crate::custom_card::compile_custom_card(&input, &vocab);
        assert!(
            compiled_custom.program.is_none(),
            "unbound anaphora spell must not compile"
        );
        let report = &compiled_custom.report;
        assert!(!report.stage2_playable);
        let stage2_diag = report
            .diagnostics
            .iter()
            .find(|d| d.stage == crate::custom_card::DiagnosticStage::Stage2)
            .expect("expected a Stage2 diagnostic");
        assert_ne!(stage2_diag.code, "outside-ordinary-creature-type");
        assert!(
            stage2_diag.code.starts_with("v2:"),
            "expected v2:* blocker reason, got {:?}",
            stage2_diag.code
        );
        assert_eq!(stage2_diag.code, "v2:subject:unbound-anaphora");

        // Cost lowering now delegates to atoms::lower_counter_kind (supports shield/stun/etc.).
        let shield_cost_card = test_card(
            "Shield Conduit",
            "Artifact",
            Some("{2}"),
            None,
            "{T}, Remove a shield counter from Shield Conduit: Draw a card.",
        );
        let compiled = compile_v2_with_reason(&shield_cost_card, &vocab)
            .expect("shield counter removal cost should lower via atoms::lower_counter_kind");
        assert!(compiled.validate(&vocab).is_ok());
    }

    #[test]
    fn gate4_b1_b2_b3_b4_fail_closed_and_semantics_guards() {
        use spellwake_engine::{
            program::Instruction,
            toolbox::{ObjectQuery, QueryZone},
        };
        use spellwake_oracle_compiler::{ast, v2::ir as v2};

        let vocab = test_vocab();

        // B1: TokenSpec::CopyOf(SelfObject) inside a SpellCast trigger creates a token copy of Self,
        // never a StackOp copying the triggering spell.
        let b1_card = test_card(
            "Spell Clone Trigger",
            "Creature \u{2014} Human",
            Some("{2}{U}"),
            Some(("2", "2")),
            "Whenever you cast an instant or sorcery spell, create a token that's a copy of this creature.",
        );
        let b1_prog = compile_v2_with_reason(&b1_card, &vocab).expect("B1 token copy should lower");
        assert!(b1_prog.validate(&vocab).is_ok());
        assert!(
            !b1_prog.triggered[0]
                .body
                .instructions
                .iter()
                .any(|ins| matches!(ins, Instruction::StackOp(_))),
            "B1: TokenSpec::CopyOf(SelfObject) must NOT lower to Instruction::StackOp"
        );
        assert!(
            b1_prog.triggered[0]
                .body
                .instructions
                .iter()
                .any(|ins| matches!(ins, Instruction::MutateObject(_))),
            "B1: TokenSpec::CopyOf(SelfObject) must emit a token-copy MutateObject"
        );

        // B1b: Effect::CopyObject(SelfObject) inside a permanent's SpellCast trigger must NOT map
        // to StackCopyTarget::TriggeringSpell.
        let mut ctx_b1 = LowerCtx::new(&vocab, "Perm", "Perm");
        ctx_b1.in_trigger = true;
        ctx_b1.trigger_is_spell_cast = true;
        let mut acc_b1 = crate::v2_lowering::ctx::BodyAcc::new();
        crate::v2_lowering::token::lower_copy_object(
            v2::PlayerRef::You,
            &v2::SubjectRef::SelfObject,
            &v2::ValueExpr::Const(1),
            &v2::EntryModifiers::default(),
            &[],
            &mut acc_b1,
            &mut ctx_b1,
        )
        .expect("token copy of self in trigger");
        assert!(
            !acc_b1
                .instructions
                .iter()
                .any(|ins| matches!(ins, Instruction::StackOp(_))),
            "B1: CopyObject(SelfObject) on a permanent trigger must NOT emit StackOp(TriggeringSpell)"
        );

        // B2: Second distinct TargetObject embedded in ValueExpr must trigger multiple-distinct-targets,
        // never silently alias to Target #1.
        let mut ctx_b2 = LowerCtx::new(&vocab, "Two Target Stat", "Two Target Stat");
        let mut acc_b2 = crate::v2_lowering::ctx::BodyAcc::new();
        let creature_target = v2::SubjectRef::TargetObject {
            filter: Box::new(v2::ObjectFilter {
                any_types: ast::CardTypeMask::CREATURE,
                ..v2::ObjectFilter::default()
            }),
            count: v2::TargetCount::Exact(1),
            another: false,
        };
        let artifact_target = v2::SubjectRef::TargetObject {
            filter: Box::new(v2::ObjectFilter {
                any_types: ast::CardTypeMask::ARTIFACT,
                ..v2::ObjectFilter::default()
            }),
            count: v2::TargetCount::Exact(1),
            another: false,
        };
        let (bt1, tc1) =
            crate::v2_lowering::atoms::lower_subject_to_target(&creature_target, &mut ctx_b2)
                .unwrap();
        acc_b2.register_target(bt1, tc1).unwrap();
        let val_with_second_target = v2::ValueExpr::ObjectStat {
            subject: Box::new(artifact_target),
            stat: ast::StatKind::ManaValue,
        };
        let b2_err = crate::v2_lowering::effect::register_value_expr_player_targets(
            &val_with_second_target,
            &mut acc_b2,
            &mut ctx_b2,
        )
        .expect_err("B2: distinct TargetObject inside ValueExpr must not silently alias target #1");
        assert_eq!(b2_err.reason_code(), "v2:multiple-distinct-targets");

        // B3a: AttachedTo(Anaphora(It)) without self_antecedent/target/trigger, or with
        // last_moved_binding set, must fail closed.
        let mut ctx_b3 = LowerCtx::new(&vocab, "Attach Guard", "Attach Guard");
        let attached_it = v2::ObjectFilter {
            any_types: ast::CardTypeMask::ENCHANTMENT,
            predicates: vec![v2::FilterPredicate::AttachedTo(Box::new(
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
            ))],
            ..v2::ObjectFilter::default()
        };
        assert_eq!(
            crate::v2_lowering::filter::lower_object_filter(&attached_it, &mut ctx_b3)
                .expect_err("B3a: unbound AttachedTo(It) must fail closed")
                .reason_code(),
            "v2:filter:pred:attached-to"
        );
        ctx_b3.self_antecedent = true;
        ctx_b3.last_moved_binding = Some(ctx_b3.alloc_binding().unwrap());
        let attached_last_moved =
            crate::v2_lowering::filter::lower_object_filter(&attached_it, &mut ctx_b3).expect(
                "B3a: AttachedTo(It) with last_moved_binding lowers via ATTACHED_TO_LAST_MOVED",
            );
        assert!(matches!(
            attached_last_moved,
            spellwake_engine::program::ObjectFilter::Clause(c)
                if c.flags.contains(spellwake_engine::program::ObjectFilterFlags::ATTACHED_TO_LAST_MOVED)
        ));

        // B3b: SharesPropertyWith(CreatureType, EquippedCreature) in trigger must bind to HOST
        // (never TriggerSubject), while unsupported SharesPropertyWith(Color, EquippedCreature) fails closed.
        let mut ctx_b3b = LowerCtx::new(&vocab, "Share Guard", "Share Guard");
        ctx_b3b.in_trigger = true;
        let shares_equipped = v2::ObjectFilter {
            any_types: ast::CardTypeMask::CREATURE,
            predicates: vec![v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::CreatureType,
                reference: Box::new(v2::SubjectRef::Anaphora(v2::AnaphoraRef::EquippedCreature)),
                negated: false,
            }],
            ..v2::ObjectFilter::default()
        };
        let lowered_equipped =
            crate::v2_lowering::filter::lower_object_filter(&shares_equipped, &mut ctx_b3b).expect(
                "B3b: SharesPropertyWith(CreatureType, EquippedCreature) should lower to HOST flag",
            );
        let eq_flags = match lowered_equipped {
            spellwake_engine::program::ObjectFilter::Clause(c) => c.flags,
            _ => panic!("expected single clause"),
        };
        assert!(eq_flags.contains(
            spellwake_engine::program::ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_HOST
        ));
        assert!(!eq_flags.contains(
            spellwake_engine::program::ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_TRIGGER
        ));
        let shares_equipped_color = v2::ObjectFilter {
            any_types: ast::CardTypeMask::CREATURE,
            predicates: vec![v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::Color,
                reference: Box::new(v2::SubjectRef::Anaphora(v2::AnaphoraRef::EquippedCreature)),
                negated: false,
            }],
            ..v2::ObjectFilter::default()
        };
        assert_eq!(
            crate::v2_lowering::filter::lower_object_filter(&shares_equipped_color, &mut ctx_b3b)
                .expect_err("B3b: SharesPropertyWith(Color, EquippedCreature) must fail closed")
                .reason_code(),
            "v2:filter:pred:shares-property-ref"
        );

        // B4: Delayed step trigger on an exiled target tags with QueryZone::Exile (not Battlefield),
        // and inner TargetObject takes precedence over outer delayed_tag_key.
        let b4_card = test_card(
            "Blink Test",
            "Instant",
            Some("{W}"),
            None,
            "Exile target creature. Return that card to the battlefield under its owner's control at the beginning of the next end step.",
        );
        let b4_prog = compile_v2_with_reason(&b4_card, &vocab).expect("B4 blink should compile");
        assert!(b4_prog.validate(&vocab).is_ok());
        let spell_body = match &b4_prog.kind {
            spellwake_engine::program::ProgramKind::Spell(spell) => &spell.body,
            _ => panic!("expected spell program"),
        };
        let delayed_body = spell_body
            .instructions
            .iter()
            .find_map(|ins| match ins {
                Instruction::ScheduleDelayedStepTrigger { body, .. } => Some(body),
                _ => None,
            })
            .expect("expected delayed step trigger");
        let has_exile_tag_query = delayed_body.instructions.iter().any(|ins| {
            matches!(
                ins,
                Instruction::ZoneOp(spec)
                    if matches!(
                        spec.source,
                        ObjectQuery::Tagged {
                            zone: Some(QueryZone::Exile),
                            ..
                        }
                    )
            )
        });
        assert!(
            has_exile_tag_query,
            "B4: delayed return of exiled card must query ObjectQuery::Tagged with QueryZone::Exile"
        );

        let mut ctx_b4 = LowerCtx::new(&vocab, "Inner Precedence", "Inner Precedence");
        ctx_b4.delayed_tag_key = Some((
            spellwake_engine::toolbox::TagKey::Label("v2:delayed:1".to_string()),
            Some(QueryZone::Battlefield),
        ));
        let mut acc_b4 = crate::v2_lowering::ctx::BodyAcc::new();
        acc_b4
            .register_target(
                spellwake_engine::program::BodyTarget::SINGLE_PERMANENT,
                v2::TargetCount::Exact(1),
            )
            .unwrap();
        let inner_q = crate::v2_lowering::atoms::lower_subject_to_query(
            &v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
            &mut acc_b4,
            &mut ctx_b4,
        )
        .unwrap();
        assert_eq!(
            inner_q,
            ObjectQuery::Targets,
            "B4: inner target must take precedence over outer delayed_tag_key"
        );
    }

    #[test]
    fn gate4_b5_b6_b7_b8_m2_m5_fail_closed_guards() {
        use spellwake_oracle_compiler::{ast, v2::ir as v2};

        let vocab = test_vocab();

        // B5: Split search with count=3 or inverted (Hand, Battlefield tapped) must NOT fuse.
        let basic_land_filter = v2::ObjectFilter {
            any_types: ast::CardTypeMask::LAND,
            required_supertypes: ast::SupertypeMask::BASIC,
            any_card: true,
            ..v2::ObjectFilter::default()
        };
        let inverted_split_effects = vec![
            v2::Effect::ZoneOp {
                actor: v2::PlayerRef::You,
                op: v2::ZoneOpKind::SearchLibrary {
                    reveal: true,
                    shuffle: false,
                    exact: false,
                },
                subject: v2::SubjectRef::Group(Box::new(basic_land_filter.clone())),
                from: vec![v2::ZoneRef {
                    zone: v2::ZoneKind::Library,
                    owner: v2::ZoneOwner::You,
                }],
                to: None,
                modifiers: v2::EntryModifiers::default(),
                except: None,
                count: Some(v2::CountSpec {
                    count: v2::ValueExpr::Const(2),
                    up_to: true,
                    any_number: false,
                }),
            },
            v2::Effect::ZoneOp {
                actor: v2::PlayerRef::You,
                op: v2::ZoneOpKind::Move,
                subject: v2::SubjectRef::OneOfThem(v2::ValueExpr::Const(1)),
                from: vec![],
                to: Some(v2::ZoneDest {
                    zone: v2::ZoneKind::Hand,
                    owner: v2::ZoneOwner::You,
                    library_position: None,
                    library_order: None,
                    under_control: None,
                }),
                modifiers: v2::EntryModifiers::default(),
                except: None,
                count: None,
            },
            v2::Effect::ZoneOp {
                actor: v2::PlayerRef::You,
                op: v2::ZoneOpKind::Move,
                subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::OtherPile),
                from: vec![],
                to: Some(v2::ZoneDest {
                    zone: v2::ZoneKind::Battlefield,
                    owner: v2::ZoneOwner::You,
                    library_position: None,
                    library_order: None,
                    under_control: None,
                }),
                modifiers: v2::EntryModifiers {
                    tapped: true,
                    ..v2::EntryModifiers::default()
                },
                except: None,
                count: None,
            },
            v2::Effect::ZoneOp {
                actor: v2::PlayerRef::You,
                op: v2::ZoneOpKind::Shuffle,
                subject: v2::SubjectRef::Player(v2::PlayerRef::You),
                from: vec![],
                to: None,
                modifiers: v2::EntryModifiers::default(),
                except: None,
                count: None,
            },
        ];
        let mut ctx_b5 = LowerCtx::new(&vocab, "Inverted Split", "Inverted Split");
        let b5_body =
            crate::v2_lowering::effect::lower_effect_body(&inverted_split_effects, &mut ctx_b5)
                .expect("B5: inverted split search lowers via BindOnly without mis-fusing");
        assert!(
            matches!(
                b5_body.instructions.first(),
                Some(spellwake_engine::program::Instruction::SearchLibrary { filter })
                    if filter.destination == spellwake_engine::program::SearchDestination::BindOnly
                        && !filter.shuffle
            ),
            "B5: inverted (Hand, Battlefield tapped) split search must NOT fuse into SplitBattlefieldTappedAndHand, got {:?}",
            b5_body.instructions
        );

        // B6: exile_if_dies fusion must NOT strip extra ObjectFilter qualifiers (e.g. color).
        let b6_effects = vec![
            v2::Effect::DealDamage {
                source: v2::SubjectRef::SelfObject,
                target: v2::SubjectRef::AnyTarget,
                amount: v2::ValueExpr::Const(2),
                divided_by: None,
            },
            v2::Effect::ApplyReplacement {
                replacement: Box::new(v2::Replacement::EventInstead {
                    event: v2::TriggerEvent::Dies {
                        subject: v2::SubjectRef::Group(Box::new(v2::ObjectFilter {
                            any_types: ast::CardTypeMask::CREATURE,
                            any_colors: ast::ColorMask::GREEN,
                            predicates: vec![v2::FilterPredicate::AffectedByPriorAction(
                                v2::PriorActionKind::DealtDamageThisWay,
                            )],
                            ..v2::ObjectFilter::default()
                        })),
                    },
                    instead: vec![v2::Effect::ZoneOp {
                        actor: v2::PlayerRef::You,
                        op: v2::ZoneOpKind::Exile {
                            face_down: false,
                            counters: None,
                        },
                        subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                        from: vec![],
                        to: None,
                        modifiers: v2::EntryModifiers::default(),
                        except: None,
                        count: None,
                    }],
                }),
                duration: v2::Duration::UntilEndOfTurn,
            },
        ];
        let mut ctx_b6 = LowerCtx::new(&vocab, "Colored Exile", "Colored Exile");
        let b6_body = crate::v2_lowering::effect::lower_effect_body(&b6_effects, &mut ctx_b6)
            .expect("B6: falls through to qualified temporary replacement without fusing");
        let fused_deal_damage = b6_body.instructions.iter().any(|ins| {
            matches!(
                ins,
                spellwake_engine::program::Instruction::DealDamage(spec) if spec.exile_if_dies
            )
        });
        assert!(
            !fused_deal_damage,
            "B6: qualified Dies(green creature dealt damage) => Exile must NOT fuse into unconditional exile_if_dies"
        );
        // And when Exile carries an unsupported modifier (`except`), neither fusion nor fallback succeeds.
        let mut b6_except_effects = b6_effects;
        if let v2::Effect::ApplyReplacement { replacement, .. } = &mut b6_except_effects[1]
            && let v2::Replacement::EventInstead { instead, .. } = replacement.as_mut()
            && let v2::Effect::ZoneOp { except, .. } = &mut instead[0]
        {
            *except = Some(Box::new(v2::SubjectRef::SelfObject));
        }
        let mut ctx_b6_except = LowerCtx::new(&vocab, "Except Exile", "Except Exile");
        assert!(
            crate::v2_lowering::effect::lower_effect_body(&b6_except_effects, &mut ctx_b6_except)
                .is_err(),
            "B6: Exile with non-empty `except` must NOT fuse and must fail closed"
        );

        // B7: KeepColorAcrossSteps(RED) on Green mana or with non-EOT duration must fail closed.
        let b7_color_mismatch = vec![
            v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation: v2::PlayerMutation::AddMana(v2::ManaSpec::Exact(v2::ManaCost {
                    symbols: vec![v2::ManaSymbol::Green],
                })),
                duration: v2::Duration::Instant,
            },
            v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation: v2::PlayerMutation::ManaRule(v2::ManaRuleKind::KeepColorAcrossSteps(
                    ast::ColorMask::RED,
                )),
                duration: v2::Duration::UntilEndOfTurn,
            },
        ];
        let mut ctx_b7 = LowerCtx::new(&vocab, "Mana Rule Guard", "Mana Rule Guard");
        let b7_mismatch_body =
            crate::v2_lowering::effect::lower_effect_body(&b7_color_mismatch, &mut ctx_b7).expect(
                "B7: unfused AddMana(Green) + standalone RetainManaMask(RED) lowers cleanly",
            );
        assert_eq!(
            b7_mismatch_body.instructions.len(),
            2,
            "B7: KeepColorAcrossSteps(RED) must NOT fuse onto Green mana (must remain 2 separate instructions)"
        );
        assert!(
            !matches!(
                &b7_mismatch_body.instructions[0],
                spellwake_engine::program::Instruction::MutatePlayer(spec)
                    if matches!(
                        &spec.op,
                        spellwake_engine::toolbox::PlayerMutation::AddMana(
                            spellwake_engine::program::EffectManaYield::RetainedUntilCleanup(_)
                        )
                    )
            ),
            "B7: Green mana must NOT be marked RetainedUntilCleanup by KeepColorAcrossSteps(RED)"
        );
        let b7_bad_duration = vec![
            v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation: v2::PlayerMutation::AddMana(v2::ManaSpec::Exact(v2::ManaCost {
                    symbols: vec![v2::ManaSymbol::Red],
                })),
                duration: v2::Duration::Instant,
            },
            v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation: v2::PlayerMutation::ManaRule(v2::ManaRuleKind::KeepColorAcrossSteps(
                    ast::ColorMask::RED,
                )),
                duration: v2::Duration::UntilYourNextTurn,
            },
        ];
        let b7_dur_body =
            crate::v2_lowering::effect::lower_effect_body(&b7_bad_duration, &mut ctx_b7).expect(
                "B7: unfused AddMana(Red) + RetainManaMask(RED, UntilYourNextTurn) lowers cleanly",
            );
        assert_eq!(
            b7_dur_body.instructions.len(),
            2,
            "B7: KeepColorAcrossSteps with UntilYourNextTurn must NOT fuse into RetainedUntilCleanup"
        );

        // B8a: CopyException::HasThisAbility with a printed keyword must fail closed.
        let b8a_card = test_card(
            "Flying Mimic",
            "Creature \u{2014} Human",
            Some("{2}{U}"),
            Some(("1", "1")),
            "Flying\n{U}: This creature becomes a copy of target creature, except it has this ability.",
        );
        let prog = compile_v2_with_reason(&b8a_card, &vocab).expect(
            "B8a: HasThisAbility on a creature with Flying now lowers via keep_resolving_ability",
        );
        let has_keep_resolving =
            prog.activated.iter().any(|a| {
                a.body.instructions.iter().any(|ins| matches!(
                ins,
                spellwake_engine::program::Instruction::ApplyContinuous(spec)
                if matches!(
                    &spec.payload,
                    spellwake_engine::toolbox::ContinuousPayload::BecomeCopy { exceptions, .. }
                    if exceptions.keep_resolving_ability && !exceptions.keep_abilities
                )
            ))
            });
        assert!(
            has_keep_resolving,
            "B8a must set keep_resolving_ability without keep_abilities"
        );

        // B8b: AdditionalCombat { followed_by_main: false } lowers to AdditionalCombat with
        // followed_by_main: false (orthogonal TurnFlowOp flag, not a new PlayerMutation variant).
        let b8b_effects = vec![v2::Effect::MutatePlayer {
            player: v2::PlayerRef::You,
            mutation: v2::PlayerMutation::AdditionalCombat {
                followed_by_main: false,
            },
            duration: v2::Duration::Instant,
        }];
        let mut ctx_b8b = LowerCtx::new(&vocab, "No Main Combat", "No Main Combat");
        let b8b_body = crate::v2_lowering::effect::lower_effect_body(&b8b_effects, &mut ctx_b8b)
            .expect("B8b: AdditionalCombat without main phase lowers cleanly");
        assert!(
            matches!(
                b8b_body.instructions.as_slice(),
                [spellwake_engine::program::Instruction::MutatePlayer(spec)]
                    if matches!(
                        spec.op,
                        spellwake_engine::toolbox::PlayerMutation::TurnFlow(
                            spellwake_engine::toolbox::TurnFlowOp::AdditionalCombat {
                                followed_by_main: false,
                                ..
                            }
                        )
                    )
            ),
            "B8b: expected AdditionalCombat with followed_by_main: false, got {:?}",
            b8b_body.instructions
        );

        // M2: Permanent NextSpellModifier with non-empty filter.zones must fail closed.
        let mut m2_prog = spellwake_engine::program::Program::artifact(None, vec![]);
        let mut ctx_m2 = LowerCtx::new(&vocab, "Zoned First Spell", "Zoned First Spell");
        let m2_static = v2::StaticAbility::NextSpellModifier {
            filter: v2::ObjectFilter {
                any_types: ast::CardTypeMask::INSTANT,
                zones: vec![v2::ZoneRef {
                    zone: v2::ZoneKind::Graveyard,
                    owner: v2::ZoneOwner::You,
                }],
                ..v2::ObjectFilter::default()
            },
            effect: Box::new(v2::StaticAbility::CostModifier {
                subject: v2::ObjectFilter::default(),
                self_spell: false,
                delta: v2::ManaCost {
                    symbols: vec![v2::ManaSymbol::Generic(1)],
                },
                less: true,
                scale: None,
                min_mana: None,
                condition: None,
            }),
        };
        assert_eq!(
            crate::v2_lowering::static_ability::lower_static_into_program(
                &m2_static,
                &mut m2_prog,
                &mut ctx_m2,
            )
            .expect_err("M2: NextSpellModifier with non-empty zones must fail closed")
            .reason_code(),
            "v2:static-next-spell-modifier-permanent"
        );

        // M5: Overload on an `another: true` or non-Exact(1) target must fail closed.
        let m5_card = test_card(
            "Bad Overload",
            "Sorcery",
            Some("{1}{R}"),
            None,
            "Destroy up to two target artifacts.\nOverload {4}{R}",
        );
        assert_eq!(
            compile_v2_with_reason(&m5_card, &vocab)
                .expect_err("M5: Overload on UpTo(2) target must fail closed")
                .reason_code(),
            "v2:kw:overload"
        );
    }

    #[test]
    fn wave32_invalid_instruction_cards_lower_and_validate() {
        let vocab = test_vocab();

        // 1. Void: PromptDomain::Number without arbitrary 100-cap + ZoneSelection::All discard
        let void_card = test_card(
            "Void",
            "Sorcery",
            Some("{3}{B}{R}"),
            None,
            "Choose a number. Destroy all artifacts and creatures with mana value equal to that number. Then target player reveals their hand and discards all nonland cards with mana value equal to the number.",
        );
        let void_prog = compile_v2_with_reason(&void_card, &vocab).expect("Void");
        assert!(void_prog.validate(&vocab).is_ok());
        // Verify Void discards ALL matching cards (not Prompt 1..=1).
        if let spellwake_engine::program::ProgramKind::Spell(spell) = &void_prog.kind {
            assert!(spell.body.instructions.iter().any(|ins| matches!(
                ins,
                spellwake_engine::program::Instruction::ZoneOp(spec)
                    if matches!(
                        spec.destination,
                        spellwake_engine::toolbox::ZoneDest::Graveyard {
                            semantics: spellwake_engine::toolbox::GraveyardSemantics::Discard,
                            ..
                        }
                    ) && spec.selection == spellwake_engine::toolbox::ZoneSelection::All
            )));
        }

        // 2. Curse of Inertia: hoisted MultiTarget across modal tap/untap branches
        let curse = test_card(
            "Curse of Inertia",
            "Enchantment \u{2014} Aura Curse",
            Some("{2}{U}"),
            None,
            "Enchant player\nWhenever a player attacks enchanted player with one or more creatures, that attacking player may tap or untap target permanent of their choice.",
        );
        let curse_prog = compile_v2_with_reason(&curse, &vocab).expect("Curse of Inertia");
        assert!(curse_prog.validate(&vocab).is_ok());

        // 3. Adipose Offspring: Emerge sacrificed toughness + honest Alien token replacement
        let adipose = test_card(
            "Adipose Offspring",
            "Creature \u{2014} Elf",
            Some("{3}{W}"),
            Some(("2", "2")),
            "Emerge {5}{W}\nWhen this creature enters, create a 2/2 white Elf creature token. If this creature's emerge cost was paid, instead create X of those tokens, where X is the sacrificed creature's toughness.",
        );
        let adipose_prog = compile_v2_with_reason(&adipose, &vocab).expect("Adipose Offspring");
        assert!(adipose_prog.validate(&vocab).is_ok());
        // Verify Emerge branch creates Alien tokens (not copies of Adipose Offspring).
        assert!(
            adipose_prog.triggered[0]
                .body
                .instructions
                .iter()
                .filter(|ins| matches!(
                    ins,
                    spellwake_engine::program::Instruction::CreateTokens { .. }
                ))
                .count()
                == 2
        );

        // 4. Urabrask, Heretic Praetor: one-shot draw replacement with inline PlayPermission
        let urabrask = test_card(
            "Urabrask, Heretic Praetor",
            "Legendary Creature \u{2014} Phyrexian",
            Some("{3}{R}{R}"),
            Some(("4", "4")),
            "Haste\nAt the beginning of your upkeep, exile the top card of your library. You may play it this turn.\nAt the beginning of each opponent's upkeep, the next time they would draw a card this turn, instead they exile the top card of their library. They may play it this turn.",
        );
        let urabrask_prog = compile_v2_with_reason(&urabrask, &vocab).expect("Urabrask");
        assert!(urabrask_prog.validate(&vocab).is_ok());

        // 5. Campsite Cuisine: sacrifice any number of Foods -> BindResolutionX -> reflexive trigger
        let campsite = test_card(
            "Campsite Cuisine",
            "Enchantment",
            Some("{1}{G}"),
            None,
            "Whenever this enchantment or a legendary creature you control enters, create a Food token.\nWhenever you attack, you may sacrifice X Foods. When you do, up to X target attacking creatures each get +3/+3 and gain trample and indestructible until end of turn.",
        );
        let campsite_prog = compile_v2_with_reason(&campsite, &vocab).expect("Campsite Cuisine");
        assert!(campsite_prog.validate(&vocab).is_ok());

        // 6. Quarantine Field: ForEach isolation counter -> single dynamic MultiTarget slot
        let qf = test_card(
            "Quarantine Field",
            "Enchantment",
            Some("{X}{X}{W}{W}"),
            None,
            "This enchantment enters with X isolation counters on it.\nWhen this enchantment enters, for each isolation counter on it, exile up to one target nonland permanent an opponent controls until this enchantment leaves the battlefield.",
        );
        let qf_prog = compile_v2_with_reason(&qf, &vocab).expect("Quarantine Field");
        assert!(qf_prog.validate(&vocab).is_ok());
        assert!(matches!(
            &qf_prog.triggered[0].body.target,
            spellwake_engine::program::BodyTarget::MultiTarget(mt)
                if mt.slots.len() == 1
                    && matches!(mt.slots[0].max, spellwake_engine::program::TargetBound::Dynamic(_))
        ));

        // 7-10. Endeavor cycle: DieRollMode::ChooseOne + UNCHOSEN_DIE_ROLL
        for (name, cost, text) in [
            (
                "Wild Endeavor",
                "{4}{G}{G}",
                "Roll two d4 and choose one result. Create a number of 3/3 green Beast creature tokens equal to that result. Then search your library for a number of basic land cards equal to the other result, put them onto the battlefield tapped, then shuffle.",
            ),
            (
                "Valiant Endeavor",
                "{4}{W}{W}",
                "Roll two d6 and choose one result. Destroy each creature with power greater than or equal to that result. Then create a number of 2/2 white Soldier creature tokens with vigilance equal to the other result.",
            ),
            (
                "Arcane Endeavor",
                "{5}{U}{U}",
                "Roll two d8 and choose one result. Draw cards equal to that result. Then you may cast an instant or sorcery spell with mana value less than or equal to the other result from your hand without paying its mana cost.",
            ),
            (
                "Reckless Endeavor",
                "{5}{R}{R}",
                "Roll two d12 and choose one result. Reckless Endeavor deals damage equal to that result to each creature. Then create a number of Treasure tokens equal to the other result.",
            ),
        ] {
            let card = test_card(name, "Sorcery", Some(cost), None, text);
            let prog = compile_v2_with_reason(&card, &vocab)
                .unwrap_or_else(|e| panic!("{name} failed: {e:?}"));
            assert!(prog.validate(&vocab).is_ok(), "{name} failed validate");
        }

        // 11. Oko emblem with chosen creature type
        let oko_emblem_spell = test_card(
            "Oko Emblem Test",
            "Sorcery",
            Some("{2}{G}"),
            None,
            "Choose a creature type. You get an emblem with \"Creatures you control of the chosen type get +3/+3 and have vigilance and hexproof.\"",
        );
        let oko_prog = compile_v2_with_reason(&oko_emblem_spell, &vocab).expect("Oko emblem");
        assert!(oko_prog.validate(&vocab).is_ok());
    }

    #[test]
    fn wave33_multiple_distinct_targets_cards_lower_and_validate() {
        let mut members = vec![
            "Angel".to_string(),
            "Beast".to_string(),
            "Dwarf".to_string(),
            "Elemental".to_string(),
            "Elf".to_string(),
            "Fish".to_string(),
            "Goblin".to_string(),
            "Human".to_string(),
            "Noble".to_string(),
            "Soldier".to_string(),
            "Warrior".to_string(),
        ];
        members.sort();
        let vocab = CreatureTypeVocabulary::new(
            "v2-lowering-w33-test-vocab".to_string(),
            [0u8; 32],
            members,
        )
        .expect("w33 vocab");

        // 1. Fight with Fire: kicker widens target creature (5 dmg) to divided 10 dmg among any number of targets
        let fwf = test_card(
            "Fight with Fire",
            "Sorcery",
            Some("{2}{R}"),
            None,
            "Kicker {5}{R}\nFight with Fire deals 5 damage to target creature. If this spell was kicked, it deals 10 damage divided as you choose among any number of targets instead.",
        );
        let fwf_prog = compile_v2_with_reason(&fwf, &vocab).expect("Fight with Fire");
        assert!(fwf_prog.validate(&vocab).is_ok());

        // 2. Into the Flood Maw: gift widens target creature an opponent controls to target nonland permanent an opponent controls
        let flood_maw = test_card(
            "Into the Flood Maw",
            "Instant",
            Some("{U}"),
            None,
            "Gift a tapped Fish\nReturn target creature an opponent controls to its owner's hand. If the gift was promised, instead return target nonland permanent an opponent controls to its owner's hand.",
        );
        let flood_maw_prog =
            compile_v2_with_reason(&flood_maw, &vocab).expect("Into the Flood Maw");
        assert!(flood_maw_prog.validate(&vocab).is_ok());

        // 3. Long River's Pull: gift widens target creature spell to target spell
        let pull = test_card(
            "Long River's Pull",
            "Instant",
            Some("{U}{U}"),
            None,
            "Gift a card\nCounter target creature spell. If the gift was promised, instead counter target spell.",
        );
        let pull_prog = compile_v2_with_reason(&pull, &vocab).expect("Long River's Pull");
        assert!(pull_prog.validate(&vocab).is_ok());

        // 4. Cruel Alliance: teamwork widens target creature MV<=3 to any creature + gain 3 life
        let cruel = test_card(
            "Cruel Alliance",
            "Sorcery",
            Some("{1}{B}"),
            None,
            "Teamwork 2\nExile target creature with mana value 3 or less. If this spell was cast using teamwork, instead exile target creature and you gain 3 life.",
        );
        let cruel_prog = compile_v2_with_reason(&cruel, &vocab).expect("Cruel Alliance");
        assert!(cruel_prog.validate(&vocab).is_ok());

        // 5. Too Evil to Stay Dead: teamwork widens gy creature MV<=4 to any gy creature + shared return to battlefield
        let too_evil = test_card(
            "Too Evil to Stay Dead",
            "Sorcery",
            Some("{3}{B}"),
            None,
            "Teamwork 4\nChoose target creature card in your graveyard with mana value 4 or less. If this spell was cast using teamwork, instead choose target creature card in your graveyard. Return the chosen card to the battlefield.",
        );
        let too_evil_prog =
            compile_v2_with_reason(&too_evil, &vocab).expect("Too Evil to Stay Dead");
        assert!(too_evil_prog.validate(&vocab).is_ok());

        // 6. Magma Opus: divided 4 damage among any number of targets + tap two target permanents + token + draw 2
        let opus = test_card(
            "Magma Opus",
            "Instant",
            Some("{6}{U}{R}"),
            None,
            "Magma Opus deals 4 damage divided as you choose among any number of targets. Tap two target permanents. Create a 4/4 blue and red Elemental creature token. Draw two cards.\n{U/R}{U/R}, Discard this card: Create a Treasure token.",
        );
        let opus_prog = compile_v2_with_reason(&opus, &vocab).expect("Magma Opus");
        assert!(opus_prog.validate(&vocab).is_ok());

        // 7. Razia, Boros Archangel: two-target RedirectNext with distinct filters (creature you control -> another creature)
        let razia = test_card(
            "Razia, Boros Archangel",
            "Legendary Creature \u{2014} Angel",
            Some("{4}{R}{R}{W}{W}"),
            Some(("6", "3")),
            "Flying, vigilance, haste\n{T}: The next 3 damage that would be dealt to target creature you control this turn is dealt to another target creature instead.",
        );
        let razia_prog = compile_v2_with_reason(&razia, &vocab).expect("Razia, Boros Archangel");
        assert!(razia_prog.validate(&vocab).is_ok());

        // 8-9. Kor Dirge / Kor Chant: two-target RedirectAll with distinct filters
        let kor_dirge = test_card(
            "Kor Dirge",
            "Instant",
            Some("{2}{B}"),
            None,
            "All damage that would be dealt this turn to target creature you control by a source of your choice is dealt to another target creature instead.",
        );
        let kor_dirge_prog = compile_v2_with_reason(&kor_dirge, &vocab).expect("Kor Dirge");
        assert!(kor_dirge_prog.validate(&vocab).is_ok());

        // 9. Kor Chant: identical two-target RedirectAll with distinct filters
        let kor_chant = test_card(
            "Kor Chant",
            "Instant",
            Some("{2}{W}"),
            None,
            "All damage that would be dealt this turn to target creature you control by a source of your choice is dealt to another target creature instead.",
        );
        let kor_chant_prog = compile_v2_with_reason(&kor_chant, &vocab).expect("Kor Chant");
        assert!(kor_chant_prog.validate(&vocab).is_ok());
    }

    #[test]
    fn wave34_unbound_anaphora_cards_lower_and_validate() {
        let mut members = vec![
            "Assassin".to_string(),
            "Cleric".to_string(),
            "Eldrazi".to_string(),
            "Human".to_string(),
            "Kor".to_string(),
            "Rogue".to_string(),
        ];
        members.sort();
        let vocab = CreatureTypeVocabulary::new(
            "v2-lowering-w34-test-vocab".to_string(),
            [0u8; 32],
            members,
        )
        .expect("w34 vocab");

        let cases = [
            (
                "Plague Boiler",
                "Artifact",
                Some("{3}"),
                None,
                "At the beginning of your upkeep, put a plague counter on this artifact.\n{1}{B}{G}: Put a plague counter on this artifact or remove a plague counter from it.\nWhen this artifact has three or more plague counters on it, sacrifice it. If you do, destroy all nonland permanents.",
            ),
            (
                "Lavabrink Floodgates",
                "Artifact",
                Some("{3}{R}"),
                None,
                "{T}: Add {R}{R}.\nAt the beginning of each player's upkeep, that player may put a doom counter on this artifact or remove a doom counter from it. Then if it has three or more doom counters on it, sacrifice this artifact. When you do, it deals 6 damage to each creature.",
            ),
            (
                "Nature's Blessing",
                "Enchantment",
                Some("{2}{G}{W}"),
                None,
                "{G}{W}, Discard a card: Put a +1/+1 counter on target creature or that creature gains banding, first strike, or trample.",
            ),
            (
                "Coax from the Blind Eternities",
                "Sorcery",
                Some("{2}{U}"),
                None,
                "You may reveal an Eldrazi card you own from outside the game or choose a face-up Eldrazi card you own in exile. Put that card into your hand.",
            ),
            (
                "Enlightened Confidant",
                "Creature \u{2014} Kor Cleric",
                Some("{1}{W}"),
                Some(("2", "2")),
                "Lifelink\nAt the beginning of your end step, if you gained life this turn, surveil 1. If you put a card with mana value less than or equal to the amount of life you gained this turn into your graveyard this way, put that card into your hand.",
            ),
            (
                "Terrific Team-Up",
                "Instant",
                Some("{3}{G}"),
                None,
                "This spell costs {2} less to cast if you control a permanent with mana value 4 or greater.\nOne or two target creatures you control each get +1/+0 until end of turn. They each deal damage equal to their power to target creature an opponent controls.",
            ),
            (
                "Tandem Takedown",
                "Instant",
                Some("{1}{G}{G}"),
                None,
                "Up to two target creatures you control each get +1/+0 until end of turn. They each deal damage equal to their power to another target creature, planeswalker, or battle.",
            ),
            (
                "Tempt with Reflections",
                "Sorcery",
                Some("{3}{U}"),
                None,
                "Tempting offer \u{2014} Choose target creature you control. Create a token that's a copy of that creature. Each opponent may create a token that's a copy of that creature. For each opponent who does, create a token that's a copy of that creature.",
            ),
            (
                "Teferi's Reproach",
                "Instant",
                Some("{2}{W}"),
                None,
                "Choose target opponent. Until that player's next turn, they gain protection from everything and their life total can't change. All nonland permanents they control phase out.\nExile Teferi's Reproach.",
            ),
            (
                "Ravenloft Adventurer",
                "Creature \u{2014} Human Rogue Assassin",
                Some("{3}{B}"),
                Some(("3", "4")),
                "When this creature enters, you take the initiative.\nIf a creature an opponent controls would die, instead exile it and put a hit counter on it.\nWhenever this creature attacks, if you've completed a dungeon, defending player loses 1 life for each card they own in exile with a hit counter on it.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, ty, cost, pt, oracle) in cases {
            let card = test_card(name, ty, cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Wave 34 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_c_wave1_anaphora_bindings_and_validator_alignment() {
        let mut members = vec![
            "Advisor".to_string(),
            "Angel".to_string(),
            "Avatar".to_string(),
            "Beast".to_string(),
            "Bird".to_string(),
            "Cleric".to_string(),
            "Construct".to_string(),
            "Demon".to_string(),
            "Dragon".to_string(),
            "Efreet".to_string(),
            "Elf".to_string(),
            "Hero".to_string(),
            "Human".to_string(),
            "Insect".to_string(),
            "Mount".to_string(),
            "Ninja".to_string(),
            "Noble".to_string(),
            "Pirate".to_string(),
            "Rogue".to_string(),
            "Shaman".to_string(),
            "Slith".to_string(),
            "Soldier".to_string(),
            "Sphinx".to_string(),
            "Vehicle".to_string(),
            "Warrior".to_string(),
            "Wizard".to_string(),
            "Zombie".to_string(),
        ];
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("lane-c-w1-test-vocab".to_string(), [0u8; 32], members)
                .expect("lane c w1 vocab");

        let cases = [
            // Exiled targets and suspended groups
            (
                "Pull from Eternity",
                "Instant",
                Some("{W}"),
                None,
                "Put target face-up exiled card into its owner's graveyard.",
            ),
            (
                "Riftsweeper",
                "Creature \u{2014} Elf Shaman",
                Some("{1}{G}"),
                Some(("2", "2")),
                "When this creature enters, choose target face-up exiled card. Its owner shuffles it into their library.",
            ),
            (
                "Runic Repetition",
                "Sorcery",
                Some("{2}{U}"),
                None,
                "Return target exiled card with flashback you own to your hand.",
            ),
            (
                "Dust of Moments",
                "Instant",
                Some("{2}{W}"),
                None,
                "Choose one \u{2014}\n\u{2022} Remove two time counters from each permanent and each suspended card.\n\u{2022} Put two time counters on each permanent with a time counter on it and each suspended card.",
            ),
            // Pile split + ChoosePile / OnePile BindingEnv
            (
                "Sphinx of Clear Skies",
                "Creature \u{2014} Sphinx",
                Some("{3}{U}{U}"),
                Some(("5", "5")),
                "Flying, ward {2}\nDomain \u{2014} Whenever this creature deals combat damage to a player, reveal the top X cards of your library, where X is the number of basic land types among lands you control. An opponent separates those cards into two piles. Put one pile into your hand and the other into your graveyard.",
            ),
            (
                "Atris, Oracle of Half-Truths",
                "Legendary Creature \u{2014} Human Advisor",
                Some("{2}{U}{B}"),
                Some(("3", "2")),
                "Menace\nWhen Atris enters, target opponent looks at the top three cards of your library and separates them into a face-down pile and a face-up pile. Put one pile into your hand and the other into your graveyard.",
            ),
            (
                "Fortune's Favor",
                "Instant",
                Some("{3}{U}"),
                None,
                "Target opponent looks at the top four cards of your library and separates them into a face-down pile and a face-up pile. Put one pile into your hand and the other into your graveyard.",
            ),
            (
                "Boneyard Parley",
                "Sorcery",
                Some("{5}{B}{B}"),
                None,
                "Exile up to five target creature cards from graveyards. An opponent separates those cards into two piles. Put all cards from the pile of your choice onto the battlefield under your control and the rest into their owners' graveyards.",
            ),
            (
                "Death or Glory",
                "Sorcery",
                Some("{4}{W}"),
                None,
                "Separate all creature cards in your graveyard into two piles. Exile the pile of an opponent's choice and return the other to the battlefield.",
            ),
            (
                "Sauron's Ransom",
                "Instant",
                Some("{1}{U}{B}"),
                None,
                "Choose an opponent. They look at the top four cards of your library and separate them into a face-down pile and a face-up pile. Put one pile into your hand and the other into your graveyard. The Ring tempts you.",
            ),
            // Per-player scoped graveyard & battlefield target loops
            (
                "Afterlife from the Loam",
                "Sorcery",
                Some("{5}{B}{B}{B}"),
                None,
                "Delve\nFor each player, choose up to one target creature card in that player's graveyard. Put those cards onto the battlefield under your control. They're Zombies in addition to their other types.",
            ),
            (
                "Sepulchral Primordial",
                "Creature \u{2014} Avatar",
                Some("{5}{B}{B}"),
                Some(("5", "4")),
                "Intimidate\nWhen this creature enters, for each opponent, you may put up to one target creature card from that player's graveyard onto the battlefield under your control.",
            ),
            (
                "Diluvian Primordial",
                "Creature \u{2014} Avatar",
                Some("{5}{U}{U}"),
                Some(("5", "5")),
                "Flying\nWhen this creature enters, for each opponent, you may cast up to one target instant or sorcery card from that player's graveyard without paying its mana cost. If a spell cast this way would be put into a graveyard, exile it instead.",
            ),
            (
                "Mass Mutiny",
                "Sorcery",
                Some("{3}{R}{R}"),
                None,
                "For each opponent, gain control of up to one target creature that player controls until end of turn. Untap those creatures. They gain haste until end of turn.",
            ),
            (
                "Mega Flare",
                "Sorcery",
                Some("{3}{R}{R}"),
                None,
                "Kicker {3}{R}{R}\nIf this spell was kicked, create a 6/6 red Dragon creature token with flying.\nFor each opponent, choose up to one target creature that player controls. Mega Flare deals damage equal to the greatest power among creatures you control to each of the chosen creatures.",
            ),
            (
                "Kitesail Larcenist",
                "Creature \u{2014} Human Pirate",
                Some("{2}{U}"),
                Some(("2", "3")),
                "Flying, ward {1}\nWhen this creature enters, for each player, choose up to one other target artifact or creature that player controls. For as long as this creature remains on the battlefield, the chosen permanents become Treasure artifacts with \"{T}, Sacrifice this artifact: Add one mana of any color\" and lose all other abilities.",
            ),
            // ReplacePrevious target propagation & SourceOwner player binding
            (
                "Sorcerer's Wand",
                "Artifact \u{2014} Equipment",
                Some("{1}"),
                None,
                "Equipped creature has \"{T}: This creature deals 1 damage to target player or planeswalker. If this creature is a Wizard, it deals 2 damage instead.\"\nEquip {3}",
            ),
            (
                "Scepter of Empires",
                "Artifact",
                Some("{3}"),
                None,
                "{T}: This artifact deals 1 damage to target player or planeswalker. It deals 3 damage instead if you control artifacts named Crown of Empires and Throne of Empires.",
            ),
            (
                "Pendant of Prosperity",
                "Artifact",
                Some("{3}"),
                None,
                "This artifact enters under the control of an opponent of your choice.\n{2}, {T}: Draw a card, then you may put a land card from your hand onto the battlefield. This artifact's owner draws a card, then that player may put a land card from their hand onto the battlefield.",
            ),
            // TriggerZone::Exile for suspended/exiled self-triggers
            (
                "Curse of the Cabal",
                "Sorcery",
                Some("{9}{B}"),
                None,
                "Target player sacrifices half the permanents they control of their choice, rounded down.\nSuspend 2\u{2014}{2}{B}{B}\nAt the beginning of each player's upkeep, if this card is suspended, that player may sacrifice a permanent of their choice. If the player does, put two time counters on this card.",
            ),
            (
                "All Hallow's Eve",
                "Sorcery",
                Some("{2}{B}{B}"),
                None,
                "Exile All Hallow's Eve with two scream counters on it.\nAt the beginning of your upkeep, if this card is exiled with a scream counter on it, remove a scream counter from it. If there are no more scream counters on it, put it into your graveyard and each player returns all creature cards from their graveyard to the battlefield.",
            ),
            // Validator alignment (PhantomTarget, OperandFamily, MultiTarget)
            (
                "Ram Through",
                "Instant",
                Some("{1}{G}"),
                None,
                "Target creature you control deals damage equal to its power to target creature you don't control. If the creature you control has trample, excess damage is dealt to that creature's controller instead.",
            ),
            (
                "Superior Numbers",
                "Sorcery",
                Some("{G}{G}"),
                None,
                "Superior Numbers deals damage to target creature equal to the number of creatures you control in excess of the number of creatures target opponent controls.",
            ),
            (
                "Consumed by Greed",
                "Instant",
                Some("{1}{B}{B}"),
                None,
                "Gift a card\nTarget opponent sacrifices a creature with the greatest power among creatures they control. If the gift was promised, return target creature card from your graveyard to your hand.",
            ),
            (
                "Reap",
                "Instant",
                Some("{1}{G}"),
                None,
                "Return up to X target cards from your graveyard to your hand, where X is the number of black permanents target opponent controls as you cast this spell.",
            ),
            (
                "Etched Slith",
                "Artifact Creature \u{2014} Slith",
                Some("{1}{B}"),
                Some(("1", "1")),
                "Menace\nWhenever this creature deals combat damage to a player, put a +1/+1 counter on it. When you do, you may remove a counter from another target permanent or opponent.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, ty, cost, pt, oracle) in cases {
            let card = test_card(name, ty, cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 1 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_b_wave_b1_temp_static_and_granted_cards_lower_and_validate() {
        let vocab = CreatureTypeVocabulary::new(
            "test-v1".into(),
            [0u8; 32],
            vec![
                "Advisor", "Angel", "Doctor", "Dragon", "Elf", "Fungus", "Human", "Kor", "Lord",
                "Mount", "Pilot", "Rogue", "Soldier", "Time", "Wall", "Warrior", "Wizard",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        )
        .unwrap();
        type CardCase<'a> = (
            &'a str,
            &'a str,
            Option<&'a str>,
            Option<(&'a str, &'a str)>,
            &'a str,
        );
        let cases: &[CardCase<'_>] = &[
            (
                "Everybody Lives!",
                "Instant",
                Some("{1}{W}"),
                None,
                "All creatures gain hexproof and indestructible until end of turn. Players gain hexproof until end of turn. Players can't lose life this turn and players can't lose the game or win the game this turn.",
            ),
            (
                "Courageous Resolve",
                "Instant",
                Some("{2}{W}"),
                None,
                "Up to one target creature you control gains protection from each of your opponents until end of turn. Draw a card.\nFateful hour \u{2014} If you have 5 or less life, you can't lose life this turn, you can't lose the game this turn, and your opponents can't win the game this turn.",
            ),
            (
                "Revel in Silence",
                "Instant",
                Some("{W}{W}"),
                None,
                "Your opponents can't cast spells or activate planeswalkers' loyalty abilities this turn.\nExile Revel in Silence.",
            ),
            (
                "Angel's Grace",
                "Instant",
                Some("{W}"),
                None,
                "Split second\nYou can't lose the game this turn and your opponents can't win the game this turn. Until end of turn, damage that would reduce your life total to less than 1 reduces it to 1 instead.",
            ),
            (
                "Jared Carthalion, True Heir",
                "Legendary Creature \u{2014} Human Warrior",
                Some("{R}{G}{W}"),
                Some(("3", "3")),
                "When Jared Carthalion enters, target opponent becomes the monarch. You can't become the monarch this turn.\nIf damage would be dealt to Jared Carthalion while you're the monarch, prevent that damage and put that many +1/+1 counters on it.",
            ),
            (
                "Stromgald Spy",
                "Creature \u{2014} Human Rogue",
                Some("{3}{B}"),
                Some(("2", "4")),
                "Whenever this creature attacks and isn't blocked, you may have defending player play with their hand revealed for as long as this creature remains on the battlefield. If you do, this creature assigns no combat damage this turn.",
            ),
            (
                "Mindbender Spores",
                "Creature \u{2014} Fungus Wall",
                Some("{2}{G}"),
                Some(("0", "1")),
                "Defender\nFlying\nWhenever this creature blocks a creature, put four fungus counters on that creature. The creature gains \"This creature doesn't untap during your untap step if it has a fungus counter on it\" and \"At the beginning of your upkeep, remove a fungus counter from this creature.\"",
            ),
            (
                "Cloudspire Coordinator",
                "Creature \u{2014} Human Pilot",
                Some("{R}{W}"),
                Some(("3", "1")),
                "When this creature enters, scry 2.\n{T}: Create X 1/1 colorless Pilot creature tokens, where X is the number of Mounts and/or Vehicles that entered the battlefield under your control this turn. The tokens have \"This token saddles Mounts and crews Vehicles as though its power were 2 greater.\"",
            ),
            (
                "The Irencrag",
                "Legendary Artifact",
                Some("{2}"),
                None,
                "{T}: Add {C}.\nWhenever a legendary creature you control enters, you may have The Irencrag become a legendary Equipment artifact named Everflame, Heroes' Legacy. If you do, it gains equip {3} and \"Equipped creature gets +3/+3\" and loses all other abilities.",
            ),
            (
                "Nahiri, the Lithomancer",
                "Legendary Planeswalker \u{2014} Nahiri",
                Some("{3}{W}{W}"),
                None,
                "+2: Create a 1/1 white Kor Soldier creature token. You may attach an Equipment you control to it.\n\u{2212}2: You may put an Equipment card from your hand or graveyard onto the battlefield.\n\u{2212}10: Create a colorless Equipment artifact token named Stoneforged Blade. It has indestructible, \"Equipped creature gets +5/+5 and has double strike,\" and equip {0}.\nNahiri, the Lithomancer can be your commander.",
            ),
            (
                "Jon Irenicus, Shattered One",
                "Legendary Creature \u{2014} Elf Wizard",
                Some("{2}{U}{B}"),
                Some(("3", "3")),
                "At the beginning of your end step, target opponent gains control of up to one target creature you control. Put two +1/+1 counters on it and tap it. It's goaded for the rest of the game and it gains \"This creature can't be sacrificed.\"\nWhenever a creature you own but don't control attacks, you draw a card.",
            ),
            (
                "Druid Class",
                "Enchantment \u{2014} Class",
                Some("{1}{G}"),
                None,
                "Landfall \u{2014} Whenever a land you control enters, you gain 1 life.\n{2}{G}: Level 2\nYou may play an additional land on each of your turns.\n{4}{G}: Level 3\nWhen this Class becomes level 3, target land you control becomes a creature with haste and \"This creature's power and toughness are each equal to the number of lands you control.\" It's still a land.",
            ),
            (
                "The Eighth Doctor",
                "Legendary Creature \u{2014} Time Lord Doctor",
                Some("{2}{G}{U}"),
                Some(("3", "3")),
                "When The Eighth Doctor enters, mill three cards.\nOnce during each of your turns, you may play a historic land or cast a historic permanent spell from your graveyard. If you do, it gains \"If this permanent would leave the battlefield, exile it instead of putting it anywhere else.\"",
            ),
            (
                "Master Chef",
                "Legendary Enchantment \u{2014} Background",
                Some("{2}{G}"),
                None,
                "Commander creatures you own have \"This creature enters with an additional +1/+1 counter on it\" and \"Other creatures you control enter with an additional +1/+1 counter on them.\"",
            ),
            (
                "Bewitching Leechcraft",
                "Enchantment \u{2014} Aura",
                Some("{1}{U}"),
                None,
                "Enchant creature\nWhen this Aura enters, tap enchanted creature.\nEnchanted creature has \"If this creature would untap during your untap step, remove a +1/+1 counter from it instead. If you do, untap it.\"",
            ),
            (
                "Serra the Benevolent",
                "Legendary Planeswalker \u{2014} Serra",
                Some("{2}{W}{W}"),
                None,
                "+2: Creatures you control with flying get +1/+1 until end of turn.\n\u{2212}3: Create a 4/4 white Angel creature token with flying and vigilance.\n\u{2212}6: You get an emblem with \"If you control a creature, damage that would reduce your life total to less than 1 reduces it to 1 instead.\"",
            ),
            (
                "Gideon of the Trials",
                "Legendary Planeswalker \u{2014} Gideon",
                Some("{1}{W}{W}"),
                None,
                "+1: Until your next turn, prevent all damage target permanent would deal.\n0: Until end of turn, Gideon becomes a 4/4 Human Soldier creature with indestructible that's still a planeswalker. Prevent all damage that would be dealt to him this turn.\n0: You get an emblem with \"As long as you control a Gideon planeswalker, you can't lose the game and your opponents can't win the game.\"",
            ),
            (
                "Palace Jailer",
                "Creature \u{2014} Human Soldier",
                Some("{2}{W}{W}"),
                Some(("2", "2")),
                "When this creature enters, you become the monarch.\nWhen this creature enters, exile target creature an opponent controls until an opponent becomes the monarch.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, ty, cost, pt, oracle) in cases {
            if ty.contains("Planeswalker") {
                let input = crate::custom_card::CustomCardCompileInput {
                    layout: "normal".to_owned(),
                    rarity: "mythic".to_owned(),
                    faces: vec![crate::custom_card::CustomCardFaceRules {
                        name: (*name).to_owned(),
                        mana_cost: cost.map(str::to_owned),
                        type_line: (*ty).to_owned(),
                        oracle_text: (*oracle).to_owned(),
                        power: None,
                        toughness: None,
                        loyalty: Some("4".to_owned()),
                        defense: None,
                        color_indicator: None,
                    }],
                };
                let report = crate::custom_card::compile_custom_card(&input, &vocab);
                if report.program.is_none() {
                    failures.push(format!("{name}: custom err = {:?}", report.report));
                }
            } else {
                let card = test_card(name, ty, *cost, *pt, oracle);
                match compile_v2_with_reason(&card, &vocab) {
                    Ok(prog) => {
                        if let Err(err) = prog.validate(&vocab) {
                            failures.push(format!("{name}: validate err = {err:?}"));
                        }
                    }
                    Err(err) => {
                        failures.push(format!("{name}: lower err = {}", err.reason_code()));
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane B Wave B1 failures ({}/{}):\n{}",
            failures.len(),
            cases.len(),
            failures.join("\n")
        );
    }

    #[test]
    fn lane_b_wave2_generalized_replacements_lower_and_validate() {
        let mut members = vec![
            "Assassin".to_string(),
            "Bear".to_string(),
            "Dragon".to_string(),
            "Elemental".to_string(),
            "Elf".to_string(),
            "Hero".to_string(),
            "Human".to_string(),
            "Jellyfish".to_string(),
            "Ooze".to_string(),
            "Shaman".to_string(),
            "Shapeshifter".to_string(),
            "Spider".to_string(),
            "Wall".to_string(),
        ];
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("lane-b-w2-test-vocab".to_string(), [0u8; 32], members)
                .expect("lane b w2 vocab");

        let cases = [
            // EnterAsCopyWithRider
            (
                "Vesuva",
                "Land",
                None,
                None,
                "You may have this land enter tapped as a copy of any land on the battlefield.",
            ),
            (
                "Callidus Assassin",
                "Creature \u{2014} Shapeshifter Assassin",
                Some("{4}{U}{B}"),
                Some(("3", "3")),
                "Flash\nPolymorphine \u{2014} You may have this creature enter tapped as a copy of any creature on the battlefield, except it has \"When this creature enters, destroy up to one other target creature with the same name as this creature.\"",
            ),
            // ManaProductionReplacement
            (
                "Nyxbloom Ancient",
                "Enchantment Creature \u{2014} Elemental",
                Some("{4}{G}{G}{G}"),
                Some(("5", "5")),
                "Trample\nIf you tap a permanent for mana, it produces three times as much of that mana instead.",
            ),
            (
                "Mana Reflection",
                "Enchantment",
                Some("{4}{G}{G}"),
                None,
                "If you tap a permanent for mana, it produces twice as much of that mana instead.",
            ),
            (
                "Contamination",
                "Enchantment",
                Some("{2}{B}"),
                None,
                "At the beginning of your upkeep, sacrifice this enchantment unless you sacrifice a creature.\nIf a land is tapped for mana, it produces {B} instead of any other type and amount.",
            ),
            (
                "Infernal Darkness",
                "Enchantment",
                Some("{2}{B}{B}"),
                None,
                "Cumulative upkeep\u{2014}Pay {B} and 1 life.\nIf a land is tapped for mana, it produces {B} instead of any other type.",
            ),
            (
                "Ritual of Subdual",
                "Enchantment",
                Some("{4}{G}{G}"),
                None,
                "Cumulative upkeep {2}\nIf a land is tapped for mana, it produces colorless mana instead of any other type.",
            ),
            (
                "Damping Sphere Mana Only",
                "Artifact",
                Some("{2}"),
                None,
                "If a land is tapped for two or more mana, it produces {C} instead of any other type and amount.",
            ),
            (
                "Pale Moon",
                "Instant",
                Some("{1}{U}"),
                None,
                "Until end of turn, if a player taps a nonbasic land for mana, it produces colorless mana instead of any other type.",
            ),
            (
                "Deep Water",
                "Enchantment",
                Some("{U}{U}"),
                None,
                "{U}: Until end of turn, if you tap a land you control for mana, it produces {U} instead of any other type.",
            ),
            (
                "Pulse of Llanowar",
                "Enchantment",
                Some("{3}{G}"),
                None,
                "If a basic land you control is tapped for mana, it produces mana of a color of your choice instead of any other type.",
            ),
            (
                "Harvest Mage",
                "Creature \u{2014} Human",
                Some("{G}"),
                Some(("1", "1")),
                "{G}, {T}, Discard a card: Until end of turn, if you tap a land for mana, it produces one mana of a color of your choice instead of any other type and amount.",
            ),
            (
                "Reality Twist",
                "Enchantment",
                Some("{U}{U}{U}"),
                None,
                "Cumulative upkeep {1}{U}{U}\nIf tapped for mana, Plains produce {R}, Swamps produce {G}, Mountains produce {W}, and Forests produce {B} instead of any other type.",
            ),
            (
                "Naked Singularity",
                "Artifact",
                Some("{5}"),
                None,
                "Cumulative upkeep {3}\nIf tapped for mana, Plains produce {R}, Islands produce {G}, Swamps produce {W}, Mountains produce {U}, and Forests produce {B} instead of any other type.",
            ),
            (
                "False Dawn",
                "Sorcery",
                Some("{1}{W}"),
                None,
                "Until end of turn, spells and abilities you control that would add colored mana instead add that much white mana. Until end of turn, you may spend white mana as though it were mana of any color.\nDraw a card.",
            ),
            // Multi-choice AsEnters (entry_tap + as_enters_body)
            (
                "Volrath's Laboratory",
                "Artifact",
                Some("{5}"),
                None,
                "As this artifact enters, choose a color and a creature type.\n{5}, {T}: Create a 2/2 creature token of the chosen color and type.",
            ),
            (
                "Riptide Replicator",
                "Artifact",
                Some("{X}{4}"),
                None,
                "As this artifact enters, choose a color and a creature type.\nThis artifact enters with X charge counters on it.\n{4}, {T}: Create an X/X creature token of the chosen color and type, where X is the number of charge counters on this artifact.",
            ),
            (
                "Temple of the Dragon Queen",
                "Land",
                None,
                None,
                "As this land enters, you may reveal a Dragon card from your hand. This land enters tapped unless you revealed a Dragon card this way or you control a Dragon.\nAs this land enters, choose a color.\n{T}: Add one mana of the chosen color.",
            ),
            // BeginStep & Explore event replacements
            (
                "Fasting",
                "Enchantment",
                Some("{W}"),
                None,
                "At the beginning of your upkeep, put a hunger counter on this enchantment. Then destroy this enchantment if it has five or more hunger counters on it.\nIf you would begin your draw step, you may skip that step instead. If you do, you gain 2 life.\nWhen you draw a card, destroy this enchantment.",
            ),
            // Resolution-time OthersEnterWithCountersExpr
            (
                "Runadi, Behemoth Caller",
                "Legendary Creature \u{2014} Elf Shaman",
                Some("{2}{G}"),
                Some(("1", "3")),
                "Whenever you cast a creature spell with mana value 5 or greater, that creature enters with X additional +1/+1 counters on it, where X is its mana value minus 4.\nCreatures you control with three or more +1/+1 counters on them have haste.\n{T}: Add {G}.",
            ),
            (
                "Communal Brewing",
                "Enchantment",
                Some("{1}{G}"),
                None,
                "When this enchantment enters, any number of target opponents each draw a card. Put an ingredient counter on this enchantment, then put an ingredient counter on it for each card drawn this way.\nWhenever you cast a creature spell, that creature enters with X additional +1/+1 counters on it, where X is the number of ingredient counters on this enchantment.",
            ),
            (
                "Printlifter Ooze",
                "Creature \u{2014} Ooze",
                Some("{1}{G}"),
                Some(("2", "2")),
                "Deathtouch\nWhenever this creature or another creature you control is turned face up, create a 0/0 green Ooze creature token with trample. The token enters with X +1/+1 counters on it, where X is the number of other creatures you control.\nDisguise {3}{G}",
            ),
            (
                "Lich's Mirror",
                "Artifact",
                Some("{5}"),
                None,
                "If you would lose the game, instead shuffle your hand, your graveyard, and all permanents you own into your library, then draw seven cards and your life total becomes 20.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, ty, cost, pt, oracle) in cases {
            let card = test_card(name, ty, cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane B Wave 2 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_a_wave2_general_filter_and_selector_predicates_lower_and_validate() {
        let mut members = vec![
            "Angel".to_string(),
            "Artificer".to_string(),
            "Cleric".to_string(),
            "Demon".to_string(),
            "Dragon".to_string(),
            "Elf".to_string(),
            "Giant".to_string(),
            "Goblin".to_string(),
            "God".to_string(),
            "Human".to_string(),
            "Imp".to_string(),
            "Pirate".to_string(),
            "Rabbit".to_string(),
            "Scout".to_string(),
            "Shaman".to_string(),
            "Skeleton".to_string(),
            "Sphinx".to_string(),
            "Spirit".to_string(),
            "Vampire".to_string(),
            "Warrior".to_string(),
            "Wizard".to_string(),
        ];
        members.sort();
        members.dedup();
        let vocab =
            CreatureTypeVocabulary::new("lane-a-w2-test-vocab".to_string(), [0u8; 32], members)
                .expect("lane a w2 vocab");

        let cases = [
            // Unified PermanentSelector + ObjectFilter predicates
            (
                "Bothersome Quasit",
                "Creature \u{2014} Goblin",
                Some("{2}{R}"),
                Some(("3", "2")),
                "Menace\nGoaded creatures your opponents control can't block.\nWhenever you cast a noncreature spell, goad target creature an opponent controls.",
            ),
            (
                "Kid Loki",
                "Legendary Creature \u{2014} God Wizard",
                Some("{1}{U}"),
                Some(("1", "2")),
                "Each creature you control that you've put one or more +1/+1 counters on this turn has hexproof.\nWhenever you draw your second card each turn, put a +1/+1 counter on Kid Loki.",
            ),
            (
                "Halls of Mist",
                "Land",
                None,
                None,
                "Cumulative upkeep {1}\nCreatures that attacked during their controller's last turn can't attack.",
            ),
            (
                "Crown of Convergence",
                "Artifact",
                Some("{2}"),
                None,
                "Play with the top card of your library revealed.\nAs long as the top card of your library is a creature card, creatures you control that share a color with that card get +1/+1.\n{G}{W}: Put the top card of your library on the bottom of your library.",
            ),
            (
                "Oviya, Automech Artisan",
                "Legendary Creature \u{2014} Human Artificer",
                Some("{3}{G}"),
                Some(("1", "2")),
                "Each creature that's attacking one of your opponents has trample.\n{G}, {T}: You may put a creature or Vehicle card from your hand onto the battlefield. If you put an artifact onto the battlefield this way, put two +1/+1 counters on it.",
            ),
            (
                "Favor of the Mighty",
                "Kindred Enchantment \u{2014} Giant",
                Some("{1}{W}"),
                None,
                "Each creature with the greatest mana value has protection from each color.",
            ),
            // Multi-forbidden keywords & combined required+forbidden subtypes
            (
                "Path of Mettle",
                "Legendary Enchantment",
                Some("{R}{W}"),
                None,
                "When Path of Mettle enters, it deals 1 damage to each creature that doesn't have first strike, double strike, vigilance, or haste.",
            ),
            (
                "Clavileño, First of the Blessed",
                "Legendary Creature \u{2014} Vampire Cleric",
                Some("{1}{W}{B}"),
                Some(("2", "2")),
                "Whenever you attack, target attacking Vampire that isn't a Demon becomes a Demon in addition to its other types. It gains \"When this creature dies, draw a card and create a tapped 4/3 white and black Vampire Demon creature token with flying.\"",
            ),
            // Attachment legality, attacking same target, controller graveyard bound, crewed source, trigger-subject exclusion
            (
                "Aura Graft",
                "Instant",
                Some("{1}{U}"),
                None,
                "Gain control of target Aura that's attached to a permanent. Attach it to another permanent it can enchant.",
            ),
            (
                "Sovereigns of Lost Alara",
                "Creature \u{2014} Spirit",
                Some("{4}{W}{U}"),
                Some(("4", "5")),
                "Exalted\nWhenever a creature you control attacks alone, you may search your library for an Aura card that could enchant that creature, put it onto the battlefield attached to that creature, then shuffle.",
            ),
            (
                "Kitesail Skirmisher",
                "Creature \u{2014} Human Pirate",
                Some("{3}{U}"),
                Some(("3", "1")),
                "Flying\nWhenever this creature attacks, another target creature attacking the same player or planeswalker gains flying until end of turn.\nEncore {4}{U}",
            ),
            (
                "Legerdemain",
                "Sorcery",
                Some("{2}{U}{U}"),
                None,
                "Exchange control of target artifact or creature and another target permanent that shares one of those types with it.",
            ),
            (
                "Gauntlets of Chaos",
                "Artifact",
                Some("{5}"),
                None,
                "{5}, Sacrifice this artifact: Exchange control of target artifact, creature, or land you control and target permanent an opponent controls that shares one of those types with it. If those permanents are exchanged this way, destroy all Auras attached to them.",
            ),
            (
                "Lullmage's Domination",
                "Sorcery",
                Some("{X}{U}{U}{U}"),
                None,
                "This spell costs {3} less to cast if it targets a creature whose controller has eight or more cards in their graveyard.\nGain control of target creature with mana value X.",
            ),
            (
                "Pawpatch Recruit",
                "Creature \u{2014} Rabbit Warrior",
                Some("{G}"),
                Some(("2", "1")),
                "Offspring {2}\nTrample\nWhenever a creature you control becomes the target of a spell or ability an opponent controls, put a +1/+1 counter on target creature you control other than that creature.",
            ),
            (
                "Selvala, Heart of the Wilds",
                "Legendary Creature \u{2014} Elf Scout",
                Some("{1}{G}{G}"),
                Some(("2", "3")),
                "Whenever another creature enters, its controller may draw a card if its power is greater than each other creature's power.\n{G}, {T}: Add X mana in any combination of colors, where X is the greatest power among creatures you control.",
            ),
            (
                "Bounce Chamber",
                "Artifact \u{2014} Attraction",
                None,
                None,
                "Visit \u{2014} Return a creature you don't control with the lowest toughness among creatures you don't control to its owner's hand.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, ty, cost, pt, oracle) in cases {
            let card = test_card(name, ty, cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave 2 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_b_wave_b3_cost_modifiers_and_mana_rules_lower_and_validate() {
        let mut members = vec![
            "Advisor".to_string(),
            "Avatar".to_string(),
            "Cleric".to_string(),
            "Dragon".to_string(),
            "Goblin".to_string(),
            "Human".to_string(),
            "Phyrexian".to_string(),
            "Pirate".to_string(),
            "Rebel".to_string(),
            "Shaman".to_string(),
            "Shapeshifter".to_string(),
            "Sphinx".to_string(),
            "Warrior".to_string(),
            "Wizard".to_string(),
            "Wurm".to_string(),
        ];
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("lane-b-w3-test-vocab".to_string(), [0u8; 32], members)
                .expect("lane b w3 vocab");

        let cases = [
            // Static cost modifiers (controller, dynamic increase, max cap, Defiler cycle)
            (
                "Damping Sphere",
                "Artifact",
                Some("{2}"),
                None,
                "If a land is tapped for two or more mana, it produces {C} instead of any other type and amount.\nEach spell a player casts costs {1} more to cast for each other spell that player has cast this turn.",
            ),
            (
                "Curse of Silence",
                "Enchantment \u{2014} Aura Curse",
                Some("{W}"),
                None,
                "Enchant player\nAs this Aura enters, choose a card name.\nSpells with the chosen name enchanted player casts cost {2} more to cast.\nWhenever enchanted player casts a spell with the chosen name, you may sacrifice this Aura. If you do, draw a card.",
            ),
            (
                "Defiler of Vigor",
                "Creature \u{2014} Phyrexian Wurm",
                Some("{3}{G}{G}"),
                Some(("6", "6")),
                "Trample\nAs an additional cost to cast green permanent spells, you may pay 2 life. Those spells cost {G} less to cast if you paid life this way. This effect reduces only the amount of green mana you pay.\nWhenever you cast a green permanent spell, put a +1/+1 counter on each creature you control.",
            ),
            (
                "Defiler of Dreams",
                "Creature \u{2014} Phyrexian Sphinx",
                Some("{3}{U}{U}"),
                Some(("4", "3")),
                "Flying\nAs an additional cost to cast blue permanent spells, you may pay 2 life. Those spells cost {U} less to cast if you paid life this way. This effect reduces only the amount of blue mana you pay.\nWhenever you cast a blue permanent spell, draw a card.",
            ),
            (
                "Valiant Changeling",
                "Creature \u{2014} Shapeshifter",
                Some("{5}{W}{W}"),
                Some(("3", "3")),
                "This spell costs {1} less to cast for each creature type among creatures you control. This effect can't reduce the amount of mana this spell costs by more than {5}.\nChangeling\nDouble strike",
            ),
            // Temporary {X} cost modifiers
            (
                "Rowan, Scion of War",
                "Legendary Creature \u{2014} Human Wizard",
                Some("{1}{B}{R}"),
                Some(("4", "2")),
                "Menace\n{T}: Spells you cast this turn that are black and/or red cost {X} less to cast, where X is the amount of life you lost this turn. Activate only as a sorcery.",
            ),
            (
                "Will, Scion of Peace",
                "Legendary Creature \u{2014} Human Wizard",
                Some("{1}{W}{U}"),
                Some(("2", "4")),
                "Vigilance\n{T}: Spells you cast this turn that are white and/or blue cost {X} less to cast, where X is the amount of life you gained this turn. Activate only as a sorcery.",
            ),
            // Self-spell cost increases
            (
                "Dragon's Prey",
                "Instant",
                Some("{2}{B}"),
                None,
                "This spell costs {2} more to cast if it targets a Dragon.\nDestroy target creature.",
            ),
            (
                "Vanish into Eternity",
                "Instant",
                Some("{2}{W}"),
                None,
                "This spell costs {3} more to cast if it targets a creature.\nExile target nonland permanent.",
            ),
            // Self-ability & category-on-permanent activation cost modifiers
            (
                "Ghostfire Blade",
                "Artifact \u{2014} Equipment",
                Some("{1}"),
                None,
                "Equipped creature gets +2/+2.\nEquip {3}\nThis Equipment's equip ability costs {2} less to activate if it targets a colorless creature.",
            ),
            (
                "Plate Armor",
                "Artifact \u{2014} Equipment",
                Some("{2}{W}"),
                None,
                "Equipped creature gets +3/+3 and has ward {1}.\nEquip {3}. This ability costs {1} less to activate for each other Equipment you control.",
            ),
            (
                "Arm-Mounted Anchor",
                "Artifact \u{2014} Equipment",
                Some("{1}{B}"),
                None,
                "Equipped creature gets +2/+2 and has menace.\nWhenever equipped creature deals combat damage to a player, draw two cards. Then discard two cards unless you discard a Pirate card.\nEquip {2}. This ability costs {2} less to activate if you have one or fewer cards in hand.",
            ),
            (
                "Crown of Gondor",
                "Legendary Artifact \u{2014} Equipment",
                Some("{3}"),
                None,
                "Equipped creature gets +1/+1 for each creature you control.\nWhen a legendary creature you control enters, if there is no monarch, you become the monarch.\nEquip {4}. This ability costs {3} less to activate if you're the monarch.",
            ),
            (
                "Bladehold War-Whip",
                "Artifact \u{2014} Equipment",
                Some("{1}{R}{W}"),
                None,
                "For Mirrodin!\nEquip abilities you activate of other Equipment cost {1} less to activate.\nEquipped creature has double strike.\nEquip {3}{R}{W}",
            ),
            (
                "Boom Scholar",
                "Creature \u{2014} Goblin Advisor",
                Some("{1}{R}{G}"),
                Some(("3", "3")),
                "Exhaust abilities of other permanents you control cost {2} less to activate.\nExhaust \u{2014} {4}{R}{G}: Creatures and Vehicles you control gain trample until end of turn. Put two +1/+1 counters on this creature.",
            ),
            // Variable-X / whole-hand reveal costs
            (
                "Martyr of Sands",
                "Creature \u{2014} Human Cleric",
                Some("{W}"),
                Some(("1", "1")),
                "{1}, Reveal X white cards from your hand, Sacrifice this creature: You gain three times X life.",
            ),
            (
                "Martyr of Ashes",
                "Creature \u{2014} Human Shaman",
                Some("{R}"),
                Some(("1", "1")),
                "{2}, Reveal X red cards from your hand, Sacrifice this creature: This creature deals X damage to each creature without flying.",
            ),
            // Empty mana pool & retain until end of combat
            (
                "Mana Short",
                "Instant",
                Some("{2}{U}"),
                None,
                "Tap all lands target player controls and that player loses all unspent mana.",
            ),
            (
                "Avatar Roku, Firebender",
                "Legendary Creature \u{2014} Human Avatar",
                Some("{4}{R}{R}"),
                Some(("4", "4")),
                "Whenever a player attacks, add six {R}. Until end of combat, you don't lose this mana as steps end.\n{R}{R}{R}: Target creature gets +3/+0 until end of turn.",
            ),
            // Spend mana as any color for abilities
            (
                "Manascape Refractor",
                "Artifact",
                Some("{3}"),
                None,
                "This artifact enters tapped.\nThis artifact has all activated abilities of all lands on the battlefield.\nYou may spend mana as though it were mana of any color to pay the activation costs of this artifact's abilities.",
            ),
            (
                "Agatha's Soul Cauldron",
                "Legendary Artifact",
                Some("{2}"),
                None,
                "You may spend mana as though it were mana of any color to activate abilities of creatures you control.\nCreatures you control with +1/+1 counters on them have all activated abilities of all creature cards exiled with Agatha's Soul Cauldron.\n{T}: Exile target card from a graveyard. When a creature card is exiled this way, put a +1/+1 counter on target creature you control.",
            ),
            // Choose-color + ThatColor mana yields
            (
                "Nykthos, Shrine to Nyx",
                "Legendary Land",
                None,
                None,
                "{T}: Add {C}.\n{2}, {T}: Choose a color. Add an amount of mana of that color equal to your devotion to that color.",
            ),
            (
                "Nyx Lotus",
                "Legendary Artifact",
                Some("{4}"),
                None,
                "Nyx Lotus enters tapped.\n{T}: Choose a color. Add an amount of mana of that color equal to your devotion to that color.",
            ),
            (
                "Three Tree City",
                "Legendary Land",
                None,
                None,
                "As Three Tree City enters, choose a creature type.\n{T}: Add {C}.\n{2}, {T}: Choose a color. Add an amount of mana of that color equal to the number of creatures you control of the chosen type.",
            ),
            (
                "Gauntlet of Power",
                "Artifact",
                Some("{5}"),
                None,
                "As this artifact enters, choose a color.\nCreatures of the chosen color get +1/+1.\nWhenever a basic land is tapped for mana of the chosen color, its controller adds an additional one mana of that color.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane B Wave B3 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_b_wave_b4_prevention_redirection_retarget_and_next_time_lower_and_validate() {
        let mut members = vec![
            "Angel".to_string(),
            "Cleric".to_string(),
            "Dinosaur".to_string(),
            "Eternal".to_string(),
            "Faerie".to_string(),
            "Fox".to_string(),
            "Hero".to_string(),
            "Human".to_string(),
            "Inkling".to_string(),
            "Rogue".to_string(),
            "Sliver".to_string(),
            "Soldier".to_string(),
            "Spirit".to_string(),
            "Vedalken".to_string(),
            "Wizard".to_string(),
        ];
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("lane-b-w4-test-vocab".to_string(), [0u8; 32], members)
                .expect("lane b w4 vocab");

        let cases = [
            // Damage prevention targets (compound targeting, MatchingPermanentOrPlayer, ReplacePrevious)
            (
                "Noble Vestige",
                "Creature \u{2014} Spirit",
                Some("{2}{W}"),
                Some(("1", "2")),
                "Flying\n{T}: Prevent the next 1 damage that would be dealt to target player or planeswalker this turn.",
            ),
            (
                "Wandering Mage",
                "Creature \u{2014} Human Cleric Wizard",
                Some("{W}{U}{B}"),
                Some(("0", "3")),
                "{W}, Pay 1 life: Prevent the next 2 damage that would be dealt to target creature this turn.\n{U}: Prevent the next 1 damage that would be dealt to target Cleric or Wizard creature this turn.\n{B}, Put a -1/-1 counter on a creature you control: Prevent the next 2 damage that would be dealt to target player or planeswalker this turn.",
            ),
            (
                "Kitsune Palliator",
                "Creature \u{2014} Fox Cleric",
                Some("{2}{W}"),
                Some(("0", "2")),
                "{T}: Prevent the next 1 damage that would be dealt to each creature and each player this turn.",
            ),
            (
                "Orim's Touch",
                "Instant",
                Some("{W}"),
                None,
                "Kicker {1}\nPrevent the next 2 damage that would be dealt to any target this turn. If this spell was kicked, prevent the next 4 damage that would be dealt to that permanent or player this turn instead.",
            ),
            // Divided multi-target damage prevention shields
            (
                "Angel of Salvation",
                "Creature \u{2014} Angel",
                Some("{6}{W}{W}"),
                Some(("5", "5")),
                "Flash; convoke\nFlying\nWhen this creature enters, prevent the next 5 damage that would be dealt this turn to any number of targets, divided as you choose.",
            ),
            (
                "Serra's Hymn",
                "Enchantment",
                Some("{W}"),
                None,
                "At the beginning of your upkeep, you may put a verse counter on this enchantment.\nSacrifice this enchantment: Prevent the next X damage that would be dealt this turn to any number of targets, divided as you choose, where X is the number of verse counters on this enchantment.",
            ),
            (
                "Embolden",
                "Instant",
                Some("{2}{W}"),
                None,
                "Prevent the next 4 damage that would be dealt this turn to any number of targets, divided as you choose.\nFlashback {1}{W}",
            ),
            (
                "Remedy",
                "Instant",
                Some("{1}{W}"),
                None,
                "Prevent the next 5 damage that would be dealt this turn to any number of targets, divided as you choose.",
            ),
            // Chosen damage source shields
            (
                "Healing Grace",
                "Instant",
                Some("{W}"),
                None,
                "Prevent the next 3 damage that would be dealt to any target this turn by a source of your choice. You gain 3 life.",
            ),
            (
                "Kithkin Armor",
                "Enchantment \u{2014} Aura",
                Some("{W}"),
                None,
                "Enchant creature\nEnchanted creature can't be blocked by creatures with power 3 or greater.\nSacrifice this Aura: The next time a source of your choice would deal damage to enchanted creature this turn, prevent that damage.",
            ),
            // Damage prevention followup loops & delayed triggers
            (
                "Test of Faith",
                "Instant",
                Some("{1}{W}"),
                None,
                "Prevent the next 3 damage that would be dealt to target creature this turn. For each 1 damage prevented this way, put a +1/+1 counter on that creature.",
            ),
            (
                "Temper",
                "Instant",
                Some("{X}{1}{W}"),
                None,
                "Prevent the next X damage that would be dealt to target creature this turn. For each 1 damage prevented this way, put a +1/+1 counter on that creature.",
            ),
            (
                "Brace for Impact",
                "Instant",
                Some("{4}{W}"),
                None,
                "Prevent all damage that would be dealt to target multicolored creature this turn. For each 1 damage prevented this way, put a +1/+1 counter on that creature.",
            ),
            (
                "Inkshield",
                "Instant",
                Some("{3}{W}{B}"),
                None,
                "Prevent all combat damage that would be dealt to you this turn. For each 1 damage prevented this way, create a 2/1 white and black Inkling creature token with flying.",
            ),
            (
                "Immortal Coil",
                "Artifact",
                Some("{2}{B}{B}"),
                None,
                "{T}, Exile two cards from your graveyard: Draw a card.\nIf damage would be dealt to you, prevent that damage. Exile a card from your graveyard for each 1 damage prevented this way.\nWhen there are no cards in your graveyard, you lose the game.",
            ),
            (
                "Refraction Trap",
                "Instant \u{2014} Trap",
                Some("{3}{W}"),
                None,
                "If an opponent cast a red instant or sorcery spell this turn, you may pay {W} rather than pay this spell's mana cost.\nPrevent the next 3 damage that a source of your choice would deal to you and/or permanents you control this turn. If damage is prevented this way, Refraction Trap deals that much damage to any target.",
            ),
            // PreventAllBut & PreventHalf static replacements
            (
                "Temple Altisaur",
                "Creature \u{2014} Dinosaur",
                Some("{4}{W}"),
                Some(("3", "4")),
                "If a source would deal damage to another Dinosaur you control, prevent all but 1 of that damage.",
            ),
            (
                "Hyperion, Supreme Hero",
                "Legendary Creature \u{2014} Eternal Hero",
                Some("{3}{W}{W}"),
                Some(("4", "4")),
                "Flash\nFlying\nIf a source would deal damage to you or a Hero you control, prevent all but 1 of that damage.",
            ),
            (
                "Forcefield",
                "Artifact",
                Some("{3}"),
                None,
                "{1}: The next time an unblocked creature of your choice would deal combat damage to you this turn, prevent all but 1 of that damage.",
            ),
            (
                "Gisela, Blade of Goldnight",
                "Legendary Creature \u{2014} Angel",
                Some("{4}{R}{W}{W}"),
                Some(("5", "5")),
                "Flying, first strike\nIf a source would deal damage to an opponent or a permanent an opponent controls, that source deals double that damage to that player or permanent instead.\nIf a source would deal damage to you or a permanent you control, prevent half that damage, rounded up.",
            ),
            (
                "Ghosts of the Innocent",
                "Creature \u{2014} Spirit",
                Some("{5}{W}{W}"),
                Some(("4", "5")),
                "If a source would deal damage to a permanent or player, it deals half that damage, rounded down, to that permanent or player instead.",
            ),
            // Bound damage redirection
            (
                "Gideon's Sacrifice",
                "Instant",
                Some("{W}"),
                None,
                "Choose a creature or planeswalker you control. All damage that would be dealt this turn to you and permanents you control is dealt to the chosen permanent instead (if it's still on the battlefield).",
            ),
            (
                "Heroic Sacrifice",
                "Instant",
                Some("{1}{W}"),
                None,
                "Choose target creature you control. Until end of turn, all damage that would be dealt to you and creatures you control is dealt to the chosen creature instead (if it's still on the battlefield). When that creature dies this turn, put its counters on up to one target creature you control and draw a card.",
            ),
            // Copy-and-retarget & self-stack retarget
            (
                "Frontline Heroism",
                "Enchantment",
                Some("{2}{R}"),
                None,
                "When this enchantment enters, create a 1/1 red Soldier creature token with haste.\nWhenever you cast a spell that targets only a single creature you control, create a 1/1 red Soldier creature token with haste, then copy that spell. The copy targets that token.",
            ),
            (
                "Ivy, Gleeful Spellthief",
                "Legendary Creature \u{2014} Faerie Rogue",
                Some("{G}{U}"),
                Some(("2", "1")),
                "Flying\nWhenever a player casts a spell that targets only a single creature other than Ivy, you may copy that spell. The copy targets Ivy.",
            ),
            (
                "Beamsplitter Mage",
                "Creature \u{2014} Vedalken Wizard",
                Some("{U}{R}"),
                Some(("2", "2")),
                "Whenever you cast an instant or sorcery spell that targets only this creature, if you control one or more other creatures that spell could target, choose one of those creatures. Copy that spell. The copy targets the chosen creature.",
            ),
            // Next-time draw replacements
            (
                "Words of Waste",
                "Enchantment",
                Some("{2}{B}"),
                None,
                "{1}: The next time you would draw a card this turn, each opponent discards a card instead.",
            ),
            (
                "Words of Wind",
                "Enchantment",
                Some("{2}{U}"),
                None,
                "{1}: The next time you would draw a card this turn, each player returns a permanent they control to its owner's hand instead.",
            ),
            (
                "Words of War",
                "Enchantment",
                Some("{2}{R}"),
                None,
                "{1}: The next time you would draw a card this turn, this enchantment deals 2 damage to any target instead.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane B Wave B4 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn v2_lowering_corpus_coverage_audit() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        let oracle_vocab = cached_oracle_vocab(&vocabulary);

        let mut total_required = 0usize;
        let mut v2_parsed_ok = 0usize;
        let mut v2_lowered_ok = 0usize;
        let dump_samples = std::env::var("V2_DUMP_SAMPLES").is_ok();
        let top_n: usize = std::env::var("V2_TOP_N")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(40);
        let inspect_codes: Vec<String> = std::env::var("V2_INSPECT_CODE")
            .map(|v| {
                v.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let inspect_limit: usize = std::env::var("V2_INSPECT_LIMIT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(15);
        let mut blocker_counts: BTreeMap<&'static str, usize> = BTreeMap::new();
        let mut blocker_samples: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();

        for card in inventory
            .cards
            .iter()
            .filter(|c| c.required_by_base_formats)
        {
            total_required += 1;

            let face_inputs: Vec<FaceInput<'_>> = card
                .faces
                .iter()
                .map(|f| FaceInput {
                    name: &f.name,
                    type_line: f.type_line.as_deref().unwrap_or(""),
                    oracle_text: f.oracle_text.as_deref().unwrap_or(""),
                })
                .collect();
            let input = CardInput {
                oracle_id: card.oracle_id.as_deref().unwrap_or(""),
                name: &card.name,
                layout: &card.layout,
                faces: face_inputs,
            };
            let compiled = compile_card_v2(&input, &oracle_vocab);
            if compiled.strictly_compiled {
                v2_parsed_ok += 1;
            }

            match compile_v2_with_inventory(card, Some(inventory), &vocabulary, true) {
                Ok(_) => {
                    v2_lowered_ok += 1;
                }
                Err(err) => {
                    let code = err.reason_code();
                    *blocker_counts.entry(code).or_insert(0) += 1;
                    let inspected = inspect_codes.iter().any(|c| c == code);
                    if (dump_samples || inspected) && code != "v2:ast-parse-incomplete" {
                        let entry = blocker_samples.entry(code).or_default();
                        let cap = if inspected { inspect_limit } else { 3 };
                        if entry.len() < cap {
                            let oracle = card
                                .faces
                                .iter()
                                .map(|f| f.oracle_text.as_deref().unwrap_or(""))
                                .collect::<Vec<_>>()
                                .join(" // ");
                            let ir = format!("{:?}", compiled.faces);
                            let ir_cap = if inspected { 900 } else { 420 };
                            let ir_short: String = ir.chars().take(ir_cap).collect();
                            entry.push(format!(
                                "{} [{}]: {} || IR={}",
                                card.name,
                                card.layout,
                                oracle.replace('\n', " | "),
                                ir_short
                            ));
                        }
                    }
                }
            }
        }

        let total_pct = if total_required == 0 {
            0.0
        } else {
            (v2_lowered_ok as f64 / total_required as f64) * 100.0
        };
        let parsed_pct = if total_required == 0 {
            0.0
        } else {
            (v2_parsed_ok as f64 / total_required as f64) * 100.0
        };
        let bind_of_parsed_pct = if v2_parsed_ok == 0 {
            0.0
        } else {
            (v2_lowered_ok as f64 / v2_parsed_ok as f64) * 100.0
        };

        eprintln!("=== V2 LOWERING CORPUS COVERAGE AUDIT ===");
        eprintln!("Total required cards:     {total_required}");
        eprintln!("v2 strictly compiled:     {v2_parsed_ok} ({parsed_pct:.2}%)");
        eprintln!(
            "v2_lowering bound valid:  {v2_lowered_ok} ({total_pct:.2}% of corpus, {bind_of_parsed_pct:.2}% of v2 parsed)"
        );
        eprintln!("--- Top {top_n} blocker reasons ---");

        let mut ranked: Vec<(&'static str, usize)> = blocker_counts.into_iter().collect();
        ranked.sort_by_key(|&(code, count)| (Reverse(count), code));
        for (idx, (code, count)) in ranked.iter().take(top_n).enumerate() {
            eprintln!("{:>2}. {:>6}  {code}", idx + 1, count);
        }
        if !inspect_codes.is_empty() {
            eprintln!("--- Inspected Blocker Samples ---");
            for want in &inspect_codes {
                if let Some(&(code, count)) = ranked.iter().find(|(c, _)| *c == want.as_str()) {
                    eprintln!("=== {code} ({count}) ===");
                    if let Some(samples) = blocker_samples.get(code) {
                        for s in samples {
                            eprintln!("  * {s}");
                        }
                    }
                }
            }
        }
        if dump_samples {
            eprintln!("--- Blocker IR Samples (Top 30 non-parse) ---");
            for (code, count) in ranked
                .into_iter()
                .filter(|(c, _)| *c != "v2:ast-parse-incomplete")
                .take(30)
            {
                eprintln!("=== {code} ({count}) ===");
                if let Some(samples) = blocker_samples.get(code) {
                    for s in samples {
                        eprintln!("  * {s}");
                    }
                }
            }
        }
    }

    fn instructions_produce_mana(instructions: &[spellwake_engine::program::Instruction]) -> bool {
        use spellwake_engine::program::Instruction;
        use spellwake_engine::toolbox::PlayerMutation;
        instructions.iter().any(|ins| match ins {
            Instruction::MutatePlayer(spec) => matches!(spec.op, PlayerMutation::AddMana(_)),
            Instruction::ForEach { body, .. } | Instruction::ForEachPlayerQuery { body, .. } => {
                instructions_produce_mana(&body.instructions)
            }
            Instruction::RepeatLoop(spec) => instructions_produce_mana(&spec.body.instructions),
            _ => false,
        })
    }

    fn instructions_have_unfiltered_battlefield_foreach(
        instructions: &[spellwake_engine::program::Instruction],
    ) -> bool {
        use spellwake_engine::program::{Instruction, ObjectFilter};
        use spellwake_engine::toolbox::{ObjectQuery, QuerySlice, QueryZone};
        instructions.iter().any(|ins| match ins {
            Instruction::ForEach { query, body, .. } => {
                let unfiltered = matches!(
                    query.as_ref(),
                    ObjectQuery::ZoneScan {
                        zone: QueryZone::Battlefield,
                        filter,
                        slice: QuerySlice::All,
                    } if **filter == ObjectFilter::any()
                );
                unfiltered || instructions_have_unfiltered_battlefield_foreach(&body.instructions)
            }
            _ => false,
        })
    }

    fn lint_program_cr_semantics(
        program: &spellwake_engine::program::Program,
    ) -> Vec<&'static str> {
        use spellwake_engine::characteristics::{ControllerSelector, StaticContinuousAbility};
        use spellwake_engine::program::{
            BodyTarget, Comparison, PlayerTriggerAction, SourceStateExpr, SourceZoneKind,
            TriggerEvent, ValueExpr,
        };
        use spellwake_engine::toolbox::ConditionExpr;

        let mut findings = Vec::new();

        // 1. CR 605.1a: Activated ability with no targets that adds mana should be in `program.mana`.
        for act in &program.activated {
            if act.body.instructions.is_empty() && act.body.triggered_modes().is_none() {
                findings.push("cr:empty-activated-body");
            }
            if !program
                .activation_tables
                .loyalty_costs
                .contains_key(&act.id)
                && act.body.target == BodyTarget::None
                && act.body.triggered_modes().is_none()
                && instructions_produce_mana(&act.body.instructions)
            {
                findings.push("cr-605.1a:mana-ability-in-activated");
            }
        }

        // 2. CR 605.1b: Triggered ability on land/artifact tapped for mana with no targets that
        //    produces mana should be in `program.mana` (ManaOutput::Triggered).
        for trig in &program.triggered {
            if trig.body.instructions.is_empty() && trig.body.triggered_modes().is_none() {
                findings.push("cr:empty-triggered-body");
            }
            let is_mana_trigger = matches!(
                &trig.condition.event,
                TriggerEvent::PlayerAction {
                    action: PlayerTriggerAction::PermanentTappedForMana(_)
                        | PlayerTriggerAction::ArtifactTappedForMana,
                    ..
                }
            );
            if is_mana_trigger
                && trig.body.target == BodyTarget::None
                && instructions_produce_mana(&trig.body.instructions)
            {
                findings.push("cr-605.1b:mana-trigger-in-triggered");
            }
            if instructions_have_unfiltered_battlefield_foreach(&trig.body.instructions) {
                findings.push("cr:unfiltered-battlefield-foreach-in-trigger");
            }
        }

        // 4. CR 604.3: Non-self Battlefield static conditioned on InZone(Battlefield) == 0 is unreachable.
        for ability in program
            .continuous
            .iter()
            .chain(&program.additional_battlefield_abilities)
        {
            if let StaticContinuousAbility::Battlefield { id, selector, .. } = ability
                && selector.controller != ControllerSelector::SourceItself
                && program.static_conditions.get(id).is_some_and(|cond| {
                    matches!(
                        cond,
                        ConditionExpr::Compare {
                            left,
                            op: Comparison::Equal,
                            right,
                        } if matches!(
                            left.as_ref(),
                            ValueExpr::SourceState(SourceStateExpr::InZone(
                                SourceZoneKind::Battlefield
                            ))
                        ) && matches!(right.as_ref(), ValueExpr::Literal(n) if *n == 0.into())
                    )
                })
            {
                findings.push("cr-604.3:unreachable-off-battlefield-static");
            }
        }

        findings
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn v2_lowering_cr_semantic_audit() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();

        let mut compiled_count = 0usize;
        let mut finding_counts: BTreeMap<&'static str, usize> = BTreeMap::new();
        let mut finding_samples: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();

        for card in inventory
            .cards
            .iter()
            .filter(|c| c.required_by_base_formats)
        {
            let Ok(program) = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true)
            else {
                continue;
            };
            compiled_count += 1;
            let mut seen_on_card: BTreeMap<&'static str, ()> = BTreeMap::new();
            for code in lint_program_cr_semantics(&program) {
                if seen_on_card.insert(code, ()).is_none() {
                    *finding_counts.entry(code).or_insert(0) += 1;
                    let samples = finding_samples.entry(code).or_default();
                    if samples.len() < 10 {
                        samples.push(card.name.clone());
                    }
                }
            }
            if let Some(back) = program.modal_back.as_deref() {
                for code in lint_program_cr_semantics(back) {
                    if seen_on_card.insert(code, ()).is_none() {
                        *finding_counts.entry(code).or_insert(0) += 1;
                        let samples = finding_samples.entry(code).or_default();
                        if samples.len() < 10 {
                            samples.push(format!("{} (back)", card.name));
                        }
                    }
                }
            }
        }

        eprintln!("=== V2 LOWERING CR SEMANTIC AUDIT ===");
        eprintln!("Compiled cards audited: {compiled_count}");
        for (code, count) in &finding_counts {
            eprintln!("  {count:>6}  {code}");
            if let Some(samples) = finding_samples.get(code) {
                eprintln!("          samples: {}", samples.join(", "));
            }
        }
        assert_eq!(
            finding_counts
                .get("cr:empty-activated-body")
                .copied()
                .unwrap_or(0),
            0,
            "activated abilities must not lower to empty instruction bodies"
        );
        assert_eq!(
            finding_counts
                .get("cr:empty-triggered-body")
                .copied()
                .unwrap_or(0),
            0,
            "triggered abilities must not lower to empty instruction bodies"
        );
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn wave_c2_parameterized_and_non_static_keywords_lower_and_validate() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        let names = [
            // Hexproof filter & chosen color
            "Niv-Mizzet, Guildpact",
            "Niv-Mizzet, Supreme",
            "Sphinx of the Guildpact",
            "General Ferrous Rokiric",
            "Tam, Mindful First-Year",
            "Skrelv, Defector Mite",
            "Mondo Gecko",
            // Protection param (ChooseKeywordAndGrant + ChosenColor expansion)
            "Angelic Intervention",
            "Giver of Runes",
            "Razor Barrier",
            "Jeweled Spirit",
            "Apostle's Blessing",
            // Complex protection clauses
            "Earnest Fellowship",
            "Geyadrone Dihada",
            "Empty-Shrine Kannushi",
            "Pledge of Loyalty",
            // Keyword family removal
            "Shay Cormac",
            "Hammerheim",
            // Suspend X
            "Benalish Commander",
            "Fungal Behemoth",
            "Aeon Chronicler",
            // End-step extra/hybrid/X cast costs
            "Timeline Culler",
            "Pinnacle Emissary",
            "Tenacious Underdog",
            "Sabin, Master Monk",
            "Broodguard Elite",
            // Generalized Devour
            "Caprichrome",
            "Feasting Hobbit",
            "Famished Worldsire",
            "Thromok the Insatiable",
            // Escalate / Echo / Entwine / Replicate / Squad / Harmonize / Cycling X
            "Collective Brutality",
            "Collective Effort",
            "Deepcavern Imp",
            "Rakdos Headliner",
            "Skizzik Surger",
            "Solar Tide",
            "Betrayal of Flesh",
            "Reiterating Bolt",
            "Exterminate!",
            "Ruthless Radrat",
            "Thrill-Kill Disciple",
            "Nature's Rhythm",
            "Zenith Festival",
            "Rampaging War Mammoth",
            "Webstrike Elite",
            "Shark Typhoon",
            "Valor's Flagship",
            // Epic & Paradigm
            "Neverending Torment",
            "Undying Flames",
            "Endless Swarm",
            "Enduring Ideal",
            "Eternal Dominion",
            "Germination Practicum",
            "Echocasting Symposium",
            "Decorum Dissertation",
            "Restoration Seminar",
            "Improvisation Capstone",
        ];
        let mut failures = Vec::new();
        for name in names {
            let Some(card) = inventory.cards.iter().find(|c| c.name == name) else {
                failures.push(format!("{name}: not found in inventory"));
                continue;
            };
            if let Err(err) = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true) {
                failures.push(format!("{name}: {} ({err:?})", err.reason_code()));
            }
        }
        assert!(
            failures.is_empty(),
            "Wave C2 cards failed lowering/validation:
{}",
            failures.join(
                "
"
            )
        );
    }

    #[test]
    fn lane_c_wave3_parameterized_triggers_and_event_scopes() {
        let mut members = vec![
            "Angel".to_string(),
            "Bird".to_string(),
            "Demon".to_string(),
            "Devil".to_string(),
            "Dragon".to_string(),
            "God".to_string(),
            "Horror".to_string(),
            "Illusion".to_string(),
            "Monk".to_string(),
            "Noble".to_string(),
            "Survivor".to_string(),
            "Druid".to_string(),
            "Elemental".to_string(),
            "Human".to_string(),
            "Knight".to_string(),
            "Ninja".to_string(),
            "Saproling".to_string(),
            "Scout".to_string(),
            "Soldier".to_string(),
            "Spirit".to_string(),
            "Tiefling".to_string(),
            "Warlock".to_string(),
            "Warrior".to_string(),
            "Wizard".to_string(),
            "Zombie".to_string(),
        ];
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("lane-c-w3-test-vocab".to_string(), [0u8; 32], members)
                .expect("lane c w3 vocab");

        let cases = [
            // Parameterized AbilityActivated (loyalty, keyword, without tap)
            (
                "Gideon the Oathless",
                "Legendary Creature \u{2014} Human Soldier",
                Some("{2}{W}"),
                Some(("3", "3")),
                "Ward\u{2014}Discard a card.\nWhenever a creature an opponent controls enters, Gideon deals 1 damage to that player.\nWhenever an opponent activates a loyalty ability, Gideon deals 1 damage to that player.",
            ),
            (
                "Keral Keep Disciples",
                "Creature \u{2014} Human Monk",
                Some("{2}{R}"),
                Some(("3", "2")),
                "Whenever you activate a loyalty ability of a Chandra planeswalker, this creature deals 1 damage to each opponent.",
            ),
            (
                "Frenzied Raider",
                "Creature \u{2014} Devil Warrior",
                Some("{R}{G}"),
                Some(("2", "2")),
                "Whenever you activate a boast ability, put a +1/+1 counter on this creature.",
            ),
            (
                "Satoru Umezawa",
                "Legendary Creature \u{2014} Human Ninja",
                Some("{1}{U}{B}"),
                Some(("2", "4")),
                "Whenever you activate a ninjutsu ability, look at the top three cards of your library. Put one of them into your hand and the rest on the bottom of your library in any order. This ability triggers only once each turn.\nEach creature card in your hand has ninjutsu {2}{U}{B}.",
            ),
            (
                "Powerleech",
                "Enchantment",
                Some("{G}{G}"),
                None,
                "Whenever an artifact an opponent controls becomes tapped or an opponent activates an artifact's ability without {T} in its activation cost, you gain 1 life.",
            ),
            // Parameterized Targeted (Aura spell, ability-only)
            (
                "Fugitive Druid",
                "Creature \u{2014} Human Druid",
                Some("{G}"),
                Some(("1", "1")),
                "Whenever this creature becomes the target of an Aura spell, you draw a card.",
            ),
            (
                "Loki, God of Mischief",
                "Legendary Creature \u{2014} God",
                Some("{2}{U}{R}"),
                Some(("3", "4")),
                "Whenever a player or permanent becomes the target of an ability you control, draw a card. This ability triggers only once each turn.",
            ),
            // Parameterized BecomesAttached (target filter)
            (
                "Bramble Elemental",
                "Creature \u{2014} Elemental",
                Some("{3}{G}{G}"),
                Some(("4", "4")),
                "Whenever an Aura becomes attached to this creature, create two 1/1 green Saproling creature tokens.",
            ),
            (
                "Siona, Captain of the Pyleas",
                "Legendary Creature \u{2014} Human Soldier",
                Some("{1}{G}{W}"),
                Some(("2", "2")),
                "When Siona enters, look at the top seven cards of your library. You may reveal an Aura card from among them and put it into your hand. Put the rest on the bottom of your library in a random order.\nWhenever an Aura you control becomes attached to a creature you control, create a 1/1 white Human Soldier creature token.",
            ),
            // CounterTriggerKind::LastCounterRemoved (battlefield + exiled)
            (
                "Orcish Mine",
                "Enchantment \u{2014} Aura",
                Some("{1}{R}{R}"),
                None,
                "Enchant land\nThis Aura enters with three ore counters on it.\nAt the beginning of your upkeep and whenever enchanted land becomes tapped, remove an ore counter from this Aura.\nWhen the last ore counter is removed from this Aura, destroy enchanted land and this Aura deals 2 damage to that land's controller.",
            ),
            (
                "Veiling Oddity",
                "Creature \u{2014} Illusion",
                Some("{3}{U}"),
                Some(("2", "3")),
                "Suspend 4\u{2014}{1}{U}\nWhen the last time counter is removed from this card while it's exiled, creatures can't be blocked this turn.",
            ),
            // DamageTriggerRecipient (ControllerOrMatchingPermanent, SourceOwner)
            (
                "Flameblade Angel",
                "Creature \u{2014} Angel",
                Some("{4}{R}{R}"),
                Some(("4", "4")),
                "Flying\nWhenever a source an opponent controls deals damage to you or a permanent you control, you may have this creature deal 1 damage to that source's controller.",
            ),
            (
                "The Beast, Deathless Prince",
                "Legendary Creature \u{2014} Demon",
                Some("{3}{B}{R}"),
                Some(("6", "6")),
                "When you cast this spell, gain control of target creature until end of turn. Untap it. It gains menace and haste until end of turn.\nThe Beast enters tapped with six stun counters on it.\nWhenever a creature deals combat damage to its owner, untap The Beast and draw a card.",
            ),
            // AttackTriggerMode::GroupAtLeastAtPlayer
            (
                "Landroval, Horizon Witness",
                "Legendary Creature \u{2014} Bird Noble",
                Some("{4}{W}"),
                Some(("3", "4")),
                "Flying\nWhenever two or more creatures you control attack a player, target attacking creature without flying gains flying until end of turn.",
            ),
            // TriggerPlayerScope::ChosenPlayer
            (
                "Sewer Nemesis",
                "Creature \u{2014} Horror",
                Some("{3}{B}"),
                Some(("*", "*")),
                "As this creature enters, choose a player.\nSewer Nemesis's power and toughness are each equal to the number of cards in the chosen player's graveyard.\nWhenever the chosen player casts a spell, that player mills a card.",
            ),
            // LandPlayedFiltered { from_zone: Exile } + SpellCast from exile
            (
                "Prosper, Tome-Bound",
                "Legendary Creature \u{2014} Tiefling Warlock",
                Some("{2}{B}{R}"),
                Some(("1", "4")),
                "Deathtouch\nAt the beginning of your end step, exile the top card of your library. Until the end of your next turn, you may play that card.\nWhenever you play a card from exile, create a Treasure token.",
            ),
            // TriggerGrouping::MaxPerTurn / OncePerInstance
            (
                "Acrobatic Cheerleader",
                "Creature \u{2014} Human Survivor",
                Some("{1}{W}"),
                Some(("2", "2")),
                "Survival \u{2014} At the beginning of your second main phase, if this creature is tapped, put a flying counter on it. This ability triggers only once.",
            ),
            // Delayed trigger target hoisting
            (
                "Adarkar Valkyrie",
                "Snow Creature \u{2014} Angel",
                Some("{4}{W}{W}"),
                Some(("4", "5")),
                "Flying, vigilance\n{T}: When target creature other than this creature dies this turn, return that card to the battlefield under your control.",
            ),
            (
                "Saffi Eriksdotter",
                "Legendary Creature \u{2014} Human Scout",
                Some("{G}{W}"),
                Some(("2", "2")),
                "Sacrifice Saffi Eriksdotter: When target creature is put into your graveyard this turn, return that card to the battlefield.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 3 failures:
{}",
            failures.join(
                "
"
            )
        );
    }

    #[test]
    fn wave_c4_zone_ops_pile_splits_token_copy_and_counters_lower_and_validate() {
        let mut members = vec![
            "Alien".to_string(),
            "Artificer".to_string(),
            "Camel".to_string(),
            "Construct".to_string(),
            "Demon".to_string(),
            "Dinosaur".to_string(),
            "Dryad".to_string(),
            "Elder".to_string(),
            "Elf".to_string(),
            "Fish".to_string(),
            "Frog".to_string(),
            "God".to_string(),
            "Golem".to_string(),
            "Human".to_string(),
            "Nymph".to_string(),
            "Phyrexian".to_string(),
            "Rogue".to_string(),
            "Soldier".to_string(),
            "Spider".to_string(),
            "Spirit".to_string(),
            "Unicorn".to_string(),
            "Vampire".to_string(),
            "Warrior".to_string(),
            "Wraith".to_string(),
            "Zombie".to_string(),
        ];
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("lane-c-w4-test-vocab".to_string(), [0u8; 32], members)
                .expect("lane c w4 vocab");
        let cases = [
            // Pillar 1: Token-Copy Modifications & Dynamic P/T Token Fusion
            (
                "Croaking Counterpart",
                "Sorcery",
                Some("{1}{G}{U}"),
                None,
                "Create a token that's a copy of target non-Frog creature, except it's a 1/1 green Frog.\nFlashback {3}{G}{U}",
            ),
            (
                "Myrkul, Lord of Bones",
                "Legendary Creature — God",
                Some("{4}{W}{B}{G}"),
                Some(("7", "5")),
                "As long as your life total is less than or equal to half your starting life total, Myrkul has indestructible.\nWhenever another nontoken creature you control dies, you may exile it. If you do, create a token that's a copy of that card, except it's an enchantment and loses all other card types.",
            ),
            (
                "Brenard, Ginger Sculptor",
                "Legendary Creature — Human Artificer",
                Some("{1}{G}{W}{U}"),
                Some(("3", "3")),
                "Each creature you control that's a Food or a Golem gets +2/+2 and has trample.\nWhenever another nontoken creature you control dies, you may exile it. If you do, create a token that's a copy of that creature, except it's a 1/1 Food Golem artifact creature in addition to its other types and it has \"{2}, {T}, Sacrifice this token: You gain 3 life.\"",
            ),
            (
                "Mirage Phalanx",
                "Creature — Human Soldier",
                Some("{4}{R}{R}"),
                Some(("4", "4")),
                "Soulbond\nAs long as Mirage Phalanx is paired with another creature, each of those creatures has \"At the beginning of combat on your turn, create a token that's a copy of this creature, except it has haste and loses soulbond. Exile it at end of combat.\"",
            ),
            (
                "Mishra, Eminent One",
                "Legendary Creature — Human Artificer",
                Some("{2}{U}{B}{R}"),
                Some(("5", "4")),
                "At the beginning of combat on your turn, create a token that's a copy of target noncreature artifact you control, except its name is Mishra's Warform and it's a 4/4 Construct artifact creature in addition to its other types. It gains haste until end of turn. Sacrifice it at the beginning of the next end step.",
            ),
            (
                "Saw in Half",
                "Instant",
                Some("{2}{B}"),
                None,
                "Destroy target creature. If that creature dies this way, its controller creates two tokens that are copies of that creature, except their power is half that creature's power and their toughness is half that creature's toughness. Round up each time.",
            ),
            (
                "Ardyn, the Usurper",
                "Legendary Creature — Elder Demon",
                Some("{5}{B}{B}{B}"),
                Some(("4", "4")),
                "Demons you control have menace, lifelink, and haste.\nStarscourge — At the beginning of combat on your turn, exile up to one target creature card from a graveyard. If you exiled a card this way, create a token that's a copy of that card, except it's a 5/5 black Demon.",
            ),
            (
                "Ritual of the Returned",
                "Instant",
                Some("{3}{B}"),
                None,
                "Exile target creature card from your graveyard. Create a black Zombie creature token. Its power is equal to that card's power and its toughness is equal to that card's toughness.",
            ),
            // Pillar 2: CounterOp Generalizations
            (
                "Quirion Beastcaller",
                "Creature — Dryad Warrior",
                Some("{1}{G}"),
                Some(("2", "2")),
                "Whenever you cast a creature spell, put a +1/+1 counter on this creature.\nWhen this creature dies, distribute X +1/+1 counters among any number of target creatures you control, where X is the number of +1/+1 counters on this creature.",
            ),
            (
                "Blessing of Frost",
                "Snow Sorcery",
                Some("{3}{G}"),
                None,
                "Distribute X +1/+1 counters among any number of creatures you control, where X is the amount of {S} spent to cast this spell. Then draw a card for each creature you control with power 4 or greater.",
            ),
            (
                "Lathiel, the Bounteous Dawn",
                "Legendary Creature — Unicorn",
                Some("{2}{G}{W}"),
                Some(("2", "2")),
                "Lifelink\nAt the beginning of each end step, if you gained life this turn, distribute up to that many +1/+1 counters among any number of other target creatures.",
            ),
            (
                "Quarry Hauler",
                "Creature — Camel",
                Some("{3}{G}"),
                Some(("4", "3")),
                "When this creature enters, for each kind of counter on target permanent, put another counter of that kind on it or remove one from it.",
            ),
            (
                "Maulfist Revolutionary",
                "Creature — Human Warrior",
                Some("{1}{G}{G}"),
                Some(("3", "3")),
                "Trample\nWhen this creature enters or dies, for each kind of counter on target permanent or player, give that permanent or player another counter of that kind.",
            ),
            (
                "Goldberry, River-Daughter",
                "Legendary Creature — Nymph",
                Some("{1}{U}"),
                Some(("1", "3")),
                "{T}: Move a counter of each kind not on Goldberry from another target permanent you control onto Goldberry.\n{U}, {T}: Move one or more counters from Goldberry onto another target permanent you control. If you do, draw a card.",
            ),
            (
                "Forgehammer Centurion",
                "Creature — Phyrexian Warrior",
                Some("{2}{R}"),
                Some(("3", "2")),
                "Whenever another creature or artifact you control is put into a graveyard from the battlefield, put an oil counter on this creature.\nWhenever this creature attacks, you may remove two oil counters from it. When you do, target creature can't block this turn.",
            ),
            (
                "Bold Plagiarist",
                "Creature — Vampire Rogue",
                Some("{2}{B}{B}"),
                Some(("3", "2")),
                "Flash\nWhenever an opponent puts one or more counters on a creature they control, they put the same number and kind of counters on this creature.",
            ),
            // Pillar 3: Pile-Splits & Zone-Ops
            (
                "Make an Example",
                "Sorcery",
                Some("{3}{B}"),
                None,
                "Each opponent separates the creatures they control into two piles. For each opponent, you choose one of their piles. Each opponent sacrifices the creatures in their chosen pile.",
            ),
            (
                "Do or Die",
                "Sorcery",
                Some("{1}{B}"),
                None,
                "Separate all creatures target player controls into two piles. Destroy all creatures in the pile of that player's choice. They can't be regenerated.",
            ),
            (
                "Whims of the Fates",
                "Sorcery",
                Some("{5}{R}"),
                None,
                "Starting with you, each player separates all permanents they control into three piles. Then each player chooses one of their piles at random and sacrifices those permanents.",
            ),
            (
                "Tasha's Hideous Laughter",
                "Sorcery",
                Some("{1}{U}{U}"),
                None,
                "Each opponent exiles cards from the top of their library until that player has exiled cards with total mana value 20 or greater.",
            ),
            (
                "Doomsday Excruciator",
                "Creature — Demon",
                Some("{B}{B}{B}{B}{B}{B}"),
                Some(("6", "6")),
                "Flying\nWhen this creature enters, if it was cast, each player exiles all but the bottom six cards of their library face down.\nAt the beginning of your upkeep, draw a card.",
            ),
            (
                "Fossil Find",
                "Sorcery",
                Some("{R/G}"),
                None,
                "Return a card at random from your graveyard to your hand, then reorder your graveyard as you choose.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 4 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn wave_c5_durations_delayed_triggers_and_steps_lower_and_validate() {
        let mut members: Vec<String> = test_vocab().members().to_vec();
        for extra in [
            "Alien",
            "Assassin",
            "Beast",
            "Bird",
            "Construct",
            "Dragon",
            "Efreet",
            "Hero",
            "Insect",
            "Mutant",
            "Phyrexian",
            "Rogue",
            "Scarecrow",
            "Spider",
            "Warlock",
            "Warrior",
        ] {
            if !members.iter().any(|m| m == extra) {
                members.push(extra.to_string());
            }
        }
        members.sort();
        let vocab = spellwake_contracts::creature_types::CreatureTypeVocabulary::new(
            "test".to_string(),
            [0u8; 32],
            members,
        )
        .expect("vocab");
        let cases = &[
            // Generic main phase (v2:step:generic-main-phase)
            (
                "Mana Drain",
                "Instant",
                Some("{U}{U}"),
                None,
                "Counter target spell. At the beginning of your next main phase, add an amount of {C} equal to that spell's mana value.",
            ),
            (
                "Chancellor of the Tangle",
                "Creature — Phyrexian Beast",
                Some("{4}{G}{G}{G}"),
                Some(("6", "7")),
                "You may reveal this card from your opening hand. If you do, at the beginning of your first main phase of the game, add {G}.\nReach, vigilance",
            ),
            // Skip next step durations (v2:skip-next-step-unexpected-duration)
            (
                "Moment of Silence",
                "Instant",
                Some("{W}"),
                None,
                "Target player skips their next combat phase this turn.",
            ),
            (
                "Elfhame Sanctuary",
                "Enchantment",
                Some("{1}{G}"),
                None,
                "At the beginning of your upkeep, you may search your library for a basic land card, reveal that card, put it into your hand, then shuffle. If you do, you skip your draw step this turn.",
            ),
            (
                "False Peace",
                "Sorcery",
                Some("{W}"),
                None,
                "Target player skips all combat phases of their next turn.",
            ),
            (
                "Empty City Ruse",
                "Sorcery",
                Some("{W}"),
                None,
                "Target opponent skips all combat phases of their next turn.",
            ),
            (
                "Savor the Moment",
                "Sorcery",
                Some("{1}{U}{U}"),
                None,
                "Take an extra turn after this one. Skip the untap step of that turn.",
            ),
            // Delayed event trigger intervening-if (v2:delayed-event-trigger-intervening-if)
            (
                "Xira, the Golden Sting",
                "Legendary Creature — Insect Assassin",
                Some("{1}{B}{R}{G}"),
                Some(("3", "3")),
                "Flying, haste\nWhenever Xira attacks, put an egg counter on another target creature without an egg counter on it. When that creature dies, if it has an egg counter on it, draw a card and create a 1/1 black Insect creature token with flying.",
            ),
            (
                "Fight for the Throne",
                "Sorcery",
                Some("{2}{G}"),
                None,
                "Put a +1/+1 counter on target creature you control. Then it fights target creature an opponent controls. When the creature an opponent controls dies this turn, if you control your commander, you become the monarch.",
            ),
            (
                "Vigorous Charge",
                "Instant",
                Some("{G}"),
                None,
                "Kicker {W}\nTarget creature gains trample until end of turn. Whenever that creature deals combat damage this turn, if this spell was kicked, you gain life equal to that damage.",
            ),
            // Delayed end-of-combat one-shot actions
            (
                "Clockwork Dragon",
                "Artifact Creature — Dragon",
                Some("{7}"),
                Some(("0", "0")),
                "Flying\nThis creature enters with six +1/+1 counters on it.\nWhenever this creature attacks or blocks, remove a +1/+1 counter from it at end of combat.\n{3}: Put a +1/+1 counter on this creature.",
            ),
            (
                "Clockwork Condor",
                "Artifact Creature — Bird",
                Some("{4}"),
                Some(("0", "0")),
                "Flying\nThis creature enters with three +1/+1 counters on it.\nWhenever this creature attacks or blocks, remove a +1/+1 counter from it at end of combat.",
            ),
            (
                "Wicker Warcrawler",
                "Artifact Creature — Scarecrow",
                Some("{5}"),
                Some(("6", "6")),
                "Whenever this creature attacks or blocks, put a -1/-1 counter on it at end of combat.",
            ),
            (
                "Frostweb Spider",
                "Snow Creature — Spider",
                Some("{2}{G}"),
                Some(("1", "3")),
                "Reach\nWhenever this creature blocks a creature with flying, put a +1/+1 counter on this creature at end of combat.",
            ),
            (
                "Teferi's Veil",
                "Enchantment",
                Some("{1}{U}"),
                None,
                "Whenever a creature you control attacks, it phases out at end of combat.",
            ),
            (
                "Fickle Efreet",
                "Creature — Efreet",
                Some("{3}{R}"),
                Some(("5", "2")),
                "Whenever this creature attacks or blocks, flip a coin at end of combat. If you lose the flip, an opponent gains control of this creature.",
            ),
            // BecomeBlocked duration (v2:become-blocked-unexpected-duration)
            (
                "Choking Vines",
                "Instant",
                Some("{X}{G}"),
                None,
                "Cast this spell only during the declare blockers step.\nX target attacking creatures become blocked. Choking Vines deals 1 damage to each of those creatures.",
            ),
            (
                "Trap Runner",
                "Creature — Human Soldier",
                Some("{2}{W}{W}"),
                Some(("2", "3")),
                "{T}: Target unblocked attacking creature becomes blocked. Activate only during combat after blockers are declared.",
            ),
            (
                "Curtain of Light",
                "Instant",
                Some("{1}{W}"),
                None,
                "Cast this spell only during combat after blockers are declared.\nTarget unblocked attacking creature becomes blocked.\nDraw a card.",
            ),
            (
                "Dazzling Beauty",
                "Instant",
                Some("{2}{W}"),
                None,
                "Cast this spell only during the declare blockers step.\nTarget unblocked attacking creature becomes blocked.\nDraw a card at the beginning of the next turn's upkeep.",
            ),
            (
                "Fog Patch",
                "Instant",
                Some("{1}{G}"),
                None,
                "Cast this spell only during the declare blockers step.\nAttacking creatures become blocked.",
            ),
            // Goad & ForAsLongAs durations
            (
                "Vislor Turlough",
                "Legendary Creature — Rogue",
                Some("{2}{B}"),
                Some(("2", "2")),
                "Deal with the Black Guardian — When Vislor Turlough enters, you may have an opponent gain control of it. If you do, it's goaded for as long as they control it.\nAt the beginning of your end step, draw a card, then you lose life equal to the number of cards in your hand.",
            ),
            (
                "Makeshift Mannequin",
                "Instant",
                Some("{3}{B}"),
                None,
                r#"Return target creature card from your graveyard to the battlefield with a mannequin counter on it. For as long as that creature has a mannequin counter on it, it has "When this creature becomes the target of a spell or ability, sacrifice it.""#,
            ),
            // Impulse play durations
            (
                "Victor Mancha, Runaway",
                "Legendary Artifact Creature — Human Hero",
                Some("{1}{R}{W}"),
                Some(("3", "3")),
                "When Victor Mancha enters, exile target card from your graveyard. You may play it for as long as you control Victor Mancha.",
            ),
            (
                "Lightning, Security Sergeant",
                "Legendary Creature — Human Soldier",
                Some("{1}{R}{W}"),
                Some(("3", "2")),
                "Menace\nWhenever Lightning deals combat damage to a player, exile the top card of your library. You may play that card for as long as you control Lightning.",
            ),
            (
                "Galvanic Relay",
                "Sorcery",
                Some("{2}{R}"),
                None,
                "Exile the top card of your library. During your next turn, you may play that card.\nStorm",
            ),
            (
                "Casey & Raph, Hotheads",
                "Legendary Creature — Human Mutant",
                Some("{2}{R}{G}"),
                Some(("4", "4")),
                "When Casey & Raph enter, choose one or both. Each mode must target a different player.\n• Target player exiles the top card of their library. Until that player's next end step, they may play that card without paying its mana cost.\n• Target player creates two Treasure tokens.",
            ),
            // PhaseOutUntil
            (
                "Out of Time",
                "Enchantment",
                Some("{1}{W}{W}"),
                None,
                "When this enchantment enters, untap all creatures, then those creatures phase out until this enchantment leaves the battlefield. Put a time counter on this enchantment for each creature that phased out this way.\nVanishing",
            ),
            (
                "The Moment",
                "Legendary Artifact",
                Some("{2}"),
                None,
                "At the beginning of your upkeep, put a time counter on The Moment.\n{2}, {T}: Untap target creature you control. It phases out until The Moment leaves the battlefield.\n{3}, {T}: Destroy each nonland permanent with mana value less than or equal to the number of time counters on The Moment. Then sacrifice The Moment. Activate only as a sorcery.",
            ),
            // StepOwner::ThatCombat & UntilEndOfThatTurn
            (
                "World at War",
                "Sorcery",
                Some("{3}{R}{R}"),
                None,
                "After the second main phase this turn, there's an additional combat phase followed by an additional main phase. At the beginning of that combat, untap all creatures that attacked this turn.\nRebound",
            ),
            (
                "Alchemist's Gambit",
                "Sorcery",
                Some("{1}{R}{R}"),
                None,
                "Cleave {4}{U}{U}{R}\nTake an extra turn after this one. During that turn, damage can't be prevented. [At the beginning of that turn's end step, you lose the game.]\nExile Alchemist's Gambit.",
            ),
        ];

        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 5 (C6) failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn wave_c6_compound_effects_turns_and_mutations_lower_and_validate() {
        let mut members: Vec<String> = test_vocab().members().to_vec();
        for extra in [
            "Angel", "Demon", "Dragon", "Goblin", "Ally", "Golem", "Nephilim", "Ogre", "Warlock",
            "Sphinx", "Time", "Lord", "Doctor", "Human", "Cleric", "Pirate", "Spirit", "Soldier",
            "Cat", "Troll", "Warrior", "Mutant", "Treefolk", "Scout", "Bird", "Bear", "Villain",
        ] {
            if !members.iter().any(|m| m == extra) {
                members.push(extra.to_string());
            }
        }
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab");
        let cases = [
            // Become Aura + Enchant
            (
                "Rageform",
                "Enchantment",
                Some("{2}{R}{R}"),
                None,
                "When this enchantment enters, it becomes an Aura with enchant creature. Manifest the top card of your library and attach this enchantment to it.\nEnchanted creature has double strike.",
            ),
            (
                "Cloudform",
                "Enchantment",
                Some("{1}{U}{U}"),
                None,
                "When this enchantment enters, it becomes an Aura with enchant creature. Manifest the top card of your library and attach this enchantment to it.\nEnchanted creature has flying and hexproof.",
            ),
            (
                "Lightform",
                "Enchantment",
                Some("{1}{W}{W}"),
                None,
                "When this enchantment enters, it becomes an Aura with enchant creature. Manifest the top card of your library and attach this enchantment to it.\nEnchanted creature has flying and lifelink.",
            ),
            // TurnControl
            (
                "Mindslaver",
                "Legendary Artifact",
                Some("{6}"),
                None,
                "{4}, {T}, Sacrifice Mindslaver: You control target player during that player's next turn.",
            ),
            (
                "Worst Fears",
                "Sorcery",
                Some("{7}{B}"),
                None,
                "You control target player during that player's next turn. Exile Worst Fears.",
            ),
            (
                "Sorin Markov",
                "Legendary Planeswalker — Sorin",
                Some("{3}{B}{B}{B}"),
                None,
                "+2: Sorin Markov deals 2 damage to any target and you gain 2 life.\n−3: Target opponent's life total becomes 10.\n−7: You control target player during that player's next turn.",
            ),
            // AdditionalStep
            (
                "Obeka, Splitter of Seconds",
                "Legendary Creature — Ogre Warlock",
                Some("{1}{U}{B}{R}"),
                Some(("2", "5")),
                "Menace\nWhenever Obeka deals combat damage to a player, you get that many additional upkeep steps after this phase.",
            ),
            (
                "Sphinx of the Second Sun",
                "Creature — Sphinx",
                Some("{6}{U}{U}"),
                Some(("6", "6")),
                "Flying\nAt the beginning of each of your postcombat main phases, there is an additional beginning phase after this phase.",
            ),
            (
                "Shadow of the Second Sun",
                "Enchantment — Aura",
                Some("{4}{U}{U}"),
                None,
                "Enchant player\nAt the beginning of each of enchanted player's postcombat main phases, there is an additional beginning phase after this phase.",
            ),
            (
                "The Ninth Doctor",
                "Legendary Creature — Time Lord Doctor",
                Some("{2}{U}{R}"),
                Some(("2", "4")),
                "Haste\nInto the TARDIS — Whenever The Ninth Doctor becomes untapped during your untap step, you get an additional upkeep step after this step.",
            ),
            (
                "Paradox Haze",
                "Enchantment — Aura",
                Some("{2}{U}"),
                None,
                "Enchant player\nAt the beginning of enchanted player's first upkeep each turn, that player gets an additional upkeep step after this step.",
            ),
            // RollDieAdd
            (
                "Diviner's Portent",
                "Instant",
                Some("{X}{U}{U}{U}"),
                None,
                "Roll a d20 and add the number of cards in your hand.\n1—14 | Draw X cards.\n15+ | Scry X, then draw X cards.",
            ),
            (
                "Revivify",
                "Instant",
                Some("{2}{W}{W}"),
                None,
                "Roll a d20 and add the number of creature cards in your graveyard that were put there from the battlefield this turn.\n1—14 | Return all creature cards in your graveyard that were put there from the battlefield this turn to your hand.\n15+ | Return those cards from your graveyard to the battlefield.",
            ),
            (
                "Gale's Redirection",
                "Instant",
                Some("{3}{U}{U}"),
                None,
                "Exile target spell, then roll a d20 and add that spell's mana value.\n1—14 | You may cast the exiled card for as long as it remains exiled, and you may spend mana as though it were mana of any color to cast that spell.\n15+ | You may cast the exiled card without paying its mana cost for as long as it remains exiled.",
            ),
            (
                "Song of Inspiration",
                "Instant",
                Some("{3}{G}"),
                None,
                "Choose up to two target permanent cards in your graveyard. Roll a d20 and add the total mana value of those cards.\n1—14 | Return those cards to your hand.\n15+ | Return those cards to your hand. You gain life equal to their total mana value.",
            ),
            // Planeswalk + ChaosEnsues
            (
                "Start the TARDIS",
                "Sorcery",
                Some("{1}{U}"),
                None,
                "Surveil 2, then draw a card. You may planeswalk.\nJump-start",
            ),
            (
                "Path of the Enigma",
                "Sorcery",
                Some("{5}{U}"),
                None,
                "Target player draws four cards.\nWill of the Planeswalkers — Starting with you, each player votes for planeswalk or chaos. If planeswalk gets more votes, planeswalk. If chaos gets more votes or the vote is tied, chaos ensues.",
            ),
            (
                "Path of the Animist",
                "Sorcery",
                Some("{3}{G}"),
                None,
                "Search your library for up to two basic land cards, put them onto the battlefield tapped, then shuffle.\nWill of the Planeswalkers — Starting with you, each player votes for planeswalk or chaos. If planeswalk gets more votes, planeswalk. If chaos gets more votes or the vote is tied, chaos ensues.",
            ),
            (
                "Path of the Ghosthunter",
                "Sorcery",
                Some("{X}{W}{W}"),
                None,
                "Create X 1/1 white Spirit creature tokens with flying.\nWill of the Planeswalkers — Starting with you, each player votes for planeswalk or chaos. If planeswalk gets more votes, planeswalk. If chaos gets more votes or the vote is tied, chaos ensues.",
            ),
            // Secret vote
            (
                "Truth or Consequences",
                "Sorcery",
                Some("{2}{U}{R}"),
                None,
                "Secret council — Each player secretly votes for truth or consequences, then those votes are revealed. You draw cards equal to the number of truth votes. Then choose an opponent at random. Truth or Consequences deals 3 damage to that player for each consequences vote.",
            ),
            // EntersTappedAndAttacking defending
            (
                "Kaalia of the Vast",
                "Legendary Creature — Human Cleric",
                Some("{1}{R}{W}{B}"),
                Some(("2", "2")),
                "Flying\nWhenever Kaalia attacks an opponent, you may put an Angel, Demon, or Dragon creature card from your hand onto the battlefield tapped and attacking that opponent.",
            ),
            (
                "Zara, Renegade Recruiter",
                "Legendary Creature — Human Pirate",
                Some("{3}{U}{R}"),
                Some(("4", "3")),
                "Flying\nWhenever Zara attacks, look at defending player's hand. You may put a creature card from it onto the battlefield under your control tapped and attacking that player or a planeswalker they control. Return that creature to its owner's hand at the beginning of the next end step.",
            ),
            // CopyForEachOther
            (
                "Zada, Hedron Grinder",
                "Legendary Creature — Goblin Ally",
                Some("{3}{R}"),
                Some(("3", "3")),
                "Whenever you cast an instant or sorcery spell that targets only Zada, copy that spell for each other creature you control that the spell could target. Each copy targets a different one of those creatures.",
            ),
            (
                "Mirrorwing Dragon",
                "Creature — Dragon",
                Some("{3}{R}{R}"),
                Some(("4", "5")),
                "Flying\nWhenever a player casts an instant or sorcery spell that targets only this creature, that player copies that spell for each other creature they control that the spell could target. Each copy targets a different one of those creatures.",
            ),
            (
                "Precursor Golem",
                "Artifact Creature — Golem",
                Some("{5}"),
                Some(("3", "3")),
                "When this creature enters, create two 3/3 colorless Golem artifact creature tokens.\nWhenever a player casts an instant or sorcery spell that targets only a single Golem, that player copies that spell for each other Golem that spell could target. Each copy targets a different one of those Golems.",
            ),
            (
                "Ink-Treader Nephilim",
                "Creature — Nephilim",
                Some("{R}{G}{W}{U}"),
                Some(("3", "3")),
                "Whenever a player casts an instant or sorcery spell, if that spell targets only this creature, copy the spell for each other creature that spell could target. Each copy targets a different one of those creatures.",
            ),
            (
                "Radiate",
                "Instant",
                Some("{3}{R}{R}"),
                None,
                "Choose target instant or sorcery spell that targets only a single permanent or player. Copy that spell for each other permanent or player the spell could target. Each copy targets a different one of those permanents and players.",
            ),
            // Friend or Foe
            (
                "Pir's Whim",
                "Sorcery",
                Some("{3}{G}"),
                None,
                "For each player, choose friend or foe. Each friend searches their library for a land card, puts it onto the battlefield tapped, then shuffles. Each foe sacrifices an artifact or enchantment of their choice.",
            ),
            (
                "Virtus's Maneuver",
                "Sorcery",
                Some("{2}{B}"),
                None,
                "For each player, choose friend or foe. Each friend returns a creature card from their graveyard to their hand. Each foe sacrifices a creature of their choice.",
            ),
            (
                "Zndrsplt's Judgment",
                "Sorcery",
                Some("{4}{U}"),
                None,
                "For each player, choose friend or foe. Each friend creates a token that's a copy of a creature they control. Each foe returns a creature they control to its owner's hand.",
            ),
            // ReplacePrevious counter-spell + ForEach player-who-cant
            (
                "Delay",
                "Instant",
                Some("{1}{U}"),
                None,
                "Counter target spell. If the spell is countered this way, exile it with three time counters on it instead of putting it into its owner's graveyard. If it doesn't have suspend, it gains suspend.",
            ),
            (
                "Hinder",
                "Instant",
                Some("{1}{U}{U}"),
                None,
                "Counter target spell. If that spell is countered this way, put that card on your choice of the top or bottom of its owner's library instead of into that player's graveyard.",
            ),
            (
                "Liliana, Waker of the Dead",
                "Legendary Planeswalker — Liliana",
                Some("{2}{B}{B}"),
                None,
                "+1: Each player discards a card. Each opponent who can't loses 3 life.\n−3: Target creature gets -X/-X until end of turn, where X is the number of cards in your graveyard.\n−7: You get an emblem with \"At the beginning of combat on your turn, put target creature card from a graveyard onto the battlefield under your control. It gains haste.\"",
            ),
            (
                "Kynaios and Tiro of Meletis",
                "Legendary Creature — Human Soldier",
                Some("{R}{G}{W}{U}"),
                Some(("2", "8")),
                "At the beginning of your end step, draw a card. Each player may put a land card from their hand onto the battlefield, then each opponent who didn't draws a card.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            if type_line.contains("Planeswalker") {
                let input = crate::custom_card::CustomCardCompileInput {
                    layout: "normal".to_string(),
                    rarity: "mythic".to_string(),
                    faces: vec![crate::custom_card::CustomCardFaceRules {
                        name: name.to_string(),
                        mana_cost: mana_cost.map(ToString::to_string),
                        type_line: type_line.to_string(),
                        oracle_text: oracle.to_string(),
                        power: None,
                        toughness: None,
                        loyalty: Some("4".to_string()),
                        defense: None,
                        color_indicator: None,
                    }],
                };
                let compiled = crate::custom_card::compile_custom_card(&input, &vocab);
                match compiled.program {
                    Some(prog) => {
                        if let Err(err) = prog.validate(&vocab) {
                            failures.push(format!("{name}: validate err = {err:?}"));
                        }
                    }
                    None => {
                        failures.push(format!(
                            "{name}: lower err = {:?}",
                            compiled.report.diagnostics
                        ));
                    }
                }
                continue;
            }
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 6 (C5) failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn wave_a6_unified_turn_history_and_filter_sweep() {
        let vocab = test_vocab();
        let cases = &[
            // Anti-bloat refactor regression: GraveyardPositionFilter (CardsAboveInGraveyard)
            (
                "Ashen Ghoul",
                "Creature — Zombie",
                Some("{3}{B}"),
                Some(("3", "1")),
                "Haste\n{B}: Return this card from your graveyard to the battlefield. Activate only during your upkeep and only if three or more creature cards are above this card.",
            ),
            // A1: prior-action-kind
            (
                "Rakdos, the Showstopper",
                "Legendary Creature — Human",
                Some("{4}{B}{R}"),
                Some(("6", "6")),
                "Flying, trample\nWhen Rakdos enters, flip a coin for each creature that isn't a Goblin, Elf, or Zombie. Destroy each creature whose coin comes up tails.",
            ),
            (
                "Thunderwave",
                "Sorcery",
                Some("{2}{R}{R}"),
                None,
                "Roll a d20.\n1—9 | Thunderwave deals 3 damage to each creature.\n10—19 | You may choose a creature. Thunderwave deals 3 damage to each creature not chosen this way.\n20 | Thunderwave deals 6 damage to each creature your opponents control.",
            ),
            (
                "Swallow Whole",
                "Sorcery",
                Some("{W}"),
                None,
                "As an additional cost to cast this spell, tap an untapped creature you control.\nExile target tapped creature. Put a +1/+1 counter on the creature tapped to pay this spell's additional cost.",
            ),
            (
                "Rise and Shine",
                "Sorcery",
                Some("{1}{U}"),
                None,
                "Target noncreature artifact you control becomes a 0/0 artifact creature. Put four +1/+1 counters on each artifact that became a creature this way.\nOverload {4}{U}{U}",
            ),
            (
                "Golden Argosy",
                "Legendary Artifact — Vehicle",
                Some("{4}"),
                Some(("3", "6")),
                "Whenever Golden Argosy attacks, exile each creature that crewed it this turn. Return them to the battlefield tapped under their owner's control at the beginning of the next end step.\nCrew 1",
            ),
            // A1: among-prior-cards
            (
                "Spirit of Resilience",
                "Creature — Spirit",
                Some("{2}{G}"),
                Some(("2", "2")),
                "Whenever one or more cards leave your graveyard, put a +1/+1 counter on this creature, then you may have this creature become a copy of an artifact or creature card from among those cards until end of turn.",
            ),
            // A1: attacked-player-this-turn
            (
                "Scourge of the Throne",
                "Creature — Goblin",
                Some("{4}{R}{R}"),
                Some(("5", "5")),
                "Flying\nDethrone\nWhenever this creature attacks for the first time each turn, if it's attacking the player with the most life or tied for most life, untap all attacking creatures. After this phase, there is an additional combat phase.",
            ),
            // Stickers (StickerKindFilter)
            (
                "Proficient Pyrodancer",
                "Creature — Goblin",
                Some("{2}{R}"),
                Some(("3", "2")),
                "When this creature enters, you may put an art sticker on a nonland permanent you own.\n{2}{R}: Another target creature with an art sticker on it gets +2/+0 and gains menace until end of turn.",
            ),
            // TurnEventMetric: TappedLandForMana & VotedRelativeToController
            (
                "Desolation",
                "Enchantment",
                Some("{1}{B}{B}"),
                None,
                "At the beginning of each end step, each player who tapped a land for mana this turn sacrifices a land of their choice. This enchantment deals 2 damage to each player who sacrificed a Plains this way.",
            ),
            (
                "Model of Unity",
                "Artifact",
                Some("{3}"),
                None,
                "Whenever players finish voting, you and each opponent who voted for a choice you voted for may scry 2.\n{T}: Add one mana of any color.",
            ),
            (
                "Grudge Keeper",
                "Creature — Zombie",
                Some("{1}{B}"),
                Some(("2", "1")),
                "Whenever players finish voting, each opponent who voted for a choice you didn't vote for loses 2 life.",
            ),
            // Relational property sharing
            (
                "Mechanized Production",
                "Enchantment — Aura",
                Some("{2}{U}{U}"),
                None,
                "Enchant artifact you control\nAt the beginning of your upkeep, create a token that's a copy of enchanted artifact. Then if you control eight or more artifacts with the same name as one another, you win the game.",
            ),
            (
                "Chrome Replicator",
                "Artifact Creature — Goblin",
                Some("{5}"),
                Some(("4", "4")),
                "When this creature enters, if you control two or more nonland, nontoken permanents with the same name as one another, create a 4/4 colorless Goblin artifact creature token.",
            ),
            (
                "Mitotic Manipulation",
                "Sorcery",
                Some("{1}{U}{U}"),
                None,
                "Look at the top seven cards of your library. You may put one of those cards onto the battlefield if it has the same name as a permanent. Put the rest on the bottom of your library in any order.",
            ),
            // Turn history: TappedForSourceAbilitiesThisTurn
            (
                "Vodalian War Machine",
                "Creature — Human",
                Some("{1}{U}{U}"),
                Some(("0", "4")),
                "Defender\nTap an untapped Elf you control: This creature can attack this turn as though it didn't have defender.\nTap an untapped Elf you control: This creature gets +2/+1 until end of turn.\nWhen this creature dies, destroy all Elves tapped this turn to pay for its abilities.",
            ),
        ];

        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A6 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn wave_c7_long_tail_special_mechanics_lower_and_validate() {
        let mut members: Vec<String> = test_vocab().members().to_vec();
        for extra in [
            "Horse", "Bird", "Insect", "Beast", "Zombie", "Goblin", "Efreet", "Mutant", "Ninja",
            "Turtle", "Spirit", "Dragon", "Human", "Rogue", "Wizard", "Warrior",
        ] {
            if !members.iter().any(|m| m == extra) {
                members.push(extra.to_string());
            }
        }
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab");
        let cases = [
            // DealDamage ReplacePrevious SelfObject source anaphora
            (
                "Frost Bite",
                "Snow Instant",
                Some("{R}"),
                None,
                "Frost Bite deals 2 damage to target creature or planeswalker. If you control three or more snow permanents, it deals 3 damage instead.",
            ),
            (
                "Court of Ire",
                "Enchantment",
                Some("{3}{R}{R}"),
                None,
                "When this enchantment enters, you become the monarch.\nAt the beginning of your upkeep, this enchantment deals 2 damage to any target. If you're the monarch, it deals 7 damage instead.",
            ),
            (
                "Slaying Fire",
                "Instant",
                Some("{2}{R}"),
                None,
                "Slaying Fire deals 3 damage to any target.\nAdamant — If at least three red mana was spent to cast this spell, it deals 4 damage instead.",
            ),
            // AbilityCounterCap fusion
            (
                "Clockwork Steed",
                "Artifact Creature — Horse",
                Some("{4}"),
                Some(("0", "3")),
                "This creature enters with four +1/+0 counters on it.\nThis creature can't be blocked by artifact creatures.\nAt end of combat, if this creature attacked or blocked this combat, remove a +1/+0 counter from it.\n{X}, {T}: Put up to X +1/+0 counters on this creature. This ability can't cause the total number of +1/+0 counters on this creature to be greater than four. Activate only during your upkeep.",
            ),
            (
                "Clockwork Avian",
                "Artifact Creature — Bird",
                Some("{5}"),
                Some(("0", "4")),
                "Flying\nThis creature enters with four +1/+0 counters on it.\nAt end of combat, if this creature attacked or blocked this combat, remove a +1/+0 counter from it.\n{X}, {T}: Put up to X +1/+0 counters on this creature. This ability can't cause the total number of +1/+0 counters on this creature to be greater than four. Activate only during your upkeep.",
            ),
            // PlayerActionKind::DoTheSame (Curse cycle)
            (
                "Curse of Disturbance",
                "Enchantment — Aura Curse",
                Some("{2}{B}"),
                None,
                "Enchant player\nWhenever enchanted player is attacked, create a 2/2 black Zombie creature token. Each opponent attacking that player does the same.",
            ),
            (
                "Curse of Vitality",
                "Enchantment — Aura Curse",
                Some("{2}{W}"),
                None,
                "Enchant player\nWhenever enchanted player is attacked, you gain 2 life. Each opponent attacking that player does the same.",
            ),
            (
                "Curse of Verbosity",
                "Enchantment — Aura Curse",
                Some("{2}{U}"),
                None,
                "Enchant player\nWhenever enchanted player is attacked, you draw a card. Each opponent attacking that player does the same.",
            ),
            // RuleRestrictionKind::CantBeCopied on spells
            (
                "Display of Power",
                "Instant",
                Some("{1}{R}{R}"),
                None,
                "This spell can't be copied.\nCopy any number of target instant and/or sorcery spells. You may choose new targets for the copies.",
            ),
            // CoinFlipMode::Count + ForEachDomain::CoinFlipOutcome
            (
                "Goblin Traprunner",
                "Creature — Goblin",
                Some("{3}{R}"),
                Some(("4", "2")),
                "Whenever this creature attacks, flip three coins. For each flip you win, create a 1/1 red Goblin creature token that's tapped and attacking.",
            ),
            (
                "Yusri, Fortune's Flame",
                "Legendary Creature — Efreet",
                Some("{1}{U}{R}"),
                Some(("2", "3")),
                "Flying\nWhenever Yusri attacks, choose a number between 1 and 5. Flip that many coins. For each flip you win, draw a card. For each flip you lose, Yusri deals 2 damage to you. If you won five flips this way, you may cast spells from your hand without paying their mana costs this turn.",
            ),
            // Two-pass ForEachPlayerWhoDoes (EachPlayer -> EachOpponent)
            (
                "Snort",
                "Sorcery",
                Some("{3}{R}"),
                None,
                "Each player may discard their hand and draw five cards. Then Snort deals 5 damage to each opponent who discarded their hand this way.\nFlashback {5}{R}",
            ),
            // EntersTappedAndAttacking follow-up fusion
            (
                "The Last Ronin's Technique",
                "Sorcery",
                Some("{3}{W}"),
                None,
                "Sneak {1}{W}\nCreate three 1/1 white Ninja Turtle Spirit creature tokens. If this spell's sneak cost was paid, they enter tapped and attacking.",
            ),
            (
                "Thousand-Faced Shadow",
                "Creature — Human Ninja",
                Some("{U}"),
                Some(("1", "1")),
                "Ninjutsu {2}{U}{U}\nFlying\nWhen this creature enters from your hand, if it's attacking, create a token that's a copy of another target attacking creature. The token enters tapped and attacking.",
            ),
            // Retarget on stack entry / copy followup
            (
                "Wyll's Reversal",
                "Instant",
                Some("{2}{R}"),
                None,
                "Choose target spell or ability with one or more targets. Roll a d20 and add the greatest power among creatures you control.\n1—14 | You may choose new targets for that spell or ability.\n15+ | Copy that spell or ability. You may choose new targets for the copy.",
            ),
            // Secret of Bloodbending (ControlPlayerDuring -> ControlPlayerNextTurn ReplacePrevious)
            (
                "Secret of Bloodbending",
                "Sorcery — Lesson",
                Some("{3}{U}{U}"),
                None,
                "As an additional cost to cast this spell, you may waterbend {10}.\nYou control target opponent during their next combat phase. If this spell's additional cost was paid, you control that player during their next turn instead.\nExile Secret of Bloodbending.",
            ),
            // Skullscorch (UnlessEffect with player target)
            (
                "Skullscorch",
                "Sorcery",
                Some("{R}{R}"),
                None,
                "Target player discards two cards at random unless that player has Skullscorch deal 4 damage to them.",
            ),
            // ForEachDomain::ColorAmong(default) WUBRG unroll
            (
                "All Suns' Dawn",
                "Sorcery",
                Some("{4}{G}"),
                None,
                "For each color, return up to one target card of that color from your graveyard to your hand. Exile All Suns' Dawn.",
            ),
            (
                "Rogues' Gallery",
                "Sorcery",
                Some("{2}{B}"),
                None,
                "For each color, return up to one target creature card of that color from your graveyard to your hand.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                    if name == "Display of Power" {
                        assert!(
                            prog.cannot_be_copied,
                            "Display of Power must set cannot_be_copied"
                        );
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 7 (C7) failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_a_wave_a7_value_filter_condition_sweep() {
        let vocab = test_vocab();
        #[allow(clippy::type_complexity)]
        let cases = &[
            // ObjectTurnHistory::AttackedBattleThisTurn
            (
                "War Historian",
                "Creature — Human Soldier",
                Some("{2}{G}"),
                Some(("3", "3")),
                "Reach\nThis creature has indestructible as long as it attacked a battle this turn.",
            ),
            (
                "War-Trained Slasher",
                "Creature — Goblin",
                Some("{3}{R}"),
                Some(("4", "3")),
                "Menace\nWhenever this creature attacks a battle, double its power until end of turn.",
            ),
            (
                "Thrashing Frontliner",
                "Creature — Goblin",
                Some("{1}{R}"),
                Some(("2", "2")),
                "Trample\nWhenever this creature attacks a battle, it gets +1/+1 until end of turn.",
            ),
            // ObjectTurnHistory::NthSpellCastThisTurn
            (
                "Codespell Cleric",
                "Creature — Human Soldier",
                Some("{W}"),
                Some(("1", "1")),
                "Vigilance\nWhen this creature enters, if it was the second spell you cast this turn, put a +1/+1 counter on target creature.",
            ),
            (
                "Alania, Divergent Storm",
                "Legendary Creature — Goblin",
                Some("{3}{U}{R}"),
                Some(("3", "5")),
                "Whenever you cast a spell, if it's the first instant spell, the first sorcery spell, or the first Goblin spell other than Alania you've cast this turn, you may have target opponent draw a card. If you do, copy that spell. You may choose new targets for the copy.",
            ),
            (
                "Vengevine",
                "Creature — Elf",
                Some("{2}{G}{G}"),
                Some(("4", "3")),
                "Haste\nWhenever you cast a spell, if it's the second creature spell you cast this turn, you may return this card from your graveyard to the battlefield.",
            ),
            // ObjectStatKind::ManaSymbolsOfColor (Chroma)
            (
                "Fiery Bombardment",
                "Enchantment",
                Some("{1}{R}"),
                None,
                "Chroma — {2}, Sacrifice a creature: This enchantment deals damage to any target equal to the number of red mana symbols in the sacrificed creature's mana cost.",
            ),
            // MaxDamageDealtBySingleSourceThisTurn unconstrained/any_permanent
            (
                "Impact Resonance",
                "Instant",
                Some("{1}{R}"),
                None,
                "Impact Resonance deals X damage divided as you choose among any number of target creatures, where X is the greatest amount of damage dealt by a source to a permanent or player this turn.",
            ),
            // PriorDifference + Discover last_zone_put + POWER_GREATER_THAN_BASE loop
            (
                "Hit the Mother Lode",
                "Sorcery",
                Some("{4}{R}{R}{R}"),
                None,
                "Discover 10. If the discovered card's mana value is less than 10, create a number of tapped Treasure tokens equal to the difference.",
            ),
            (
                "Sovereign Okinec Ahau",
                "Legendary Creature — Human Soldier",
                Some("{2}{G}{W}"),
                Some(("3", "4")),
                "Ward {2}\nWhenever Sovereign Okinec Ahau attacks, for each creature you control with power greater than that creature's base power, put a number of +1/+1 counters on that creature equal to the difference.",
            ),
            // Additional cost exiled/revealed card stat + multi-zone commander stat
            (
                "Draconic Intervention",
                "Sorcery",
                Some("{2}{R}{R}"),
                None,
                "As an additional cost to cast this spell, exile an instant or sorcery card from your graveyard.\nDraconic Intervention deals X damage to each non-Goblin creature, where X is the exiled card's mana value. If a creature dealt damage this way would die this turn, exile it instead.\nExile Draconic Intervention.",
            ),
            (
                "Dragon's Fire",
                "Instant",
                Some("{1}{R}"),
                None,
                "As an additional cost to cast this spell, you may reveal a Goblin card from your hand or choose a Goblin you control.\nDragon's Fire deals 3 damage to target creature or planeswalker. If you revealed a Goblin card or chose a Goblin as you cast this spell, Dragon's Fire deals damage equal to the power of that card or creature instead.",
            ),
            (
                "Monstrous Emergence",
                "Sorcery",
                Some("{1}{G}"),
                None,
                "As an additional cost to cast this spell, choose a creature you control or reveal a creature card from your hand.\nMonstrous Emergence deals damage equal to the power of the creature you chose or the card you revealed to target creature.",
            ),
            (
                "Rashmi and Ragavan",
                "Legendary Creature — Elf",
                Some("{2}{G}{U}"),
                Some(("3", "4")),
                "Whenever you cast your first spell during each of your turns, exile the top card of target opponent's library and create a Treasure token. Then you may cast the exiled card without paying its mana cost if its mana value is less than the number of artifacts you control. If you don't cast it this way, put it into its owner's hand.",
            ),
            (
                "Stinging Study",
                "Instant",
                Some("{4}{B}"),
                None,
                "You draw X cards and you lose X life, where X is the mana value of a commander you own on the battlefield or in the command zone.",
            ),
        ];

        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A7 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn wave_c8_cross_lane_sweep_lower_and_validate() {
        let mut members: Vec<String> = test_vocab().members().to_vec();
        for extra in [
            "Human",
            "Wizard",
            "Warrior",
            "Construct",
            "Eldrazi",
            "Sliver",
            "Demon",
            "Primarch",
            "Astartes",
            "Phoenix",
            "Minotaur",
            "Soldier",
            "Elf",
            "Cleric",
        ] {
            if !members.iter().any(|m| m == extra) {
                members.push(extra.to_string());
            }
        }
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab");
        let cases = [
            // PayObjectManaCost in lower_unless (v2:optional-nested-control-flow)
            (
                "Disruption Aura",
                "Enchantment — Aura",
                Some("{2}{U}"),
                None,
                "Enchant artifact\nEnchanted artifact has \"At the beginning of your upkeep, sacrifice this artifact unless you pay its mana cost.\"",
            ),
            (
                "Essence Leak",
                "Enchantment — Aura",
                Some("{U}"),
                None,
                "Enchant permanent\nAs long as enchanted permanent is red or green, it has \"At the beginning of your upkeep, sacrifice this permanent unless you pay its mana cost.\"",
            ),
            (
                "Pendrell Flux",
                "Enchantment — Aura",
                Some("{1}{U}"),
                None,
                "Enchant creature\nEnchanted creature has \"At the beginning of your upkeep, sacrifice this creature unless you pay its mana cost.\"",
            ),
            (
                "Tariff",
                "Sorcery",
                Some("{1}{W}"),
                None,
                "Each player sacrifices the creature they control with the greatest mana value unless they pay that creature's mana cost. If two or more creatures a player controls are tied for greatest, that player chooses one.",
            ),
            // Stack-entry copy + retarget (v2:retarget-non-target-subject + Hive Mind + Wyll's Reversal)
            (
                "Bill Potts",
                "Legendary Creature — Human",
                Some("{3}{R}"),
                Some(("2", "3")),
                "Whenever you cast an instant or sorcery spell that targets only Bill Potts or activate an ability that targets only Bill Potts, copy that spell or ability. You may choose new targets for the copy. This ability triggers only once each turn.\nDoctor's companion",
            ),
            (
                "Pit Automaton",
                "Artifact Creature — Construct",
                Some("{2}"),
                Some(("0", "4")),
                "Defender\n{T}: Add {C}{C}. Spend this mana only to activate abilities.\n{2}, {T}: When you next activate an exhaust ability that isn't a mana ability this turn, copy it. You may choose new targets for the copy.",
            ),
            (
                "Wyll's Reversal",
                "Instant",
                Some("{2}{R}"),
                None,
                "Choose target spell or ability with one or more targets. Roll a d20 and add the greatest power among creatures you control.\n1—14 | You may choose new targets for that spell or ability.\n15+ | You may choose new targets for that spell or ability, then copy it. You may choose new targets for the copy.",
            ),
            (
                "Hive Mind",
                "Enchantment",
                Some("{5}{U}"),
                None,
                "Whenever a player casts an instant or sorcery spell, each other player copies that spell. Each of those players may choose new targets for their copy.",
            ),
            (
                "Repeated Reverberation",
                "Instant",
                Some("{2}{R}{R}"),
                None,
                "When you next cast an instant spell, cast a sorcery spell, or activate a loyalty ability this turn, copy that spell or ability twice. You may choose new targets for the copies.",
            ),
            // BalanceKeepFewest + RepeatProcessSameWay
            (
                "Balance",
                "Sorcery",
                Some("{1}{W}"),
                None,
                "Each player chooses a number of lands they control equal to the number of lands controlled by the player who controls the fewest, then sacrifices the rest. Players discard cards and sacrifice creatures the same way.",
            ),
            (
                "Balancing Act",
                "Sorcery",
                Some("{2}{W}{W}"),
                None,
                "Each player chooses a number of permanents they control equal to the number of permanents controlled by the player who controls the fewest, then sacrifices the rest. Each player discards cards the same way.",
            ),
            (
                "Restore Balance",
                "Sorcery",
                None,
                None,
                "Suspend 6—{W}\nEach player chooses a number of lands they control equal to the number of lands controlled by the player who controls the fewest, then sacrifices the rest. Players sacrifice creatures and discard cards the same way.",
            ),
            (
                "Magus of the Balance",
                "Creature — Human Wizard",
                Some("{1}{W}"),
                Some(("2", "2")),
                "{4}{W}, {T}, Sacrifice this creature: Each player chooses a number of lands they control equal to the number of lands controlled by the player who controls the fewest, then sacrifices the rest. Players discard cards and sacrifice creatures the same way.",
            ),
            // Bounded optional {X} payment (XMaxBound)
            (
                "Mortarion, Daemon Primarch",
                "Legendary Creature — Demon Primarch",
                Some("{5}{B}"),
                Some(("5", "6")),
                "Flying\nPrimarch of the Death Guard — At the beginning of your end step, you may pay {X}. If you do, create X 2/2 black Astartes Warrior creature tokens with menace. X can't be greater than the amount of life you lost this turn.",
            ),
            (
                "Shanna, Purifying Blade",
                "Legendary Creature — Human Warrior",
                Some("{G}{W}{U}"),
                Some(("3", "3")),
                "Lifelink\nAt the beginning of your end step, you may pay {X}. If you do, draw X cards. X can't be greater than the amount of life you gained this turn.",
            ),
            (
                "Well of Lost Dreams",
                "Artifact",
                Some("{4}"),
                None,
                "Whenever you gain life, you may pay {X}, where X is less than or equal to the amount of life you gained. If you do, draw X cards.",
            ),
            // Promise of Loyalty (choose counter + sacrifice the rest)
            (
                "Promise of Loyalty",
                "Sorcery",
                Some("{4}{W}"),
                None,
                "Each player puts a vow counter on a creature they control and sacrifices the rest. Each of those creatures can't attack you or planeswalkers you control for as long as it has a vow counter on it.",
            ),
            // Jaya's Phoenix (loyalty ability copy + retarget)
            (
                "Jaya's Phoenix",
                "Creature — Phoenix",
                Some("{4}{R}"),
                Some(("3", "3")),
                "Flying, haste\nWhenever this creature deals combat damage to a player or planeswalker, copy the next loyalty ability you activate this turn when you activate it. You may choose new targets for the copy.",
            ),
            // Compound permanent-or-player in PreventDamage (Cautery Sliver)
            (
                "Cautery Sliver",
                "Creature — Sliver",
                Some("{R}{W}"),
                Some(("2", "2")),
                "All Slivers have \"{1}, Sacrifice this permanent: This permanent deals 1 damage to any target.\"\nAll Slivers have \"{1}, Sacrifice this permanent: Prevent the next 1 damage that would be dealt to target player, planeswalker, or Sliver creature this turn.\"",
            ),
        ];

        let mut failures = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 8 (C8) failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_b_wave_b7_tail_lower_and_validate() {
        let mut members = vec![
            "Angel".to_string(),
            "Construct".to_string(),
            "Demon".to_string(),
            "Elemental".to_string(),
            "Giant".to_string(),
            "Hero".to_string(),
            "Horror".to_string(),
            "Human".to_string(),
            "Hydra".to_string(),
            "Ninja".to_string(),
            "Ogre".to_string(),
            "Ooze".to_string(),
            "Phoenix".to_string(),
            "Rat".to_string(),
            "Shaman".to_string(),
            "Shapeshifter".to_string(),
            "Sphinx".to_string(),
            "Spider".to_string(),
            "Spirit".to_string(),
            "Squirrel".to_string(),
            "Symbiote".to_string(),
            "Warlock".to_string(),
            "Wizard".to_string(),
            "Zombie".to_string(),
        ];
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("lane-b-w7-test-vocab".to_string(), [0u8; 32], members)
                .expect("lane b w7 vocab");

        let cases = &[
            // Mana rules
            (
                "Consume Spirit",
                "Sorcery",
                Some("{X}{1}{B}"),
                None,
                "Spend only black mana on X.\nConsume Spirit deals X damage to any target and you gain X life.",
            ),
            (
                "Throne of Eldraine",
                "Legendary Artifact",
                Some("{5}"),
                None,
                "As Throne of Eldraine enters, choose a color.\n{T}: Add four mana of the chosen color. Spend this mana only to cast monocolored spells of that color.\n{3}, {T}: Draw two cards. Spend only mana of the chosen color to activate this ability.",
            ),
            (
                "Cavern of Souls",
                "Land",
                None,
                None,
                "As this land enters, choose a creature type.\n{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a creature spell of the chosen type, and that spell can't be countered.",
            ),
            (
                "Séance Board",
                "Artifact",
                Some("{2}"),
                None,
                "Morbid — At the beginning of each end step, if a creature died this turn, put a soul counter on this artifact.\n{T}: Add X mana of any one color, where X is the number of soul counters on this artifact. Spend this mana only to cast instant, sorcery, Demon, and Spirit spells.",
            ),
            (
                "Niko Defies Destiny",
                "Enchantment — Saga",
                Some("{1}{W}{U}"),
                None,
                "I — You gain 2 life for each foretold card you own in exile.\nII — Add {W}{U}. Spend this mana only to foretell cards or cast spells that have foretell.\nIII — Return target card with foretell from your graveyard to your hand.",
            ),
            // Static subject selectors
            (
                "Kaya, Bane of the Dead (static)",
                "Enchantment",
                Some("{3}{W/B}{W/B}{W/B}"),
                None,
                "Your opponents and permanents your opponents control with hexproof can be the targets of spells and abilities you control as though they didn't have hexproof.",
            ),
            (
                "Abuelo's Awakening",
                "Sorcery",
                Some("{X}{3}{W}"),
                None,
                "Return target artifact or non-Aura enchantment card from your graveyard to the battlefield with X additional +1/+1 counters on it. It's a 1/1 Spirit creature with flying in addition to its other types.",
            ),
            (
                "Become Anonymous",
                "Instant",
                Some("{2}{U}{U}"),
                None,
                "Exile target nontoken creature you own and the top two cards of your library in a face-down pile, shuffle that pile, then cloak those cards. They enter tapped.",
            ),
            (
                "Perennation",
                "Sorcery",
                Some("{3}{W}{B}{G}"),
                None,
                "Return target permanent card from your graveyard to the battlefield with a hexproof counter and an indestructible counter on it.",
            ),
            // Retarget non-target subject (copy + choose new targets)
            (
                "Bill Potts",
                "Legendary Creature — Human",
                Some("{3}{R}"),
                Some(("3", "2")),
                "Whenever you cast an instant or sorcery spell that targets only Bill Potts or activate an ability that targets only Bill Potts, copy that spell or ability. You may choose new targets for the copy. This ability triggers only once each turn.",
            ),
            (
                "Pit Automaton",
                "Artifact Creature — Construct",
                Some("{2}"),
                Some(("0", "4")),
                "Defender\n{T}: Add {C}{C}. Spend this mana only to activate abilities.\n{2}, {T}: When you next activate an exhaust ability that isn't a mana ability this turn, copy it. You may choose new targets for the copy.",
            ),
            (
                "Split Decision",
                "Instant",
                Some("{1}{U}"),
                None,
                "Will of the council — Choose target instant or sorcery spell. Starting with you, each player votes for denial or duplication. If denial gets more votes, counter the spell. If duplication gets more votes or the vote is tied, copy the spell. You may choose new targets for the copy.",
            ),
            (
                "Repeated Reverberation",
                "Instant",
                Some("{2}{R}{R}"),
                None,
                "When you next cast an instant spell, cast a sorcery spell, or activate a loyalty ability this turn, copy that spell or ability twice. You may choose new targets for the copies.",
            ),
            (
                "Sunken Palace",
                "Land — Cave",
                None,
                None,
                "This land enters tapped.\n{T}: Add {U}.\n{1}{U}, {T}, Exile seven cards from your graveyard: Add {U}. When you spend this mana to cast a spell or activate an ability, copy that spell or ability. You may choose new targets for the copy.",
            ),
            (
                "Jaya's Phoenix",
                "Creature — Phoenix",
                Some("{3}{R}{R}"),
                Some(("3", "3")),
                "Flying, haste\nWhenever this creature deals combat damage to a player or planeswalker, copy the next loyalty ability you activate this turn when you activate it. You may choose new targets for the copy.\nWhenever you cast a planeswalker spell, you may return this card from your graveyard to the battlefield.",
            ),
            // As-enters replacement effects
            (
                "Gift of Doom",
                "Enchantment — Aura",
                Some("{4}{B}"),
                None,
                "Enchant creature\nEnchanted creature has deathtouch and indestructible.\nMorph—Sacrifice another creature.\nAs this Aura is turned face up, you may attach it to a creature.",
            ),
            (
                "Molten Sentry",
                "Creature — Elemental",
                Some("{3}{R}"),
                Some(("0", "0")),
                "As this creature enters, flip a coin. If the coin comes up heads, this creature enters as a 5/2 creature with haste. If it comes up tails, this creature enters as a 2/5 creature with defender.",
            ),
            (
                "Sigarda's Splendor",
                "Enchantment",
                Some("{2}{W}{W}"),
                None,
                "As this enchantment enters, note your life total.\nAt the beginning of your upkeep, draw a card if your life total is greater than or equal to the last noted life total for this enchantment. Then note your life total.\nWhenever you cast a white spell, you gain 1 life.",
            ),
            (
                "Neverwinter Hydra",
                "Creature — Hydra",
                Some("{X}{X}{G}{G}"),
                Some(("0", "0")),
                "As this creature enters, roll X d6. It enters with a number of +1/+1 counters on it equal to the total of those results.\nTrample\nWard {4}",
            ),
            // Temp-static-unsupported batch
            (
                "Osteomancer Adept",
                "Creature — Squirrel Warlock",
                Some("{1}{B}"),
                Some(("2", "2")),
                "Deathtouch\n{T}: Until end of turn, you may cast creature spells from your graveyard by foraging in addition to paying their other costs. If you cast a spell this way, that creature enters with a finality counter on it.",
            ),
            (
                "Gwenom, Remorseless",
                "Legendary Creature — Symbiote Spider Hero",
                Some("{3}{B}{B}"),
                Some(("4", "4")),
                "Deathtouch, lifelink\nWhenever Gwenom attacks, until end of turn, you may look at the top card of your library any time and you may play cards from the top of your library. If you cast a spell this way, pay life equal to its mana value rather than pay its mana cost.",
            ),
            (
                "Nashi, Moon Sage's Scion",
                "Legendary Creature — Rat Ninja",
                Some("{1}{B}{B}"),
                Some(("3", "2")),
                "Ninjutsu {3}{B}\nWhenever Nashi deals combat damage to a player, exile the top card of each player's library. Until end of turn, you may play one of those cards. If you cast a spell this way, pay life equal to its mana value rather than paying its mana cost.",
            ),
            (
                "Sphinx of Forgotten Lore",
                "Creature — Sphinx",
                Some("{2}{U}{U}"),
                Some(("3", "3")),
                "Flash\nFlying\nWhenever this creature attacks, target instant or sorcery card in your graveyard gains flashback until end of turn. The flashback cost is equal to that card's mana cost.",
            ),
            (
                "Ethereal Valkyrie",
                "Creature — Spirit Angel",
                Some("{4}{W}{U}"),
                Some(("4", "4")),
                "Flying\nWhenever this creature enters or attacks, draw a card, then exile a card from your hand face down. It becomes foretold. Its foretell cost is its mana cost reduced by {2}.",
            ),
        ];

        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane B Wave B7 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_a_wave_a8_mana_source_traits_and_lowering_sweep() {
        let vocab = CreatureTypeVocabulary::new(
            "test-vocab".to_string(),
            [0u8; 32],
            vec![
                "Bat".to_string(),
                "Bird".to_string(),
                "Elf".to_string(),
                "Hedgehog".to_string(),
                "Horror".to_string(),
                "Human".to_string(),
                "Moonfolk".to_string(),
                "Noble".to_string(),
                "Phoenix".to_string(),
                "Pirate".to_string(),
                "Siren".to_string(),
                "Wizard".to_string(),
                "Zombie".to_string(),
            ],
        )
        .expect("vocab");
        let cases = &[
            // ManaSourceTrait consolidation (Desert, Cave, Artifact)
            (
                "Cataclysmic Prospecting",
                "Sorcery",
                Some("{X}{R}{R}"),
                None,
                "Cataclysmic Prospecting deals X damage to each creature. For each mana from a Desert spent to cast this spell, create a tapped Treasure token.",
            ),
            (
                "Bat Colony",
                "Enchantment",
                Some("{2}{W}"),
                None,
                "When this enchantment enters, create a 1/1 black Bat creature token with flying for each mana from a Cave spent to cast it.",
            ),
            (
                "Coin of Mastery",
                "Artifact",
                Some("{3}"),
                None,
                "Each creature you control enters with an additional +1/+1 counter on it for each mana from an artifact source spent to cast it.
{T}: Create a Treasure token.",
            ),
            (
                "Shadow the Hedgehog",
                "Legendary Creature — Hedgehog",
                Some("{2}{B}{R}"),
                Some(("4", "2")),
                "Haste
Chaos Control — Each spell you cast has split second if mana from an artifact was spent to cast it.",
            ),
            // TurnEventMetric::GraveyardDepartures & CardsCycled + FilterStatKind::ObjectControllerLandCount
            (
                "Syrix, Carrier of the Flame",
                "Legendary Creature — Phoenix",
                Some("{1}{B}{R}"),
                Some(("3", "3")),
                "Flying, haste
At the beginning of each end step, if a creature card left your graveyard this turn, target Phoenix you control deals damage equal to its power to any target.",
            ),
            (
                "Spellpyre Phoenix",
                "Creature — Phoenix",
                Some("{3}{R}{R}"),
                Some(("4", "2")),
                "Flying\nWhen this creature enters, you may return target instant or sorcery card with a cycling ability from your graveyard to your hand.\nAt the beginning of each end step, if you cycled two or more cards this turn, return this card from your graveyard to your hand.",
            ),
            (
                "Sheltering Prayers",
                "Enchantment",
                Some("{W}"),
                None,
                "Basic lands each player controls have shroud as long as that player controls three or fewer lands.",
            ),
            // Pure lowering wins
            (
                "Fastbond",
                "Enchantment",
                Some("{G}"),
                None,
                "You may play any number of lands on each of your turns.
Whenever you play a land, if it wasn't the first land you played this turn, this enchantment deals 1 damage to you.",
            ),
            (
                "Wonderscape Sage",
                "Creature — Moonfolk Wizard",
                Some("{1}{U}"),
                Some(("1", "3")),
                "Flying
{T}, Return a land you control to its owner's hand: Draw a card. Then discard a card unless that land had a nonbasic land type.",
            ),
            (
                "Hordewing Skaab",
                "Creature — Zombie Horror",
                Some("{4}{U}"),
                Some(("3", "3")),
                "Flying
Other Zombies you control have flying.
Whenever one or more Zombies you control deal combat damage to one or more of your opponents, you may draw cards equal to the number of opponents dealt damage this way. If you do, discard that many cards.",
            ),
            (
                "Malcolm, Keen-Eyed Navigator",
                "Legendary Creature — Siren Pirate",
                Some("{2}{U}"),
                Some(("2", "2")),
                "Flying
Whenever one or more Pirates you control deal damage to your opponents, you create a Treasure token for each opponent dealt damage.",
            ),
            (
                "Visions of Dominance",
                "Sorcery",
                Some("{2}{G}"),
                None,
                "Put a +1/+1 counter on target creature, then double the number of +1/+1 counters on it.\nFlashback {8}{G}{G}. This spell costs {X} less to cast this way, where X is the greatest mana value of a commander you own on the battlefield or in the command zone.",
            ),
            (
                "Visions of Ruin",
                "Sorcery",
                Some("{3}{R}"),
                None,
                "Each opponent sacrifices an artifact. For each artifact sacrificed this way, you create a Treasure token.\nFlashback {8}{R}{R}. This spell costs {X} less to cast this way, where X is the greatest mana value of a commander you own on the battlefield or in the command zone.",
            ),
            (
                "Visions of Duplicity",
                "Sorcery",
                Some("{2}{U}"),
                None,
                "Exchange control of two target creatures you don't control.\nFlashback {8}{U}{U}. This spell costs {X} less to cast this way, where X is the greatest mana value of a commander you own on the battlefield or in the command zone.",
            ),
            (
                "Visions of Dread",
                "Sorcery",
                Some("{2}{B}"),
                None,
                "Target opponent puts a creature card of their choice from their graveyard onto the battlefield under your control.\nFlashback {8}{B}{B}. This spell costs {X} less to cast this way, where X is the greatest mana value of a commander you own on the battlefield or in the command zone.",
            ),
            (
                "Visions of Glory",
                "Sorcery",
                Some("{4}{W}"),
                None,
                "Create a 1/1 white Human creature token for each creature you control.
Flashback {8}{W}{W}. This spell costs {X} less to cast this way, where X is the greatest mana value of a commander you own on the battlefield or in the command zone.",
            ),
        ];

        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A8 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn wave_c9_cross_lane_sweep_lower_and_validate() {
        let mut members: Vec<String> = test_vocab().members().to_vec();
        for extra in [
            "Human",
            "Soldier",
            "Citizen",
            "Doctor",
            "Time",
            "Lord",
            "Dragon",
            "Angel",
            "Demon",
            "Cleric",
            "Rogue",
            "Warrior",
            "Wizard",
            "Efreet",
            "Halfling",
            "Cat",
            "Bear",
            "Eldrazi",
            "Spawn",
            "Vampire",
            "Scarecrow",
            "Goblin",
            "Warlock",
            "Mercenary",
            "Shapeshifter",
            "Orc",
        ] {
            if !members.iter().any(|m| m == extra) {
                members.push(extra.to_string());
            }
        }
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab");
        let cases = [
            // CantAttackTarget in ApplyContinuous (player-as-object)
            (
                "Champions of Minas Tirith",
                "Creature — Human Soldier",
                Some("{4}{W}"),
                Some(("6", "5")),
                "When this creature enters, you become the monarch.\nAt the beginning of combat on each opponent's turn, if you're the monarch, that opponent may pay {X}, where X is the number of cards in their hand. If they don't, they can't attack you this combat.",
            ),
            (
                "The Second Doctor",
                "Legendary Creature — Time Lord Doctor",
                Some("{2}{W}{U}"),
                Some(("2", "4")),
                "Players have no maximum hand size.\nHow Civil of You — At the beginning of your end step, each player may draw a card. Each opponent who does can't attack you or permanents you control during their next turn.",
            ),
            (
                "Willie Lumpkin, Postman",
                "Legendary Creature — Human Citizen",
                Some("{1}{U}"),
                Some(("1", "2")),
                "Willie Lumpkin can't be blocked.\nWhenever Willie Lumpkin deals combat damage to an opponent, you draw a card and that player may draw a card. If they do, that player can't attack you or permanents you control during their next turn.",
            ),
            // ReplacePrevious fusions (Embermouth Sentinel, Nissa's Pilgrimage, Thranduil's Decree)
            (
                "Embermouth Sentinel",
                "Artifact Creature — Dragon",
                Some("{2}"),
                Some(("2", "1")),
                "When this creature enters, you may search your library for a basic land card, reveal it, then shuffle and put that card on top. If you control a Dragon, put that card onto the battlefield tapped instead.",
            ),
            (
                "Nissa's Pilgrimage",
                "Sorcery",
                Some("{2}{G}"),
                None,
                "Search your library for up to two basic Forest cards, reveal those cards, and put one onto the battlefield tapped and the rest into your hand. Then shuffle.\nSpell mastery — If there are two or more instant and/or sorcery cards in your graveyard, search your library for up to three basic Forest cards instead of two.",
            ),
            (
                "Thranduil's Decree",
                "Instant",
                Some("{1}{U}{U}"),
                None,
                "Counter target spell. If a permanent spell is countered this way, exile it instead of putting it into its owner's graveyard. You may cast that card without paying its mana cost for as long as it remains exiled.",
            ),
            // Phantom-target fixes (Capricious Efreet, Soulfire Eruption)
            (
                "Capricious Efreet",
                "Creature — Efreet",
                Some("{4}{R}{R}"),
                Some(("6", "4")),
                "At the beginning of your upkeep, choose target nonland permanent you control and up to two target nonland permanents you don't control. Destroy one of them at random.",
            ),
            // OneOfThem + Hideaway (Evercoat Ursine, Twilight Diviner, Orvar)
            (
                "Evercoat Ursine",
                "Creature — Bear",
                Some("{4}{G}"),
                Some(("6", "5")),
                "Trample\nHideaway 3, hideaway 3\nWhenever this creature deals combat damage to a player, if there are cards exiled with it, you may play one of them without paying its mana cost.",
            ),
            (
                "Twilight Diviner",
                "Creature — Vampire Cleric",
                Some("{2}{B}"),
                Some(("2", "3")),
                "When this creature enters, surveil 2.\nWhenever one or more other creatures you control enter, if they entered or were cast from a graveyard, create a token that's a copy of one of them. This ability triggers only once each turn.",
            ),
            // Compound Reveal + TheRest (Kaalia, Harper Recruiter) + Grim Contest
            (
                "Kaalia, Zenith Seeker",
                "Legendary Creature — Human Cleric",
                Some("{R}{W}{B}"),
                Some(("3", "3")),
                "Flying, vigilance\nWhen Kaalia enters, look at the top six cards of your library. You may reveal an Angel card, a Demon card, and/or a Dragon card from among them and put them into your hand. Put the rest on the bottom of your library in a random order.",
            ),
            (
                "Harper Recruiter",
                "Creature — Human Warrior",
                Some("{2}{W}"),
                Some(("3", "1")),
                "Flying\nWhenever this creature attacks, look at the top four cards of your library. You may reveal a Cleric card, a Rogue card, a Warrior card, and/or a Wizard card from among them and put those cards into your hand. Put the rest on the bottom of your library in a random order.",
            ),
            (
                "Grim Contest",
                "Instant",
                Some("{1}{B}{G}"),
                None,
                "Choose target creature you control and target creature an opponent controls. Each of those creatures deals damage equal to its toughness to the other.",
            ),
            // Delayed step trigger capturing spell controller (Arcane Denial)
            (
                "Arcane Denial",
                "Instant",
                Some("{1}{U}"),
                None,
                "Counter target spell. Its controller may draw up to two cards at the beginning of the next turn's upkeep.\nYou draw a card at the beginning of the next turn's upkeep.",
            ),
            // ManaRule + CantBeCountered fusion (Delighted Halfling)
            (
                "Delighted Halfling",
                "Creature — Halfling Citizen",
                Some("{G}"),
                Some(("1", "2")),
                "{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast a legendary spell, and that spell can't be countered.",
            ),
            // Bolster dynamic amount (Dragonscale General, Sunbringer's Touch)
            (
                "Dragonscale General",
                "Creature — Human Warrior",
                Some("{3}{W}"),
                Some(("2", "3")),
                "At the beginning of your end step, bolster X, where X is the number of tapped creatures you control.",
            ),
            (
                "Sunbringer's Touch",
                "Sorcery",
                Some("{2}{G}{G}"),
                None,
                "Bolster X, where X is the number of cards in your hand. Each creature you control with a +1/+1 counter on it gains trample until end of turn.",
            ),
            // ChooseColor + Scaled ThatColor (Astral Cornucopia, Selvala, Loot)
            (
                "Astral Cornucopia",
                "Artifact",
                Some("{X}{X}{X}"),
                None,
                "This artifact enters with X charge counters on it.\n{T}: Choose a color. Add one mana of that color for each charge counter on this artifact.",
            ),
            // Chosen-color protection on player/self (Seht's Tiger, Pristine Skywise)
            (
                "Seht's Tiger",
                "Creature — Cat",
                Some("{2}{W}{W}"),
                Some(("3", "3")),
                "Flash\nWhen this creature enters, you gain protection from the color of your choice until end of turn.",
            ),
            (
                "Pristine Skywise",
                "Creature — Dragon",
                Some("{4}{W}{U}"),
                Some(("6", "4")),
                "Flying\nWhenever you cast a noncreature spell, untap this creature. It gains protection from the color of your choice until end of turn.",
            ),
            // BranchCondition + BindVariable(IfPrevious(false)) fusion (Blood Lust)
            (
                "Blood Lust",
                "Instant",
                Some("{1}{R}"),
                None,
                "If target creature has toughness 5 or greater, it gets +4/-4 until end of turn. Otherwise, it gets +4/-X until end of turn, where X is its toughness minus 1.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 9 (C9) failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_b_wave_b8_regressions() {
        let mut members = vec![
            "Archer".to_string(),
            "Archon".to_string(),
            "Berserker".to_string(),
            "Cat".to_string(),
            "Construct".to_string(),
            "Dragon".to_string(),
            "Efreet".to_string(),
            "Elemental".to_string(),
            "Elf".to_string(),
            "Giant".to_string(),
            "Goblin".to_string(),
            "God".to_string(),
            "Human".to_string(),
            "Kithkin".to_string(),
            "Knight".to_string(),
            "Merfolk".to_string(),
            "Sivitri".to_string(),
            "Warrior".to_string(),
            "Wizard".to_string(),
        ];
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("lane-b-wave-b8-vocab".to_string(), [0u8; 32], members)
                .expect("vocab");
        let cases = [
            (
                "Champion of the Weird",
                "Creature — Goblin Berserker",
                Some("{2}{B}{R}"),
                Some(("5", "5")),
                "As an additional cost to cast this spell, behold a Goblin and exile it. (Exile a Goblin you control or a Goblin card from your hand.)\nPay 1 life, Blight 2: Target opponent blights 2. Activate only as a sorcery.\nWhen this creature leaves the battlefield, return the exiled card to its owner's hand.",
            ),
            (
                "Champion of the Clachan",
                "Creature — Kithkin Knight",
                Some("{2}{W}"),
                Some(("4", "5")),
                "Flash\nAs an additional cost to cast this spell, behold a Kithkin and exile it. (Exile a Kithkin you control or a Kithkin card from your hand.)\nOther Kithkin you control get +1/+1.\nWhen this creature leaves the battlefield, return the exiled card to its owner's hand.",
            ),
            (
                "Champions of the Perfect",
                "Creature — Elf Warrior",
                Some("{3}{G}"),
                Some(("6", "6")),
                "As an additional cost to cast this spell, behold an Elf and exile it. (Exile an Elf you control or an Elf card from your hand.)\nWhenever you cast a creature spell, draw a card.\nWhen this creature leaves the battlefield, return the exiled card to its owner's hand.",
            ),
            (
                "Champion of the Path",
                "Creature — Elemental",
                Some("{3}{R}"),
                Some(("5", "5")),
                "As an additional cost to cast this spell, behold an Elemental and exile it. (Exile an Elemental you control or an Elemental card from your hand.)\nWhenever another Elemental you control enters, it deals damage equal to its power to each opponent.\nWhen this creature leaves the battlefield, return the exiled card to its owner's hand.",
            ),
            (
                "Champions of the Shoal",
                "Creature — Merfolk Wizard",
                Some("{3}{U}"),
                Some(("4", "6")),
                "As an additional cost to cast this spell, behold a Merfolk and exile it. (Exile a Merfolk you control or a Merfolk card from your hand.)\nWhenever this creature enters or becomes tapped, tap up to one target creature and put a stun counter on it.\nWhen this creature leaves the battlefield, return the exiled card to its owner's hand.",
            ),
            (
                "Stalking Leonin",
                "Creature — Cat Archer",
                Some("{2}{W}"),
                Some(("3", "3")),
                "When this creature enters, secretly choose an opponent.\nReveal the player you chose: Exile target creature that's attacking you if it's controlled by the chosen player. Activate only once.",
            ),
            (
                "Guardian Archon",
                "Creature — Archon",
                Some("{4}{W}{W}"),
                Some(("5", "5")),
                "Flying\nAs this creature enters, secretly choose an opponent.\nReveal the player you chose: You and target permanent you control each gain protection from the chosen player until end of turn. Activate only once.",
            ),
            // Replacement instead-body (reflexive triggers in inline replacement bodies)
            (
                "Primitive Etchings",
                "Enchantment",
                Some("{2}{G}{G}"),
                None,
                "Reveal the first card you draw each turn. Whenever you reveal a creature card this way, draw a card.",
            ),
            (
                "Rowen",
                "Enchantment",
                Some("{2}{G}{G}"),
                None,
                "Reveal the first card you draw each turn. Whenever you reveal a basic land card this way, draw a card.",
            ),
            (
                "Keranos, God of Storms",
                "Legendary Enchantment Creature — God",
                Some("{3}{U}{R}"),
                Some(("6", "5")),
                "Indestructible\nAs long as your devotion to blue and red is less than seven, Keranos isn't a creature.\nReveal the first card you draw on each of your turns. Whenever you reveal a land card this way, draw a card. Whenever you reveal a nonland card this way, Keranos deals 3 damage to any target.",
            ),
            (
                "Visions of Dread",
                "Sorcery",
                Some("{2}{B}"),
                None,
                "Target opponent puts a creature card of their choice from their graveyard onto the battlefield under your control.\nFlashback {8}{B}{B}. This spell costs {X} less to cast this way, where X is the greatest mana value of a commander you own on the battlefield or in the command zone. (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
            ),
            (
                "Visions of Dominance",
                "Sorcery",
                Some("{2}{G}"),
                None,
                "Put a +1/+1 counter on target creature, then double the number of +1/+1 counters on it.\nFlashback {8}{G}{G}. This spell costs {X} less to cast this way, where X is the greatest mana value of a commander you own on the battlefield or in the command zone. (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
            ),
            (
                "Visions of Ruin",
                "Sorcery",
                Some("{3}{R}"),
                None,
                "Each opponent sacrifices an artifact. For each artifact sacrificed this way, you create a Treasure token.\nFlashback {8}{R}{R}. This spell costs {X} less to cast this way, where X is the greatest mana value of a commander you own on the battlefield or in the command zone. (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
            ),
            (
                "Visions of Duplicity",
                "Sorcery",
                Some("{2}{U}"),
                None,
                "Exchange control of two target creatures you don't control.\nFlashback {8}{U}{U}. This spell costs {X} less to cast this way, where X is the greatest mana value of a commander you own on the battlefield or in the command zone. (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
            ),
            (
                "Visions of Glory",
                "Sorcery",
                Some("{4}{W}"),
                None,
                "Create a 1/1 white Human creature token for each creature you control.\nFlashback {8}{W}{W}. This spell costs {X} less to cast this way, where X is the greatest mana value of a commander you own on the battlefield or in the command zone. (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
            ),
            (
                "Acolyte of Bahamut",
                "Legendary Enchantment — Background",
                Some("{1}{G}"),
                None,
                "Commander creatures you own have \"The first Dragon spell you cast each turn costs {2} less to cast.\"",
            ),
            (
                "Demonic Tourist Laser",
                "Stickers",
                None,
                None,
                "{TK}{TK} — Outlast {1} ({1}, {T}: Put a +1/+1 counter on this creature. Outlast only as a sorcery.)\n{TK}{TK}{TK} — When this permanent dies, you get seven {TK}.\n{TK}{TK} — 1/4\n{TK}{TK}{TK}{TK}{TK} — 9/6",
            ),
            (
                "Timely Ward",
                "Enchantment — Aura",
                Some("{2}{W}"),
                None,
                "You may cast this spell as though it had flash if it targets a commander.\nEnchant creature\nEnchanted creature has indestructible.",
            ),
            (
                "Fall from Favor",
                "Enchantment — Aura",
                Some("{2}{U}"),
                None,
                "Enchant creature\nWhen this Aura enters, tap enchanted creature and you become the monarch.\nEnchanted creature doesn't untap during its controller's untap step unless that player is the monarch.",
            ),
        ];

        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in &cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane B Wave B8 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn wave_c10_cross_lane_sweep_lower_and_validate() {
        let mut members: Vec<String> = test_vocab().members().to_vec();
        for extra in [
            "Human",
            "Soldier",
            "Mount",
            "Pilot",
            "Scarecrow",
            "Goblin",
            "Warlock",
            "Noble",
            "Ally",
            "Knight",
            "Cleric",
            "Sphinx",
            "Halfling",
            "Horror",
            "Doctor",
            "Time",
            "Lord",
            "Ogre",
            "Devil",
            "Phyrexian",
            "Beast",
            "Rat",
            "Mutant",
            "Ninja",
            "Zombie",
        ] {
            if !members.iter().any(|m| m == extra) {
                members.push(extra.to_string());
            }
        }
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab");
        let cases = [
            // BecomeSaddled
            (
                "Alacrian Armory",
                "Artifact",
                Some("{3}{W}"),
                None,
                "Creatures you control get +0/+1 and have vigilance.
At the beginning of combat on your turn, choose up to one target Mount or Vehicle you control. Until end of turn, that permanent becomes saddled if it's a Mount and becomes an artifact creature if it's a Vehicle.",
            ),
            (
                "Kolodin, Triumph Caster",
                "Legendary Creature — Human Pilot",
                Some("{R}{W}"),
                Some(("2", "3")),
                "Mounts and Vehicles you control have haste.
Whenever a Mount you control enters, it becomes saddled until end of turn.
Whenever a Vehicle you control enters, it becomes an artifact creature until end of turn.",
            ),
            (
                "Guidelight Matrix",
                "Artifact",
                Some("{2}"),
                None,
                "When this artifact enters, draw a card.
{2}, {T}: Target Mount you control becomes saddled until end of turn. Activate only as a sorcery.
{2}, {T}: Target Vehicle you control becomes an artifact creature until end of turn.",
            ),
            // StartingWith(EachOpponent)
            (
                "Sadistic Shell Game",
                "Sorcery",
                Some("{4}{B}"),
                None,
                "Starting with the next opponent in turn order, each player chooses a creature you don't control. Destroy the chosen creatures.",
            ),
            (
                "Manifold Insights",
                "Sorcery",
                Some("{2}{U}"),
                None,
                "Reveal the top ten cards of your library. Starting with the next opponent in turn order, each opponent chooses a different nonland card from among them. Put the chosen cards into your hand and the rest on the bottom of your library in a random order.",
            ),
            (
                "Rejoin the Fight",
                "Sorcery",
                Some("{3}{B}"),
                None,
                "Mill three cards. Then starting with the next opponent in turn order, each opponent chooses a creature card in your graveyard that hasn't been chosen. Return each card chosen this way to the battlefield under your control.",
            ),
            // OnlyFilterCanAttack
            (
                "Bumi, Unleashed",
                "Legendary Creature — Human Noble Ally",
                Some("{3}{R}{G}"),
                Some(("5", "4")),
                "Trample
When Bumi enters, earthbend 4.
Whenever Bumi deals combat damage to a player, untap all lands you control. After this phase, there is an additional combat phase. Only land creatures can attack during that combat phase.",
            ),
            // Retarget(TheCopy) inside conditional
            (
                "Split Decision",
                "Instant",
                Some("{1}{U}"),
                None,
                "Will of the council — Choose target instant or sorcery spell. Starting with you, each player votes for denial or duplication. If denial gets more votes, counter the spell. If duplication gets more votes or the vote is tied, copy the spell. You may choose new targets for the copy.",
            ),
            // Targeted player refs + AnyNumberOfTargetPlayers + AnyOtherPlayer
            (
                "Turtle Tracks",
                "Sorcery",
                Some("{3}{G}"),
                None,
                "Any number of target players may each search their library for a basic land card, put it onto the battlefield under their control, then shuffle.",
            ),
            (
                "Singularity Rupture",
                "Sorcery",
                Some("{3}{U}{U}{B}"),
                None,
                "Destroy all creatures, then any number of target players each mill half their library, rounded down.",
            ),
            (
                "Curse of Surveillance",
                "Enchantment — Aura Curse",
                Some("{4}{U}"),
                None,
                "Enchant player
At the beginning of enchanted player's upkeep, any number of target players other than that player each draw cards equal to the number of Curses attached to that player.",
            ),
            (
                "Ice Cave",
                "Enchantment",
                Some("{3}{U}{U}"),
                None,
                "Whenever a player casts a spell, any other player may pay that spell's mana cost. If a player does, counter the spell.",
            ),
            // ForEachPlayerWhoCant ChooseBranch(Optional)
            (
                "Osseous Sticktwister",
                "Artifact Creature — Scarecrow",
                Some("{1}{B}"),
                Some(("2", "2")),
                "Lifelink
Delirium — At the beginning of your end step, if there are four or more card types among cards in your graveyard, each opponent may sacrifice a nonland permanent of their choice or discard a card. Then this creature deals damage equal to its power to each opponent who didn't sacrifice a permanent or discard a card this way.",
            ),
            (
                "Zoyowa Lava-Tongue",
                "Legendary Creature — Goblin Warlock",
                Some("{B}{R}"),
                Some(("2", "2")),
                "Deathtouch
At the beginning of your end step, if you descended this turn, each opponent may discard a card or sacrifice a permanent of their choice. Zoyowa deals 3 damage to each opponent who didn't.",
            ),
            // Effect::Guess + GuessedCorrectly
            (
                "Master of Predicaments",
                "Creature — Sphinx",
                Some("{3}{U}{U}"),
                Some(("4", "4")),
                "Flying
Whenever this creature deals combat damage to a player, choose a card in your hand. That player guesses whether the card's mana value is greater than 4. If the player guessed wrong, you may cast the card without paying its mana cost.",
            ),
            (
                "Liar's Pendulum",
                "Artifact",
                Some("{1}"),
                None,
                "{2}, {T}: Choose a card name. Target opponent guesses whether a card with that name is in your hand. You may reveal your hand. If you do and your opponent guessed wrong, draw a card.",
            ),
            // ManaRule ChosenCreatureType & Forger's Foundry
            (
                "Cavern of Souls",
                "Land",
                None,
                None,
                "As this land enters, choose a creature type.
{T}: Add {C}.
{T}: Add one mana of any color. Spend this mana only to cast a creature spell of the chosen type, and that spell can't be countered.",
            ),
            // CantPhaseIn -> PhaseOutUntilSourceLeaves
            (
                "The Phasing of Zhalfir",
                "Enchantment — Saga",
                Some("{2}{U}{U}"),
                None,
                "Read ahead
I, II — Another target nonland permanent phases out. It can't phase in for as long as you control this Saga.
III — Destroy all creatures. For each creature destroyed this way, its controller creates a 2/2 black Phyrexian creature token.",
            ),
            // Protection from each of ref's colors
            (
                "Samite Elder",
                "Creature — Human Cleric",
                Some("{2}{W}"),
                Some(("1", "2")),
                "{T}: Choose target permanent you control. Creatures you control gain protection from each of that permanent's colors until end of turn.",
            ),
            (
                "Éowyn, Fearless Knight",
                "Legendary Creature — Human Knight",
                Some("{2}{R}{W}"),
                Some(("3", "4")),
                "Haste
When Éowyn enters, exile target creature an opponent controls with greater power. Legendary creatures you control gain protection from each of that creature's colors until end of turn.",
            ),
            // AttachTo player on Move
            (
                "Lynde, Cheerful Tormentor",
                "Legendary Creature — Human Warlock",
                Some("{1}{U}{B}{R}"),
                Some(("2", "4")),
                "Deathtouch
Whenever a Curse is put into your graveyard from the battlefield, return it to the battlefield attached to you at the beginning of the next end step.
At the beginning of your upkeep, you may attach a Curse attached to you to one of your opponents. If you do, draw two cards.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let spec = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_inventory(&spec, None, &vocab, true) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 10 (C10) failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn lane_a_wave_a9_cards_lower_and_validate() {
        type CardCase<'a> = (
            &'a str,
            &'a str,
            Option<&'a str>,
            Option<(&'a str, &'a str)>,
            &'a str,
        );
        let mut members: Vec<String> = test_vocab().members().to_vec();
        for extra in [
            "Gnome", "Soldier", "Pegasus", "Human", "Warlock", "Ogre", "Devil", "Warrior", "Archon",
        ] {
            if !members.iter().any(|m| m == extra) {
                members.push(extra.to_string());
            }
        }
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab");
        let cases: &[CardCase<'_>] = &[
            (
                "Barracks of the Thousand",
                "Legendary Artifact Land",
                None,
                None,
                "{T}: Add {W}.\nWhenever you cast an artifact or creature spell using mana produced by Barracks of the Thousand, create a white Gnome Soldier artifact creature token with \"This token's power and toughness are each equal to the number of artifacts and/or creatures you control.\"",
            ),
            (
                "The Myriad Pools",
                "Legendary Land — Cave",
                None,
                None,
                "{T}: Add {U}.\nWhenever you cast a permanent spell using mana produced by The Myriad Pools, up to one other target permanent you control becomes a copy of that spell until end of turn.",
            ),
            (
                "Tecutlan, the Searing Rift",
                "Legendary Land — Cave",
                None,
                None,
                "{T}: Add {R}.\nWhenever you cast a permanent spell using mana produced by Tecutlan, discover X, where X is that spell's mana value.",
            ),
            (
                "Boreas Charger",
                "Creature — Pegasus",
                Some("{2}{W}"),
                Some(("2", "1")),
                "Flying\nWhen this creature leaves the battlefield, choose an opponent who controls more lands than you. Search your library for a number of Plains cards equal to the difference, reveal those cards, put one onto the battlefield tapped and the rest into your hand, then shuffle.",
            ),
            (
                "Winter, Misanthropic Guide",
                "Legendary Creature — Human Warlock",
                Some("{B}{R}{G}"),
                Some(("3", "4")),
                "Ward {2}\nAt the beginning of your upkeep, each player draws two cards.\nDelirium — As long as there are four or more card types among cards in your graveyard, each opponent's maximum hand size is equal to seven minus the number of those card types.",
            ),
            (
                "Thousand-Year Storm",
                "Enchantment",
                Some("{4}{U}{R}"),
                None,
                "Whenever you cast an instant or sorcery spell, copy it for each other instant and sorcery spell you've cast before it this turn. You may choose new targets for the copies.",
            ),
            (
                "Graceful Takedown",
                "Sorcery",
                Some("{1}{G}"),
                None,
                "Any number of target enchanted creatures you control and up to one other target creature you control each deal damage equal to their power to target creature you don't control.",
            ),
            (
                "Friendly Rivalry",
                "Instant",
                Some("{R}{G}"),
                None,
                "Target creature you control and up to one other target legendary creature you control each deal damage equal to their power to target creature you don't control.",
            ),
            (
                "Curse of Surveillance",
                "Enchantment — Aura Curse",
                Some("{4}{U}"),
                None,
                "Enchant player\nAt the beginning of enchanted player's upkeep, any number of target players other than that player each draw cards equal to the number of Curses attached to that player.",
            ),
            (
                "The Beamtown Bullies",
                "Legendary Creature — Ogre Devil Warrior",
                Some("{1}{B}{R}{G}"),
                Some(("4", "4")),
                "Vigilance, haste\n{T}: Target opponent whose turn it is puts target nonlegendary creature card from your graveyard onto the battlefield under their control. It gains haste. Goad it. At the beginning of the next end step, exile it.",
            ),
            (
                "Vengeful Archon",
                "Creature — Archon",
                Some("{4}{W}{W}{W}"),
                Some(("7", "7")),
                "Flying\n{X}: Prevent the next X damage that would be dealt to you this turn. If damage is prevented this way, this creature deals that much damage to target player or planeswalker.",
            ),
        ];

        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A9 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn wave_c11_cross_lane_sweep_lower_and_validate() {
        let mut members: Vec<String> = test_vocab().members().to_vec();
        for extra in [
            "Human",
            "Druid",
            "Sliver",
            "Rhino",
            "Shaman",
            "Elemental",
            "Villain",
            "Wizard",
            "Angel",
            "Dinosaur",
            "Beast",
            "Snake",
            "Spirit",
            "Horror",
            "Eldrazi",
            "Elephant",
            "Soldier",
            "Warrior",
            "Barbarian",
            "Serpent",
        ] {
            if !members.iter().any(|m| m == extra) {
                members.push(extra.to_string());
            }
        }
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab");
        let cases = [
            (
                "Infinite Obliteration",
                "Sorcery",
                Some("{1}{B}{B}"),
                None,
                "Choose a creature card name. Search target opponent's graveyard, hand, and library for any number of cards with that name and exile them. Then that player shuffles.",
            ),
            (
                "Wood Sage",
                "Creature — Human Druid",
                Some("{G}{U}"),
                Some(("1", "1")),
                "{T}: Choose a creature card name. Reveal the top four cards of your library and put all of them with that name into your hand. Put the rest into your graveyard.",
            ),
            (
                "The Crowd Goes Wild",
                "Sorcery",
                Some("{X}{G}"),
                None,
                "Assist
Support X.
Each creature with a +1/+1 counter on it gains trample until end of turn.",
            ),
            (
                "Mesmeric Sliver",
                "Creature — Sliver",
                Some("{3}{U}"),
                Some(("2", "2")),
                r#"All Slivers have "When this permanent enters, you may fateseal 1.""#,
            ),
            (
                "Spin into Myth",
                "Instant",
                Some("{4}{U}"),
                None,
                "Put target creature on top of its owner's library, then fateseal 2.",
            ),
            (
                "Meteor Swarm",
                "Sorcery",
                Some("{X}{R}{R}{R}"),
                None,
                "Meteor Swarm deals 8 damage divided as you choose among X target creatures and/or planeswalkers.",
            ),
            (
                "Ghired, Conclave Exile",
                "Legendary Creature — Human Shaman",
                Some("{2}{R}{G}{W}"),
                Some(("2", "5")),
                "When Ghired enters, create a 4/4 green Rhino creature token with trample.
Whenever Ghired attacks, populate. The token enters tapped and attacking.",
            ),
            (
                "Time and Tide",
                "Instant",
                Some("{U}{U}"),
                None,
                "Simultaneously, all phased-out creatures phase in and all creatures with phasing phase out.",
            ),
            (
                "Portal Mage",
                "Creature — Human Wizard",
                Some("{2}{U}"),
                Some(("2", "2")),
                "Flash
When this creature enters during the declare attackers step, you may reselect which player or permanent target attacking creature is attacking.",
            ),
            (
                "Misleading Signpost",
                "Artifact",
                Some("{2}{U}"),
                None,
                "Flash
When this artifact enters during the declare attackers step, you may reselect which player or permanent target attacking creature is attacking.
{T}: Add {U}.",
            ),
            (
                "Taunt",
                "Sorcery",
                Some("{U}"),
                None,
                "During target player's next turn, creatures that player controls attack you if able.",
            ),
            (
                "The Serpent Society",
                "Legendary Creature — Human Snake Villain",
                Some("{2}{B}{B}"),
                Some(("4", "4")),
                "Deathtouch
Ward—Get five poison counters.
Whenever another creature you control with deathtouch dies, each opponent sacrifices a nontoken creature of their choice.",
            ),
            (
                "Starving Revenant",
                "Creature — Spirit Horror",
                Some("{2}{B}{B}"),
                Some(("4", "4")),
                "When this creature enters, surveil 2. Then for each card you put on top of your library, you draw a card and you lose 3 life.
Descend 8 — Whenever you draw a card, if there are eight or more permanent cards in your graveyard, target opponent loses 1 life and you gain 1 life.",
            ),
        ];
        let mut failures: Vec<String> = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let spec = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_inventory(&spec, None, &vocab, true) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 11 (C11) failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn wave_c12_cross_lane_sweep_lower_and_validate() {
        let mut members: Vec<String> = test_vocab().members().to_vec();
        for extra in [
            "Dog",
            "Ogre",
            "Samurai",
            "Mercenary",
            "Elephant",
            "Bird",
            "Beast",
            "Wizard",
            "Soldier",
            "Zombie",
            "Demon",
            "Human",
            "Rebel",
            "Alien",
            "Hero",
            "Nixilis",
        ] {
            if !members.iter().any(|m| m == extra) {
                members.push(extra.to_string());
            }
        }
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("test-c12".to_string(), [0u8; 32], members).expect("vocab");
        let cases = &[
            (
                "Tamiyo, Field Researcher",
                "Legendary Planeswalker — Tamiyo",
                Some("{1}{G}{W}{U}"),
                None,
                "+1: Choose up to two target creatures. Until your next turn, whenever either of those creatures deals combat damage, you draw a card.
−2: Tap up to two target nonland permanents. They don't untap during their controller's next untap step.
−7: Draw three cards. You get an emblem with \"You may cast spells from your hand without paying their mana costs.\"",
            ),
            (
                "Wild Dogs",
                "Creature — Dog",
                Some("{G}"),
                Some(("2", "1")),
                "At the beginning of your upkeep, if a player has more life than each other player, the player with the most life gains control of this creature.
Cycling {2}",
            ),
            (
                "Ghazbán Ogre",
                "Creature — Ogre",
                Some("{G}"),
                Some(("2", "2")),
                "At the beginning of your upkeep, if a player has more life than each other player, the player with the most life gains control of this creature.",
            ),
            (
                "Sokenzan Renegade",
                "Creature — Ogre Samurai Mercenary",
                Some("{2}{R}"),
                Some(("3", "3")),
                "Bushido 1
At the beginning of your upkeep, if a player has more cards in hand than each other player, the player who has the most cards in hand gains control of this creature.",
            ),
            (
                "Wild Mammoth",
                "Creature — Elephant",
                Some("{2}{G}"),
                Some(("3", "4")),
                "At the beginning of your upkeep, if a player controls more creatures than each other player, the player who controls the most creatures gains control of this creature.",
            ),
            (
                "Thoughtbound Primoc",
                "Creature — Bird Beast",
                Some("{2}{R}"),
                Some(("2", "3")),
                "Flying
At the beginning of your upkeep, if a player controls more Wizards than each other player, the player who controls the most Wizards gains control of this creature.",
            ),
            (
                "Loxodon Peacekeeper",
                "Creature — Elephant Soldier",
                Some("{1}{W}"),
                Some(("4", "4")),
                "At the beginning of your upkeep, the player with the lowest life total gains control of this creature. If two or more players are tied for lowest life total, you choose one of them, and that player gains control of this creature.",
            ),
            (
                "Purging Scythe",
                "Artifact",
                Some("{5}"),
                None,
                "At the beginning of your upkeep, this artifact deals 2 damage to the creature with the least toughness. If two or more creatures are tied for least toughness, you choose one of them.",
            ),
            (
                "From Under the Floorboards",
                "Sorcery",
                Some("{3}{B}{B}"),
                None,
                "Madness {X}{B}{B}
Create three 2/2 black Zombie creature tokens tapped and you gain 3 life. If this spell's madness cost was paid, instead create X of those tokens tapped and you gain X life.",
            ),
            (
                "Welcome to the Fold",
                "Sorcery",
                Some("{2}{U}{U}"),
                None,
                "Madness {X}{U}{U}
Gain control of target creature if its toughness is 2 or less. If this spell's madness cost was paid, instead gain control of that creature if its toughness is X or less.",
            ),
            (
                "Shadowgrange Archfiend",
                "Creature — Demon",
                Some("{6}{B}"),
                Some(("8", "4")),
                "When this creature enters, each opponent sacrifices a creature with the greatest power among creatures they control. You gain life equal to the greatest power among creatures sacrificed this way.
Madness—{2}{B}, Pay 8 life.",
            ),
            (
                "Confession Dial",
                "Artifact",
                Some("{3}"),
                None,
                "When this artifact enters, surveil 3.
{T}: Target legendary creature card in your graveyard gains escape until end of turn. The escape cost is equal to its mana cost plus exile four other cards from your graveyard.",
            ),
            (
                "Desdemona, Freedom's Edge",
                "Legendary Creature — Human Rebel",
                Some("{1}{R}{W}"),
                Some(("3", "3")),
                "Vigilance
Whenever Desdemona attacks, target creature card in your graveyard that's an artifact or that has mana value 3 or less gains escape until end of turn. The escape cost is equal to its mana cost plus exile three other cards from your graveyard.",
            ),
            (
                "Ob Nixilis of the Black Oath",
                "Legendary Planeswalker — Nixilis",
                Some("{3}{B}{B}"),
                None,
                "+2: Each opponent loses 1 life. You gain life equal to the life lost this way.
−2: Create a 5/5 black Demon creature token with flying. You lose 2 life.
−8: You get an emblem with \"{1}{B}, Sacrifice a creature: You gain X life and draw X cards, where X is the sacrificed creature's power.\"
Ob Nixilis of the Black Oath can be your commander.",
            ),
            (
                "Sundering Stroke",
                "Sorcery",
                Some("{6}{R}"),
                None,
                "Sundering Stroke deals 7 damage divided as you choose among one, two, or three targets. If at least seven red mana was spent to cast this spell, instead Sundering Stroke deals 7 damage to each of those permanents and/or players.",
            ),
            (
                "Court of Cunning",
                "Enchantment",
                Some("{1}{U}{U}"),
                None,
                "When this enchantment enters, you become the monarch.
At the beginning of your upkeep, any number of target players each mill two cards. If you're the monarch, each of those players mills ten cards instead.",
            ),
            (
                "Chocobo Kick",
                "Sorcery",
                Some("{1}{G}"),
                None,
                "Kicker—Return a land you control to its owner's hand.
Target creature you control deals damage equal to its power to target creature an opponent controls. If this spell was kicked, the creature you control deals twice that much damage instead.",
            ),
            (
                "Haphazard Bombardment",
                "Enchantment",
                Some("{5}{R}"),
                None,
                "When this enchantment enters, choose four nonenchantment permanents you don't control and put an aim counter on each of them.
At the beginning of your end step, if two or more permanents you don't control have an aim counter on them, destroy one of those permanents at random.",
            ),
        ];
        let mut failures: Vec<String> = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in cases {
            if type_line.contains("Planeswalker") {
                let input = crate::custom_card::CustomCardCompileInput {
                    layout: "normal".to_string(),
                    rarity: "mythic".to_string(),
                    faces: vec![crate::custom_card::CustomCardFaceRules {
                        name: name.to_string(),
                        mana_cost: mana_cost.map(ToString::to_string),
                        type_line: type_line.to_string(),
                        oracle_text: oracle.to_string(),
                        power: None,
                        toughness: None,
                        loyalty: Some("4".to_string()),
                        defense: None,
                        color_indicator: None,
                    }],
                };
                let compiled = crate::custom_card::compile_custom_card(&input, &vocab);
                if compiled.program.is_none() {
                    failures.push(format!(
                        "{name}: custom compile failed: {:?}",
                        compiled.report.diagnostics
                    ));
                }
            } else {
                let spec = test_card(name, type_line, mana_cost, pt, oracle);
                match compile_v2_with_inventory(&spec, None, &vocab, true) {
                    Ok(prog) => {
                        if let Err(err) = prog.validate(&vocab) {
                            failures.push(format!("{name}: validate err = {err:?}"));
                        }
                    }
                    Err(err) => {
                        failures.push(format!("{name}: lower err = {}", err.reason_code()));
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 12 (C12) failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_a_wave_a10_cards_lower_and_validate() {
        type CardCase<'a> = (
            &'a str,
            &'a str,
            Option<&'a str>,
            Option<(&'a str, &'a str)>,
            &'a str,
        );
        let mut members: Vec<String> = test_vocab().members().to_vec();
        for extra in [
            "Djinn",
            "Cleric",
            "Spirit",
            "Astartes",
            "Dreadnought",
            "Vampire",
            "Kor",
            "Illusion",
            "Human",
            "Wizard",
            "Avatar",
            "Rat",
            "Warlock",
            "Snail",
            "Bird",
            "Soldier",
            "Hero",
            "Ogre",
            "Warrior",
            "Dragon",
            "Phyrexian",
            "Beast",
            "Squirrel",
            "Samurai",
            "Wolf",
            "Halfling",
            "Horror",
            "Goblin",
            "Orc",
            "Noble",
            "Shapesifter",
            "Shapeshifter",
            "Rebel",
            "Ally",
            "Eldrazi",
            "Spawn",
        ] {
            if !members.iter().any(|m| m == extra) {
                members.push(extra.to_string());
            }
        }
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab");
        let cases: &[CardCase<'_>] = &[
            (
                "Severance Priest",
                "Creature — Djinn Cleric",
                Some("{W}{B}{G}"),
                Some(("3", "3")),
                "Deathtouch\nWhen this creature enters, target opponent reveals their hand. You may choose a nonland card from it. If you do, exile that card.\nWhen this creature leaves the battlefield, the exiled card's owner creates an X/X white Spirit creature token, where X is the mana value of the exiled card.",
            ),
            (
                "The Aesir Escape Valhalla",
                "Enchantment — Saga",
                Some("{2}{G}"),
                None,
                "(As this Saga enters and after your draw step, add a lore counter.)\nI — Exile a permanent card from your graveyard. You gain life equal to its mana value.\nII — Put a number of +1/+1 counters on target creature you control equal to the mana value of the exiled card.\nIII — Return this Saga and the exiled card to their owner's hand.",
            ),
            (
                "Redemptor Dreadnought",
                "Artifact Creature — Astartes Dreadnought",
                Some("{5}"),
                Some(("4", "4")),
                "Fallen Warrior — As an additional cost to cast this spell, you may exile a creature card from your graveyard.\nTrample\nPlasma Incinerator — Whenever this creature attacks, if a card is exiled with it, it gets +X/+X until end of turn, where X is the power of the exiled card.",
            ),
            (
                "Bishop of Binding",
                "Creature — Vampire Cleric",
                Some("{3}{W}"),
                Some(("1", "1")),
                "When this creature enters, exile target creature an opponent controls until this creature leaves the battlefield.\nWhenever this creature attacks, target Vampire gets +X/+X until end of turn, where X is the power of the exiled card.",
            ),
            (
                "Skyclave Apparition",
                "Creature — Kor Spirit",
                Some("{1}{W}{W}"),
                Some(("2", "2")),
                "When this creature enters, exile up to one target nonland, nontoken permanent you don't control with mana value 4 or less.\nWhen this creature leaves the battlefield, the exiled card's owner creates an X/X blue Illusion creature token, where X is the mana value of the exiled card.",
            ),
            (
                "Elite Arcanist",
                "Creature — Human Wizard",
                Some("{3}{U}"),
                Some(("1", "1")),
                "When this creature enters, you may exile an instant card from your hand.\n{X}, {T}: Copy the exiled card. You may cast the copy without paying its mana cost. X is the mana value of the exiled card.",
            ),
            (
                "Breathstealer's Crypt",
                "Enchantment",
                Some("{2}{U}{B}"),
                None,
                "If a player would draw a card, instead they draw a card and reveal it. If it's a creature card, that player discards it unless they pay 3 life.",
            ),
            (
                "Chains of Mephistopheles",
                "Enchantment",
                Some("{1}{B}"),
                None,
                "If a player would draw a card except the first one they draw in each of their draw steps, that player discards a card instead. If the player discards a card this way, they draw a card. If the player doesn't discard a card this way, they mill a card.",
            ),
            (
                "Shadow of Mortality",
                "Creature — Avatar",
                Some("{13}{B}{B}"),
                Some(("7", "7")),
                "If your life total is less than your starting life total, this spell costs {X} less to cast, where X is the difference.",
            ),
            (
                "Wick, the Whorled Mind",
                "Legendary Creature — Rat Warlock",
                Some("{3}{B}"),
                Some(("2", "4")),
                "Whenever Wick or another Rat you control enters, create a 1/1 black Snail creature token if you don't control a Snail. Otherwise, put a +1/+1 counter on a Snail you control.\n{U}{B}{R}, Sacrifice a Snail: Wick deals damage equal to the sacrificed creature's power to each opponent. Then draw cards equal to the sacrificed creature's power.",
            ),
            (
                "Hulkling, Burgeoning Bruiser",
                "Legendary Creature — Shapeshifter Hero",
                Some("{1}{G}"),
                Some(("2", "2")),
                "Vigilance\nWhenever another creature you control enters, if it has greater power or toughness than Hulkling, put a +1/+1 counter on Hulkling.",
            ),
            (
                "Evolving Adaptive",
                "Creature — Phyrexian Warrior",
                Some("{G}"),
                Some(("0", "0")),
                "This creature enters with an oil counter on it.\nThis creature gets +1/+1 for each oil counter on it.\nWhenever another creature you control enters, if that creature has greater power or toughness than this creature, put an oil counter on this creature.",
            ),
            (
                "Bride's Gown",
                "Artifact — Equipment",
                Some("{1}{W}"),
                None,
                "Equipped creature gets +2/+0. It gets an additional +0/+2 and has first strike as long as an Equipment named Groom's Finery is attached to a creature you control.\nEquip {2}",
            ),
            (
                "Groom's Finery",
                "Artifact — Equipment",
                Some("{1}{B}"),
                None,
                "Equipped creature gets +2/+0. It gets an additional +0/+2 and has deathtouch as long as an Equipment named Bride's Gown is attached to a creature you control.\nEquip {2}",
            ),
            (
                "Stolen Uniform",
                "Instant",
                Some("{U}"),
                None,
                "Choose target creature you control and target Equipment. Gain control of that Equipment until end of turn. Attach it to the chosen creature. When you lose control of that Equipment this turn, if it's attached to a creature you control, unattach it.",
            ),
            (
                "Sting, the Glinting Dagger",
                "Legendary Artifact — Equipment",
                Some("{2}"),
                None,
                "Equipped creature gets +1/+1 and has haste.\nAt the beginning of each combat, untap equipped creature.\nEquipped creature has first strike as long as it's blocking or blocked by a Goblin or Orc.\nEquip {2}",
            ),
            (
                "Éowyn, Lady of Rohan",
                "Legendary Creature — Human Noble",
                Some("{2}{W}"),
                Some(("2", "4")),
                "At the beginning of combat on your turn, target creature gains your choice of first strike or vigilance until end of turn. If that creature is equipped, it gains first strike and vigilance until end of turn instead.\nEquip abilities you activate cost {1} less to activate.",
            ),
            (
                "Instill Furor",
                "Enchantment — Aura",
                Some("{1}{R}"),
                None,
                "Enchant creature\nEnchanted creature has \"At the beginning of your end step, sacrifice this creature unless it attacked this turn.\"",
            ),
            (
                "Dog Umbra",
                "Enchantment — Aura",
                Some("{1}{W}"),
                None,
                "Flash\nEnchant creature\nAs long as another player controls enchanted creature, it can't attack or block. Otherwise, this Aura has umbra armor.",
            ),
            (
                "Spry and Mighty",
                "Sorcery",
                Some("{3}{G}"),
                None,
                "Choose exactly two creatures you control. You draw X cards and the chosen creatures get +X/+X and gain trample until end of turn, where X is the difference between the chosen creatures' powers.",
            ),
            (
                "General Tazri",
                "Legendary Creature — Human Ally",
                Some("{4}{W}"),
                Some(("3", "4")),
                "When General Tazri enters, you may search your library for an Ally creature card, reveal it, put it into your hand, then shuffle.\n{W}{U}{B}{R}{G}: Ally creatures you control get +X/+X until end of turn, where X is the number of colors among those creatures.",
            ),
            (
                "Glimpse the Impossible",
                "Sorcery",
                Some("{2}{R}"),
                None,
                "Exile the top three cards of your library. You may play those cards this turn. At the beginning of the next end step, if any of those cards remain exiled, put them into your graveyard, then create a 0/1 colorless Eldrazi Spawn creature token for each card put into your graveyard this way. Those tokens have \"Sacrifice this token: Add {C}.\"",
            ),
            (
                "Mnemonic Betrayal",
                "Sorcery",
                Some("{1}{U}{B}"),
                None,
                "Exile all opponents' graveyards. You may cast spells from among those cards this turn, and mana of any type can be spent to cast them. At the beginning of the next end step, if any of those cards remain exiled, return them to their owners' graveyards.\nExile Mnemonic Betrayal.",
            ),
            (
                "Valakut Exploration",
                "Enchantment",
                Some("{2}{R}"),
                None,
                "Landfall — Whenever a land you control enters, exile the top card of your library. You may play that card for as long as it remains exiled.\nAt the beginning of your end step, if there are cards exiled with this enchantment, put them into their owner's graveyard, then this enchantment deals that much damage to each opponent.",
            ),
            (
                "Colfenor's Urn",
                "Artifact",
                Some("{3}"),
                None,
                "Whenever a creature with toughness 4 or greater is put into your graveyard from the battlefield, you may exile it.\nAt the beginning of the end step, if three or more cards have been exiled with this artifact, sacrifice it. If you do, return those cards to the battlefield under their owner's control.",
            ),
            (
                "Repay in Kind",
                "Sorcery",
                Some("{5}{B}{B}"),
                None,
                "Each player's life total becomes the lowest life total among all players.",
            ),
            (
                "Roiling Horror",
                "Creature — Horror",
                Some("{3}{B}{B}"),
                Some(("*", "*")),
                "Roiling Horror's power and toughness are each equal to your life total minus the life total of an opponent with the most life.\nSuspend X—{X}{B}{B}{B}. X can't be 0.",
            ),
            (
                "Alaborn Zealot",
                "Creature — Human Soldier",
                Some("{W}"),
                Some(("1", "1")),
                "When this creature blocks a creature, destroy both creatures.",
            ),
            (
                "Dead-Iron Sledge",
                "Artifact — Equipment",
                Some("{1}"),
                None,
                "Whenever equipped creature blocks or becomes blocked by a creature, destroy both creatures.\nEquip {2}",
            ),
            (
                "Laccolith Rig",
                "Enchantment — Aura",
                Some("{R}"),
                None,
                "Enchant creature\nWhenever enchanted creature becomes blocked, you may have it deal damage equal to its power to target creature. If you do, the first creature assigns no combat damage this turn.",
            ),
            (
                "Meteor Crater",
                "Land",
                None,
                None,
                "{T}: Choose a color of a permanent you control. Add one mana of that color.",
            ),
            (
                "Corrupted Grafstone",
                "Artifact",
                Some("{2}"),
                None,
                "This artifact enters tapped.\n{T}: Choose a color of a card in your graveyard. Add one mana of that color.",
            ),
        ];

        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A10 failures:\n{}",
            failures.join("\n")
        );
    }
    #[test]
    fn wave_c13_cross_lane_sweep_lower_and_validate() {
        let vocab = CreatureTypeVocabulary::new(
            "wave-c13".to_string(),
            [0u8; 32],
            [
                "Avatar",
                "Bard",
                "Cat",
                "Citizen",
                "Drone",
                "Elf",
                "Goblin",
                "Human",
                "Illusion",
                "Incarnation",
                "Lizard",
                "Rebel",
                "Soldier",
                "Warlock",
                "Wizard",
                "Zombie",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        )
        .expect("vocab");
        type CardCase<'a> = (
            &'a str,
            &'a str,
            Option<&'a str>,
            Option<(&'a str, &'a str)>,
            &'a str,
        );
        let cases: &[CardCase<'_>] = &[
            (
                "Mind Bend",
                "Instant",
                Some("{U}"),
                None,
                "Change the text of target permanent by replacing all instances of one color word with another or one basic land type with another.",
            ),
            (
                "Crystal Spray",
                "Instant",
                Some("{2}{U}"),
                None,
                "Change the text of target spell or permanent by replacing all instances of one color word with another or one basic land type with another until end of turn.
Draw a card.",
            ),
            (
                "Whim of Volrath",
                "Instant",
                Some("{U}"),
                None,
                "Buyback {2}
Change the text of target permanent by replacing all instances of one color word with another or one basic land type with another until end of turn.",
            ),
            (
                "Trait Doctoring",
                "Sorcery",
                Some("{U}"),
                None,
                "Change the text of target permanent by replacing all instances of one color word with another or one basic land type with another until end of turn.
Cipher",
            ),
            (
                "Baleful Mastery",
                "Instant",
                Some("{3}{B}"),
                None,
                "You may pay {1}{B} rather than pay this spell's mana cost.
If the {1}{B} cost was paid, an opponent draws a card.
Exile target creature or planeswalker.",
            ),
            (
                "Fervent Mastery",
                "Sorcery",
                Some("{3}{R}{R}"),
                None,
                "You may pay {2}{R}{R} rather than pay this spell's mana cost.
If the {2}{R}{R} cost was paid, an opponent discards any number of cards, then draws that many cards.
Search your library for up to three cards, put them into your hand, shuffle, then discard three cards at random.",
            ),
            (
                "Quicksilver Fountain",
                "Artifact",
                Some("{3}"),
                None,
                "At the beginning of each player's upkeep, that player puts a flood counter on target non-Island land they control of their choice. That land is an Island for as long as it has a flood counter on it.
At the beginning of each end step, if all lands on the battlefield are Islands, remove all flood counters from them.",
            ),
            (
                "Inscription of Insight",
                "Sorcery",
                Some("{3}{U}"),
                None,
                "Kicker {2}{U}{U}
Choose one. If this spell was kicked, choose any number instead.
• Return up to two target creatures to their owners' hands.
• Scry 2, then draw two cards.
• Target player creates an X/X blue Illusion creature token, where X is the number of cards in their hand.",
            ),
            (
                "Inscription of Ruin",
                "Sorcery",
                Some("{2}{B}"),
                None,
                "Kicker {2}{B}{B}
Choose one. If this spell was kicked, choose any number instead.
• Target opponent discards two cards.
• Return target creature card with mana value 2 or less from your graveyard to the battlefield.
• Destroy target creature with mana value 3 or less.",
            ),
            (
                "Inscription of Abundance",
                "Instant",
                Some("{1}{G}"),
                None,
                "Kicker {2}{G}
Choose one. If this spell was kicked, choose any number instead.
• Put two +1/+1 counters on target creature.
• Target player gains X life, where X is the greatest power among creatures they control.
• Target creature you control fights target creature you don't control.",
            ),
            (
                "Lion's Eye Diamond",
                "Artifact",
                Some("{0}"),
                None,
                "Discard your hand, Sacrifice this artifact: Add three mana of any one color. Activate only as an instant.",
            ),
            (
                "Diamond Lion",
                "Artifact Creature — Cat",
                Some("{2}"),
                Some(("2", "2")),
                "{T}, Discard your hand, Sacrifice this creature: Add three mana of any one color. Activate only as an instant.",
            ),
            (
                "Avacyn's Judgment",
                "Sorcery",
                Some("{1}{R}"),
                None,
                "Madness {X}{R}
Avacyn's Judgment deals 2 damage divided as you choose among any number of targets. If this spell's madness cost was paid, it deals X damage divided as you choose among those permanents and/or players instead.",
            ),
            (
                "Shatterskull Smashing",
                "Sorcery",
                Some("{X}{R}{R}"),
                None,
                "Shatterskull Smashing deals X damage divided as you choose among up to two target creatures and/or planeswalkers. If X is 6 or more, Shatterskull Smashing deals twice X damage divided as you choose among them instead.",
            ),
            (
                "Animal Attendant",
                "Creature — Human Citizen",
                Some("{1}{G}"),
                Some(("1", "2")),
                "{T}: Add one mana of any color. If that mana is spent to cast a non-Human creature spell, that creature enters with an additional +1/+1 counter on it.",
            ),
            (
                "Golgari Brownscale",
                "Creature — Lizard",
                Some("{1}{G}{G}"),
                Some(("2", "3")),
                "When this card is put into your hand from your graveyard, you gain 2 life.
Dredge 2",
            ),
            (
                "Rinoa, Angel Wing",
                "Legendary Creature — Human Rebel Warlock",
                Some("{2}{G}{W}"),
                Some(("3", "3")),
                "At the beginning of combat on your turn, creatures you control with flying get +1/+1 and gain vigilance until end of turn.
Whenever one or more attacking creatures you control die, you may return one of them to the battlefield tapped under its owner's control with a flying counter on it. Do this only once each turn.",
            ),
            (
                "Sinister Waltz",
                "Sorcery",
                Some("{3}{B}{R}"),
                None,
                "Choose three target creature cards in your graveyard. Return two of them at random to the battlefield and put the other on the bottom of your library.",
            ),
            (
                "Confusion in the Ranks",
                "Enchantment",
                Some("{3}{R}{R}"),
                None,
                "Whenever an artifact, creature, or enchantment enters, its controller chooses target permanent another player controls that shares a card type with it. Exchange control of those permanents.",
            ),
            (
                "Songcrafter Mage",
                "Creature — Human Bard",
                Some("{G}{U}{R}"),
                Some(("3", "2")),
                "Flash
When this creature enters, target instant or sorcery card in your graveyard gains harmonize until end of turn. Its harmonize cost is equal to its mana cost.",
            ),
            (
                "Lim-Dûl's Vault",
                "Instant",
                Some("{U}{B}"),
                None,
                "Look at the top five cards of your library. As many times as you choose, you may pay 1 life, put those cards on the bottom of your library in any order, then look at the top five cards of your library. Then shuffle and put the last cards you looked at this way on top in any order.",
            ),
            (
                "Dance with Calamity",
                "Sorcery",
                Some("{7}{R}"),
                None,
                "Shuffle your library. As many times as you choose, you may exile the top card of your library. If the total mana value of the cards exiled this way is 13 or less, you may cast any number of spells from among those cards without paying their mana costs.",
            ),
        ];
        let mut failures: Vec<String> = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in cases {
            if type_line.contains("Planeswalker") {
                let input = crate::custom_card::CustomCardCompileInput {
                    layout: "normal".to_string(),
                    rarity: "mythic".to_string(),
                    faces: vec![crate::custom_card::CustomCardFaceRules {
                        name: name.to_string(),
                        mana_cost: mana_cost.map(ToString::to_string),
                        type_line: type_line.to_string(),
                        oracle_text: oracle.to_string(),
                        power: None,
                        toughness: None,
                        loyalty: Some("3".to_string()),
                        defense: None,
                        color_indicator: None,
                    }],
                };
                let compiled = crate::custom_card::compile_custom_card(&input, &vocab);
                if compiled.program.is_none() {
                    failures.push(format!(
                        "{name}: custom compile failed: {:?}",
                        compiled.report.diagnostics
                    ));
                }
            } else {
                let spec = test_card(name, type_line, mana_cost, pt, oracle);
                match compile_v2_with_inventory(&spec, None, &vocab, true) {
                    Ok(prog) => {
                        if let Err(err) = prog.validate(&vocab) {
                            failures.push(format!("{name}: validate err = {err:?}"));
                        }
                    }
                    Err(err) => {
                        failures.push(format!("{name}: lower err = {}", err.reason_code()));
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 13 (C13) failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_b_wave_b11_cards_lower_and_validate() {
        let mut members: Vec<String> = [
            "Ally",
            "Berserker",
            "Citizen",
            "Cleric",
            "Construct",
            "Demon",
            "Dinosaur",
            "Doctor",
            "Dragon",
            "Eldrazi",
            "Elemental",
            "Elephant",
            "Fish",
            "Fractal",
            "Giant",
            "Goblin",
            "Guest",
            "Hero",
            "Horror",
            "Human",
            "Mercenary",
            "Mutant",
            "Ogre",
            "Ooze",
            "Shaman",
            "Shapeshifter",
            "Spider",
            "Spirit",
            "Symbiote",
            "Time Lord",
            "Turtle",
            "Vedalken",
            "Wall",
            "Warlock",
            "Warrior",
            "Wizard",
            "Zombie",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        members.sort();
        let vocab = CreatureTypeVocabulary::new("wave-b11-vocab".to_string(), [0u8; 32], members)
            .expect("wave b11 vocab");
        let cases = [
            (
                "Emrakul, the World Anew",
                "Legendary Creature — Eldrazi",
                Some("{12}"),
                Some(("12", "12")),
                "When you cast this spell, gain control of all creatures target player controls.\nFlying, protection from spells and from permanents that were cast this turn\nWhen Emrakul leaves the battlefield, sacrifice all creatures you control.\nMadness—Pay six {C}.",
            ),
            (
                "Shadowgrange Archfiend",
                "Creature — Demon",
                Some("{6}{B}"),
                Some(("8", "4")),
                "When this creature enters, each opponent sacrifices a creature with the greatest power among creatures they control. You gain life equal to the greatest power among creatures sacrificed this way.\nMadness—{2}{B}, Pay 8 life.",
            ),
            (
                "From Under the Floorboards",
                "Sorcery",
                Some("{3}{B}{B}"),
                None,
                "Madness {X}{B}{B}\nCreate three tapped 2/2 black Zombie creature tokens and you gain 3 life. If this spell's madness cost was paid, instead create X of those tokens and you gain X life.",
            ),
            (
                "Welcome to the Fold",
                "Sorcery",
                Some("{2}{U}{U}"),
                None,
                "Madness {X}{U}{U}\nGain control of target creature if its toughness is 2 or less. If this spell's madness cost was paid, instead gain control of that creature if its toughness is X or less.",
            ),
            (
                "Foggy Swamp Visions",
                "Sorcery",
                Some("{2}{B}"),
                None,
                "As an additional cost to cast this spell, waterbend {X}.\nExile X target creature cards from graveyards. For each creature card exiled this way, create a token that's a copy of it. At the beginning of your next end step, sacrifice those tokens.",
            ),
            (
                "Katara, Water Tribe's Hope",
                "Legendary Creature — Human Warrior Ally",
                Some("{2}{W}{W}{U}"),
                Some(("3", "3")),
                "Vigilance\nWhen Katara enters, create a 1/1 white Ally creature token.\nWaterbend {X}: Creatures you control have base power and toughness X/X until end of turn. X can't be 0. Activate only during your turn.",
            ),
            (
                "Waterbender's Restoration",
                "Instant — Lesson",
                Some("{1}{W}"),
                None,
                "As an additional cost to cast this spell, waterbend {X}.\nExile X target creatures you control. Return those cards to the battlefield under their owner's control at the beginning of the next end step.",
            ),
            (
                "Crashing Wave",
                "Sorcery",
                Some("{U}{U}"),
                None,
                "As an additional cost to cast this spell, waterbend {X}.\nTap up to X target creatures, then distribute three stun counters among any number of tapped creatures your opponents control.",
            ),
            (
                "Quintorius, Loremaster",
                "Legendary Creature — Elephant Cleric",
                Some("{3}{R}{W}"),
                Some(("3", "5")),
                "Vigilance\nAt the beginning of your end step, exile target noncreature, nonland card from your graveyard. Create a 3/2 red and white Spirit creature token.\n{1}{R}{W}, {T}, Sacrifice a Spirit: Choose target card exiled with Quintorius. You may cast that card this turn without paying its mana cost. If that spell would be put into a graveyard, put it on the bottom of its owner's library instead.",
            ),
            (
                "Kylox's Voltstrider",
                "Artifact — Vehicle",
                Some("{1}{U}{R}"),
                Some(("4", "4")),
                "Collect evidence 6: This Vehicle becomes an artifact creature until end of turn.\nWhenever this Vehicle attacks, you may cast an instant or sorcery spell from among cards exiled with it. If that spell would be put into a graveyard, put it on the bottom of its owner's library instead.\nCrew 2",
            ),
            (
                "Scheming Fence",
                "Creature — Human Citizen",
                Some("{W}{U}"),
                Some(("2", "3")),
                "As this creature enters, you may choose a nonland permanent.\nActivated abilities of the chosen permanent can't be activated.\nThis creature has all activated abilities of the chosen permanent except for loyalty abilities. You may spend mana as though it were mana of any color to activate those abilities.",
            ),
            (
                "Koh, the Face Stealer",
                "Legendary Creature — Shapeshifter Spirit",
                Some("{4}{B}{B}"),
                Some(("6", "6")),
                "When Koh enters, exile up to one other target creature.\nWhenever another nontoken creature dies, you may exile it.\nPay 1 life: Choose a creature card exiled with Koh.\nKoh has all activated and triggered abilities of the last chosen card.",
            ),
            (
                "Soul Immolation",
                "Sorcery",
                Some("{4}{R}"),
                None,
                "As an additional cost to cast this spell, blight X. X can't be greater than the greatest toughness among creatures you control.\nSoul Immolation deals X damage to each opponent and each creature they control.",
            ),
            (
                "Plumb the Forbidden",
                "Instant",
                Some("{1}{B}"),
                None,
                "As an additional cost to cast this spell, you may sacrifice one or more creatures. When you do, copy this spell for each creature sacrificed this way.\nYou draw a card and lose 1 life.",
            ),
            (
                "Kill-Suit Cultist",
                "Creature — Goblin Berserker",
                Some("{R}"),
                Some(("1", "1")),
                "This creature attacks each combat if able.\n{B}, Sacrifice this creature: The next time damage would be dealt to target creature this turn, destroy that creature instead.",
            ),
            (
                "Soul Echo",
                "Enchantment",
                Some("{X}{W}{W}"),
                None,
                "This enchantment enters with X echo counters on it.\nYou don't lose the game for having 0 or less life.\nAt the beginning of your upkeep, sacrifice this enchantment if there are no echo counters on it. Otherwise, target opponent may choose that for each 1 damage that would be dealt to you until your next upkeep, you remove an echo counter from this enchantment instead.",
            ),
            (
                "Gather Specimens",
                "Instant",
                Some("{3}{U}{U}{U}"),
                None,
                "If a creature would enter the battlefield under an opponent's control this turn, it enters under your control instead.",
            ),
            (
                "Yidaro, Wandering Monster",
                "Legendary Creature — Dinosaur Turtle",
                Some("{5}{R}{R}"),
                Some(("8", "8")),
                "Trample, haste\nCycling {1}{R}\nWhen you cycle this card, shuffle it into your library from your graveyard. If you've cycled a card named Yidaro, Wandering Monster four or more times this game, put it onto the battlefield from your graveyard instead.",
            ),
            (
                "The Fourteenth Doctor",
                "Legendary Creature — Time Lord Doctor",
                Some("{G}{W}{U}"),
                Some(("3", "4")),
                "When you cast this spell, reveal the top fourteen cards of your library. Put all Doctor cards revealed this way into your graveyard and the rest on the bottom of your library in a random order.\nYou may have The Fourteenth Doctor enter as a copy of a Doctor card in your graveyard that was put there from your library this turn. If you do, it gains haste until end of turn.",
            ),
            (
                "Superior Spider-Man",
                "Legendary Creature — Spider Human Hero",
                Some("{2}{U}{B}"),
                Some(("4", "4")),
                "Mind Swap — You may have Superior Spider-Man enter as a copy of any creature card in a graveyard, except his name is Superior Spider-Man and he's a 4/4 Spider Human Hero in addition to his other types. When you do, exile that card.",
            ),
            (
                "Wall of Stolen Identity",
                "Creature — Shapeshifter Wall",
                Some("{3}{U}"),
                Some(("0", "0")),
                "You may have this creature enter as a copy of any creature on the battlefield, except it's a Wall in addition to its other types and has defender. When you do, tap the copied creature and it doesn't untap during its controller's untap step for as long as you control this creature.",
            ),
            (
                "Gemini Engine",
                "Artifact Creature — Construct",
                Some("{6}"),
                Some(("3", "4")),
                "Whenever this creature attacks, create a colorless Construct artifact creature token named Twin that's attacking. Its power is equal to this creature's power and its toughness is equal to this creature's toughness. Sacrifice the token at end of combat.",
            ),
            (
                "Pyramids",
                "Artifact",
                Some("{6}"),
                None,
                "{2}: Choose one —\n• Destroy target Aura attached to a land.\n• The next time target land would be destroyed this turn, remove all damage marked on it instead.",
            ),
            (
                "Mirrormind Crown",
                "Artifact — Equipment",
                Some("{4}"),
                None,
                "As long as this Equipment is attached to a creature, the first time you would create one or more tokens each turn, you may instead create that many tokens that are copies of equipped creature.\nEquip {2}",
            ),
            (
                "Moonlit Meditation",
                "Enchantment — Aura",
                Some("{2}{U}"),
                None,
                "Enchant artifact or creature you control\nThe first time you would create one or more tokens each turn, you may instead create that many tokens that are copies of enchanted permanent.",
            ),
            (
                "Esix, Fractal Bloom",
                "Legendary Creature — Fractal",
                Some("{4}{G}{U}"),
                Some(("4", "4")),
                "Flying\nThe first time you would create one or more tokens during each of your turns, you may instead choose a creature other than Esix and create that many tokens that are copies of that creature.",
            ),
            (
                "Ring of Ma'rûf",
                "Artifact",
                Some("{5}"),
                None,
                "{5}, {T}, Exile this artifact: The next time you would draw a card this turn, instead put a card you own from outside the game into your hand.",
            ),
            (
                "Abundance",
                "Enchantment",
                Some("{2}{G}{G}"),
                None,
                "If you would draw a card, you may instead choose land or nonland and reveal cards from the top of your library until you reveal a card of the chosen kind. Put that card into your hand and put all other cards revealed this way on the bottom of your library in any order.",
            ),
            (
                "Cursed Mirror",
                "Artifact",
                Some("{2}{R}"),
                None,
                "{T}: Add {R}.\nAs this artifact enters, you may have it become a copy of any creature on the battlefield until end of turn, except it has haste.",
            ),
            (
                "Quicksilver Elemental",
                "Creature — Elemental",
                Some("{3}{U}{U}"),
                Some(("3", "4")),
                "{U}: This creature gains all activated abilities of target creature until end of turn.\nYou may spend blue mana as though it were mana of any color to pay the activation costs of this creature's abilities.",
            ),
            (
                "Grell Philosopher",
                "Creature — Horror Wizard",
                Some("{3}{U}"),
                Some(("3", "4")),
                "Aberrant Tinkering — When this creature enters and at the beginning of your upkeep, each Horror you control gains all activated abilities of target artifact an opponent controls until end of turn. You may spend blue mana as though it were mana of any color to activate those abilities.",
            ),
            (
                "Symbiote Spider-Man",
                "Legendary Creature — Symbiote Spider Hero",
                Some("{2}{U}"),
                Some(("2", "4")),
                "Whenever this creature deals combat damage to a player, look at that many cards from the top of your library. Put one of them into your hand and the rest into your graveyard.\nFind New Host — {2}{U/B}, Exile this card from your graveyard: Put a +1/+1 counter on target creature you control. It gains this card's other abilities. Activate only as a sorcery.",
            ),
            (
                "Glimpse the Cosmos",
                "Sorcery",
                Some("{1}{U}"),
                None,
                "Look at the top three cards of your library. Put one of them into your hand and the rest on the bottom of your library in any order.\nAs long as you control a Giant, you may cast this card from your graveyard by paying {U} rather than paying its mana cost. If you cast this card this way and it would be put into your graveyard, exile it instead.",
            ),
            (
                "Xander's Pact",
                "Sorcery",
                Some("{4}{B}{B}"),
                None,
                "Casualty 2\nEach opponent exiles the top card of their library. You may cast spells from among those cards this turn. If you cast a spell this way, pay life equal to that spell's mana value rather than pay its mana cost.",
            ),
            (
                "Inside Information",
                "Sorcery",
                Some("{X}{B}{B}"),
                None,
                "Exile the top X cards of target opponent's library. You may play those cards this turn. If you cast a spell this way, pay life equal to its mana value rather than pay its mana cost.",
            ),
            (
                "Mystic Reflection",
                "Instant",
                Some("{1}{U}"),
                None,
                "Choose target nonlegendary creature. The next time one or more creatures or planeswalkers enter this turn, they enter as copies of the chosen creature.\nForetell {U}",
            ),
            (
                "Ogre Battlecaster",
                "Creature — Ogre Shaman",
                Some("{2}{R}"),
                Some(("3", "3")),
                "First strike\nWhenever this creature attacks, you may cast target instant or sorcery card from your graveyard by paying {R}{R} in addition to its other costs. If that spell would be put into a graveyard, exile it instead. When you cast that spell, this creature gets +X/+0 until end of turn, where X is that spell's mana value.",
            ),
            (
                "Havengul Lich",
                "Creature — Zombie Wizard",
                Some("{3}{U}{B}"),
                Some(("4", "4")),
                "{1}: You may cast target creature card in a graveyard this turn. When you cast it this turn, this creature gains all activated abilities of that card until end of turn.",
            ),
        ];
        let mut failures: Vec<String> = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let spec = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_inventory(&spec, None, &vocab, true) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane B Wave 11 (B11) failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_a_wave_a11_cards_lower_and_validate() {
        let mut members: Vec<String> = test_vocab().members().to_vec();
        for extra in [
            "Ally",
            "Beast",
            "Beeble",
            "Bird",
            "Cat",
            "Citizen",
            "Hydra",
            "Illusion",
            "Phyrexian",
            "Robot",
            "Spirit",
            "Warrior",
        ] {
            if !members.iter().any(|m| m == extra) {
                members.push(extra.to_string());
            }
        }
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("test".to_string(), [0u8; 32], members).expect("vocab");

        let cases = [
            (
                "Foggy Swamp Visions",
                "Sorcery",
                Some("{2}{B}"),
                None,
                "As an additional cost to cast this spell, waterbend {X}.\nExile X target creature cards from graveyards. For each creature card exiled this way, create a token that's a copy of it. At the beginning of your next end step, sacrifice those tokens.",
            ),
            (
                "Katara, Water Tribe's Hope",
                "Legendary Creature — Human Warrior Ally",
                Some("{2}{W}{W}{U}"),
                Some(("3", "3")),
                "Vigilance\nWhen Katara enters, create a 1/1 white Ally creature token.\nWaterbend {X}: Creatures you control have base power and toughness X/X until end of turn. X can't be 0. Activate only during your turn.",
            ),
            (
                "Waterbender's Restoration",
                "Instant — Lesson",
                Some("{W}{U}"),
                None,
                "As an additional cost to cast this spell, waterbend {X}.\nExile X target creatures you control. Return those cards to the battlefield under their owner's control at the beginning of the next end step.",
            ),
            (
                "Crashing Wave",
                "Sorcery",
                Some("{U}{U}"),
                None,
                "As an additional cost to cast this spell, waterbend {X}.\nTap up to X target creatures, then distribute three stun counters among any number of tapped creatures your opponents control.",
            ),
            (
                "Bamboozling Beeble",
                "Creature — Beeble",
                Some("{2}{U}"),
                Some(("2", "2")),
                "Protection from Robots\n{1}, {T}: The next time target player would roll one or more dice this turn, instead they roll that many dice plus one and you choose one of those rolls to ignore.",
            ),
            (
                "Viral Spawning",
                "Sorcery",
                Some("{2}{G}"),
                None,
                "Create a 3/3 green Phyrexian Beast creature token with toxic 1.\nCorrupted — As long as an opponent has three or more poison counters and this card is in your graveyard, it has flashback {2}{G}.",
            ),
            (
                "Swans of Bryn Argoll",
                "Creature — Bird Spirit",
                Some("{2}{W/U}{W/U}"),
                Some(("4", "3")),
                "Flying\nIf a source would deal damage to this creature, prevent that damage. The source's controller draws cards equal to the damage prevented this way.",
            ),
            (
                "Inscription of Insight",
                "Sorcery",
                Some("{3}{U}"),
                None,
                "Kicker {2}{U}{U}\nChoose one. If this spell was kicked, choose any number instead.\n• Return up to two target creatures to their owners' hands.\n• Scry 2, then draw two cards.\n• Target player creates an X/X blue Illusion creature token, where X is the number of cards in their hand.",
            ),
            (
                "Inscription of Ruin",
                "Sorcery",
                Some("{2}{B}"),
                None,
                "Kicker {2}{B}{B}\nChoose one. If this spell was kicked, choose any number instead.\n• Target opponent discards two cards.\n• Return target creature card with mana value 2 or less from your graveyard to the battlefield.\n• Destroy target creature with mana value 3 or less.",
            ),
            (
                "Inscription of Abundance",
                "Instant",
                Some("{1}{G}"),
                None,
                "Kicker {2}{G}\nChoose one. If this spell was kicked, choose any number instead.\n• Put two +1/+1 counters on target creature.\n• Target player gains X life, where X is the greatest power among creatures they control.\n• Target creature you control fights target creature you don't control.",
            ),
            (
                "Inside Information",
                "Sorcery",
                Some("{X}{B}{B}"),
                None,
                "Exile the top X cards of target opponent's library. You may play those cards this turn. If you cast a spell this way, pay life equal to its mana value rather than pay its mana cost.",
            ),
            (
                "Animal Attendant",
                "Creature — Human Citizen",
                Some("{1}{G}"),
                Some(("1", "2")),
                "{T}: Add one mana of any color. If that mana is spent to cast a non-Human creature spell, that creature enters with an additional +1/+1 counter on it.",
            ),
            (
                "Diamond Lion",
                "Artifact Creature — Cat",
                Some("{2}"),
                Some(("2", "2")),
                "{T}, Discard your hand, Sacrifice this creature: Add three mana of any one color. Activate only as an instant.",
            ),
            (
                "Lion's Eye Diamond",
                "Artifact",
                Some("{0}"),
                None,
                "Discard your hand, Sacrifice this artifact: Add three mana of any one color. Activate only as an instant.",
            ),
            (
                "Street Spasm",
                "Instant",
                Some("{X}{R}"),
                None,
                "Street Spasm deals X damage to target creature without flying you don't control.\nOverload {X}{X}{R}{R}",
            ),
            (
                "March of Progress",
                "Sorcery",
                Some("{2}{U}"),
                None,
                "Choose target artifact creature you control. For each creature chosen this way, create a token that's a copy of it.\nOverload {6}{U}",
            ),
            (
                "Escape Detection",
                "Instant",
                Some("{2}{U}"),
                None,
                "Freerunning—Return a blue creature you control to its owner's hand.\nReturn target creature to its owner's hand.\nDraw a card.",
            ),
            (
                "Nyxborn Hydra",
                "Enchantment Creature — Hydra",
                Some("{X}{G}"),
                Some(("0", "1")),
                "Bestow {X}{G}{G}\nReach, trample\nThis permanent enters with X +1/+1 counters on it.\nEnchanted creature gets +1/+1 for each +1/+1 counter on this Aura and has reach and trample.",
            ),
        ];

        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in &cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A11 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn wave_c14_cross_lane_sweep_lower_and_validate() {
        let vocab = CreatureTypeVocabulary::new(
            "wave-c14-vocab".to_string(),
            [0u8; 32],
            [
                "Beeble",
                "Bird",
                "Dragon",
                "Fish",
                "Human",
                "Mount",
                "Robot",
                "Shapeshifter",
                "Soldier",
                "Spirit",
                "Vampire",
                "Vehicle",
                "Warrior",
                "Zombie",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        )
        .expect("vocab");
        type Case<'a> = (
            &'a str,
            &'a str,
            Option<&'a str>,
            Option<(&'a str, &'a str)>,
            &'a str,
        );
        let cases: &[Case<'_>] = &[
            (
                "Death-Mask Duplicant",
                "Artifact Creature — Shapeshifter",
                Some("{7}"),
                Some(("5", "5")),
                "Imprint — {1}: Exile target creature card from your graveyard.\nAs long as a card exiled with this creature has flying, this creature has flying. The same is true for fear, first strike, double strike, haste, landwalk, protection, and trample.",
            ),
            (
                "Cairn Wanderer",
                "Creature — Shapeshifter",
                Some("{4}{B}"),
                Some(("4", "4")),
                "Changeling\nAs long as a creature card with flying is in a graveyard, this creature has flying. The same is true for fear, first strike, double strike, deathtouch, haste, landwalk, lifelink, protection, reach, trample, shroud, and vigilance.",
            ),
            (
                "Eater of Virtue",
                "Legendary Artifact — Equipment",
                Some("{1}"),
                None,
                "Whenever equipped creature dies, exile it.\nEquipped creature gets +2/+0.\nAs long as a card exiled with Eater of Virtue has flying, equipped creature has flying. The same is true for first strike, double strike, deathtouch, haste, hexproof, indestructible, lifelink, menace, protection, reach, trample, and vigilance.\nEquip {1}",
            ),
            (
                "Rayami, First of the Fallen",
                "Legendary Creature — Vampire",
                Some("{1}{B}{G}{U}"),
                Some(("5", "4")),
                "If a nontoken creature would die, exile that card with a blood counter on it instead.\nAs long as an exiled creature card with a blood counter on it has flying, Rayami has flying. The same is true for first strike, double strike, deathtouch, haste, hexproof, indestructible, lifelink, menace, protection, reach, trample, and vigilance.",
            ),
            (
                "Concerted Effort",
                "Enchantment",
                Some("{2}{W}{W}"),
                None,
                "At the beginning of each upkeep, creatures you control gain flying until end of turn if a creature you control has flying. The same is true for fear, first strike, double strike, landwalk, protection, trample, and vigilance.",
            ),
            (
                "Bamboozling Beeble",
                "Creature — Beeble",
                Some("{2}{U}"),
                Some(("2", "2")),
                "Protection from Robots\n{1}, {T}: The next time target player would roll one or more dice this turn, instead they roll that many dice plus one and you choose one of those rolls to ignore.",
            ),
            (
                "Invoke Justice",
                "Sorcery",
                Some("{1}{W}{W}{W}{W}"),
                None,
                "Return target permanent card from your graveyard to the battlefield, then distribute four +1/+1 counters among any number of creatures and/or Vehicles target player controls.",
            ),
            (
                "Colfenor's Urn",
                "Artifact",
                Some("{3}"),
                None,
                "Whenever a creature with toughness 4 or greater is put into your graveyard from the battlefield, you may exile it.\nAt the beginning of the end step, if three or more cards have been exiled with this artifact, sacrifice it. If you do, return those cards to the battlefield under their owner's control.",
            ),
            (
                "Primordial Mist",
                "Enchantment",
                Some("{4}{U}"),
                None,
                "At the beginning of your end step, you may manifest the top card of your library.\nExile a face-down permanent you control face up: You may play that card this turn.",
            ),
            (
                "Flash",
                "Instant",
                Some("{1}{U}"),
                None,
                "You may put a creature card from your hand onto the battlefield. If you do, sacrifice it unless you pay its mana cost reduced by {2}.",
            ),
            (
                "Barrow Ghoul",
                "Creature — Zombie",
                Some("{1}{B}"),
                Some(("4", "4")),
                "At the beginning of your upkeep, sacrifice this creature unless you exile the top creature card of your graveyard.",
            ),
            (
                "Rhystic Cave",
                "Land",
                None,
                None,
                "{T}: Choose a color. Add one mana of that color unless any player pays {1}. Activate only as an instant.",
            ),
            (
                "Leadership Vacuum",
                "Instant",
                Some("{2}{U}"),
                None,
                "Target player returns each commander they control from the battlefield to the command zone.\nDraw a card.",
            ),
            (
                "Hellkite Courser",
                "Creature — Dragon",
                Some("{4}{R}{R}"),
                Some(("6", "5")),
                "Flying\nWhen this creature enters, you may put a commander you own from the command zone onto the battlefield. It gains haste. Return it to the command zone at the beginning of the next end step.",
            ),
            (
                "Urza Assembles the Titans",
                "Enchantment — Saga",
                Some("{3}{W}{W}"),
                None,
                "Read ahead\nI — Scry 4, then you may reveal the top card of your library. If a planeswalker card is revealed this way, put it into your hand.\nII — You may put a planeswalker card with mana value 6 or less from your hand onto the battlefield.\nIII — You may activate the loyalty abilities of planeswalkers you control twice this turn rather than only once.",
            ),
            (
                "Cartographer's Hawk",
                "Creature — Bird",
                Some("{1}{W}"),
                Some(("2", "1")),
                "Flying\nWhen this creature deals combat damage to a player who controls more lands than you, return it to its owner's hand. If you do, you may search your library for a Plains card, put it onto the battlefield tapped, then shuffle.",
            ),
        ];
        let mut failures: Vec<String> = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in cases {
            let spec = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_inventory(&spec, None, &vocab, true) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 14 (C14) failures:\n{}",
            failures.join("\n")
        );
    }
    #[test]
    fn lane_a_wave_a12_cards_lower_and_validate() {
        let mut members: Vec<String> = [
            "Advisor",
            "Astartes",
            "Beast",
            "Berserker",
            "Demon",
            "Human",
            "Hydra",
            "Insect",
            "Mutant",
            "Noble",
            "Zombie",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        members.sort();
        let vocab = CreatureTypeVocabulary::new(
            "v2-lowering-wave-a12-vocab".to_string(),
            [0u8; 32],
            members,
        )
        .expect("wave a12 vocab");
        let cases = [
            (
                "Khârn the Betrayer",
                "Legendary Creature — Astartes Berserker",
                Some("{3}{R}"),
                Some(("5", "1")),
                "Berzerker — Khârn the Betrayer attacks or blocks each combat if able.\nSigil of Corruption — When you lose control of Khârn the Betrayer, draw two cards.\nThe Betrayer — If damage would be dealt to Khârn the Betrayer, prevent that damage and an opponent of your choice gains control of it.",
            ),
            (
                "Polukranos, Unchained",
                "Legendary Creature — Zombie Hydra",
                Some("{2}{B}{G}"),
                Some(("0", "0")),
                "Polukranos enters with six +1/+1 counters on it. It escapes with twelve +1/+1 counters on it instead.\nIf damage would be dealt to Polukranos while it has a +1/+1 counter on it, prevent that damage and remove that many +1/+1 counters from it.\n{1}{B}{G}: Polukranos fights another target creature.\nEscape—{4}{B}{G}, Exile six other cards from your graveyard.",
            ),
            (
                "Bloatfly Swarm",
                "Creature — Insect Mutant",
                Some("{3}{B}"),
                Some(("0", "0")),
                "Flying\nThis creature enters with five +1/+1 counters on it.\nIf damage would be dealt to this creature while it has a +1/+1 counter on it, prevent that damage, remove that many +1/+1 counters from it, then give each player a rad counter for each +1/+1 counter removed this way.",
            ),
            (
                "Deflecting Palm",
                "Instant",
                Some("{R}{W}"),
                None,
                "The next time a source of your choice would deal damage to you this turn, prevent that damage. If damage is prevented this way, Deflecting Palm deals that much damage to that source's controller.",
            ),
            (
                "Sokrates, Athenian Teacher",
                "Legendary Creature — Human Advisor",
                Some("{1}{W}{U}"),
                Some(("0", "4")),
                "Defender\nSokrates has hexproof as long as it's untapped.\nSokratic Dialogue — {T}: Until end of turn, target creature gains \"If this creature would deal combat damage to a player, prevent that damage. This creature's controller and that player each draw half that many cards, rounded down.\"",
            ),
            (
                "Louisoix's Sacrifice",
                "Instant",
                Some("{U}"),
                None,
                "As an additional cost to cast this spell, sacrifice a legendary creature or pay {2}.\nCounter target activated ability, triggered ability, or noncreature spell.",
            ),
            (
                "Tale's End",
                "Instant",
                Some("{1}{U}"),
                None,
                "Counter target activated ability, triggered ability, or legendary spell.",
            ),
            (
                "Invoke Justice",
                "Sorcery",
                Some("{1}{W}{W}{W}{W}"),
                None,
                "Return target permanent card from your graveyard to the battlefield, then distribute four +1/+1 counters among any number of creatures and/or Vehicles target player controls.",
            ),
            (
                "Overblaze",
                "Instant — Arcane",
                Some("{3}{R}"),
                None,
                "Each time target permanent would deal damage to a permanent or player this turn, it deals double that damage to that permanent or player instead.\nSplice onto Arcane {2}{R}{R}",
            ),
            (
                "Loot, Exuberant Explorer",
                "Legendary Creature — Beast Noble",
                Some("{2}{G}"),
                Some(("1", "4")),
                "You may play an additional land on each of your turns.\n{4}{G}{G}, {T}: Look at the top six cards of your library. You may reveal a creature card with mana value less than or equal to the number of lands you control from among them and put it onto the battlefield. Put the rest on the bottom in a random order.",
            ),
            (
                "Artificer's Hex",
                "Enchantment — Aura",
                Some("{B}"),
                None,
                "Enchant Equipment\nAt the beginning of your upkeep, if enchanted Equipment is attached to a creature, destroy that creature.",
            ),
            (
                "Xathrid Demon",
                "Creature — Demon",
                Some("{3}{B}{B}{B}"),
                Some(("7", "7")),
                "Flying, trample\nAt the beginning of your upkeep, sacrifice a creature other than this creature, then each opponent loses life equal to the sacrificed creature's power. If you can't sacrifice a creature, tap this creature and you lose 7 life.",
            ),
        ];

        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in &cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A12 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn wave_c15_cross_lane_sweep_lower_and_validate() {
        let vocab = test_vocab();
        let cases = [
            (
                "Silhouette",
                "Instant",
                Some("{1}{U}"),
                None,
                "Choose target creature. If a spell or ability that targets that creature would cause a source to deal damage to that creature this turn, prevent that damage.",
            ),
            (
                "Nature's Kiss",
                "Enchantment — Aura",
                Some("{1}{G}"),
                None,
                "Enchant creature\n{1}, Exile the top card of your graveyard: Enchanted creature gets +1/+1 until end of turn.",
            ),
            (
                "Alms",
                "Enchantment",
                Some("{W}"),
                None,
                "{1}, Exile the top card of your graveyard: Prevent the next 1 damage that would be dealt to target creature this turn.",
            ),
            (
                "Polukranos, Unchained",
                "Legendary Creature — Zombie Warrior",
                Some("{2}{B}{G}"),
                Some(("0", "0")),
                "Polukranos enters with six +1/+1 counters on it. It escapes with twelve +1/+1 counters on it instead.\nIf damage would be dealt to Polukranos while it has a +1/+1 counter on it, prevent that damage and remove that many +1/+1 counters from it.\n{1}{B}{G}: Polukranos fights another target creature.\nEscape—{4}{B}{G}, Exile six other cards from your graveyard.",
            ),
            (
                "Mirri, Weatherlight Duelist",
                "Legendary Creature — Human Warrior",
                Some("{1}{G}{W}"),
                Some(("3", "2")),
                "First strike\nWhenever Mirri attacks, each opponent can't block with more than one creature this combat.\nAs long as Mirri is tapped, no more than one creature can attack you each combat.",
            ),
            (
                "Odric, Master Tactician",
                "Legendary Creature — Human Soldier",
                Some("{2}{W}{W}"),
                Some(("3", "4")),
                "First strike\nWhenever Odric and at least three other creatures attack, you choose which creatures block this combat and how those creatures block.",
            ),
            (
                "Brutal Hordechief",
                "Creature — Goblin Warrior",
                Some("{3}{B}"),
                Some(("3", "3")),
                "Whenever a creature you control attacks, defending player loses 1 life and you gain 1 life.\n{3}{R/W}{R/W}: Creatures your opponents control block this turn if able, and you choose how those creatures block.",
            ),
            (
                "Fury Storm",
                "Instant",
                Some("{2}{R}{R}"),
                None,
                "When you cast this spell, copy it for each time you've cast your commander from the command zone this game. You may choose new targets for the copies.\nCopy target instant or sorcery spell. You may choose new targets for the copy.",
            ),
            (
                "Study Hall",
                "Land",
                None,
                None,
                "{T}: Add {C}.\n{1}, {T}: Add one mana of any color. When you spend this mana to cast your commander, scry X, where X is the number of times it's been cast from the command zone this game.",
            ),
            (
                "Narset's Reversal",
                "Instant",
                Some("{U}{U}"),
                None,
                "Copy target instant or sorcery spell, then return it to its owner's hand. You may choose new targets for the copy.",
            ),
            (
                "Intet, the Dreamer",
                "Legendary Creature — Human Soldier",
                Some("{3}{G}{U}{R}"),
                Some(("6", "6")),
                "Flying\nWhenever Intet deals combat damage to a player, you may pay {2}{U}. If you do, exile the top card of your library face down. You may look at that card for as long as it remains exiled. You may play that card without paying its mana cost for as long as Intet remains on the battlefield.",
            ),
            (
                "Overblaze",
                "Instant — Arcane",
                Some("{3}{R}"),
                None,
                "Each time target permanent would deal damage to a permanent or player this turn, it deals double that damage to that permanent or player instead.\nSplice onto Arcane {2}{R}{R}",
            ),
            (
                "Transforming Flourish",
                "Instant",
                Some("{2}{R}"),
                None,
                "Demonstrate\nDestroy target artifact or creature you don't control. If that permanent is destroyed this way, its controller exiles cards from the top of their library until they exile a nonland card, then they may cast that card without paying its mana cost.",
            ),
            (
                "Coin of Fate",
                "Artifact",
                Some("{1}{W}"),
                None,
                "When this artifact enters, surveil 1.\n{3}{W}, {T}, Exile two creature cards from your graveyard, Sacrifice this artifact: An opponent chooses one of the exiled cards. You put that card on the bottom of your library and return the other to the battlefield tapped. You become the monarch.",
            ),
        ];
        let mut failures: Vec<String> = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let spec = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_inventory(&spec, None, &vocab, true) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 15 (C15) failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_a_wave_a13_cards_lower_and_validate() {
        let mut members: Vec<String> = [
            "Advisor",
            "Angel",
            "Artificer",
            "Assassin",
            "Beast",
            "Cleric",
            "Construct",
            "Demon",
            "Dragon",
            "Druid",
            "Elf",
            "Giant",
            "Goblin",
            "Horror",
            "Human",
            "Knight",
            "Merfolk",
            "Mutant",
            "Noble",
            "Scientist",
            "Soldier",
            "Spirit",
            "Vampire",
            "Warrior",
            "Wizard",
            "Zombie",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        members.sort();
        let vocab = CreatureTypeVocabulary::new(
            "v2-lowering-wave-a13-vocab".to_string(),
            [0u8; 32],
            members,
        )
        .expect("wave a13 vocab");
        let cases = [
            (
                "Honorable Passage",
                "Instant",
                Some("{1}{W}"),
                None,
                "The next time a source of your choice would deal damage to any target this turn, prevent that damage. If damage from a red source is prevented this way, Honorable Passage deals that much damage to the source's controller.",
            ),
            (
                "Shadowbane",
                "Instant",
                Some("{1}{W}"),
                None,
                "The next time a source of your choice would deal damage to you and/or creatures you control this turn, prevent that damage. If damage from a black source is prevented this way, you gain that much life.",
            ),
            (
                "Comeuppance",
                "Instant",
                Some("{3}{W}"),
                None,
                "Prevent all damage that would be dealt to you and planeswalkers you control this turn by sources you don't control. If damage from a creature source is prevented this way, Comeuppance deals that much damage to that creature. If damage from a noncreature source is prevented this way, Comeuppance deals that much damage to the source's controller.",
            ),
            (
                "Twinning Glass",
                "Artifact",
                Some("{4}"),
                None,
                "{1}, {T}: You may cast a spell from your hand without paying its mana cost if it has the same name as a spell that was cast this turn.",
            ),
            (
                "Retraced Image",
                "Sorcery",
                Some("{U}"),
                None,
                "Reveal a card in your hand, then put that card onto the battlefield if it has the same name as a permanent.",
            ),
            (
                "Cemetery Illuminator",
                "Creature — Spirit",
                Some("{1}{U}{U}"),
                Some(("2", "3")),
                "Flying\nWhenever this creature enters or attacks, exile a card from a graveyard.\nYou may look at the top card of your library any time.\nOnce each turn, you may cast a spell from the top of your library if it shares a card type with a card exiled with this creature.",
            ),
            (
                "Scion of Halaster",
                "Legendary Enchantment — Background",
                Some("{1}{B}"),
                None,
                "Commander creatures you own have \"The first time you would draw a card each turn, instead look at the top two cards of your library. Put one of them into your graveyard and the other back on top of your library. Then draw a card.\"",
            ),
            (
                "Professor Hojo",
                "Legendary Creature — Human Scientist",
                Some("{1}{G}"),
                Some(("1", "3")),
                "The first activated ability you activate during your turn that targets a creature you control costs {2} less to activate.\nWhenever one or more creatures you control become the target of an activated ability, draw a card. This ability triggers only once each turn.",
            ),
            (
                "Change of Plans",
                "Instant",
                Some("{X}{1}{U}"),
                None,
                "Each of X target creatures you control connive. You may have any number of them phase out.",
            ),
            (
                "Turf War",
                "Enchantment",
                Some("{4}{R}"),
                None,
                "When this enchantment enters, for each player, put a contested counter on target land that player controls.\nWhenever a creature deals combat damage to a player, if that player controls one or more lands with contested counters on them, that creature's controller gains control of one of those lands of their choice and untaps it.",
            ),
        ];

        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in &cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        let tezzeret_card = test_card(
            "Tezzeret, Betrayer of Flesh",
            "Legendary Planeswalker — Tezzeret",
            Some("{2}{U}{U}"),
            None,
            "The first activated ability of an artifact you activate each turn costs {2} less to activate.\n+1: Draw two cards. Then discard two cards unless you discard an artifact card.\n−2: Target artifact becomes an artifact creature. If it isn't a Vehicle, it has base power and toughness 4/4.\n−6: You get an emblem with \"Whenever an artifact you control becomes tapped, draw a card.\"",
        );
        let tezzeret_inv = spellwake_content::Inventory::single_custom(
            tezzeret_card,
            vec![Some("4".to_string())],
            vec![None],
            None,
            vec!["U".to_string()],
        );
        match compile_v2_with_inventory(&tezzeret_inv.cards[0], Some(&tezzeret_inv), &vocab, true) {
            Ok(prog) => {
                if let Err(err) = prog.validate(&vocab) {
                    failures.push(format!(
                        "Tezzeret, Betrayer of Flesh: validate err = {err:?}"
                    ));
                }
            }
            Err(err) => {
                failures.push(format!(
                    "Tezzeret, Betrayer of Flesh: lower err = {}",
                    err.reason_code()
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A13 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn lane_b_wave_b13_cards_lower_and_validate() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        let names = [
            "The Twelfth Doctor",
            "Anhelo, the Painter",
            "Ashad, the Lone Cyberman",
            "Death-Mask Duplicant",
            "Cairn Wanderer",
            "Eater of Virtue",
            "Altar of the Wretched // Wretched Bonemass",
            "Rayami, First of the Fallen",
            "Concerted Effort",
            "The Enigma Jewel // Locus of Enlightenment",
            "Deification",
            "Odric, Master Tactician",
            "Brutal Hordechief",
            "Clay Champion",
            "Nova Pentacle",
            "Cuombajj Witches",
            "Karplusan Minotaur",
            "Pandemonium",
            "Flooded Woodlands",
            "Reclamation",
            "Artificial Evolution",
            "Comeuppance",
        ];
        let mut failures = Vec::new();
        for name in names {
            let Some(card) = inventory.cards.iter().find(|c| c.name == name) else {
                failures.push(format!("{name}: not found in catalogue"));
                continue;
            };
            if let Err(err) = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true) {
                failures.push(format!("{name}: {}", err.reason_code()));
            }
        }
        assert!(
            failures.is_empty(),
            "Lane B Wave B13 failures:\n{}",
            failures.join("\n")
        );
    }
    #[test]
    fn wave_c16_cross_lane_sweep_lower_and_validate() {
        let vocab = test_vocab();
        let cases = [
            (
                "Desertion",
                "Instant",
                Some("{3}{U}{U}"),
                None,
                "Counter target spell. If an artifact or creature spell is countered this way, put that card onto the battlefield under your control instead of into its owner's graveyard.",
            ),
            (
                "Goblin Lyre",
                "Artifact",
                Some("{1}"),
                None,
                "Sacrifice this artifact: Flip a coin. If you win the flip, this artifact deals damage to target opponent or planeswalker equal to the number of creatures you control. If you lose the flip, this artifact deals damage to you equal to the number of creatures that opponent or that planeswalker's controller controls.",
            ),
            (
                "Silver Surfer, Galactus's Herald",
                "Legendary Creature — Human",
                Some("{2}{W}{U}"),
                Some(("3", "3")),
                "Flying\nWhen Silver Surfer enters, you may search your library for a card named Galactus, Devourer of Worlds, reveal it, put it into your hand, then shuffle.\nWhenever Silver Surfer deals combat damage to a player, until the end of your next turn, target creature attacks that player each combat if able.",
            ),
            (
                "Gaze of Pain",
                "Sorcery",
                Some("{1}{B}"),
                None,
                "Until end of turn, whenever a creature you control attacks and isn't blocked, you may choose to have it deal damage equal to its power to a target creature. If you do, it assigns no combat damage this turn.",
            ),
            (
                "Immard, the Stormcleaver",
                "Legendary Creature — Human Soldier",
                Some("{1}{U}{R}{W}"),
                Some(("4", "4")),
                "Whenever Immard, the Stormcleaver enters or attacks, put a charge counter on it or remove one from it. When you remove a counter this way, choose one —\n• Immard deals 4 damage to any target.\n• Immard gains lifelink and indestructible until end of turn.",
            ),
            (
                "Memory Vessel",
                "Artifact",
                Some("{5}"),
                None,
                "{T}, Exile this artifact: Each player exiles the top seven cards of their library. Until your next turn, players may play cards they exiled this way, and they can't play cards from their hand. Activate only as a sorcery.",
            ),
            (
                "Loot, Exuberant Explorer",
                "Legendary Creature — Beast",
                Some("{2}{G}"),
                Some(("1", "4")),
                "You may play an additional land on each of your turns.\n{4}{G}{G}, {T}: Look at the top six cards of your library. You may reveal a creature card with mana value less than or equal to the number of lands you control from among them and put it onto the battlefield. Put the rest on the bottom in a random order.",
            ),
            (
                "Radagast the Brown",
                "Legendary Creature — Human",
                Some("{2}{G}{G}"),
                Some(("2", "5")),
                "Whenever Radagast or another nontoken creature you control enters, look at the top X cards of your library, where X is that creature's mana value. You may reveal a creature card that doesn't share a creature type with a creature you control from among those cards and put it into your hand. Put the rest on the bottom of your library in a random order.",
            ),
            (
                "Dodgy Jalopy",
                "Artifact — Vehicle",
                Some("{2}{G}"),
                Some(("*", "5")),
                "Trample\nDodgy Jalopy's power is equal to the greatest mana value among creatures you control.\nCrew 3\nScavenge {2}{G}",
            ),
            (
                "Boneyard Mycodrax",
                "Creature — Human",
                Some("{3}{B}"),
                Some(("*", "*")),
                "Boneyard Mycodrax's power and toughness are each equal to the number of other creature cards in your graveyard.\nScavenge {4}{B}",
            ),
            (
                "Parnesse, the Subtle Brush",
                "Legendary Creature — Human",
                Some("{2}{U}{B}{R}"),
                Some(("4", "4")),
                "Whenever you or a permanent you control becomes the target of a spell or ability an opponent controls, counter that spell or ability unless that player pays 4 life.\nWhenever you copy a spell, up to one target opponent may also copy that spell. They may choose new targets for that copy.",
            ),
            (
                "Chiss-Goria, Forge Tyrant",
                "Legendary Creature — Human",
                Some("{6}{R}{R}{R}"),
                Some(("5", "4")),
                "Affinity for artifacts\nFlying, haste\nWhenever Chiss-Goria attacks, exile the top five cards of your library. You may cast an artifact spell from among them this turn. If you do, it has affinity for artifacts.",
            ),
        ];
        let mut failures: Vec<String> = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let spec = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_inventory(&spec, None, &vocab, true) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 16 (C16) failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_a_wave_a14_cards_lower_and_validate() {
        let mut members: Vec<String> = [
            "Dragon", "Efreet", "Eldrazi", "Human", "Knight", "Sphinx", "Spirit", "Wurm",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        members.sort();
        let vocab = CreatureTypeVocabulary::new(
            "v2-lowering-wave-a14-vocab".to_string(),
            [0u8; 32],
            members,
        )
        .expect("wave a14 vocab");
        let cases = [
            (
                "Shiko and Narset, Unified",
                "Legendary Creature \u{2014} Human Spirit Dragon",
                Some("{1}{U}{R}{W}"),
                Some(("4", "4")),
                "Flying, vigilance\nFlurry \u{2014} Whenever you cast your second spell each turn, copy that spell if it targets a permanent or player, and you may choose new targets for the copy. If you don't copy a spell this way, draw a card.",
            ),
            (
                "Not of This World",
                "Kindred Instant \u{2014} Eldrazi",
                Some("{7}"),
                None,
                "Counter target spell or ability that targets a permanent you control.\nThis spell costs {7} less to cast if it targets a spell or ability that targets a creature you control with power 7 or greater.",
            ),
            (
                "Emissary of Grudges",
                "Creature \u{2014} Efreet",
                Some("{5}{R}"),
                Some(("6", "5")),
                "Flying, haste\nAs this creature enters, secretly choose an opponent.\nReveal the player you chose: Choose new targets for target spell or ability if it's controlled by the chosen player and if it targets you or a permanent you control. Activate only once.",
            ),
            (
                "Ormos, Archive Keeper",
                "Legendary Creature \u{2014} Sphinx",
                Some("{4}{U}{U}"),
                Some(("5", "5")),
                "Flying\nIf you would draw a card while your library has no cards in it, instead put five +1/+1 counters on Ormos.\n{1}{U}{U}, Discard three cards with different names: Draw five cards.",
            ),
            (
                "Transmutation Font",
                "Artifact",
                Some("{5}"),
                None,
                "{T}: Create your choice of a Blood token, a Clue token, or a Food token.\n{3}, {T}, Sacrifice three artifact tokens with different names: Search your library for an artifact card, put it onto the battlefield, then shuffle. Activate only as a sorcery.",
            ),
            (
                "Well-Laid Plans",
                "Enchantment",
                Some("{2}{U}"),
                None,
                "Prevent all damage that would be dealt to a creature by another creature if they share a color.",
            ),
            (
                "Detection Tower",
                "Land",
                None,
                None,
                "{T}: Add {C}.\n{1}, {T}: Until end of turn, your opponents and creatures your opponents control with hexproof can be the targets of spells and abilities you control as though they didn't have hexproof.",
            ),
            (
                "Seasons Past",
                "Sorcery",
                Some("{4}{G}{G}"),
                None,
                "Return any number of cards with different mana values from your graveyard to your hand. Put Seasons Past on the bottom of its owner's library.",
            ),
            (
                "Moorland Rescuer",
                "Creature \u{2014} Human Knight",
                Some("{5}{W}"),
                Some(("4", "4")),
                "When this creature dies, return any number of other creature cards with total power X or less from your graveyard to the battlefield, where X is this creature's power. Exile this card.",
            ),
            (
                "Desert Were-Worm",
                "Creature \u{2014} Dragon Wurm",
                Some("{4}{R}{R}"),
                Some(("4", "6")),
                "This creature gets +2/+0 for each Mountain you control.\nWhenever you attack with creatures with total power 12 or greater for the first time each turn, untap all attacking creatures. After this phase, there is an additional combat phase.",
            ),
            (
                "Ugin's Mastery",
                "Enchantment",
                Some("{4}"),
                None,
                "Whenever you cast a colorless creature spell, manifest the top card of your library.\nWhenever you attack with creatures with total power 6 or greater, you may turn a face-down creature you control face up.",
            ),
        ];

        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in &cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A14 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn lane_b_wave_b14_cards_lower_and_validate() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        let names = [
            "Spider-Man 2099",
            "Serra Avenger",
            "Jace Reawakened",
            "Null Summoner",
            "Azula, Cunning Usurper",
            "Tinybones, Bauble Burglar",
            "Brago's Representative",
            "Ballot Broker",
            "Tivit, Seller of Secrets",
            "Standard Bearer",
            "Coalition Flag",
            "Coalition Honor Guard",
            "Haktos the Unscarred",
            "Commander's Plate",
            "Lavabrink Venturer",
            "Xantcha, Sleeper Agent",
            "The Aetherspark",
            "Galactus, Devourer of Worlds",
            "Public Enemy",
            "Weeping Angel",
            "Open the Omenpaths",
            "Omnath, Locus of All",
            "Tannuk, Steadfast Second",
        ];
        let mut failures = Vec::new();
        for name in names {
            let Some(card) = inventory.cards.iter().find(|c| c.name == name) else {
                failures.push(format!("{name}: not found in catalogue"));
                continue;
            };
            if let Err(err) = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true) {
                failures.push(format!("{name}: {}", err.reason_code()));
            }
        }
        assert!(
            failures.is_empty(),
            "Lane B Wave B14 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_c_wave_17_batch() {
        let mut members: Vec<String> = [
            "Advisor",
            "Beast",
            "Bird",
            "Cleric",
            "Clown",
            "Druid",
            "Elemental",
            "Elf",
            "Germ",
            "Goblin",
            "Hero",
            "Horror",
            "Human",
            "Mount",
            "Ninja",
            "Phyrexian",
            "Robot",
            "Rogue",
            "Shaman",
            "Soldier",
            "Spirit",
            "Vampire",
            "Villain",
            "Warrior",
            "Zombie",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        members.sort();
        let vocab =
            CreatureTypeVocabulary::new("v2-w17-test-vocab".to_string(), [0u8; 32], members)
                .expect("w17 vocab");
        let cases = [
            (
                "Rise from the Wreck",
                "Sorcery",
                Some("{2}{G}"),
                None,
                "Return up to one target creature card, up to one target Mount card, up to one target Vehicle card, and up to one target creature card with no abilities from your graveyard to your hand.",
            ),
            (
                "Kotose, the Silent Spider",
                "Legendary Creature — Human Ninja",
                Some("{3}{U}{B}"),
                Some(("4", "4")),
                "When Kotose enters, exile target card other than a basic land card from an opponent's graveyard. Search that player's graveyard, hand, and library for any number of cards with the same name as that card and exile them. Then that player shuffles. For as long as you control Kotose, you may play one of the exiled cards, and you may spend mana as though it were mana of any color to cast it.",
            ),
            (
                "Attempted Murder",
                "Sorcery",
                Some("{X}{U}{B}"),
                None,
                "Choose target creature. Roll X six-sided dice. For each even result, put two -1/-1 counters on that creature. For each odd result, create a 1/2 blue Bird creature token with flying named Storm Crow.",
            ),
            (
                "Clown Car",
                "Artifact — Vehicle",
                Some("{X}"),
                Some(("1", "1")),
                "When this Vehicle enters, roll X six-sided dice. For each odd result, create a 1/1 white Clown Robot artifact creature token. For each even result, put a +1/+1 counter on this Vehicle.\nCrew 2",
            ),
            (
                "Living Laser",
                "Legendary Creature — Elemental Villain",
                Some("{2}{R}"),
                Some(("3", "1")),
                "Haste\nWhenever Living Laser attacks, for each card you've discarded this turn, create a token that's a copy of Living Laser, except the token isn't legendary. The tokens enter tapped and attacking. Exile the tokens at the beginning of the next end step.",
            ),
            (
                "Summoner's Grimoire",
                "Artifact — Book Equipment",
                Some("{3}{G}"),
                None,
                "Job select\nEquipped creature is a Shaman in addition to its other types and has \"Whenever this creature attacks, you may put a creature card from your hand onto the battlefield. If that card is an enchantment card, it enters tapped and attacking.\"\nAbraxas — Equip {3}",
            ),
            (
                "Kalitas, Bloodchief of Ghet",
                "Legendary Creature — Vampire Warrior",
                Some("{5}{B}{B}"),
                Some(("5", "5")),
                "{B}{B}{B}, {T}: Destroy target creature. If that creature dies this way, create a black Vampire creature token. Its power is equal to that creature's power and its toughness is equal to that creature's toughness.",
            ),
            (
                "Outlaws' Merriment",
                "Enchantment",
                Some("{1}{R}{W}{W}"),
                None,
                "At the beginning of your upkeep, choose one at random. Create a red and white creature token with those characteristics.\n• 3/1 Human Warrior with trample and haste.\n• 2/1 Human Cleric with lifelink and haste.\n• 1/2 Human Rogue with haste and \"When this token enters, it deals 1 damage to any target.\"",
            ),
            (
                "Kethis, the Hidden Hand",
                "Legendary Creature — Elf Advisor",
                Some("{W}{B}{G}"),
                Some(("3", "4")),
                "Legendary spells you cast cost {1} less to cast.\nExile two legendary cards from your graveyard: Until end of turn, each legendary card in your graveyard gains \"You may play this card from your graveyard.\"",
            ),
            (
                "The Grim Captain's Locker",
                "Legendary Artifact",
                Some("{3}{B}"),
                None,
                "{T}: Surveil 1.\n{T}: Until end of turn, each creature card in your graveyard gains \"Escape—{3}{B}, Exile four other cards from your graveyard.\"",
            ),
            (
                "Rix Maadi Guildmage",
                "Creature — Human Shaman",
                Some("{B}{R}"),
                Some(("2", "2")),
                "{B}{R}: Target blocking creature gets -1/-1 until end of turn.\n{B}{R}: Target player who lost life this turn loses 1 life.",
            ),
            (
                "Crown of Doom",
                "Artifact",
                Some("{3}"),
                None,
                "Whenever a creature attacks you or a planeswalker you control, it gets +2/+0 until end of turn.\n{2}: Target player other than this artifact's owner gains control of it. Activate only during your turn.",
            ),
            (
                "Phyrexian Vindicator",
                "Creature — Phyrexian Horror",
                Some("{W}{W}{W}{W}"),
                Some(("5", "5")),
                "Flying\nIf damage would be dealt to this creature, prevent that damage. When damage is prevented this way, this creature deals that much damage to any other target.",
            ),
            (
                "Call for Aid",
                "Sorcery",
                Some("{4}{R}"),
                None,
                "Gain control of all creatures target opponent controls until end of turn. Untap those creatures. They gain haste until end of turn. You can't attack that player this turn. You can't sacrifice those creatures this turn.",
            ),
            (
                "Detection Tower",
                "Land",
                None,
                None,
                "{T}: Add {C}.\n{1}, {T}: Until end of turn, your opponents and creatures your opponents control with hexproof can be the targets of spells and abilities you control as though they didn't have hexproof.",
            ),
        ];
        let mut failures: Vec<String> = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let spec = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_inventory(&spec, None, &vocab, true) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 17 (C17) failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_a_wave_a15_cards_lower_and_validate() {
        let vocab = CreatureTypeVocabulary::new(
            "wave-a15-inline".to_string(),
            [0u8; 32],
            [
                "Demon",
                "Dreadnought",
                "Goblin",
                "Human",
                "Knight",
                "Minion",
                "Nightmare",
                "Phyrexian",
                "Troll",
                "Wizard",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        )
        .expect("inline vocab");

        let cases = [
            (
                "Xantcha, Sleeper Agent",
                "Legendary Creature \u{2014} Phyrexian Minion",
                Some("{1}{B}{R}"),
                Some(("5", "5")),
                "Xantcha enters under the control of an opponent of your choice.\nXantcha attacks each combat if able and can't attack its owner or planeswalkers its owner controls.\n{3}: Xantcha's controller loses 2 life and you draw a card. Any player may activate this ability.",
            ),
            (
                "Tasha, the Witch Queen",
                "Legendary Planeswalker \u{2014} Tasha",
                Some("{3}{U}{B}"),
                None,
                "Whenever you cast a spell you don't own, create a 3/3 black Demon creature token.\n+1: Draw a card. For each opponent, exile up to one target instant or sorcery card from that player's graveyard and put a page counter on it.\n\u{2212}3: You may cast a spell from among cards in exile with page counters on them without paying its mana cost.\nTasha, the Witch Queen can be your commander.",
            ),
            (
                "Ashiok, Nightmare Muse",
                "Legendary Planeswalker \u{2014} Ashiok",
                Some("{3}{U}{B}"),
                None,
                "+1: Create a 2/3 blue and black Nightmare creature token with \"Whenever this token attacks or blocks, each opponent exiles the top two cards of their library.\"\n\u{2212}3: Return target nonland permanent to its owner's hand, then that player exiles a card from their hand.\n\u{2212}7: You may cast up to three spells from among face-up cards your opponents own from exile without paying their mana costs.",
            ),
            (
                "Mossbridge Troll",
                "Creature \u{2014} Troll",
                Some("{5}{G}{G}"),
                Some(("5", "5")),
                "If this creature would be destroyed, regenerate it.\nTap any number of untapped creatures you control other than this creature with total power 10 or greater: This creature gets +20/+20 until end of turn.",
            ),
            (
                "Phyrexian Dreadnought",
                "Artifact Creature \u{2014} Phyrexian Dreadnought",
                Some("{1}"),
                Some(("12", "12")),
                "Trample\nWhen this creature enters, sacrifice it unless you sacrifice any number of creatures with total power 12 or greater.",
            ),
            (
                "Goblin Researcher",
                "Creature \u{2014} Goblin Wizard",
                Some("{1}{R}"),
                Some(("2", "1")),
                "When this creature enters, exile the top card of your library. During any turn you attacked with this creature, you may play that card.",
            ),
            (
                "Summon: Brynhildr",
                "Enchantment Creature \u{2014} Saga Knight",
                Some("{1}{R}"),
                Some(("2", "1")),
                "I \u{2014} Chain \u{2014} Exile the top card of your library. During any turn you put a lore counter on this Saga, you may play that card.\nII, III \u{2014} Gestalt Mode \u{2014} When you next cast a creature spell this turn, it gains haste until end of turn.",
            ),
        ];

        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in &cases {
            if type_line.contains("Planeswalker") {
                let input = crate::custom_card::CustomCardCompileInput {
                    layout: "normal".to_string(),
                    rarity: "mythic".to_string(),
                    faces: vec![crate::custom_card::CustomCardFaceRules {
                        name: name.to_string(),
                        mana_cost: mana_cost.map(str::to_string),
                        type_line: type_line.to_string(),
                        oracle_text: oracle.to_string(),
                        power: None,
                        toughness: None,
                        loyalty: Some("5".to_string()),
                        defense: None,
                        color_indicator: None,
                    }],
                };
                let res = crate::custom_card::compile_custom_card(&input, &vocab);
                match res.program {
                    Some(prog) => {
                        if let Err(err) = prog.validate(&vocab) {
                            failures.push(format!("{name}: validate err = {err:?}"));
                        }
                    }
                    None => {
                        failures.push(format!("{name}: custom err = {:?}", res.report));
                    }
                }
                continue;
            }
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A15 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn lane_b_wave_b15_cards_lower_and_validate() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        let names = [
            // Batch 1: Static & selector tail (9)
            "Nils, Discipline Enforcer",
            "Tyrannical Pitlord",
            "Aberrant Return",
            "Tomik, Distinguished Advokist",
            "Tamiyo, Collector of Tales",
            "Ashiok, Dream Render",
            "Echoes of Eternity",
            "Ashling's Prerogative",
            "Kodama of the Center Tree",
            // Batch 2: Restriction notes & cycling replacement (5)
            "Gilded Drake",
            "Whippoorwill",
            "Retether",
            "Pollen Remedy",
            "Abandoned Sarcophagus",
            // Batch 3: Generalized voting domains (7 - clears v2:effect-vote-domain to 0)
            "Council's Judgment",
            "Custodi Squire",
            "Council Guardian",
            "Círdan the Shipwright",
            "Mob Verdict",
            "Vault 11: Voter's Dilemma",
            "Trap the Trespassers",
            // Batch 4: Clean tail & cross-lane assist (7)
            "Gaze of the Gorgon",
            "Venomous Breath",
            "Soulgorger Orgg",
            "Sengir, the Dark Baron",
            "Mindblaze",
            "Scrying Glass",
            "Halfdane",
        ];
        let mut failures = Vec::new();
        for name in names {
            let Some(card) = inventory.cards.iter().find(|c| c.name == name) else {
                failures.push(format!("{name}: not found in catalogue"));
                continue;
            };
            if let Err(err) = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true) {
                failures.push(format!("{name}: {}", err.reason_code()));
            }
        }
        assert!(
            failures.is_empty(),
            "Lane B Wave B15 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_c_wave_c18_cross_lane_sweep_cards_compile_and_validate() {
        let mut labels: Vec<String> = [
            "Bear",
            "Beast",
            "Berserker",
            "Cat",
            "Citizen",
            "Elk",
            "Human",
            "Kavu",
            "Mutant",
            "Samurai",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        labels.sort();
        labels.dedup();
        let vocab = CreatureTypeVocabulary::new("v2-c18-vocab".into(), [18u8; 32], labels)
            .expect("c18 vocab");
        let cases = [
            (
                "Chomping Kavu",
                "Creature — Kavu",
                Some("{3}{G}"),
                Some(("3", "3")),
                "Backup 1\nThis creature can't be blocked by creatures with power 2 or less.",
            ),
            (
                "Streetwise Negotiator",
                "Creature — Cat Citizen",
                Some("{1}{G}"),
                Some(("0", "2")),
                "Backup 1\nThis creature assigns combat damage equal to its toughness rather than its power.",
            ),
            (
                "Errant Minion",
                "Enchantment — Aura",
                Some("{2}{U}"),
                None,
                "Enchant creature\nAt the beginning of the upkeep of enchanted creature's controller, that player may pay any amount of mana. This Aura deals 2 damage to that player. Prevent X of that damage, where X is the amount of mana that player paid this way.",
            ),
            (
                "Power Leak",
                "Enchantment — Aura",
                Some("{1}{U}"),
                None,
                "Enchant enchantment\nAt the beginning of the upkeep of enchanted enchantment's controller, that player may pay any amount of mana. This Aura deals 2 damage to that player. Prevent X of that damage, where X is the amount of mana that player paid this way.",
            ),
            (
                "Yuriko, Blade of the Mighty",
                "Legendary Creature — Human Samurai",
                Some("{1}{W}{B}"),
                Some(("2", "3")),
                "During combat, players can't cast spells or activate abilities that aren't mana abilities.\nWhenever a creature you control attacks a player alone, it gains double strike until end of turn.",
            ),
            (
                "Jiang Yanggu, Alone",
                "Legendary Creature — Human Berserker",
                Some("{2}{R}"),
                Some(("2", "2")),
                "Menace\nWhenever a creature you control attacks a player alone, discard a card, then draw a card. Then put a +1/+1 counter on that creature for each card you've discarded this turn.",
            ),
            (
                "Watchful Radstag",
                "Creature — Elk Mutant",
                Some("{2}{G}"),
                Some(("2", "2")),
                "Evolve\nWhenever this creature evolves, create a token that's a copy of it.",
            ),
            (
                "Renegade Krasis",
                "Creature — Beast Mutant",
                Some("{1}{G}{G}"),
                Some(("3", "2")),
                "Evolve\nWhenever this creature evolves, put a +1/+1 counter on each other creature you control with a +1/+1 counter on it.",
            ),
            (
                "Thassa's Intervention",
                "Instant",
                Some("{X}{U}{U}"),
                None,
                "Choose one —\n• Look at the top X cards of your library. Put up to two of them into your hand and the rest on the bottom of your library in a random order.\n• Counter target spell unless its controller pays twice {X}.",
            ),
            (
                "Melee",
                "Instant",
                Some("{4}{R}"),
                None,
                "Cast this spell only during combat on your turn before blockers are declared.\nYou choose which creatures block this combat and how those creatures block.\nWhenever a creature attacks and isn't blocked this combat, untap it and remove it from combat.",
            ),
            (
                "Edgar's Awakening",
                "Sorcery",
                Some("{3}{B}{B}"),
                None,
                "Return target creature card from your graveyard to the battlefield.\nWhen you discard this card, you may pay {B}. When you do, return target creature card from your graveyard to your hand.",
            ),
            (
                "Evendo, Waking Haven",
                "Land — Planet",
                None,
                None,
                "This land enters tapped.\n{T}: Add {G}.\nStation (Tap another creature you control: Put charge counters equal to its power on this Planet. Station only as a sorcery.)\n12+ | {G}, {T}: Add {G} for each creature you control.",
            ),
            (
                "Uthros, Titanic Godcore",
                "Land — Planet",
                None,
                None,
                "This land enters tapped.\n{T}: Add {U}.\nStation (Tap another creature you control: Put charge counters equal to its power on this Planet. Station only as a sorcery.)\n12+ | {U}, {T}: Add {U} for each artifact you control.",
            ),
            (
                "Nahiri's Lithoforming",
                "Sorcery",
                Some("{X}{R}{R}"),
                None,
                "Sacrifice X lands. For each land sacrificed this way, draw a card. You may play X additional lands this turn. Lands you control enter tapped this turn.",
            ),
            (
                "Remand",
                "Instant",
                Some("{1}{U}"),
                None,
                "Counter target spell. If that spell is countered this way, put it into its owner's hand instead of into that player's graveyard.\nDraw a card.",
            ),
            (
                "Rites of Initiation",
                "Instant",
                Some("{R}"),
                None,
                "Discard any number of cards at random. Creatures you control get +1/+0 until end of turn for each card discarded this way.",
            ),
            (
                "Truce",
                "Instant",
                Some("{2}{W}"),
                None,
                "Each player may draw up to two cards. For each card less than two a player draws this way, that player gains 2 life.",
            ),
            (
                "Temporary Truce",
                "Sorcery",
                Some("{1}{W}"),
                None,
                "Each player may draw up to two cards. For each card less than two a player draws this way, that player gains 2 life.",
            ),
            (
                "Prismatic Boon",
                "Instant",
                Some("{X}{W}{U}"),
                None,
                "Choose a color. X target creatures gain protection from the chosen color until end of turn.",
            ),
            (
                "Bathe in Light",
                "Instant",
                Some("{1}{W}"),
                None,
                "Radiance — Choose a color. Target creature and each other creature that shares a color with it gain protection from the chosen color until end of turn.",
            ),
        ];
        let mut failures: Vec<String> = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let spec = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_inventory(&spec, None, &vocab, true) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 18 (C18) failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_a_wave_a16_cards_lower_and_validate() {
        let vocab = CreatureTypeVocabulary::new(
            "wave-a16-inline".to_string(),
            [0u8; 32],
            ["Efreet", "Eldrazi", "Oyster"]
                .into_iter()
                .map(str::to_string)
                .collect(),
        )
        .expect("inline vocab");

        let cases = [
            (
                "Peace Talks",
                "Sorcery",
                Some("{1}{W}"),
                None,
                "This turn and next turn, creatures can't attack, and players and permanents can't be the targets of spells or activated abilities.",
            ),
            (
                "Shah of Naar Isle",
                "Creature \u{2014} Efreet",
                Some("{3}{R}"),
                Some(("6", "6")),
                "Trample\nEcho {0} (At the beginning of your upkeep, if this came under your control since the beginning of your last upkeep, sacrifice it unless you pay its echo cost.)\nWhen this creature's echo cost is paid, each opponent may draw up to three cards.",
            ),
            (
                "Hibernation's End",
                "Enchantment",
                Some("{4}{G}"),
                None,
                "Cumulative upkeep {1} (At the beginning of your upkeep, put an age counter on this permanent, then sacrifice it unless you pay its upkeep cost for each age counter on it.)\nWhenever you pay this enchantment's cumulative upkeep, you may search your library for a creature card with mana value equal to the number of age counters on this enchantment, put it onto the battlefield, then shuffle.",
            ),
            (
                "Thought Lash",
                "Enchantment",
                Some("{2}{U}{U}"),
                None,
                "Cumulative upkeep\u{2014}Exile the top card of your library. (At the beginning of your upkeep, put an age counter on this permanent, then sacrifice it unless you pay its upkeep cost for each age counter on it.)\nWhen a player doesn't pay this enchantment's cumulative upkeep, that player exiles all cards from their library.\nExile the top card of your library: Prevent the next 1 damage that would be dealt to you this turn.",
            ),
            (
                "Heart of Bogardan",
                "Enchantment",
                Some("{2}{R}{R}"),
                None,
                "Cumulative upkeep {2} (At the beginning of your upkeep, put an age counter on this permanent, then sacrifice it unless you pay its upkeep cost for each age counter on it.)\nWhen a player doesn't pay this enchantment's cumulative upkeep, this enchantment deals X damage to target player or planeswalker and each creature that player or that planeswalker's controller controls, where X is twice the number of age counters on this enchantment minus 2.",
            ),
            (
                "Emrakul, the Promised End",
                "Legendary Creature \u{2014} Eldrazi",
                Some("{13}"),
                Some(("13", "13")),
                "This spell costs {1} less to cast for each card type among cards in your graveyard.\nWhen you cast this spell, you gain control of target opponent during that player's next turn. After that turn, that player takes an extra turn.\nFlying, trample, protection from instants",
            ),
            (
                "Giant Oyster",
                "Creature \u{2014} Oyster",
                Some("{2}{U}{U}"),
                Some(("0", "3")),
                "You may choose not to untap this creature during your untap step.\n{T}: For as long as this creature remains tapped, target tapped creature doesn't untap during its controller's untap step, and at the beginning of each of your draw steps, put a -1/-1 counter on that creature. When this creature leaves the battlefield or becomes untapped, remove all -1/-1 counters from the creature.",
            ),
            (
                "Dimensional Breach",
                "Sorcery",
                Some("{5}{W}{W}"),
                None,
                "Exile all permanents. For as long as any of those cards remain exiled, at the beginning of each player's upkeep, that player returns one of the exiled cards they own to the battlefield.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A16 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_c_wave_19_lowering_tests() {
        let vocab = test_vocab();
        let cases = &[
            (
                "Longhorn Sharpshooter",
                "Creature — Goblin",
                Some("{2}{R}"),
                Some(("3", "3")),
                "Reach\nWhen this card becomes plotted, it deals 2 damage to any target.\nPlot {3}{R}",
            ),
            (
                "The Peregrine Dynamo",
                "Legendary Artifact Creature — Goblin",
                Some("{3}"),
                Some(("1", "5")),
                "Haste\n{1}, {T}: Copy target activated or triggered ability you control from another legendary source that's not a commander. You may choose new targets for the copy.",
            ),
            (
                "Glyph of Life",
                "Instant",
                Some("{W}"),
                None,
                "Choose target Goblin creature. Whenever that creature is dealt damage by an attacking creature this turn, you gain that much life.",
            ),
            (
                "Concussive Bolt",
                "Sorcery",
                Some("{3}{R}{R}"),
                None,
                "Concussive Bolt deals 4 damage to target player or planeswalker.\nMetalcraft — If you control three or more artifacts, creatures controlled by that player or by that planeswalker's controller can't block this turn.",
            ),
            (
                "Aladdin's Lamp",
                "Artifact",
                Some("{10}"),
                None,
                "{X}, {T}: The next time you would draw a card this turn, instead look at the top X cards of your library, put all but one of them on the bottom of your library in a random order, then draw a card. X can't be 0.",
            ),
            (
                "Dragonspark Reactor",
                "Artifact",
                Some("{2}"),
                None,
                "Whenever this artifact or another artifact you control enters, put a charge counter on this artifact.\n{4}, Sacrifice this artifact: It deals damage equal to the number of charge counters on it to target player and that much damage to up to one target creature.",
            ),
            (
                "Bigger on the Inside",
                "Enchantment — Aura",
                Some("{3}{R}{G}"),
                None,
                "Enchant artifact or land\nEnchanted permanent has \"{T}: Target player adds two mana of any one color. The next spell they cast this turn has cascade.\"",
            ),
            (
                "Endless Whispers",
                "Enchantment",
                Some("{2}{B}{B}"),
                None,
                "Each creature has \"When this creature dies, choose target opponent. That player puts this card from its owner's graveyard onto the battlefield under their control at the beginning of the next end step.\"",
            ),
            (
                "Braids, Arisen Nightmare",
                "Legendary Creature — Goblin",
                Some("{1}{B}{B}"),
                Some(("3", "3")),
                "At the beginning of your end step, you may sacrifice an artifact, creature, enchantment, land, or planeswalker. If you do, each opponent may sacrifice a permanent of their choice that shares a card type with it. For each opponent who doesn't, that player loses 2 life and you draw a card.",
            ),
            (
                "Great Train Heist",
                "Instant",
                Some("{R}"),
                None,
                "Spree\n+ {2}{R} — Untap all creatures you control. If it's your combat phase, there is an additional combat phase after this phase.\n+ {2} — Creatures you control get +1/+0 and gain first strike until end of turn.\n+ {R} — Choose target opponent. Whenever a creature you control deals combat damage to that player this turn, create a tapped Treasure token.",
            ),
        ];
        let mut failures: Vec<String> = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle) in cases {
            let spec = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_inventory(&spec, None, &vocab, true) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave 19 (C19) failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn lane_b_wave_b16_cards_lower_and_validate() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        let names = [
            // Batch 1: Commander pregame color choice & non-generic activation cost reduction (5)
            "Clara Oswald",
            "The Prismatic Piper",
            "Faceless One",
            "Flying Drone",
            "Kami of Jealous Thirst",
            // Batch 2: Keyword cost paid/unpaid triggers (6)
            "Shah of Naar Isle",
            "Balduvian Fallen",
            "Hibernation's End",
            "Heart of Bogardan",
            "Thought Lash",
            "Market Gnome",
            // Batch 3: Life bidding (3)
            "Pain's Reward",
            "Mages' Contest",
            "Illicit Auction",
            // Batch 4: Note characteristic (2)
            "Jeweled Amulet",
            "Volo, Itinerant Scholar",
            // Batch 5: Simultaneous secret choices (5)
            "Prisoner's Dilemma",
            "Expert-Level Safe",
            "Malik, Grim Manipulator",
            "Menacing Ogre",
            "Wheel of Misfortune",
            // Batch 6: As-enters, scoped duration & inline search replacement (3)
            "Nameless Race",
            "Temporal Aperture",
            "Archmage Ascension",
        ];
        let mut failures = Vec::new();
        for name in names {
            let Some(card) = inventory.cards.iter().find(|c| c.name == name) else {
                failures.push(format!("{name}: not found in catalogue"));
                continue;
            };
            if let Err(err) = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true) {
                failures.push(format!("{name}: {}", err.reason_code()));
            }
        }
        assert!(
            failures.is_empty(),
            "Lane B Wave B16 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_a_wave_a17_cards_lower_and_validate() {
        let vocab = CreatureTypeVocabulary::new(
            "wave-a17-inline".to_string(),
            [0u8; 32],
            [
                "Angel", "Cleric", "Dragon", "Fish", "Golem", "Horror", "Soldier", "Spirit",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        )
        .expect("inline vocab");

        let cases = [
            (
                "Endless Whispers",
                "Enchantment",
                Some("{2}{B}{B}"),
                None,
                "Each creature has \"When this creature dies, choose target opponent. That player puts this card from its owner's graveyard onto the battlefield under their control at the beginning of the next end step.\"",
            ),
            (
                "Archmage Ascension",
                "Enchantment",
                Some("{2}{U}"),
                None,
                "At the beginning of each end step, if you drew two or more cards this turn, you may put a quest counter on this enchantment.\nAs long as this enchantment has six or more quest counters on it, if you would draw a card, you may instead search your library for a card, put that card into your hand, then shuffle.",
            ),
            (
                "Bigger on the Inside",
                "Enchantment \u{2014} Aura",
                Some("{3}{R}{G}"),
                None,
                "Enchant artifact or land\nEnchanted permanent has \"{T}: Target player adds two mana of any one color. The next spell they cast this turn has cascade.\"",
            ),
            (
                "Strict Proctor",
                "Creature \u{2014} Spirit Cleric",
                Some("{1}{W}"),
                Some(("1", "3")),
                "Flying\nWhenever a permanent entering causes a triggered ability to trigger, counter that ability unless its controller pays {2}.",
            ),
            (
                "Aboleth Spawn",
                "Creature \u{2014} Fish Horror",
                Some("{2}{U}"),
                Some(("2", "3")),
                "Flash\nWard {2}\nProbing Telepathy \u{2014} Whenever a creature entering under an opponent's control causes a triggered ability of that creature to trigger, you may copy that ability. You may choose new targets for the copy.",
            ),
            (
                "Firebender Ascension",
                "Enchantment",
                Some("{1}{R}"),
                None,
                "When this enchantment enters, create a 2/2 red Soldier creature token with firebending 1.\nWhenever a creature you control attacking causes a triggered ability of that creature to trigger, put a quest counter on this enchantment. Then if it has four or more quest counters on it, you may copy that ability. You may choose new targets for the copy.",
            ),
            (
                "Guiding Spirit",
                "Creature \u{2014} Angel Spirit",
                Some("{1}{W}{U}"),
                Some(("1", "2")),
                "Flying\n{T}: If the top card of target player's graveyard is a creature card, put that card on top of that player's library.",
            ),
            (
                "Dragon Cultist",
                "Legendary Enchantment \u{2014} Background",
                Some("{4}{R}"),
                None,
                "Commander creatures you own have \"At the beginning of your end step, if a source you controlled dealt 5 or more damage this turn, create a 4/4 red Dragon creature token with flying.\"",
            ),
        ];

        let mut failures = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        let jade_seedstones = InventoryCard {
            name: "Jade Seedstones // Jadeheart Attendant".to_string(),
            layout: "transform".to_string(),
            faces: vec![
                CatalogFace {
                    name: "Jade Seedstones".to_string(),
                    type_line: Some("Artifact".to_string()),
                    mana_cost: Some("{3}{G}".to_string()),
                    oracle_text: Some("When this artifact enters, distribute three +1/+1 counters among one, two, or three target creatures you control.\nCraft with creature {5}{G}{G} ({5}{G}{G}, Exile this artifact, Exile a creature you control or a creature card from your graveyard: Return this card transformed under its owner's control. Craft only as a sorcery.)".to_string()),
                    power: None,
                    toughness: None,
                },
                CatalogFace {
                    name: "Jadeheart Attendant".to_string(),
                    type_line: Some("Artifact Creature \u{2014} Golem".to_string()),
                    mana_cost: None,
                    oracle_text: Some("When this creature enters, you gain life equal to the mana value of the exiled card used to craft it.".to_string()),
                    power: Some("7".to_string()),
                    toughness: Some("7".to_string()),
                },
            ],
            ..test_card("Jade Seedstones", "Artifact", Some("{3}{G}"), None, "")
        };
        match compile_v2_with_inventory(&jade_seedstones, None, &vocab, false) {
            Ok(prog) => {
                if let Err(err) = prog.validate(&vocab) {
                    failures.push(format!("Jade Seedstones: validate err = {err:?}"));
                }
            }
            Err(err) => {
                failures.push(format!(
                    "Jade Seedstones: lower err = {}",
                    err.reason_code()
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A17 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_a_wave_a18_cards_lower_and_validate() {
        let vocab = CreatureTypeVocabulary::new(
            "wave-a18-inline".to_string(),
            [0u8; 32],
            [
                "Elf",
                "Faerie",
                "Human",
                "Knight",
                "Noble",
                "Rebel",
                "Shapeshifter",
                "Warlock",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        )
        .expect("inline vocab");

        let cases = [
            (
                "Machine God's Effigy",
                "Artifact",
                Some("{4}"),
                None,
                "You may have this artifact enter as a copy of any creature on the battlefield, except it's an artifact and it has \"{T}: Add {U}.\" (It's not a creature.)\n{T}: Add {U}.",
            ),
            (
                "Imposter Mech",
                "Artifact \u{2014} Vehicle",
                Some("{1}{U}"),
                Some(("3", "1")),
                "You may have this Vehicle enter as a copy of a creature an opponent controls, except it's a Vehicle artifact with crew 3 and it loses all other card types.\nCrew 3",
            ),
            (
                "Flesh Duplicate",
                "Creature \u{2014} Shapeshifter Rebel",
                Some("{U}{U}"),
                Some(("0", "0")),
                "You may have this creature enter as a copy of any creature on the battlefield, except it has vanishing 3 if that creature doesn't have vanishing. (A permanent with vanishing 3 enters with three time counters on it. At the beginning of your upkeep, remove a time counter from it. When the last is removed, sacrifice it.)",
            ),
            (
                "Moritte of the Frost",
                "Legendary Snow Creature \u{2014} Shapeshifter",
                Some("{2}{G}{U}{U}"),
                Some(("0", "0")),
                "Changeling (This card is every creature type.)\nYou may have Moritte enter as a copy of a permanent you control, except it's legendary and snow in addition to its other types and, if it's a creature, it enters with two additional +1/+1 counters on it and has changeling.",
            ),
            (
                "Jaya Ballard",
                "Legendary Planeswalker \u{2014} Jaya",
                Some("{2}{R}{R}{R}"),
                None,
                "+1: Add {R}{R}{R}. Spend this mana only to cast instant or sorcery spells.\n+1: Discard up to three cards, then draw that many cards.\n\u{2212}8: You get an emblem with \"You may cast instant and sorcery spells from your graveyard. If a spell cast this way would be put into your graveyard, exile it instead.\"",
            ),
            (
                "Garland, Royal Kidnapper",
                "Legendary Creature \u{2014} Human Knight",
                Some("{3}{U}{B}"),
                Some(("5", "5")),
                "When Garland enters, target opponent becomes the monarch.\nWhenever an opponent becomes the monarch, gain control of target creature that player controls for as long as they're the monarch.\nCreatures you control but don't own get +2/+2 and can't be sacrificed.",
            ),
            (
                "Eriette, the Beguiler",
                "Legendary Creature \u{2014} Human Warlock",
                Some("{1}{W}{U}{B}"),
                Some(("4", "4")),
                "Lifelink\nWhenever an Aura you control becomes attached to a nonland permanent an opponent controls with mana value less than or equal to that Aura's mana value, gain control of that permanent for as long as that Aura is attached to it.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            if type_line.contains("Planeswalker") {
                let input = crate::custom_card::CustomCardCompileInput {
                    layout: "normal".to_string(),
                    rarity: "mythic".to_string(),
                    faces: vec![crate::custom_card::CustomCardFaceRules {
                        name: name.to_string(),
                        mana_cost: mana_cost.map(str::to_string),
                        type_line: type_line.to_string(),
                        oracle_text: oracle.to_string(),
                        power: None,
                        toughness: None,
                        loyalty: Some("5".to_string()),
                        defense: None,
                        color_indicator: None,
                    }],
                };
                let res = crate::custom_card::compile_custom_card(&input, &vocab);
                match res.program {
                    Some(prog) => {
                        if let Err(err) = prog.validate(&vocab) {
                            failures.push(format!("{name}: validate err = {err:?}"));
                        }
                    }
                    None => {
                        failures.push(format!("{name}: custom err = {:?}", res.report));
                    }
                }
                continue;
            }
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A18 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn lane_b_wave_b17_cards_lower_and_validate() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        let names = [
            // Batch 1: Entry-copy type replacement & conditional keyword grants (4)
            "Machine God's Effigy",
            "Imposter Mech",
            "Flesh Duplicate",
            "Moritte of the Frost",
            // Batch 2: Emblems with activated abilities & graveyard cast-exile folding (2)
            "Jaya Ballard",
            "Karn, Living Legacy",
            // Batch 3: Runtime-bound ForAsLongAs durations (2)
            "Eriette, the Beguiler",
            "Garland, Royal Kidnapper",
            // Batch 4: Activation object-mana costs, target-stat reduction, repeatable cast cost & craft stat (5)
            "Back from the Brink",
            "Merseine",
            "Belt of Giant Strength",
            "Jade Seedstones // Jadeheart Attendant",
            "Taste of Paradise",
            // Batch 5: As-enters LKI snapshot binding & cast-time creature type choice (2)
            "Dracoplasm",
            "Caller of the Hunt",
            // Batch 6: Die-roll state tracks, loyalty removal, exploit, unattach subtype, adapt & reflect replacements (6)
            "Luck Bobblehead",
            "Way of the Mind Sculptor",
            "Silumgar Scavenger",
            "Shuriken",
            "Biomancer's Familiar",
            "Eye for an Eye",
        ];
        let mut failures = Vec::new();
        for name in names {
            let Some(card) = inventory.cards.iter().find(|c| c.name == name) else {
                failures.push(format!("{name}: not found in catalogue"));
                continue;
            };
            if let Err(err) = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true) {
                failures.push(format!("{name}: {}", err.reason_code()));
            }
        }
        assert!(
            failures.is_empty(),
            "Lane B Wave B17 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn lane_b_wave_b23_cards_lower_and_validate() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        let names = [
            "Lukka, Coppercoat Outcast",
            "Monk Class",
            "Nazgûl",
            "Seven Dwarves",
            "Diligent Farmhand",
            "Pardic Firecat",
            "Cunning Giant",
            "Butcher Orgg",
            "Xenosquirrels",
            "Night Shift of the Living Dead",
        ];
        let mut failures = Vec::new();
        for name in names {
            let Some(card) = inventory.cards.iter().find(|c| c.name == name) else {
                failures.push(format!("{name}: not found in catalogue"));
                continue;
            };
            if let Err(err) = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true) {
                failures.push(format!("{name}: {}", err.reason_code()));
            }
        }
        assert!(
            failures.is_empty(),
            "Lane B Wave B23 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn wave_c20_cards_compile_and_validate() {
        let vocab = CreatureTypeVocabulary::new(
            "wave-c20".to_string(),
            [0u8; 32],
            vec![
                "Bird".to_string(),
                "Book".to_string(),
                "Cleric".to_string(),
                "Construct".to_string(),
                "Goblin".to_string(),
                "Human".to_string(),
                "Insect".to_string(),
                "Mercenary".to_string(),
                "Soldier".to_string(),
                "Squirrel".to_string(),
                "Villain".to_string(),
            ],
        )
        .expect("vocab");
        type WaveC20Case<'a> = (
            &'a str,
            &'a str,
            Option<&'a str>,
            Option<(&'a str, &'a str)>,
            Option<&'a str>,
            &'a str,
        );
        let cases: &[WaveC20Case<'_>] = &[
            (
                "Verdant Command",
                "Instant",
                Some("{1}{G}{G}"),
                None,
                None,
                "Choose two \u{2014}\n\u{2022} Target player creates two tapped 1/1 green Squirrel creature tokens.\n\u{2022} Counter target loyalty ability of a planeswalker.\n\u{2022} Exile target card from a graveyard.\n\u{2022} Target player gains 3 life.",
            ),
            (
                "Warbreak Trumpeter",
                "Creature \u{2014} Goblin",
                Some("{R}"),
                Some(("1", "1")),
                None,
                "Morph {X}{X}{R} (You may cast this card face down as a 2/2 creature for {3}. Turn it face up any time for its morph cost.)\nWhen this creature is turned face up, create X 1/1 red Goblin creature tokens.",
            ),
            (
                "Bane of the Living",
                "Creature \u{2014} Insect",
                Some("{2}{B}{B}"),
                Some(("4", "3")),
                None,
                "Morph {X}{B}{B} (You may cast this card face down as a 2/2 creature for {3}. Turn it face up any time for its morph cost.)\nWhen this creature is turned face up, all creatures get -X/-X until end of turn.",
            ),
            (
                "Jaya Ballard",
                "Legendary Planeswalker \u{2014} Jaya",
                Some("{2}{R}{R}{R}"),
                None,
                Some("5"),
                "+1: Add {R}{R}{R}. Spend this mana only to cast instant or sorcery spells.\n+1: Discard up to three cards, then draw that many cards.\n\u{2212}8: You get an emblem with \"You may cast instant and sorcery spells from your graveyard. If a spell cast this way would be put into your graveyard, exile it instead.\"",
            ),
            (
                "Glacial Plating",
                "Snow Enchantment \u{2014} Aura",
                Some("{2}{W}{W}"),
                None,
                None,
                "Enchant creature\nCumulative upkeep {S} (At the beginning of your upkeep, put an age counter on this permanent, then sacrifice it unless you pay its upkeep cost for each age counter on it. {S} can be paid with one mana from a snow source.)\nEnchanted creature gets +3/+3 for each age counter on this Aura.",
            ),
            (
                "Cover of Winter",
                "Snow Enchantment",
                Some("{2}{W}"),
                None,
                None,
                "Cumulative upkeep {S} (At the beginning of your upkeep, put an age counter on this permanent, then sacrifice it unless you pay its upkeep cost for each age counter on it. {S} can be paid with one mana from a snow source.)\nIf a creature would deal combat damage to you and/or one or more creatures you control, prevent X of that damage, where X is the number of age counters on this enchantment.\n{S}: Put an age counter on this enchantment.",
            ),
            (
                "Echo Chamber",
                "Artifact",
                Some("{4}"),
                None,
                None,
                "{4}, {T}: An opponent chooses target creature they control. Create a token that's a copy of that creature. That token gains haste until end of turn. Exile the token at the beginning of the next end step. Activate only as a sorcery.",
            ),
            (
                "Fatal Lore",
                "Sorcery",
                Some("{2}{B}{B}"),
                None,
                None,
                "An opponent chooses one \u{2014}\n\u{2022} You draw three cards.\n\u{2022} You destroy up to two target creatures that player controls. They can't be regenerated. That player draws up to three cards.",
            ),
            (
                "Wojek Apothecary",
                "Creature \u{2014} Human Cleric",
                Some("{2}{W}{W}"),
                Some(("1", "1")),
                None,
                "Radiance \u{2014} {T}: Prevent the next 1 damage that would be dealt to target creature and each other creature that shares a color with it this turn.",
            ),
            (
                "Taskmaster, Mercenary Mimic",
                "Legendary Creature \u{2014} Human Mercenary Villain",
                Some("{2}{U}{B}"),
                Some(("3", "3")),
                None,
                "Photographic Reflexes \u{2014} At the beginning of your first main phase, until your next turn, Taskmaster becomes a copy of up to one target creature on the battlefield or creature card in a graveyard, except his name is Taskmaster, Mercenary Mimic and he's a legendary Human Mercenary Villain creature.",
            ),
            (
                "Codie, Vociferous Codex",
                "Legendary Artifact Creature \u{2014} Book Construct",
                Some("{3}"),
                Some(("1", "4")),
                None,
                "You can't cast permanent spells.\n{4}, {T}: Add {W}{U}{B}{R}{G}. When you next cast a spell this turn, exile cards from the top of your library until you exile an instant or sorcery card with lesser mana value. Until end of turn, you may cast that card without paying its mana cost. Put each other card exiled this way on the bottom of your library in a random order.",
            ),
            (
                "The Eagles Are Coming!",
                "Instant",
                Some("{W}"),
                None,
                None,
                "Kicker {2}{W}{W} (You may pay an additional {2}{W}{W} as you cast this spell.)\nChoose target creature you own. If this spell was kicked, instead choose any number of target creatures you own. Return each chosen creature to your hand. At the beginning of the next upkeep, create a 4/4 white Bird Soldier creature token with flying for each creature returned to your hand this way.",
            ),
        ];
        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, loyalty, oracle) in cases {
            if let Some(loy) = loyalty {
                let input = crate::custom_card::CustomCardCompileInput {
                    layout: "normal".to_string(),
                    rarity: "mythic".to_string(),
                    faces: vec![crate::custom_card::CustomCardFaceRules {
                        name: name.to_string(),
                        mana_cost: mana_cost.map(str::to_string),
                        type_line: type_line.to_string(),
                        oracle_text: oracle.to_string(),
                        power: None,
                        toughness: None,
                        loyalty: Some(loy.to_string()),
                        defense: None,
                        color_indicator: None,
                    }],
                };
                let res = crate::custom_card::compile_custom_card(&input, &vocab);
                match res.program {
                    Some(prog) => {
                        if let Err(err) = prog.validate(&vocab) {
                            failures.push(format!("{name}: validate err = {err:?}"));
                        }
                    }
                    None => {
                        failures.push(format!("{name}: lower err = {:?}", res.report.diagnostics))
                    }
                }
                continue;
            }
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane C Wave C20 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_a_wave_a19_cards_lower_and_validate() {
        let vocab = CreatureTypeVocabulary::new(
            "wave-a19-inline".to_string(),
            [0u8; 32],
            [
                "Angel",
                "Cat",
                "Dwarf",
                "Elf",
                "Faerie",
                "God",
                "Nightstalker",
                "Noble",
                "Warrior",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        )
        .expect("inline vocab");

        let cases = [
            (
                "Maralen, Fae Ascendant",
                "Legendary Creature \u{2014} Elf Faerie Noble",
                Some("{1}{B}{G}{U}"),
                Some(("4", "5")),
                "Flying\nWhenever Maralen or another Elf or Faerie you control enters, exile the top two cards of target opponent's library.\nOnce each turn, you may cast a spell with mana value less than or equal to the number of Elves and Faeries you control from among cards exiled with Maralen this turn without paying its mana cost.",
            ),
            (
                "Akroma, Vision of Ixidor",
                "Legendary Creature \u{2014} Angel",
                Some("{5}{W}{W}"),
                Some(("6", "6")),
                "Flying, first strike, vigilance, trample\nAt the beginning of each combat, until end of turn, each other creature you control gets +1/+1 if it has flying, +1/+1 if it has first strike, and so on for double strike, deathtouch, haste, hexproof, indestructible, lifelink, menace, protection, reach, trample, vigilance, and partner.\nPartner",
            ),
            (
                "Urborg Panther",
                "Creature \u{2014} Nightstalker Cat",
                Some("{2}{B}"),
                Some(("2", "2")),
                "{B}, Sacrifice this creature: Destroy target creature blocking it.\nSacrifice a creature named Feral Shadow, a creature named Breathstealer, and this creature: Search your library for a card named Spirit of the Night, put that card onto the battlefield, then shuffle.",
            ),
            (
                "Bruenor Battlehammer",
                "Legendary Creature \u{2014} Dwarf Warrior",
                Some("{2}{R}{W}"),
                Some(("5", "3")),
                "Each creature you control gets +2/+0 for each Equipment attached to it.\nYou may pay {0} rather than pay the equip cost of the first equip ability you activate each turn.",
            ),
            (
                "Cryptic Gateway",
                "Artifact",
                Some("{5}"),
                None,
                "Tap two untapped creatures you control: You may put a creature card from your hand that shares a creature type with each creature tapped this way onto the battlefield.",
            ),
            (
                "Common Cause",
                "Enchantment",
                Some("{2}{W}"),
                None,
                "Nonartifact creatures get +2/+2 as long as they all share a color.",
            ),
            (
                "Vault 21: House Gambit",
                "Enchantment \u{2014} Saga",
                Some("{1}{R}"),
                None,
                "(As this Saga enters and after your draw step, add a lore counter. Sacrifice after III.)\nI, II \u{2014} Discard a card, then draw a card.\nIII \u{2014} Reveal up to five nonland cards from your hand. For each of those cards that has the same mana value as another card revealed this way, create a Treasure token.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        let toralf_input = crate::custom_card::CustomCardCompileInput {
            layout: "modal_dfc".to_string(),
            rarity: "mythic".to_string(),
            faces: vec![
                crate::custom_card::CustomCardFaceRules {
                    name: "Toralf, God of Fury".to_string(),
                    mana_cost: Some("{2}{R}{R}".to_string()),
                    type_line: "Legendary Creature \u{2014} God".to_string(),
                    oracle_text: "Trample\nWhenever a creature or planeswalker an opponent controls is dealt excess noncombat damage, Toralf deals damage equal to the excess to any target other than that permanent.".to_string(),
                    power: Some("5".to_string()),
                    toughness: Some("4".to_string()),
                    loyalty: None,
                    defense: None,
                    color_indicator: None,
                },
                crate::custom_card::CustomCardFaceRules {
                    name: "Toralf's Hammer".to_string(),
                    mana_cost: Some("{1}{R}".to_string()),
                    type_line: "Legendary Artifact \u{2014} Equipment".to_string(),
                    oracle_text: "Equipped creature has \"{1}{R}, {T}, Unattach Toralf's Hammer: It deals 3 damage to any target. Return Toralf's Hammer to its owner's hand.\"\nEquipped creature gets +3/+0 as long as it's legendary.\nEquip {1}{R}".to_string(),
                    power: None,
                    toughness: None,
                    loyalty: None,
                    defense: None,
                    color_indicator: None,
                },
            ],
        };
        let toralf_res = crate::custom_card::compile_custom_card(&toralf_input, &vocab);
        match toralf_res.program {
            Some(prog) => {
                if let Err(err) = prog.validate(&vocab) {
                    failures.push(format!("Toralf: validate err = {err:?}"));
                }
            }
            None => {
                failures.push(format!("Toralf: custom err = {:?}", toralf_res.report));
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A19 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_a_wave_a20_cards_lower_and_validate() {
        let mut labels = vec![
            "Cat".to_string(),
            "Warrior".to_string(),
            "Human".to_string(),
            "Wizard".to_string(),
            "Horror".to_string(),
            "Mutant".to_string(),
            "Merfolk".to_string(),
            "Villain".to_string(),
            "Avatar".to_string(),
            "Zombie".to_string(),
            "Goblin".to_string(),
            "Assassin".to_string(),
        ];
        labels.sort();
        let vocab =
            CreatureTypeVocabulary::new("wave-a20-test".to_string(), [0u8; 32], labels).unwrap();

        let cases = [
            (
                "Portal Manipulator",
                "Creature \u{2014} Human Wizard",
                Some("{2}{W/U}"),
                Some(("3", "2")),
                "Flash\nWhen this creature enters during the declare attackers step, choose target player and any number of target attacking creatures their opponents control. Those creatures are now attacking that player.",
            ),
            (
                "Necrotic Plague",
                "Enchantment \u{2014} Aura",
                Some("{2}{B}{B}"),
                None,
                "Enchant creature\nEnchanted creature has \"At the beginning of your upkeep, sacrifice this creature.\"\nWhen enchanted creature dies, its controller chooses target creature one of their opponents controls. Return this card from its owner's graveyard to the battlefield attached to that creature.",
            ),
            (
                "Mythos of Snapdax",
                "Sorcery",
                Some("{2}{W}{W}"),
                None,
                "Each player chooses an artifact, a creature, an enchantment, and a planeswalker from among the nonland permanents they control, then sacrifices the rest. If {B}{R} was spent to cast this spell, you choose the permanents for each player instead.",
            ),
            (
                "Grime Gorger",
                "Creature \u{2014} Horror",
                Some("{1}{B}{G}"),
                Some(("3", "3")),
                "Menace\nWhenever this creature attacks, exile up to one card of each card type from defending player's graveyard. Put a +1/+1 counter on this creature for each card exiled this way.",
            ),
            (
                "Namor the Sub-Mariner",
                "Legendary Creature \u{2014} Mutant Merfolk Villain",
                Some("{3}{U}{U}"),
                Some(("*", "4")),
                "Flying\nNamor's power is equal to the number of Merfolk you control.\nWhenever you cast a noncreature spell with one or more blue mana symbols in its mana cost, create that many 1/1 blue Merfolk creature tokens.",
            ),
            (
                "Gandalf, Westward Voyager",
                "Legendary Creature \u{2014} Avatar Wizard",
                Some("{3}{G}{U}"),
                Some(("5", "5")),
                "Whenever you cast a spell with mana value 5 or greater, each opponent reveals the top card of their library. If any of those cards shares a card type with that spell, copy that spell, you may choose new targets for the copy, and each opponent draws a card. Otherwise, you draw a card.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, type_line, mana_cost, pt, oracle) in cases {
            let card = test_card(name, type_line, mana_cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                }
                Err(err) => {
                    failures.push(format!("{name}: lower err = {}", err.reason_code()));
                }
            }
        }
        let liliana_input = crate::custom_card::CustomCardCompileInput {
            layout: "normal".to_string(),
            rarity: "mythic".to_string(),
            faces: vec![crate::custom_card::CustomCardFaceRules {
                name: "Liliana, Dreadhorde General".to_string(),
                mana_cost: Some("{4}{B}{B}".to_string()),
                type_line: "Legendary Planeswalker \u{2014} Liliana".to_string(),
                oracle_text: "Whenever a creature you control dies, draw a card.\n+1: Create a 2/2 black Zombie creature token.\n\u{2212}4: Each player sacrifices two creatures of their choice.\n\u{2212}9: Each opponent chooses a permanent they control of each permanent type and sacrifices the rest.".to_string(),
                power: None,
                toughness: None,
                loyalty: Some("6".to_string()),
                defense: None,
                color_indicator: None,
            }],
        };
        let liliana_res = crate::custom_card::compile_custom_card(&liliana_input, &vocab);
        match liliana_res.program {
            Some(prog) => {
                if let Err(err) = prog.validate(&vocab) {
                    failures.push(format!("Liliana: validate err = {err:?}"));
                }
            }
            None => {
                failures.push(format!("Liliana: custom err = {:?}", liliana_res.report));
            }
        }
        let ajani_input = crate::custom_card::CustomCardCompileInput {
            layout: "transform".to_string(),
            rarity: "mythic".to_string(),
            faces: vec![
                crate::custom_card::CustomCardFaceRules {
                    name: "Ajani, Nacatl Pariah".to_string(),
                    mana_cost: Some("{1}{W}".to_string()),
                    type_line: "Legendary Creature \u{2014} Cat Warrior".to_string(),
                    oracle_text: "When Ajani enters, create a 2/1 white Cat Warrior creature token.\nWhenever one or more other Cats you control die, you may exile Ajani, then return him to the battlefield transformed under his owner's control.".to_string(),
                    power: Some("1".to_string()),
                    toughness: Some("2".to_string()),
                    loyalty: None,
                    defense: None,
                    color_indicator: None,
                },
                crate::custom_card::CustomCardFaceRules {
                    name: "Ajani, Nacatl Avenger".to_string(),
                    mana_cost: None,
                    type_line: "Legendary Planeswalker \u{2014} Ajani".to_string(),
                    oracle_text: "+2: Put a +1/+1 counter on each Cat you control.\n0: Create a 2/1 white Cat Warrior creature token. When you do, if you control a red permanent other than Ajani, he deals damage equal to the number of creatures you control to any target.\n\u{2212}4: Each opponent chooses an artifact, a creature, an enchantment, and a planeswalker from among the nonland permanents they control, then sacrifices the rest.".to_string(),
                    power: None,
                    toughness: None,
                    loyalty: Some("3".to_string()),
                    defense: None,
                    color_indicator: Some(vec!["W".to_string(), "R".to_string()]),
                },
            ],
        };
        let ajani_res = crate::custom_card::compile_custom_card(&ajani_input, &vocab);
        match ajani_res.program {
            Some(prog) => {
                if let Err(err) = prog.validate(&vocab) {
                    failures.push(format!("Ajani: validate err = {err:?}"));
                }
            }
            None => {
                failures.push(format!("Ajani: custom err = {:?}", ajani_res.report));
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A20 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_a_wave_a21_cards_lower_and_validate() {
        let vocab = CreatureTypeVocabulary::new(
            "wave-a21-test".to_string(),
            [1u8; 32],
            vec![
                "Bear".to_string(),
                "Druid".to_string(),
                "Elf".to_string(),
                "Goblin".to_string(),
                "Halfling".to_string(),
                "Horror".to_string(),
                "Human".to_string(),
                "Servo".to_string(),
                "Warrior".to_string(),
                "Wizard".to_string(),
            ],
        )
        .expect("vocab");
        type CardCase<'a> = (
            &'a str,
            &'a str,
            &'a str,
            Option<(&'a str, &'a str)>,
            &'a str,
        );
        let cards: &[CardCase<'_>] = &[
            (
                "Rasputin Dreamweaver",
                "Legendary Creature \u{2014} Human Wizard",
                "{4}{W}{U}",
                Some(("4", "1")),
                "Rasputin enters with seven dream counters on it.\nRemove a dream counter from Rasputin: Add {C}.\nRemove a dream counter from Rasputin: Prevent the next 1 damage that would be dealt to Rasputin this turn.\nAt the beginning of your upkeep, if Rasputin started the turn untapped, put a dream counter on it.\nRasputin can't have more than seven dream counters on it.",
            ),
            (
                "Sudden Substitution",
                "Instant",
                "{2}{U}{U}",
                None,
                "Split second\nExchange control of target noncreature spell and target creature. Then the spell's controller may choose new targets for it.",
            ),
            (
                "Animation Module",
                "Artifact",
                "{1}",
                None,
                "Whenever one or more +1/+1 counters are put on a permanent you control, you may pay {1}. If you do, create a 1/1 colorless Servo artifact creature token.\n{3}, {T}: Choose a counter on target permanent or player. Give that permanent or player another counter of that kind.",
            ),
            (
                "Illusionist's Gambit",
                "Instant",
                "{2}{U}{U}",
                None,
                "Cast this spell only during the declare blockers step on an opponent's turn.\nRemove all attacking creatures from combat and untap them. After this phase, there is an additional combat phase. Each of those creatures attacks that combat if able. They can't attack you or planeswalkers you control that combat.",
            ),
            (
                "Doomsday",
                "Sorcery",
                "{B}{B}{B}",
                None,
                "Search your library and graveyard for five cards and exile the rest. Put the chosen cards on top of your library in any order. You lose half your life, rounded up.",
            ),
            (
                "Gollum, Obsessed Stalker",
                "Legendary Creature \u{2014} Halfling Horror",
                "{1}{B}",
                Some(("1", "1")),
                "Skulk\nAt the beginning of your end step, each opponent dealt combat damage this game by a creature named Gollum, Obsessed Stalker loses life equal to the amount of life you gained this turn.",
            ),
            (
                "Cultural Exchange",
                "Sorcery",
                "{4}{U}{U}",
                None,
                "Choose any number of creatures target player controls. Choose the same number of creatures another target player controls. Those players exchange control of those creatures.",
            ),
            (
                "Everything Comes to Dust",
                "Sorcery",
                "{7}{W}{W}{W}",
                None,
                "Convoke\nExile all creatures except those that share a creature type with a creature that convoked this spell, all artifacts, and all enchantments.",
            ),
        ];
        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle_text) in cards {
            let card = spellwake_content::InventoryCard {
                scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
                oracle_id: Some("00000000-0000-0000-0000-000000000001".to_string()),
                name: name.to_string(),
                layout: "normal".to_string(),
                faces: vec![spellwake_content::CatalogFace {
                    name: name.to_string(),
                    type_line: Some(type_line.to_string()),
                    oracle_text: Some(oracle_text.to_string()),
                    mana_cost: Some(mana_cost.to_string()),
                    power: pt.map(|(p, _)| p.to_string()),
                    toughness: pt.map(|(_, t)| t.to_string()),
                }],
                legalities: BTreeMap::new(),
                eligible_formats: Vec::new(),
                required_by_base_formats: true,
                program_evidence: "wave-a21-unit-test",
            };
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                    if name == "Rasputin Dreamweaver" && prog.mana.len() != 1 {
                        failures.push(format!(
                            "{name}: expected 1 CR 605.1a mana ability, got {}",
                            prog.mana.len()
                        ));
                    }
                }
                Err(err) => {
                    failures.push(format!(
                        "{name}: lowering err = {} ({err:?})",
                        err.reason_code()
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A21 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn wave_c24_lowering_and_validation_checks() {
        let vocab = test_vocab();
        let cases = [
            (
                "Rot-Curse Rakshasa",
                "{1}{B}",
                "Creature \u{2014} Human",
                Some("5"),
                Some("5"),
                None,
                "Trample\nDecayed\nRenew \u{2014} {X}{B}{B}, Exile this card from your graveyard: Put a decayed counter on each of X target creatures. Activate only as a sorcery.",
            ),
            (
                "Burning-Rune Demon",
                "{4}{B}{B}",
                "Creature \u{2014} Human",
                Some("6"),
                Some("6"),
                None,
                "Flying\nWhen this creature enters, you may search your library for exactly two cards not named Burning-Rune Demon that have different names. If you do, reveal those cards. An opponent chooses one of them. Put the chosen card into your hand and the other into your graveyard, then shuffle.",
            ),
            (
                "Doubling Cube",
                "{2}",
                "Artifact",
                None,
                None,
                None,
                "{3}, {T}: Double the amount of each type of unspent mana you have.",
            ),
            (
                "Mandate of Peace",
                "{1}{W}",
                "Instant",
                None,
                None,
                None,
                "Cast this spell only during combat.\nYour opponents can't cast spells this turn.\nEnd the combat phase.",
            ),
            (
                "Karmic Justice",
                "{2}{W}",
                "Enchantment",
                None,
                None,
                None,
                "Whenever a spell or ability an opponent controls destroys a noncreature permanent you control, you may destroy target permanent that opponent controls.",
            ),
            (
                "Risky Move",
                "{3}{R}{R}{R}",
                "Enchantment",
                None,
                None,
                None,
                "At the beginning of each player's upkeep, that player gains control of this enchantment.\nWhen you gain control of this enchantment from another player, choose a creature you control and an opponent. Flip a coin. If you lose the flip, that opponent gains control of that creature.",
            ),
            (
                "Bomb Squad",
                "{3}{R}",
                "Creature \u{2014} Human",
                Some("1"),
                Some("1"),
                None,
                "{T}: Put a fuse counter on target creature.\nAt the beginning of your upkeep, put a fuse counter on each creature with a fuse counter on it.\nWhenever a creature has four or more fuse counters on it, remove all fuse counters from it and destroy it. That creature deals 4 damage to its controller.",
            ),
            (
                "Nine-Lives Familiar",
                "{1}{B}{B}",
                "Creature \u{2014} Human",
                Some("1"),
                Some("1"),
                None,
                "This creature enters with eight revival counters on it if you cast it.\nWhen this creature dies, if it had a revival counter on it, return it to the battlefield with one fewer revival counter on it at the beginning of the next end step.",
            ),
            (
                "Rasputin Dreamweaver",
                "{4}{W}{U}",
                "Legendary Creature \u{2014} Human",
                Some("4"),
                Some("1"),
                None,
                "Rasputin enters with seven dream counters on it.\nRemove a dream counter from Rasputin: Add {C}.\nRemove a dream counter from Rasputin: Prevent the next 1 damage that would be dealt to Rasputin this turn.\nAt the beginning of your upkeep, if Rasputin started the turn untapped, put a dream counter on it.\nRasputin can't have more than seven dream counters on it.",
            ),
            (
                "Critical Hit",
                "{1}{R}",
                "Instant",
                None,
                None,
                None,
                "Target creature gains double strike until end of turn.\nWhen you roll a natural 20, return this card from your graveyard to your hand.",
            ),
            (
                "Netherese Puzzle-Ward",
                "{3}{U}",
                "Enchantment",
                None,
                None,
                None,
                "Focus Beam \u{2014} At the beginning of your upkeep, roll a d4. Scry X, where X is the result.\nPerfect Illumination \u{2014} Whenever you roll a die's highest natural result, draw a card.",
            ),
            (
                "Resolute Veggiesaur",
                "{3}{G}",
                "Creature \u{2014} Human",
                Some("4"),
                Some("4"),
                None,
                "Trample\nWhenever you roll your third die each turn, put a +1/+1 counter on this creature.",
            ),
            (
                "Stubborn Burrowfiend",
                "{1}{G}",
                "Creature \u{2014} Human",
                Some("2"),
                Some("2"),
                None,
                "Whenever this creature becomes saddled for the first time each turn, mill two cards, then this creature gets +X/+X until end of turn, where X is the number of creature cards in your graveyard.\nSaddle 2",
            ),
        ];
        for (name, mana, ty, p, t, l, oracle) in cases {
            let input = crate::custom_card::CustomCardCompileInput {
                layout: "normal".to_string(),
                rarity: "rare".to_string(),
                faces: vec![crate::custom_card::CustomCardFaceRules {
                    name: name.to_string(),
                    mana_cost: Some(mana.to_string()),
                    type_line: ty.to_string(),
                    oracle_text: oracle.to_string(),
                    power: p.map(str::to_string),
                    toughness: t.map(str::to_string),
                    loyalty: l.map(str::to_string),
                    defense: None,
                    color_indicator: None,
                }],
            };
            let res = crate::custom_card::compile_custom_card(&input, &vocab);
            let prog = res
                .program
                .unwrap_or_else(|| panic!("{name} failed lowering: {:?}", res.report.diagnostics));
            assert_eq!(prog.validate(&vocab), Ok(()), "{name} failed validate");
            if name == "Doubling Cube" {
                assert_eq!(
                    prog.mana.len(),
                    1,
                    "Doubling Cube must be a CR 605.1a mana ability"
                );
                assert_eq!(prog.activated.len(), 0);
            }
            if name == "Rasputin Dreamweaver" {
                assert_eq!(
                    prog.mana.len(),
                    1,
                    "Rasputin {{C}} ability must be a CR 605.1a mana ability"
                );
                assert_eq!(prog.activated.len(), 1);
                assert_eq!(prog.triggered.len(), 1);
            }
            if name == "Critical Hit" {
                assert_eq!(
                    prog.triggered.len(),
                    1,
                    "Critical Hit must hoist graveyard trigger"
                );
                assert_eq!(
                    prog.triggered[0].condition.zone,
                    spellwake_engine::program::TriggerZone::Graveyard
                );
            }
        }
        let mut homura = test_card(
            "Homura, Human Ascendant // Homura's Essence",
            "Legendary Creature \u{2014} Human",
            Some("{4}{R}{R}"),
            Some(("4", "4")),
            "",
        );
        homura.layout = "flip".to_string();
        homura.faces = vec![
            CatalogFace {
                name: "Homura, Human Ascendant".to_string(),
                mana_cost: Some("{4}{R}{R}".to_string()),
                type_line: Some("Legendary Creature \u{2014} Human".to_string()),
                oracle_text: Some(
                    "Homura can't block.\nWhen Homura dies, return it to the battlefield flipped."
                        .to_string(),
                ),
                power: Some("4".to_string()),
                toughness: Some("4".to_string()),
            },
            CatalogFace {
                name: "Homura's Essence".to_string(),
                mana_cost: None,
                type_line: Some("Legendary Enchantment".to_string()),
                oracle_text: Some(
                    "Creatures you control get +2/+2 and have flying and \"{R}: This creature gets +1/+0 until end of turn.\""
                        .to_string(),
                ),
                power: None,
                toughness: None,
            },
        ];
        let homura_prog = compile_v2_with_reason(&homura, &vocab).expect("Homura lowers");
        assert_eq!(homura_prog.validate(&vocab), Ok(()));
    }

    #[test]
    fn lane_a_wave_a22_cards_lower_and_validate() {
        let vocab = CreatureTypeVocabulary::new(
            "test-wave-a22".to_string(),
            [0u8; 32],
            vec![
                "Elemental".to_string(),
                "Elk".to_string(),
                "Human".to_string(),
                "Phoenix".to_string(),
                "Warlock".to_string(),
            ],
        )
        .unwrap();
        type WaveA22CardSpec<'a> = (
            &'a str,
            &'a str,
            &'a str,
            Option<(&'a str, &'a str)>,
            &'a str,
        );
        let cards: &[WaveA22CardSpec<'_>] = &[
            (
                "Jegantha, the Wellspring",
                "Legendary Creature — Elemental Elk",
                "{4}{R/G}",
                Some(("5", "5")),
                "Companion — No card in your starting deck has more than one of the same mana symbol in its mana cost.\n{T}: Add {W}{U}{B}{R}{G}. This mana can't be spent to pay generic mana costs.",
            ),
            (
                "Firestorm Phoenix",
                "Creature — Phoenix",
                "{4}{R}{R}",
                Some(("3", "2")),
                "Flying\nIf this creature would die, return it to its owner's hand instead. Until that player's next turn, that player plays with that card revealed in their hand and can't play it.",
            ),
            (
                "Cosmic Intervention",
                "Instant",
                "{3}{W}",
                None,
                "If a permanent you control would be put into a graveyard from the battlefield this turn, exile it instead. Return it to the battlefield under its owner's control at the beginning of the next end step.\nForetell {1}{W}",
            ),
            (
                "Ecological Appreciation",
                "Sorcery",
                "{X}{2}{G}",
                None,
                "Search your library and graveyard for up to four creature cards with different names that each have mana value X or less and reveal them. An opponent chooses two of those cards. Shuffle the chosen cards into your library and put the rest onto the battlefield. Exile Ecological Appreciation.",
            ),
            (
                "Signal the Clans",
                "Instant",
                "{R}{G}",
                None,
                "Search your library for three creature cards and reveal them. If you reveal three cards with different names, choose one of them at random and put that card into your hand. Shuffle the rest into your library.",
            ),
            (
                "Fight or Flight",
                "Enchantment",
                "{3}{W}",
                None,
                "At the beginning of combat on each opponent's turn, separate all creatures that player controls into two piles. Only creatures in the pile of their choice can attack this turn.",
            ),
            (
                "Grave Endeavor",
                "Instant",
                "{5}{B}{B}",
                None,
                "Roll two d10 and choose one result. Return a creature card from your graveyard to the battlefield with a number of +1/+1 counters on it equal to that result. Then each opponent loses X life and you gain X life, where X is the other result.",
            ),
            (
                "Winter, Cynical Opportunist",
                "Legendary Creature — Human Warlock",
                "{2}{B}{G}",
                Some(("2", "5")),
                "Deathtouch\nWhenever Winter attacks, mill three cards.\nDelirium — At the beginning of your end step, you may exile any number of cards from your graveyard with four or more card types among them. If you do, put a permanent card from among them onto the battlefield with a finality counter on it.",
            ),
        ];
        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle_text) in cards {
            let card = spellwake_content::InventoryCard {
                scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
                oracle_id: Some("00000000-0000-0000-0000-000000000001".to_string()),
                name: name.to_string(),
                layout: "normal".to_string(),
                faces: vec![spellwake_content::CatalogFace {
                    name: name.to_string(),
                    type_line: Some(type_line.to_string()),
                    oracle_text: Some(oracle_text.to_string()),
                    mana_cost: Some(mana_cost.to_string()),
                    power: pt.map(|(p, _)| p.to_string()),
                    toughness: pt.map(|(_, t)| t.to_string()),
                }],
                legalities: BTreeMap::new(),
                eligible_formats: Vec::new(),
                required_by_base_formats: true,
                program_evidence: "wave-a22-unit-test",
            };
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                    if name == "Jegantha, the Wellspring" && prog.mana.len() != 1 {
                        failures.push(format!(
                            "{name}: expected 1 CR 605.1a mana ability, got {}",
                            prog.mana.len()
                        ));
                    }
                    if name == "Signal the Clans" {
                        let has_random = matches!(
                            &prog.kind,
                            spellwake_engine::program::ProgramKind::Spell(s)
                                if s.body.instructions.iter().any(|ins| {
                                    matches!(
                                        ins,
                                        spellwake_engine::program::Instruction::ZoneOp(spec)
                                            if matches!(
                                                spec.selection,
                                                spellwake_engine::toolbox::ZoneSelection::Random { .. }
                                            )
                                    )
                                })
                        );
                        if !has_random {
                            failures.push(format!(
                                "{name}: expected ZoneSelection::Random for 'choose one of them at random'"
                            ));
                        }
                    }
                }
                Err(err) => {
                    let oracle_vocab = cached_oracle_vocab(&vocab);
                    let input = CardInput {
                        oracle_id: card.oracle_id.as_deref().unwrap_or(""),
                        name: &card.name,
                        layout: &card.layout,
                        faces: vec![FaceInput {
                            name,
                            type_line,
                            oracle_text,
                        }],
                    };
                    let compiled = compile_card_v2(&input, &oracle_vocab);
                    failures.push(format!(
                        "{name}: lowering err = {} ({err:?})\n  IR = {:?}",
                        err.reason_code(),
                        compiled.faces
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A22 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn wave_b21_cards_lower_and_validate() {
        let vocab = CreatureTypeVocabulary::new(
            "wave-b21-test".to_string(),
            [0u8; 32],
            vec![
                "Angel",
                "Avatar",
                "Dragon",
                "Dwarf",
                "Elemental",
                "Human",
                "Kavu",
                "Noble",
                "Octopus",
                "Rogue",
                "Shapeshifter",
                "Spirit",
                "Wizard",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        )
        .expect("valid vocab");
        type CardCase<'a> = (
            &'a str,
            &'a str,
            Option<&'a str>,
            Option<(&'a str, &'a str)>,
            &'a str,
        );
        let cards: &[CardCase<'_>] = &[
            (
                "Fork",
                "Instant",
                Some("{R}{R}"),
                None,
                "Copy target instant or sorcery spell, except that the copy is red. You may choose new targets for the copy.",
            ),
            (
                "Cephalid Facetaker",
                "Creature \u{2014} Octopus Rogue",
                Some("{2}{U}"),
                Some(("1", "4")),
                "This creature can't be blocked.\nAt the beginning of combat on your turn, you may have this creature become a copy of another target creature until end of turn, except it's 1/4 and has \"This creature can't be blocked.\"",
            ),
            (
                "Sakashima of a Thousand Faces",
                "Legendary Creature \u{2014} Human Rogue",
                Some("{3}{U}"),
                Some(("3", "1")),
                "You may have Sakashima enter as a copy of another creature you control, except it has Sakashima's other abilities.\nThe \"legend rule\" doesn't apply to permanents you control.\nPartner",
            ),
            (
                "Altered Ego",
                "Creature \u{2014} Shapeshifter",
                Some("{X}{2}{U}{G}"),
                Some(("0", "0")),
                "This spell can't be countered.\nYou may have this creature enter as a copy of any creature on the battlefield, except it enters with X additional +1/+1 counters on it.",
            ),
            (
                "Terror of the Peaks",
                "Creature \u{2014} Dragon",
                Some("{3}{R}{R}"),
                Some(("5", "4")),
                "Flying\nSpells your opponents cast that target this creature cost an additional 3 life to cast.\nWhenever another creature you control enters, this creature deals damage equal to that creature's power to any target.",
            ),
            (
                "Archangel of Tithes",
                "Creature \u{2014} Angel",
                Some("{1}{W}{W}{W}"),
                Some(("3", "5")),
                "Flying\nAs long as this creature is untapped, creatures can't attack you or planeswalkers you control unless their controller pays {1} for each of those creatures.\nAs long as this creature is attacking, creatures can't block unless their controller pays {1} for each of those creatures.",
            ),
            (
                "Dáin, Lord of the Iron Hills",
                "Legendary Creature \u{2014} Dwarf Noble",
                Some("{1}{W}"),
                Some(("2", "2")),
                "Vigilance\nStoried (If you control three or more artifacts, legendaries, and/or Sagas, you have an enduring story for the rest of the game.)\nAs long as you have an enduring story, creatures can't attack you unless their controller pays {1} for each of those creatures.",
            ),
            (
                "Yavimaya Kavu",
                "Creature \u{2014} Kavu",
                Some("{2}{R}{G}"),
                Some(("*", "*")),
                "Yavimaya Kavu's power is equal to the number of red creatures on the battlefield.\nYavimaya Kavu's toughness is equal to the number of green creatures on the battlefield.",
            ),
            (
                "Gaea's Liege",
                "Creature \u{2014} Avatar",
                Some("{3}{G}{G}{G}"),
                Some(("*", "*")),
                "As long as Gaea's Liege isn't attacking, its power and toughness are each equal to the number of Forests you control. As long as Gaea's Liege is attacking, its power and toughness are each equal to the number of Forests defending player controls.\n{T}: Target land becomes a Forest until this creature leaves the battlefield.",
            ),
            (
                "Asmoranomardicadaistinaculdacar",
                "Legendary Creature \u{2014} Human Wizard",
                None,
                Some(("3", "3")),
                "As long as you've discarded a card this turn, you may pay {B/R} to cast this spell.\nWhen Asmoranomardicadaistinaculdacar enters, you may search your library for a card named The Underworld Cookbook, reveal it, put it into your hand, then shuffle.\nSacrifice two Foods: Target creature deals 6 damage to itself.",
            ),
            (
                "Infernal Harvest",
                "Sorcery",
                Some("{1}{B}"),
                None,
                "As an additional cost to cast this spell, return X Swamps you control to their owner's hand.\nInfernal Harvest deals X damage divided as you choose among any number of target creatures.",
            ),
            (
                "Evershrike",
                "Creature \u{2014} Elemental Spirit",
                Some("{3}{W/B}{W/B}"),
                Some(("2", "2")),
                "Flying\nThis creature gets +2/+2 for each Aura attached to it.\n{X}{W/B}{W/B}: Return this card from your graveyard to the battlefield. You may put an Aura card with mana value X or less from your hand onto the battlefield attached to it. If you don't, exile this creature.",
            ),
            (
                "Magosi, the Waterveil",
                "Land",
                None,
                None,
                "This land enters tapped.\n{T}: Add {U}.\n{U}, {T}: Put an eon counter on this land. Skip your next turn.\n{T}, Remove an eon counter from this land and return it to its owner's hand: Take an extra turn after this one.",
            ),
            (
                "Ravenous Trap",
                "Instant \u{2014} Trap",
                Some("{2}{B}{B}"),
                None,
                "If an opponent had three or more cards put into their graveyard from anywhere this turn, you may pay {0} rather than pay this spell's mana cost.\nExile target player's graveyard.",
            ),
            (
                "Tectonic Split",
                "Enchantment",
                Some("{4}{G}{G}"),
                None,
                "As an additional cost to cast this spell, sacrifice half the lands you control, rounded up.\nHexproof\nLands you control have \"{T}: Add three mana of any one color.\"",
            ),
            (
                "Rift Elemental",
                "Creature \u{2014} Elemental",
                Some("{R}"),
                Some(("1", "1")),
                "{1}{R}, Remove a time counter from a permanent you control or suspended card you own: This creature gets +2/+0 until end of turn.",
            ),
        ];
        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle_text) in cards {
            let card = spellwake_content::InventoryCard {
                scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
                oracle_id: Some("00000000-0000-0000-0000-000000000001".to_string()),
                name: name.to_string(),
                layout: "normal".to_string(),
                faces: vec![spellwake_content::CatalogFace {
                    name: name.to_string(),
                    type_line: Some(type_line.to_string()),
                    oracle_text: Some(oracle_text.to_string()),
                    mana_cost: mana_cost.map(str::to_string),
                    power: pt.map(|(p, _)| p.to_string()),
                    toughness: pt.map(|(_, t)| t.to_string()),
                }],
                legalities: BTreeMap::new(),
                eligible_formats: Vec::new(),
                required_by_base_formats: true,
                program_evidence: "wave-b21-unit-test",
            };
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                    if name == "Asmoranomardicadaistinaculdacar" {
                        match &prog.conditional_cost {
                            Some(spellwake_engine::program::ConditionalCastCost::Alternative {
                                mana,
                                extra,
                                ..
                            }) => {
                                if !mana.required.is_empty() || extra.len() != 1 {
                                    failures.push(format!(
                                        "{name}: hybrid alt cost must not double-count base mana: mana={mana:?} extra={extra:?}"
                                    ));
                                }
                            }
                            other => {
                                failures.push(format!(
                                    "{name}: expected Alternative conditional cost, got {other:?}"
                                ));
                            }
                        }
                    }
                }
                Err(err) => {
                    failures.push(format!(
                        "{name}: lowering err = {} ({err:?})",
                        err.reason_code()
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane B Wave B21 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn lane_a_wave_a23_cards() {
        let vocab = CreatureTypeVocabulary::new(
            "wave-a23".to_string(),
            [0u8; 32],
            [
                "Alien", "Employee", "Giant", "Goblin", "Human", "Squirrel", "Vampire", "Zombie",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        )
        .expect("vocab");
        let cards = &[
            (
                "Xenosquirrels",
                "Creature \u{2014} Alien Squirrel",
                "{2}{B}",
                Some(("1", "1")),
                "This creature enters with two +1/+1 counters on it.\nAfter you roll a die, you may remove a +1/+1 counter from this creature. If you do, increase or decrease the result by 1.",
            ),
            (
                "Night Shift of the Living Dead",
                "Enchantment",
                "{2}{B}",
                None,
                "After you roll a die, you may pay 1 life. If you do, increase or decrease the result by 1. Do this only once each turn.\nWhenever you roll a 6, create a 2/2 black Zombie Employee creature token.",
            ),
            (
                "Crystalline Giant",
                "Artifact Creature \u{2014} Giant",
                "{3}",
                Some(("3", "3")),
                "At the beginning of combat on your turn, choose a kind of counter at random that this creature doesn't have on it from among flying, first strike, deathtouch, hexproof, lifelink, menace, reach, trample, vigilance, and +1/+1. Put a counter of that kind on this creature.",
            ),
            (
                "Ice Cauldron",
                "Artifact",
                "{4}",
                None,
                "{X}, {T}: You may exile a nonland card from your hand. You may cast that card for as long as it remains exiled. Put a charge counter on this artifact and note the type and amount of mana spent to pay this activation cost. Activate only if there are no charge counters on this artifact.\n{T}, Remove a charge counter from this artifact: Add this artifact's last noted type and amount of mana. Spend this mana only to cast the last card exiled with this artifact.",
            ),
            (
                "Krovikan Vampire",
                "Creature \u{2014} Vampire",
                "{3}{B}{B}",
                Some(("3", "3")),
                "At the beginning of each end step, if a creature dealt damage by this creature this turn died, put that card onto the battlefield under your control. Sacrifice it when you lose control of this creature.",
            ),
        ];
        let mut failures = Vec::new();
        for &(name, type_line, mana_cost, pt, oracle_text) in cards {
            let card = spellwake_content::InventoryCard {
                scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
                oracle_id: Some("00000000-0000-0000-0000-000000000001".to_string()),
                name: name.to_string(),
                layout: "normal".to_string(),
                faces: vec![spellwake_content::CatalogFace {
                    name: name.to_string(),
                    type_line: Some(type_line.to_string()),
                    oracle_text: Some(oracle_text.to_string()),
                    mana_cost: Some(mana_cost.to_string()),
                    power: pt.map(|(p, _)| p.to_string()),
                    toughness: pt.map(|(_, t)| t.to_string()),
                }],
                legalities: BTreeMap::new(),
                eligible_formats: Vec::new(),
                required_by_base_formats: true,
                program_evidence: "wave-a23-unit-test",
            };
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                    if name == "Ice Cauldron" {
                        let links_exile = prog.activated.iter().any(|ab| {
                            ab.body.instructions.iter().any(|ins| {
                                matches!(
                                    ins,
                                    spellwake_engine::program::Instruction::ZoneOp(spec)
                                        if matches!(
                                            spec.destination,
                                            spellwake_engine::toolbox::ZoneDest::Exile {
                                                link_to_source: true,
                                                ..
                                            }
                                        ) && matches!(
                                            spec.selection,
                                            spellwake_engine::toolbox::ZoneSelection::Prompt { .. }
                                        )
                                )
                            })
                        });
                        if !links_exile {
                            failures.push(format!(
                                "{name}: expected linked prompt exile for first activated ability"
                            ));
                        }
                    }
                    if name == "Crystalline Giant" {
                        let has_random_counter = prog.triggered.iter().any(|tr| {
                            tr.body.instructions.iter().any(|ins| {
                                matches!(
                                    ins,
                                    spellwake_engine::program::Instruction::MutatePlayer(spec)
                                        if matches!(
                                            spec.op,
                                            spellwake_engine::toolbox::PlayerMutation::RandomEvent(
                                                spellwake_engine::toolbox::RandomEventOp::PutRandomMissingCounter {
                                                    ref kinds,
                                                    ..
                                                }
                                            ) if kinds.len() == 10
                                        )
                                )
                            })
                        });
                        if !has_random_counter {
                            failures.push(format!(
                                "{name}: expected PutRandomMissingCounter with 10 counter kinds"
                            ));
                        }
                    }
                }
                Err(err) => {
                    failures.push(format!(
                        "{name}: lowering err = {} ({err:?})",
                        err.reason_code()
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Lane A Wave A23 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn wave_b25_corpus_unlocks() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        let names = [
            "Animate Dead",
            "Dance of the Dead",
            "Spellweaver Volute",
            "Call to Arms",
            "Light Up the Night",
            "Piracy",
        ];
        for name in names {
            let card = inventory
                .cards
                .iter()
                .find(|c| c.name == name)
                .unwrap_or_else(|| panic!("missing card {name}"));
            let prog = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true)
                .unwrap_or_else(|err| {
                    panic!("{name} failed lowering: {} ({err:?})", err.reason_code())
                });
            if matches!(
                name,
                "Animate Dead" | "Dance of the Dead" | "Spellweaver Volute"
            ) {
                assert!(
                    matches!(
                        prog.kind,
                        spellwake_engine::program::ProgramKind::Permanent(ref perm)
                            if matches!(
                                perm.attachment,
                                Some(spellwake_engine::attachment::AttachmentKind::Aura(
                                    spellwake_engine::attachment::EnchantRestriction::GraveyardCard(_)
                                ))
                            )
                    ),
                    "{name}: expected Aura(GraveyardCard(_))"
                );
            }
            if name == "Light Up the Night" {
                assert!(
                    matches!(
                        prog.cast_timing,
                        Some(
                            spellwake_engine::program::CastTimingRestriction::WhenAlternativeCast(
                                _
                            )
                        )
                    ),
                    "Light Up the Night: expected WhenAlternativeCast(XNonZero)"
                );
            }
        }
    }

    #[test]
    fn lane_a_wave_a26_cards() {
        let vocab = CreatureTypeVocabulary::new(
            "wave-a26-test-vocab".to_owned(),
            [0u8; 32],
            vec!["Elemental".to_owned(), "Human".to_owned()],
        )
        .expect("vocab");
        let single_cases = [
            (
                "Wernog, Rider's Chaplain",
                "Legendary Creature \u{2014} Human",
                Some("{W}{B}"),
                Some(("1", "2")),
                "When Wernog, Rider's Chaplain enters or leaves the battlefield, each opponent may investigate. Each opponent who doesn't loses 1 life. You investigate X times, where X is one plus the number of opponents who investigated this way.\nPartner\u{2014}Friends forever (You can have two commanders if both have this ability.)",
            ),
            (
                "Tempt with Mayhem",
                "Instant",
                Some("{1}{R}{R}"),
                None,
                "Tempting offer \u{2014} Choose target instant or sorcery spell. Each opponent may copy that spell and may choose new targets for the copy they control. You copy that spell once plus an additional time for each opponent who copied the spell this way. You may choose new targets for the copies you control.",
            ),
            (
                "Wood Elemental",
                "Creature \u{2014} Elemental",
                Some("{3}{G}"),
                Some(("*", "*")),
                "As this creature enters, sacrifice any number of untapped Forests.\nWood Elemental's power and toughness are each equal to the number of Forests sacrificed as it entered.",
            ),
        ];

        let mut failures = Vec::new();
        for (name, ty, cost, pt, oracle) in single_cases {
            let card = test_card(name, ty, cost, pt, oracle);
            match compile_v2_with_reason(&card, &vocab) {
                Ok(prog) => {
                    if let Err(err) = prog.validate(&vocab) {
                        failures.push(format!("{name}: validate err = {err:?}"));
                    }
                    if name == "Wernog, Rider's Chaplain" {
                        if prog.triggered.len() != 1 {
                            failures.push(format!(
                                "{name}: expected 1 combined ETB/LTB trigger, got {}",
                                prog.triggered.len()
                            ));
                        }
                        let has_state_track = prog.triggered.iter().all(|tr| {
                            tr.body.instructions.iter().any(|ins| {
                                matches!(
                                    ins,
                                    spellwake_engine::program::Instruction::UpdateStateTrack { .. }
                                )
                            })
                        });
                        if !has_state_track {
                            failures.push(format!(
                                "{name}: expected StateTrack counter in ETB and LTB triggers"
                            ));
                        }
                    }
                    if name == "Tempt with Mayhem" {
                        let has_track = match &prog.kind {
                            spellwake_engine::program::ProgramKind::Spell(spell) => {
                                spell.body.instructions.iter().any(|ins| {
                                    matches!(
                                        ins,
                                        spellwake_engine::program::Instruction::UpdateStateTrack { .. }
                                    )
                                })
                            }
                            _ => false,
                        };
                        if !has_track {
                            failures.push(format!(
                                "{name}: expected StateTrack acceptance counter in spell body"
                            ));
                        }
                    }
                    if name == "Wood Elemental" {
                        let has_as_enters = prog
                            .permanent()
                            .and_then(|p| p.as_enters_body.as_ref())
                            .is_some();
                        if !has_as_enters {
                            failures.push(format!("{name}: expected as_enters_body"));
                        }
                        if prog.continuous.is_none() {
                            failures.push(format!("{name}: expected defining CDA for */*"));
                        }
                    }
                }
                Err(err) => {
                    failures.push(format!(
                        "{name}: lowering err = {} ({err:?})",
                        err.reason_code()
                    ));
                }
            }
        }

        // Transform card: The Long Reach of Night // Animus of Night's Reach
        let long_reach = InventoryCard {
            scryfall_id: "00000000-0000-0000-0000-000000000000".to_owned(),
            oracle_id: Some("wave-a26-long-reach".to_owned()),
            name: "The Long Reach of Night // Animus of Night's Reach".to_owned(),
            layout: "transform".to_owned(),
            faces: vec![
                CatalogFace {
                    name: "The Long Reach of Night".to_owned(),
                    type_line: Some("Enchantment \u{2014} Saga".to_owned()),
                    mana_cost: Some("{3}{B}".to_owned()),
                    power: None,
                    toughness: None,
                    oracle_text: Some(
                        "(As this Saga enters and after your draw step, add a lore counter.)\nI, II \u{2014} Each opponent sacrifices a creature of their choice unless they discard a card.\nIII \u{2014} Exile this Saga, then return it to the battlefield transformed under your control."
                            .to_owned(),
                    ),
                },
                CatalogFace {
                    name: "Animus of Night's Reach".to_owned(),
                    type_line: Some("Enchantment Creature".to_owned()),
                    mana_cost: Some(String::new()),
                    power: Some("0".to_owned()),
                    toughness: Some("4".to_owned()),
                    oracle_text: Some(
                        "Menace (This creature can't be blocked except by two or more creatures.)\nWhenever this creature attacks, it gets +X/+0 until end of turn, where X is the number of creature cards in defending player's graveyard."
                            .to_owned(),
                    ),
                },
            ],
            legalities: BTreeMap::new(),
            eligible_formats: Vec::new(),
            required_by_base_formats: true,
            program_evidence: "",
        };
        match compile_v2_with_reason(&long_reach, &vocab) {
            Ok(prog) => {
                if let Err(err) = prog.validate(&vocab) {
                    failures.push(format!("The Long Reach of Night: validate err = {err:?}"));
                }
                let back_triggers = prog
                    .transform_back
                    .as_ref()
                    .map(|b| b.triggered.len())
                    .unwrap_or(0);
                if back_triggers != 1 {
                    failures.push(format!(
                        "The Long Reach of Night: expected 1 attack trigger on back face, got {back_triggers}"
                    ));
                }
            }
            Err(err) => {
                failures.push(format!(
                    "The Long Reach of Night: lowering err = {} ({err:?})",
                    err.reason_code()
                ));
            }
        }

        assert!(
            failures.is_empty(),
            "Lane A Wave A26 failures:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn wave_b26_corpus_unlocks() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        let names = [
            "Exchange of Words",
            "Deadpool, Trading Card",
            "Urgent Necropsy",
            "Bludgeon Brawl",
            "Wood Elemental",
            "Snowblind",
        ];
        for name in names {
            let card = inventory
                .cards
                .iter()
                .find(|c| c.name == name)
                .unwrap_or_else(|| panic!("missing card {name}"));
            let prog = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true)
                .unwrap_or_else(|err| {
                    panic!("{name} failed lowering: {} ({err:?})", err.reason_code())
                });
            if name == "Urgent Necropsy" {
                assert!(
                    prog.extra_cast_costs.iter().any(|c| matches!(
                        c,
                        spellwake_engine::activated::ExtraActivationCost::CollectEvidence(_)
                    )),
                    "Urgent Necropsy: expected dynamic CollectEvidence extra cast cost"
                );
            }
            if name == "Snowblind" {
                assert!(
                    prog.static_conditions
                        .values()
                        .all(|cond| format!("{cond:?}").contains("AttachedHost")),
                    "Snowblind: static conditions must test AttachedHost, not AbilitySource"
                );
            }
        }
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn wave_b34_corpus_unlocks() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        let names = ["Scythe Specter", "Stronghold Gambit"];
        for name in names {
            let card = inventory
                .cards
                .iter()
                .find(|c| c.name == name)
                .unwrap_or_else(|| panic!("missing card {name}"));
            let prog = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true)
                .unwrap_or_else(|err| {
                    panic!("{name} failed lowering: {} ({err:?})", err.reason_code())
                });
            let debug_repr = format!("{prog:?}");
            assert!(
                debug_repr.contains("append_bindings: true"),
                "{name}: expected multi-player ZoneOp to accumulate bindings with append_bindings: true"
            );
            assert!(
                debug_repr.contains("BoundFiltered"),
                "{name}: expected prior-batch extremum filtering via BoundFiltered"
            );
        }
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn wave_b35_corpus_unlocks() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        let names = [
            "Hollow Warrior",
            "Inspire Awe",
            "Blex, Vexing Pest // Search for Blex",
        ];
        for name in names {
            let card = inventory
                .cards
                .iter()
                .find(|c| c.name == name)
                .unwrap_or_else(|| panic!("missing card {name}"));
            let prog = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true)
                .unwrap_or_else(|err| {
                    panic!("{name} failed lowering: {} ({err:?})", err.reason_code())
                });
            let debug_repr = format!("{prog:?}");
            if name == "Hollow Warrior" {
                assert!(
                    debug_repr.contains("CombatDeclarationTax")
                        && debug_repr.contains("TapPermanent")
                        && debug_repr.contains("NotAttackingOrBlocking"),
                    "Hollow Warrior: expected CombatDeclarationTax with TapPermanent excluding attackers/blockers"
                );
            }
            if name == "Inspire Awe" {
                assert!(
                    debug_repr.contains("PreventDamageShield") && debug_repr.contains("AnyOf"),
                    "Inspire Awe: expected De Morgan expanded AnyOf source filter on PreventDamageShield"
                );
            }
            if name == "Blex, Vexing Pest // Search for Blex" {
                assert!(
                    !debug_repr.contains("OptionalSequence"),
                    "Search for Blex: any-number move + TheRest must not wrap TheRest in OptionalSequence"
                );
                assert!(
                    debug_repr.contains("AdjustLife") && debug_repr.contains("Bound(BindingId("),
                    "Search for Blex: expected life loss scaled by hand-moved binding count"
                );
            }
        }
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn wave_b48_corpus_unlocks() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        let names = [
            "Ojer Axonil, Deepest Might // Temple of Power",
            "Taii Wakeen, Perfect Shot",
            "Curse of Bloodletting",
            "Captain's Maneuver",
            "Leader, Super-Genius",
        ];
        for name in names {
            let card = inventory
                .cards
                .iter()
                .find(|c| c.name == name)
                .unwrap_or_else(|| panic!("missing card {name}"));
            let prog = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true)
                .unwrap_or_else(|err| {
                    panic!("{name} failed lowering: {} ({err:?})", err.reason_code())
                });
            let dbg = format!("{prog:?}");
            match name {
                "Ojer Axonil, Deepest Might // Temple of Power" => {
                    assert!(
                        dbg.contains("FloorToExpr")
                            && dbg.contains("any_recipient: true")
                            && !dbg.contains("CardTypeMask(63)"),
                        "Ojer Axonil: expected FloorToExpr, any_recipient: true, and non-permanent-restricted red source filter"
                    );
                }
                "Taii Wakeen, Perfect Shot" => {
                    assert!(
                        dbg.contains("AddExpr(EventValue(ChosenX))")
                            && dbg.contains("NoncombatOnly"),
                        "Taii Wakeen: expected temporary NoncombatOnly AddExpr(ChosenX)"
                    );
                }
                "Curse of Bloodletting" => {
                    assert!(
                        dbg.contains("Aura(Player)") && dbg.contains("recipient: AttachedHost"),
                        "Curse of Bloodletting: expected Aura(Player) with AttachedHost Multiply(2)"
                    );
                }
                "Captain's Maneuver" => {
                    assert!(
                        dbg.contains("RedirectNextDamage") && dbg.contains("DistinctFromSlot(0)"),
                        "Captain's Maneuver: expected dual-target RedirectNextDamage with DistinctFromSlot(0)"
                    );
                }
                "Leader, Super-Genius" => {
                    assert!(
                        dbg.contains("event: Connive") && dbg.contains("ReplaceWithBody"),
                        "Leader, Super-Genius: expected ReplaceableEvent::Connive with ReplaceWithBody"
                    );
                }
                _ => {}
            }
        }
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn wave_b58_corpus_unlocks() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        for name in [
            "Vesuvan Doppelganger",
            "Hulking Metamorph",
            "Vizier of Many Faces",
            "Martyrdom",
            "Arcee, Sharpshooter // Arcee, Acrobatic Coupe",
        ] {
            let card = inventory
                .cards
                .iter()
                .find(|c| c.name == name)
                .unwrap_or_else(|| panic!("missing card {name}"));
            let prog = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true)
                .unwrap_or_else(|err| {
                    panic!("{name} failed lowering: {} ({err:?})", err.reason_code())
                });
            let dbg = format!("{prog:?}");
            match name {
                "Vesuvan Doppelganger" => {
                    assert!(
                        dbg.contains("keep_own_colors: true")
                            && dbg.contains("keep_colors: true")
                            && dbg.contains("keep_resolving_ability: true"),
                        "Vesuvan Doppelganger: expected keep_own_colors, BecomeCopy keep_colors, and keep_resolving_ability"
                    );
                }
                "Hulking Metamorph" => {
                    assert!(
                        dbg.contains("keep_own_pt: true") && dbg.contains("prototype: Some("),
                        "Hulking Metamorph: expected keep_own_pt and prototype face"
                    );
                }
                "Vizier of Many Faces" => {
                    assert!(
                        dbg.contains("require_embalmed: true")
                            && dbg.contains("from_embalm: true")
                            && dbg.contains("no_mana_cost: true"),
                        "Vizier of Many Faces: expected require_embalmed conditional exception and from_embalm token copy"
                    );
                }
                "Martyrdom" => {
                    assert!(
                        dbg.contains("GrantActivatedRestricted")
                            && dbg.contains("OnlyPlayer(Controller)")
                            && dbg.contains("RedirectNextDamage"),
                        "Martyrdom: expected granted RedirectNextDamage with OnlyPlayer(Controller)"
                    );
                }
                "Arcee, Sharpshooter // Arcee, Acrobatic Coupe" => {
                    assert!(
                        dbg.contains("or_artifact_subtype: Some(Vehicle)")
                            && dbg.contains("TriggerEventCount")
                            && dbg.contains("PaidNamedCounters"),
                        "Arcee: expected or_artifact_subtype: Some(Vehicle), TriggerEventCount, and PaidNamedCounters"
                    );
                }
                _ => {}
            }
        }
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn wave_b72_corpus_unlocks() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        for name in [
            "Invasion Plans",
            "Sanctum Lurker",
            "Elvish Refueler",
            "Wonder Man, Hollywood Hero",
            "Swirl the Mists",
        ] {
            let card = inventory
                .cards
                .iter()
                .find(|c| c.name == name)
                .unwrap_or_else(|| panic!("missing card {name}"));
            let prog = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true)
                .unwrap_or_else(|err| {
                    panic!("{name} failed lowering: {} ({err:?})", err.reason_code())
                });
            let dbg = format!("{prog:?}");
            match name {
                "Invasion Plans" => {
                    assert!(
                        dbg.contains("AllDefendingCreaturesMustBlock")
                            && dbg.contains("AttackingPlayerChoosesBlockers"),
                        "Invasion Plans: expected AllDefendingCreaturesMustBlock + AttackingPlayerChoosesBlockers"
                    );
                }
                "Sanctum Lurker" => {
                    assert!(
                        dbg.contains("SbaExemption")
                            && dbg.contains("ZeroLoyalty")
                            && dbg.contains("GrantLoyalty"),
                        "Sanctum Lurker: expected SbaExemption(ZeroLoyalty) + GrantLoyalty"
                    );
                }
                "Elvish Refueler" => {
                    assert!(
                        dbg.contains("ActivateExhaustAsThoughNotActivated")
                            && dbg.contains("ExhaustActivatedThisTurn")
                            && dbg.contains("Exhaust"),
                        "Elvish Refueler: expected Exhaust restriction + conditional ActivateExhaustAsThoughNotActivated"
                    );
                }
                "Wonder Man, Hollywood Hero" => {
                    assert!(
                        dbg.contains("ExtraPowerUpActivation") && dbg.contains("PowerUp"),
                        "Wonder Man, Hollywood Hero: expected PowerUp restriction + ExtraPowerUpActivation"
                    );
                }
                "Swirl the Mists" => {
                    assert!(
                        dbg.contains("ChooseColor")
                            && dbg.contains("AllColorWordsToSourceEntryColor"),
                        "Swirl the Mists: expected ChooseColor + AllColorWordsToSourceEntryColor"
                    );
                }
                _ => {}
            }
        }
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn wave_a60_unlocked_cards_program_sanity() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        for name in ["Share the Spoils", "Ian Malcolm, Chaotician"] {
            let card = inventory
                .cards
                .iter()
                .find(|c| c.name == name)
                .unwrap_or_else(|| panic!("missing card {name}"));
            let prog = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true)
                .unwrap_or_else(|err| {
                    panic!("{name} failed lowering: {} ({err:?})", err.reason_code())
                });
            let dbg = format!("{prog:?}");
            match name {
                "Share the Spoils" => {
                    assert!(
                        dbg.contains("ZoneCastExt")
                            && dbg.contains("lands_allowed: true")
                            && dbg.contains("any_player: true")
                            && dbg.contains("spend_mana_as_any_color: true")
                            && dbg.contains("on_cast_trigger: Some("),
                        "Share the Spoils: expected ZoneCastExt with lands_allowed + any_player + spend_mana_as_any_color + on_cast_trigger"
                    );
                }
                "Ian Malcolm, Chaotician" => {
                    assert!(
                        dbg.contains("ZoneCastExt")
                            && dbg.contains("any_player: true")
                            && dbg.contains("own_turn_only: true")
                            && dbg.contains("any_type: true")
                            && dbg.contains("owner: OwnerOpponent"),
                        "Ian Malcolm, Chaotician: expected ZoneCastExt with any_player + own_turn_only + any_type + owner: OwnerOpponent"
                    );
                }
                _ => {}
            }
        }
    }

    #[test]
    #[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
    fn wave_b78_unlocked_cards_program_sanity() {
        let (inventory, vocabulary, _registry) =
            crate::keyword_creatures::tests::current_catalogue();
        for name in [
            "Kang the Conqueror",
            "Magus Lucea Kane",
            "Nissa of Shadowed Boughs",
            "Sawblade Skinripper",
        ] {
            let card = inventory
                .cards
                .iter()
                .find(|c| c.name == name)
                .unwrap_or_else(|| panic!("missing card {name}"));
            let prog = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true)
                .unwrap_or_else(|err| {
                    panic!("{name} failed lowering: {} ({err:?})", err.reason_code())
                });
            println!("=== {name} ===\n{prog:#?}");
            let dbg = format!("{prog:?}");
            match name {
                "Kang the Conqueror" => {
                    assert!(
                        dbg.contains("CantActivatePowerUpAbilities")
                            && dbg.contains("PowerUp")
                            && dbg.contains("ExtraTurn"),
                        "Kang the Conqueror: expected PowerUp + ExtraTurn + CantActivatePowerUpAbilities"
                    );
                }
                "Magus Lucea Kane" => {
                    assert!(
                        dbg.contains("HasXInCost")
                            && dbg.contains("ScheduleDelayedEventTrigger")
                            && dbg.contains("once: true")
                            && dbg.contains("AnyOf("),
                        "Magus Lucea Kane: expected one-shot AnyOf ScheduleDelayedEventTrigger with HasXInCost"
                    );
                }
                "Nissa of Shadowed Boughs" => {
                    assert!(
                        dbg.contains("PlusOne") && dbg.contains("Battlefield"),
                        "Nissa of Shadowed Boughs: expected Battlefield move with +1/+1 counters"
                    );
                }
                "Sawblade Skinripper" => {
                    assert!(
                        dbg.contains("SacrificedMatchingThisTurn") && dbg.contains("DealDamage"),
                        "Sawblade Skinripper: expected SacrificedMatchingThisTurn damage"
                    );
                }
                _ => {}
            }
        }
    }
}
