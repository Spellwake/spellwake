//! Physical components of a merged or melded permanent (CR 713, 730).
use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CombinedPermanent {
    /// The first component occupies the normal origin field of GameObject.
    // Store post-setup provenance on the originating component, even when
    // another component becomes the top card.
    additional: Vec<(ObjectOrigin, bool)>,
    #[cfg(debug_assertions)]
    developer_printings: BTreeMap<CardId, std::sync::Arc<DeveloperPrinting>>,
    pub(super) definition: Program,
    // Source-backed top face for display; inherited abilities live in definition.
    top_face: Box<Program>,
    mutations: usize,
    meld_face: Option<[CardId; 2]>,
    augmented: bool,
}

impl GameObject {
    /// Origins in top-to-bottom order. Each component is part of this single permanent.
    pub fn component_origins(&self) -> impl Iterator<Item = &ObjectOrigin> {
        std::iter::once(&self.origin).chain(
            self.combined
                .iter()
                .flat_map(|combined| combined.additional.iter().map(|(origin, _)| origin)),
        )
    }

    /// Source face for an effective merged definition. A later copy effect can
    /// independently supply the visible face (CR 613.2a).
    pub fn displayed_face<'a>(&'a self, effective: &'a Program) -> &'a Program {
        self.combined
            .as_ref()
            .filter(|value| &value.definition == effective)
            .map_or(effective, |value| value.top_face.as_ref())
    }

    /// Printed mana value of an actual melded face, including a melded face
    /// that remains on top of additional mutating components (CR 202.3c).
    pub(crate) fn melded_mana_value(
        &self,
        programs: &BTreeMap<CardId, Program>,
    ) -> Option<RulesInteger> {
        let [first, second] = self.combined.as_ref()?.meld_face?;
        Some(
            programs
                .get(&first)?
                .mana_value()
                .plus(&programs.get(&second)?.mana_value()),
        )
    }

    /// Number of successful mutations in this incarnation, independently of copy effects.
    pub fn times_mutated(&self) -> usize {
        self.combined
            .as_ref()
            .map_or(0, |combined| combined.mutations)
    }

    /// Whether this permanent has already been combined with an Augment card.
    #[must_use]
    pub fn is_augmented(&self) -> bool {
        self.combined
            .as_ref()
            .is_some_and(|combined| combined.augmented)
    }

    /// Physical meld card pair backing a melded permanent, if melded (CR 712.4).
    #[must_use]
    pub fn meld_cards(&self) -> Option<[CardId; 2]> {
        self.combined.as_ref()?.meld_face
    }
}

