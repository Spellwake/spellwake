//! Engine-owned resumable cast price paging (`NativePriceQuery`).
use super::{DecisionSession, cast_variants::Variants, target_search::NativeTargetQuery, types::*};
use crate::{
    mana::{CastResource, ManaType},
    object_identity::{ObjectId, ObjectZone},
    targets::TargetRef,
};
use std::{collections::BTreeMap, sync::Arc};

const STEPS: usize = 128;
const MAX_UNPLAYABLE_TRIALS: usize = 2048;
const ROWS: usize = 64;
const MAX_PAGE_WEIGHT: usize = 65_536;

pub(crate) fn available_mana(pool: &BTreeMap<ManaType, u32>, sources: &[ManaSourceInfo]) -> u32 {
    let mut best = BTreeMap::<ObjectId, u32>::new();
    for source in sources {
        let amount = best.entry(source.source).or_default();
        *amount = (*amount).max(source.total_amount());
    }
    pool.values()
        .copied()
        .chain(best.into_values())
        .fold(0, u32::saturating_add)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PricePosition {
    pub family: usize,
    pub values: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct PricePage {
    pub options: Vec<CastCostOption>,
    pub cursor: Option<PricePosition>,
}

pub struct ResolvedPricePage {
    pub page: PricePage,
    pub target_queries: Vec<Arc<NativeTargetQuery>>,
}

impl ResolvedPricePage {
    #[must_use]
    pub fn targets(&self, id: u32) -> Option<&NativeTargetQuery> {
        if !self.page.options.iter().any(|o| o.target_query == Some(id)) {
            return None;
        }
        self.target_queries.get(id as usize).map(Arc::as_ref)
    }
}

pub struct NativePriceQuery {
    pub(crate) families: Vec<(PriceFamily, Vec<u32>)>,
    pub(crate) zone: ObjectZone,
    pub(crate) sources: Vec<ManaSourceInfo>,
    pub(crate) targets: Vec<TargetRef>,
}

#[derive(Default)]
pub(crate) struct PriceSearch {
    pub(crate) trials: usize,
    pub(crate) deferred: Vec<(PriceFamily, Vec<u32>)>,
    pub(crate) registered: bool,
}

impl PriceSearch {
    pub(crate) fn pending(&self) -> bool {
        self.registered || !self.deferred.is_empty()
    }
}

pub(crate) enum PriceFamily {
    Modifiers {
        base: ParsedManaCost,
        x: Option<u32>,
        title: String,
        additional: Vec<AdditionalCostChoice>,
        life: Arc<Vec<(ObjectId, u8, ManaType)>>,
        counters: Arc<Vec<ObjectId>>,
        available: u32,
    },
    Side {
        label: String,
        cost: ParsedManaCost,
        face: Option<CastFace>,
        adventure: bool,
        maximum: u32,
    },
    Multikicker {
        base: ParsedManaCost,
        step: ParsedManaCost,
        index: u16,
        x: Option<u32>,
        minimum: u32,
        maximum: u32,
    },
    RemoveCounters {
        base: ParsedManaCost,
        source: ObjectId,
        per_counter: u32,
        maximum: u32,
    },
    Quoted(Vec<CastCostOption>),
}

impl PriceFamily {
    pub(crate) fn start(&self) -> Option<Vec<u32>> {
        match self {
            Self::Modifiers { life, counters, .. } => {
                let mut values = vec![0; life.len() + counters.len()];
                self.advance(&mut values).then_some(values)
            }
            Self::Side { .. } | Self::Quoted(_) => Some(vec![0]),
            Self::Multikicker {
                minimum, maximum, ..
            } => (*minimum > 0 && minimum <= maximum).then_some(vec![*minimum]),
            Self::RemoveCounters { maximum, .. } => (*maximum > 0).then_some(vec![1]),
        }
    }

    pub(crate) fn contains(&self, values: &[u32]) -> bool {
        match self {
            Self::Modifiers {
                life,
                counters,
                available,
                ..
            } => {
                values.len() == life.len() + counters.len()
                    && values[..life.len()].iter().all(|&v| v <= 1)
                    && values[life.len()..]
                        .iter()
                        .map(|&v| u64::from(v))
                        .sum::<u64>()
                        <= u64::from(*available)
                    && values.iter().any(|&v| v > 0)
            }
            Self::Side { maximum, .. } => matches!(values, [n] if n <= maximum),
            Self::Multikicker {
                minimum, maximum, ..
            } => matches!(values, [n] if *n > 0 && n >= minimum && n <= maximum),
            Self::RemoveCounters { maximum, .. } => {
                matches!(values, [n] if *n > 0 && n <= maximum)
            }
            Self::Quoted(rows) => matches!(values, [n] if (*n as usize) < rows.len()),
        }
    }

    pub(crate) fn advance(&self, values: &mut [u32]) -> bool {
        if let Self::Modifiers {
            life, available, ..
        } = self
        {
            let mut spent = values[life.len()..].iter().copied().sum::<u32>();
            for (i, n) in values.iter_mut().enumerate() {
                if (i < life.len() && *n == 0) || (i >= life.len() && spent < *available) {
                    *n += 1;
                    return true;
                }
                if i >= life.len() {
                    spent -= *n;
                }
                *n = 0;
            }
            return false;
        }
        let Some(next) = values[0].checked_add(1) else {
            return false;
        };
        values[0] = next;
        self.contains(values)
    }

    pub(crate) fn apply(&self, variants: &mut Variants<'_, '_>, values: &[u32]) {
        let n = values[0];
        match self {
            Self::Quoted(rows) => variants.options.push(rows[n as usize].clone()),
            Self::Modifiers {
                base,
                x,
                title,
                additional,
                life,
                counters,
                ..
            } => {
                let mut cost = base.clone();
                let mut intent = CastIntent::default();
                let mut names = Vec::new();
                if !title.is_empty() {
                    names.push(title.clone());
                }
                for (i, &(source, amount, color)) in life.iter().enumerate() {
                    if values[i] == 0 {
                        continue;
                    }
                    if let Some(pip) = cost.colored.get_mut(&color) {
                        *pip = pip.saturating_sub(1);
                    }
                    if intent.life_source.is_none() {
                        intent.life_source = Some(source);
                    } else {
                        intent.extra_life_sources.push(source);
                    }
                    let mut name = format!("Pay {amount} life");
                    if life.len() > 1 {
                        name.push_str(&format!(
                            " ({} {})",
                            variants.session.object_name(source),
                            i + 1
                        ));
                    }
                    names.push(name);
                }
                for (i, &source) in counters.iter().enumerate() {
                    let amount = values[life.len() + i];
                    if amount == 0 {
                        continue;
                    }
                    cost = cost.with_extra_generic(amount);
                    if intent.counter_source.is_none() {
                        intent.counter_source = Some(source);
                        intent.counter_mana = Some(amount);
                    } else {
                        intent.extra_counter_payments.push((source, amount));
                    }
                    let mut name =
                        format!("Add {amount} counter{}", if amount == 1 { "" } else { "s" });
                    if counters.len() > 1 {
                        name.push_str(&format!(
                            " ({} {})",
                            variants.session.object_name(source),
                            i + 1
                        ));
                    }
                    names.push(name);
                }
                variants.quote(
                    names.join(" · "),
                    &cost,
                    *x,
                    Some(intent),
                    additional,
                    Vec::new(),
                );
            }
            Self::Side {
                label,
                cost,
                face,
                adventure,
                ..
            } => {
                variants.add_priced(
                    &format!("{label} · X = {n}"),
                    &cost.with_x(n),
                    *face,
                    *adventure,
                    false,
                    Vec::new(),
                    Some(n),
                );
            }
            Self::Multikicker {
                base,
                step,
                index,
                x,
                ..
            } => {
                let mut extra = step.clone();
                extra.generic = extra.generic.saturating_mul(n);
                extra.snow = extra.snow.saturating_mul(n);
                for amount in extra.colored.values_mut() {
                    *amount = amount.saturating_mul(n);
                }
                let cost = base.with_extra_cost(&extra);
                variants.quote(
                    format!("Kicked ×{n}"),
                    &cost,
                    *x,
                    None,
                    &[AdditionalCostChoice {
                        index: *index,
                        times: n,
                    }],
                    Vec::new(),
                );
            }
            Self::RemoveCounters {
                base,
                source,
                per_counter,
                ..
            } => {
                let mut cost = base.clone();
                cost.generic = base.generic.saturating_sub(n.saturating_mul(*per_counter));
                let name = variants.session.object_name(*source);
                variants.add(
                    &format!("Remove {n} counters from {name}"),
                    &cost,
                    None,
                    false,
                    false,
                    vec![NativeCastResource::Resource(
                        CastResource::RemoveCounterForReduction {
                            permanent: *source,
                            count: n,
                        },
                    )],
                );
            }
        }
    }
}

fn option_weight(option: &CastCostOption) -> usize {
    let base = 192 + option.id.len() + option.label.len() + option.cost.len();
    let targets = option.targets.as_ref().map_or(0, |t| t.len() * 48);
    let slots = option.slots.as_ref().map_or(0, |ss| {
        ss.iter()
            .map(|s| {
                64 + s.targets.len() * 48
                    + s.tuples.len() * 96
                    + s.second_target_masks
                        .iter()
                        .map(|m| m.len() * 12)
                        .sum::<usize>()
                    + s.third_target_masks.len() * 12
            })
            .sum::<usize>()
    });
    let plans: usize = option
        .target_plans
        .iter()
        .map(|row| row.iter().map(|g| g.len() * 48 + 8).sum::<usize>())
        .sum();
    let taps = option.taps.len() * 80;
    let cands = option.candidates.len() * 48;
    let res = option.resources.len() * 64;
    base + targets + slots + plans + taps + cands + res
}

fn price_id(family: usize, values: &[u32], offset: usize) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    let mut id = Sha256::new();
    id.update((family as u64).to_le_bytes());
    for &digit in values {
        id.update(digit.to_le_bytes());
    }
    id.update((offset as u64).to_le_bytes());
    let mut out = String::with_capacity(6 + 64);
    out.push_str("price-");
    for byte in id.finalize() {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

impl Variants<'_, '_> {
    pub(crate) fn family(&mut self, family: PriceFamily) {
        let Some(mut values) = family.start() else {
            return;
        };
        loop {
            if self.session.check_error().is_err() {
                return;
            }
            if self.first.is_none() && self.search.trials >= MAX_UNPLAYABLE_TRIALS {
                self.session.record_capacity_exceeded();
                return;
            }
            if self.first.is_some() && (self.search.trials >= STEPS || self.options.len() >= ROWS) {
                self.search.deferred.push((family, values));
                return;
            }
            self.search.trials += 1;
            family.apply(self, &values);
            if !family.advance(&mut values) {
                return;
            }
        }
    }

    pub(crate) fn register_prices(&mut self) {
        if self.first.is_none() {
            return;
        }
        let mut weight = 0usize;
        let split = self
            .options
            .iter()
            .take(ROWS)
            .take_while(|row| {
                let size = option_weight(row);
                if weight != 0 && weight.saturating_add(size) > MAX_PAGE_WEIGHT {
                    return false;
                }
                weight += size;
                true
            })
            .count();
        if split < self.options.len() {
            self.search.deferred.insert(
                0,
                (PriceFamily::Quoted(self.options.split_off(split)), vec![0]),
            );
        }
        if self.search.deferred.is_empty() {
            return;
        }
        let query = NativePriceQuery {
            families: std::mem::take(&mut self.search.deferred),
            zone: self.zone,
            targets: self.targets.to_vec(),
            sources: self.mana_sources.to_vec(),
        };
        self.session.register_price_query(self.source, query);
        self.search.registered = true;
    }
}

impl NativePriceQuery {
    fn start(&self, family: usize) -> Option<PricePosition> {
        Some(PricePosition {
            family,
            values: self.families.get(family)?.1.clone(),
        })
    }

    pub fn page(
        &self,
        session: &DecisionSession<'_>,
        source: ObjectId,
        existing_target_queries: &[Arc<NativeTargetQuery>],
        cursor: Option<&PricePosition>,
    ) -> Result<Option<ResolvedPricePage>, DecisionSessionError> {
        let paged_session = DecisionSession::new(session.state, session.actor)
            .with_visible_objects(session.visible_object_ids())
            .with_display_metadata(
                session.display_names.clone(),
                session.rules_texts.clone(),
                session.split_names.clone(),
            )
            .with_target_queries(existing_target_queries.to_vec());

        let Some(mut position) = cursor.cloned().or_else(|| self.start(0)) else {
            return Ok(None);
        };
        let mut variants = Variants {
            session: &paged_session,
            source,
            zone: self.zone,
            mana_sources: &self.sources,
            targets: &self.targets,
            first: None,
            options: Vec::new(),
            search: PriceSearch::default(),
        };
        let mut weight = 0usize;
        for _ in 0..STEPS {
            let Some((family, start)) = self.families.get(position.family) else {
                return Ok(None);
            };
            if !family.contains(&position.values)
                || position.values.iter().rev().cmp(start.iter().rev()).is_lt()
            {
                return Ok(None);
            }
            let before = variants.options.len();
            family.apply(&mut variants, &position.values);
            paged_session.check_error()?;
            if variants.options.len() > before {
                let mut added_weight = 0usize;
                for (offset, row) in variants.options[before..].iter_mut().enumerate() {
                    row.id = price_id(position.family, &position.values, offset);
                    added_weight = added_weight.saturating_add(option_weight(row));
                }
                if weight > 0
                    && (weight.saturating_add(added_weight) > MAX_PAGE_WEIGHT
                        || variants.options.len() > ROWS)
                {
                    variants.options.truncate(before);
                    break;
                }
                weight = weight.saturating_add(added_weight);
            }
            if !family.advance(&mut position.values) {
                let Some(next) = self.start(position.family + 1) else {
                    return Ok(Some(ResolvedPricePage {
                        page: PricePage {
                            options: variants.options,
                            cursor: None,
                        },
                        target_queries: paged_session.take_target_queries(),
                    }));
                };
                position = next;
            }
            if variants.options.len() >= ROWS || weight >= MAX_PAGE_WEIGHT {
                break;
            }
        }
        Ok(Some(ResolvedPricePage {
            page: PricePage {
                options: variants.options,
                cursor: Some(position),
            },
            target_queries: paged_session.take_target_queries(),
        }))
    }
}
