//! Speed is a player designation, independent of the permanents that started it.
use super::*;
use crate::{
    occurrence::{EventCause, RulesOccurrence, TriggerInstanceId},
    stack_window::StackEntry,
};
impl EffectWindow {
    pub(crate) fn enter_speed_turn(&mut self, number: u64, active: SeatId) {
        self.triggers.enter_speed_turn(number, active);
    }
    /// Current speed, including zero before the player's engines have started.
    pub fn speed(&self, player: SeatId) -> u8 {
        self.characteristics
            .speed
            .get(&player)
            .copied()
            .unwrap_or(0)
    }
    /// Active maximum speed cap (CR 702.179, default 4, overridable via `MaxSpeedCap`).
    pub fn max_speed_cap(&self) -> u8 {
        let mut cap = 4u8;
        for rule in &self.temporary_rules {
            if let crate::program::TemporaryRuleKind::MaxSpeedCap(n) = rule.rule
                && n > 0
            {
                cap = n;
            }
        }
        for obj in self.window.cards().iter() {
            if !matches!(
                obj.zone(),
                crate::object_identity::ObjectZone::Battlefield
                    | crate::object_identity::ObjectZone::Command
            ) {
                continue;
            }
            if let Some(prog) = obj.base_program(&self.programs) {
                for ab in prog
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(prog.additional_battlefield_abilities.iter())
                {
                    if let crate::characteristics::StaticContinuousAbility::SupplementalRule {
                        rule,
                        ..
                    } = ab
                        && let crate::characteristics::SupplementalVariantRule::MaxSpeedCap(n) =
                            rule.as_ref()
                        && *n > 0
                    {
                        cap = *n;
                    }
                }
            }
        }
        cap
    }
    /// Owner of a pending source-free speed trigger in the APNAP order-choice domain.
    pub fn waiting_speed_trigger(&self, instance: TriggerInstanceId) -> Option<SeatId> {
        self.triggers.speed_waiting().get(&instance).copied()
    }
    pub(super) fn resolve_speed(
        &mut self,
        entry: &StackEntry,
        index: usize,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if entry.kind() != &StackKind::Speed {
            return Err(EffectError::InconsistentProgram);
        }
        let player = entry.controller();
        let initial = self.speed(player);
        let max_speed = self.max_speed_cap();
        if initial == 0 || initial >= max_speed {
            return Ok(());
        }
        let before = self.rules_snapshot(None)?;
        self.characteristics.speed.insert(player, initial + 1);
        self.emit_from(
            EventCause::Instruction {
                entry: entry.id(),
                instruction: index,
            },
            &before,
            None,
            append,
            |_, _, _| {
                Ok(vec![RulesOccurrence::SpeedChanged {
                    player,
                    before: initial,
                    after: initial + 1,
                }])
            },
        )
    }
}