impl GameObjects {
    /// Merge an already-authorized resolving spell with a battlefield object. The
    /// host keeps its incarnation, controller, tap state and all object-bound work.
    /// `definition` contains the complete copiable result at the merge cut.
    pub(crate) fn merge_mutating_spell(
        &mut self,
        spell: ObjectId,
        host: ObjectId,
        on_top: bool,
        definition: Program,
        top_face: Program,
    ) -> Result<GameObject, ObjectIdentityError> {
        let incoming = self.get(spell).ok_or(ObjectIdentityError::UnknownObject)?;
        let host_object = self.get(host).ok_or(ObjectIdentityError::UnknownObject)?;
        if incoming.zone != ObjectZone::Stack
            || host_object.zone != ObjectZone::Battlefield
            || incoming.owner != host_object.owner
            || definition.permanent().is_none()
        {
            return Err(ObjectIdentityError::InvalidCombination);
        }
        let mut new_host = host_object.clone();
        let origin = match incoming.origin() {
            ObjectOrigin::PermanentSpellCopy { definition } => ObjectOrigin::Token {
                definition: definition.clone(),
            },
            other => other.clone(),
        };
        let mutations = new_host
            .times_mutated()
            .checked_add(1)
            .ok_or(ObjectIdentityError::RevisionExhausted)?;
        let meld_face = (!on_top)
            .then(|| new_host.combined.as_ref().and_then(|v| v.meld_face))
            .flatten();
        #[cfg(debug_assertions)]
        let developer_printings = {
            let mut printings = new_host
                .combined
                .as_ref()
                .map(|previous| previous.developer_printings.clone())
                .unwrap_or_default();
            for card in [host_object, incoming] {
                if let (Some(id), Some(printing)) = (card.card_id(), &card.developer_printing) {
                    printings.insert(id, printing.clone());
                }
            }
            if on_top {
                new_host.developer_printing = incoming.developer_printing.clone();
            }
            printings
        };
        let augmented = new_host.is_augmented();
        let mut additional = new_host
            .combined
            .take()
            .map_or_else(Vec::new, |previous| previous.additional);
        if on_top {
            additional.insert(
                0,
                (
                    std::mem::replace(&mut new_host.origin, origin),
                    new_host.conjured,
                ),
            );
            new_host.conjured = incoming.conjured;
            new_host.transformed = incoming.transformed;
            new_host.prototype = incoming.prototype;
            new_host.face_down = incoming.face_down;
        } else {
            additional.push((origin, incoming.conjured));
        }
        new_host.combined = Some(Box::new(CombinedPermanent {
            additional,
            #[cfg(debug_assertions)]
            developer_printings,
            top_face: Box::new(top_face),
            definition,
            mutations,
            meld_face,
            augmented,
        }));
        let new_revision = self.next_revision(self.revision)?;
        let physical = incoming.card_id();
        self.current.remove(&spell);
        self.current.insert(host, new_host.clone());
        if let Some(card) = physical {
            self.by_card.insert(card, host);
        }
        self.revision = new_revision;
        Ok(new_host)
    }

    /// Combine an Augment card from its owner's hand onto a Host permanent on the battlefield.
    /// The host keeps its incarnation, controller, tap state, counters, and object-bound work;
    /// `definition` contains the complete combined permanent program.
    pub(crate) fn merge_augmented_card(
        &mut self,
        augment: ObjectId,
        host: ObjectId,
        definition: Program,
    ) -> Result<GameObject, ObjectIdentityError> {
        let incoming = self
            .get(augment)
            .ok_or(ObjectIdentityError::UnknownObject)?;
        let host_object = self.get(host).ok_or(ObjectIdentityError::UnknownObject)?;
        if incoming.zone != ObjectZone::Hand(incoming.owner)
            || host_object.zone != ObjectZone::Battlefield
            || host_object.is_augmented()
            || definition.permanent().is_none()
        {
            return Err(ObjectIdentityError::InvalidCombination);
        }
        let mut new_host = host_object.clone();
        let origin = incoming.origin().clone();
        let mutations = new_host.times_mutated();
        let meld_face = new_host.combined.as_ref().and_then(|v| v.meld_face);
        #[cfg(debug_assertions)]
        let developer_printings = {
            let mut printings = new_host
                .combined
                .as_ref()
                .map(|previous| previous.developer_printings.clone())
                .unwrap_or_default();
            for card in [host_object, incoming] {
                if let (Some(id), Some(printing)) = (card.card_id(), &card.developer_printing) {
                    printings.insert(id, printing.clone());
                }
            }
            printings
        };
        let mut additional = new_host
            .combined
            .take()
            .map_or_else(Vec::new, |previous| previous.additional);
        additional.push((origin, incoming.conjured));
        new_host.combined = Some(Box::new(CombinedPermanent {
            additional,
            #[cfg(debug_assertions)]
            developer_printings,
            top_face: Box::new(definition.clone()),
            definition,
            mutations,
            meld_face,
            augmented: true,
        }));
        let new_revision = self.next_revision(self.revision)?;
        let physical = incoming.card_id();
        self.current.remove(&augment);
        self.current.insert(host, new_host.clone());
        if let Some(card) = physical {
            self.by_card.insert(card, host);
        }
        self.revision = new_revision;
        Ok(new_host)
    }

