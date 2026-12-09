//! Army creation and growth are separate rules events within one resolution.

use super::*;
use crate::{
    characteristics::{
        ResolvedDuration, ResolvedPart, ResolvedParts, SubtypeOperation, TypeChange, TypeOperation,
    },
    occurrence::EventCause,
};

impl EffectWindow {
    pub(super) fn controlled_armies(
        &self,
        controller: SeatId,
        army: CreatureTypeId,
    ) -> Result<BTreeSet<ObjectId>, EffectError> {
        Ok(self
            .evaluated_characteristics()?
            .objects
            .values()
            .filter(|object| {
                object.zone == ObjectZone::Battlefield
                    && object.is_creature()
                    && object.controller == Some(controller)
                    && object.current_creature_subtypes.contains(&army)
            })
            .map(|object| object.object)
            .collect())
    }

    pub(super) fn grow_army(
        &mut self,
        cursor: &ResolutionCursor,
        controller: SeatId,
        object: ObjectId,
        [army, subtype]: [CreatureTypeId; 2],
        amount: u16,
        journal: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let entry = self
            .window
            .resolving()
            .filter(|entry| entry.id() == cursor.entry && entry.controller() == controller)
            .ok_or(EffectError::InconsistentSelectionWork)?
            .clone();
        let state = self.evaluated_characteristics()?;
        let current = state
            .get(object)
            .filter(|permanent| {
                permanent.zone == ObjectZone::Battlefield
                    && permanent.is_creature()
                    && permanent.controller == Some(controller)
                    && permanent.current_creature_subtypes.contains(&army)
            })
            .ok_or(EffectError::InconsistentSelectionWork)?;
        let already_subtype = current.current_creature_subtypes.contains(&subtype);
        self.place_plus_one_counter_amount(
            vec![object],
            i64::from(amount).into(),
            EventCause::Instruction {
                entry: cursor.entry,
                instruction: cursor.instruction,
            },
            journal,
        )?;
        if !already_subtype {
            self.modify_objects_for_duration(
                &entry,
                cursor.instruction,
                [object].into(),
                ResolvedParts(vec![ResolvedPart::Type(TypeChange {
                    land_subtypes: SubtypeOperation::Keep,
                    supertypes: TypeOperation::Keep,
                    types: TypeOperation::Keep,
                    subtypes: SubtypeOperation::Add([subtype].into()),
                })]),
                ResolvedDuration::NoStatedDuration,
                journal,
            )?;
        }
        Ok(())
    }

    /// CR 701.44a: Build a 0/0 black <subtype> Army creature token program when the
    /// amassing player does not currently control an Army creature.
    pub(super) fn build_amass_army_token_program(
        &self,
        army: CreatureTypeId,
        subtype: CreatureTypeId,
    ) -> Result<Program, EffectError> {
        let mut program = Program::creature(
            None,
            0.into(),
            0.into(),
            [subtype, army].into_iter().collect(),
        );
        program.effect_defined_colors =
            Some(BTreeSet::from([crate::characteristics::Color::Black]));
        let ordered = if subtype == army {
            vec![crate::token::TokenSubtype::Creature(army)]
        } else {
            vec![
                crate::token::TokenSubtype::Creature(subtype),
                crate::token::TokenSubtype::Creature(army),
            ]
        };
        let def = crate::token::TokenDefinition::new(
            program,
            crate::token::TokenName::Default {
                ordered_subtypes: ordered,
            },
            &self.creature_vocabulary,
        )
        .map_err(|_| EffectError::InconsistentProgram)?;
        def.materialize(&self.creature_vocabulary)
            .map_err(|_| EffectError::InconsistentProgram)
    }
}