    /// Combine two exiled physical meld cards owned by `owner` into a single
    /// battlefield permanent with their combined back face (CR 701.37a, 712.4).
    pub(crate) fn meld_exiled_pair(
        &mut self,
        first: ObjectId,
        second: ObjectId,
        owner: SeatId,
        controller: SeatId,
        definition: Program,
    ) -> Result<GameObject, ObjectIdentityError> {
        if first == second || definition.permanent().is_none() {
            return Err(ObjectIdentityError::InvalidCombination);
        }
        let first_obj = self.get(first).ok_or(ObjectIdentityError::UnknownObject)?;
        let second_obj = self.get(second).ok_or(ObjectIdentityError::UnknownObject)?;
        if first_obj.zone != ObjectZone::Exile
            || second_obj.zone != ObjectZone::Exile
            || first_obj.owner != owner
            || second_obj.owner != owner
        {
            return Err(ObjectIdentityError::InvalidCombination);
        }
        let (Some(first_card), Some(second_card)) = (first_obj.card_id(), second_obj.card_id())
        else {
            return Err(ObjectIdentityError::InvalidCombination);
        };
        let (id, next_identity) = self.allocate_identity()?;
        let revision = self.next_revision(self.revision)?;
        let melded = GameObject {
            #[cfg(debug_assertions)]
            developer_printing: first_obj.developer_printing.clone(),
            conjured: first_obj.conjured,
            combined: Some(Box::new(CombinedPermanent {
                additional: vec![(ObjectOrigin::Card(second_card), second_obj.conjured)],
                #[cfg(debug_assertions)]
                developer_printings: second_obj
                    .developer_printing
                    .clone()
                    .map(|printing| (second_card, printing))
                    .into_iter()
                    .collect(),
                top_face: Box::new(definition.clone()),
                definition,
                mutations: 0,
                meld_face: Some([first_card, second_card]),
                augmented: false,
            })),
            other_arrivals: None,
            id,
            origin: ObjectOrigin::Card(first_card),
            owner,
            zone: ObjectZone::Battlefield,
            controller: Some(controller),
            default_controller: Some(controller),
            tapped: Some(false),
            corpse_return: false,
            unearthed: false,
            adventure: false,
            prototype: false,
            split_half: None,
            last_transformed_at: None,
            transformed: false,
            face_down: None,
            control_history: Some(ControlHistory::new(revision)),
        };
        self.current.remove(&first);
        self.current.remove(&second);
        self.current.insert(id, melded.clone());
        self.by_card.insert(first_card, id);
        self.by_card.insert(second_card, id);
        self.next_identity = next_identity;
        self.revision = revision;
        Ok(melded)
    }

    /// Materialize each underlying component when the single permanent leaves. All
    /// resulting cards and tokens receive new identities and revert to their own faces.
    /// When `commander_split` is `Some(commanders)`, CR 903.9c routes commander components
    /// to `ObjectDestination::Command` while non-commander components go to `destination`.
    pub(super) fn separate_components(
        &mut self,
        before: &GameObject,
        top_after: &GameObject,
        destination: ObjectDestination,
        commander_split: Option<&BTreeSet<CardId>>,
    ) -> Result<Vec<ObjectId>, ObjectIdentityError> {
        let Some(combined) = &before.combined else {
            return Ok(Vec::new());
        };
        let mut arrivals = vec![top_after.id];
        for (origin, conjured) in &combined.additional {
            let (id, next_identity) = self.allocate_identity()?;
            let revision = self.next_revision(self.revision)?;
            let comp_dest = if let Some(commanders) = commander_split
                && matches!(origin, ObjectOrigin::Card(c) if commanders.contains(c))
            {
                ObjectDestination::Command
            } else {
                destination
            };
            let (comp_zone, comp_controller) = comp_dest.placement(before.owner);
            let mut component = top_after.clone();
            component.id = id;
            component.origin = origin.clone();
            component.conjured = *conjured;
            component.zone = comp_zone;
            component.controller = comp_controller;
            component.default_controller = comp_controller;
            component.tapped = (comp_zone == ObjectZone::Battlefield).then_some(false);
            component.control_history =
                (comp_zone == ObjectZone::Battlefield).then(|| ControlHistory::new(revision));
            #[cfg(debug_assertions)]
            {
                component.developer_printing = component
                    .card_id()
                    .and_then(|id| combined.developer_printings.get(&id).cloned());
            }
            if let Some(card) = component.card_id() {
                self.by_card.insert(card, id);
                self.insert_ordered_zone(id, before.owner, comp_dest);
            }
            self.current.insert(id, component);
            arrivals.push(id);
            self.next_identity = next_identity;
            self.revision = revision;
        }
        Ok(arrivals.into_iter().skip(1).collect())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn card(n: u64, owner: SeatId, place: ObjectDestination, cards: &mut GameObjects) -> ObjectId {
        let seeded = cards
            .seed_card(cards.revision(), CardId(n), owner, place)
            .unwrap();
        let id = seeded.after.id();
        *cards = seeded.next;
        id
    }
    fn creature() -> Program {
        Program::creature(None, 3.into(), 3.into(), BTreeSet::new())
    }
    #[test]
    fn conjured_provenance_follows_each_component_across_merges_and_moves() {
        let owner = SeatId(1);
        for on_top in [false, true] {
            let mut cards = GameObjects::new(0);
            let host = card(
                1,
                owner,
                ObjectDestination::Battlefield { controller: owner },
                &mut cards,
            );
            let change = cards
                .conjure_card(
                    CardId(2),
                    owner,
                    ObjectDestination::Stack { controller: owner },
                )
                .unwrap();
            let spell = change.after.id();
            cards = change.next;
            let merged = cards
                .merge_mutating_spell(spell, host, on_top, creature(), creature())
                .unwrap();
            assert_eq!(merged.was_conjured(), on_top);
            let moved = cards
                .apply_zone_move(cards.revision(), host, ObjectDestination::Hand)
                .unwrap()
                .require_moved()
                .unwrap()
                .next;
            for id in [CardId(1), CardId(2)] {
                let face = moved.get(moved.current_identity(id).unwrap()).unwrap();
                assert_eq!(face.was_conjured(), id == CardId(2));
            }
        }
    }
    #[test]
    fn mutate_keeps_the_host_for_multiple_merges_and_each_component_leaves_once() {
        let a = SeatId(1);
        let mut cards = GameObjects::new(0);
        let host = card(
            1,
            a,
            ObjectDestination::Battlefield { controller: a },
            &mut cards,
        );
        let original_epoch = cards.get(host).unwrap().control_epoch();
        let under = card(2, a, ObjectDestination::Stack { controller: a }, &mut cards);
        let above = card(3, a, ObjectDestination::Stack { controller: a }, &mut cards);
        let mutating = cards
            .merge_mutating_spell(under, host, false, creature(), creature())
            .unwrap();
        assert_eq!(mutating.id(), host);
        let combined = cards
            .merge_mutating_spell(above, host, true, creature(), creature())
            .unwrap();
        assert_eq!(combined.id(), host);
        assert_eq!(combined.times_mutated(), 2);
        assert_eq!(combined.control_epoch(), original_epoch);
        assert_eq!(cards.iter().count(), 1);
        let order: Vec<_> = combined
            .component_origins()
            .map(|origin| match origin {
                ObjectOrigin::Card(card) => card.0,
                _ => panic!("expected a physical card"),
            })
            .collect();
        assert_eq!(order, vec![3, 1, 2]);
        for n in [1, 2, 3] {
            assert_eq!(cards.current_identity(CardId(n)), Some(host));
        }
        let exited = cards
            .apply_zone_move(cards.revision(), host, ObjectDestination::Hand)
            .unwrap()
            .require_moved()
            .unwrap()
            .next;
        let ids: BTreeSet<_> = (1..=3)
            .map(|n| exited.current_identity(CardId(n)).unwrap())
            .collect();
        assert_eq!(ids.len(), 3);
        assert!(!ids.contains(&host));
        assert!(exited.iter().all(|c| c.zone() == ObjectZone::Hand(a)
            && c.times_mutated() == 0
            && c.component_origins().count() == 1));
    }
}
