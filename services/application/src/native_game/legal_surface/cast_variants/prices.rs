//! Continuations for cast prices. Only the cursor crosses the wire. Both the
//! first page and later pages run the same complete native announcement.
use super::*;
use crate::player_wire::PlayerCastCostOption;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub(crate) type Registry = BTreeMap<PlayerHandle, Arc<Query>>;
const STEPS: usize = 128;
const MAX_UNPLAYABLE_TRIALS: usize = 2048;
const ROWS: usize = 64;
const BYTES: usize = crate::player_wire::MAX_PLAYER_WIRE_BYTES / 4;

/// A proposal bound only. The complete command, including the chosen sources,
/// is validated for every amount and can still require a different payment.
pub(super) fn available_mana(snapshot: &PlayerSnapshot, sources: &[ManaSourceInfo]) -> u32 {
    let mut best = BTreeMap::<_, u32>::new();
    for source in sources {
        let amount = best.entry(&source.source).or_default();
        *amount = (*amount).max(source.total_amount());
    }
    current_mana_pool(snapshot)
        .into_values()
        .chain(best.into_values())
        .fold(0, u32::saturating_add)
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Position {
    family: usize,
    values: Vec<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Page {
    pub(crate) options: Vec<PlayerCastCostOption>,
    pub(crate) cursor: Option<Position>,
}

pub(crate) struct Resolved {
    pub(crate) page: Page,
    queries: Vec<Arc<target_search::TargetQuery>>,
}

impl Resolved {
    pub(crate) fn targets(&self, id: u32) -> Option<&target_search::TargetQuery> {
        if !self.page.options.iter().any(|o| o.target_query == Some(id)) {
            return None;
        }
        self.queries.get(id as usize).map(Arc::as_ref)
    }
}

pub(crate) fn resolve(
    surface: &LegalActionSurface,
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    source: &PlayerHandle,
    cursor: Option<&Position>,
) -> Result<Option<Resolved>, NativeBridgeError> {
    let Some(query) = surface.price_queries.get(source) else {
        return Ok(None);
    };
    if !snapshot
        .cast_offers
        .iter()
        .flatten()
        .any(|o| &o.source == source && o.has_more_prices)
    {
        return Ok(None);
    }
    let mut staged = scope.staged_probe();
    staged
        .target_queries
        .get_mut()
        .expect("local registry")
        .clone_from(&surface.target_queries);
    let Some(page) = query.page(&staged, snapshot, source, cursor)? else {
        return Ok(None);
    };
    Ok(Some(Resolved {
        page,
        queries: staged.target_queries.into_inner().expect("local registry"),
    }))
}

pub(crate) struct Query {
    families: Vec<(Family, Vec<u32>)>,
    zone: PlayerZoneKind,
    sources: Vec<ManaSourceInfo>,
    targets: Vec<PlayerTarget>,
}

#[derive(Default)]
pub(super) struct Search {
    trials: usize,
    deferred: Vec<(Family, Vec<u32>)>,
    registered: bool,
}

impl Search {
    pub(super) fn pending(&self) -> bool {
        self.registered || !self.deferred.is_empty()
    }
}

pub(super) enum Family {
    Modifiers {
        base: ParsedManaCost,
        x: Option<u32>,
        title: String,
        additional: Vec<PlayerAdditionalCost>,
        life: Arc<Vec<(PlayerHandle, u8, ManaColor)>>,
        counters: Arc<Vec<PlayerHandle>>,
        available: u32,
    },
    Side {
        label: String,
        cost: ParsedManaCost,
        face: Option<PlayerCastFace>,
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
        source: PlayerHandle,
        per_counter: u32,
        maximum: u32,
    },
    Quoted(Vec<PlayerCastCostOption>),
}

impl Family {
    fn start(&self) -> Option<Vec<u32>> {
        match self {
            Self::Modifiers { life, counters, .. } => {
                let mut values = vec![0; life.len() + counters.len()];
                // The all-zero branch is the unmodified quote.
                self.advance(&mut values).then_some(values)
            }
            Self::Side { .. } | Self::Quoted(_) => Some(vec![0]),
            Self::Multikicker {
                minimum, maximum, ..
            } => (*minimum > 0 && minimum <= maximum).then_some(vec![*minimum]),
            Self::RemoveCounters { maximum, .. } => (*maximum > 0).then_some(vec![1]),
        }
    }

    fn contains(&self, values: &[u32]) -> bool {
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

    // One mixed-radix path. No counter distribution or life-source subset is
    // materialized until its turn. Carrying resets only the lower coordinates.
    fn advance(&self, values: &mut [u32]) -> bool {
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

    fn apply(&self, variants: &mut Variants<'_, '_>, values: &[u32]) {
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
                let mut intent = PlayerCastIntent::default();
                let mut names = Vec::new();
                if !title.is_empty() {
                    names.push(title.clone());
                }
                for (i, (source, amount, color)) in life.iter().enumerate() {
                    if values[i] == 0 {
                        continue;
                    }
                    if let Some(pip) = cost.colored.get_mut(color) {
                        *pip = pip.saturating_sub(1);
                    }
                    if intent.life_source.is_none() {
                        intent.life_source = Some(source.clone());
                    } else {
                        intent.extra_life_sources.push(source.clone());
                    }
                    let mut name = format!("Pay {amount} life");
                    if life.len() > 1 {
                        name.push_str(&format!(
                            " ({} {})",
                            object_display_name(variants.snapshot, source),
                            i + 1
                        ));
                    }
                    names.push(name);
                }
                for (i, source) in counters.iter().enumerate() {
                    let amount = values[life.len() + i];
                    if amount == 0 {
                        continue;
                    }
                    cost = cost.with_extra_generic(amount);
                    if intent.counter_source.is_none() {
                        intent.counter_source = Some(source.clone());
                        intent.counter_mana = Some(amount);
                    } else {
                        intent.extra_counter_payments.push((source.clone(), amount));
                    }
                    let mut name =
                        format!("Add {amount} counter{}", if amount == 1 { "" } else { "s" });
                    if counters.len() > 1 {
                        name.push_str(&format!(
                            " ({} {})",
                            object_display_name(variants.snapshot, source),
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
                    vec![],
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
                    vec![],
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
                // Printed multikickers have a concrete ManaCost. Scale it
                // directly instead of rebuilding a price n times on resume.
                let mut extra = step.clone();
                extra.generic = extra.generic.saturating_mul(n);
                extra.snow = extra.snow.saturating_mul(n);
                for amount in extra.colored.values_mut() {
                    *amount = amount.saturating_mul(n);
                }
                let cost = base.with_extra_cost(&extra);
                let times =
                    RulesCount::try_from(n.to_string()).expect("positive multikicker count");
                variants.quote(
                    format!("Kicked ×{n}"),
                    &cost,
                    *x,
                    None,
                    &[PlayerAdditionalCost {
                        index: *index,
                        times,
                    }],
                    vec![],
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
                let name = object_display_name(variants.snapshot, source);
                variants.add(
                    &format!("Remove {n} counters from {name}"),
                    &cost,
                    None,
                    false,
                    false,
                    vec![PlayerCastResource::RemoveCounterForReduction {
                        source: source.clone(),
                        count: n,
                    }],
                );
            }
        }
    }
}

fn price_bytes(option: &PlayerCastCostOption) -> usize {
    serde_json::to_vec(option).map_or(BYTES, |bytes| bytes.len())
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
    pub(super) fn family(&mut self, family: Family) {
        let Some(mut values) = family.start() else {
            return;
        };
        loop {
            if self.scope.checked_probe().is_err() {
                return;
            }
            // Without a witness the next batch is still needed to establish
            // playability. A run of rejected prices is never the verdict, but
            // fail closed with `TargetCapacity` once an unplayable search exceeds
            // the synchronous host budget so huge/infinite mana cannot stall.
            if self.first.is_none() && self.search.trials >= MAX_UNPLAYABLE_TRIALS {
                if let Some(error) = &self.scope.probe_error {
                    error.get_or_init(|| NativeBridgeError::TargetCapacity);
                }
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

    pub(super) fn register_prices(&mut self) {
        if self.first.is_none() {
            return;
        }
        let mut bytes = 0usize;
        let split = self
            .options
            .iter()
            .take(ROWS)
            .take_while(|row| {
                let size = price_bytes(row);
                if bytes != 0 && bytes.saturating_add(size) > BYTES {
                    return false;
                }
                bytes += size;
                true
            })
            .count();
        if split < self.options.len() {
            self.search
                .deferred
                .insert(0, (Family::Quoted(self.options.split_off(split)), vec![0]));
        }
        if self.search.deferred.is_empty() {
            return;
        }
        let query = Query {
            families: std::mem::take(&mut self.search.deferred),
            zone: self.zone,
            targets: self.targets.to_vec(),
            sources: self.mana_sources.to_vec(),
        };
        self.scope
            .price_queries
            .lock()
            .expect("local price registry")
            .insert(self.object.handle.clone(), Arc::new(query));
        self.search.registered = true;
    }
}

impl Query {
    fn start(&self, family: usize) -> Option<Position> {
        Some(Position {
            family,
            values: self.families.get(family)?.1.clone(),
        })
    }

    pub(crate) fn page(
        &self,
        scope: &NativeScope<'_>,
        snapshot: &PlayerSnapshot,
        source: &PlayerHandle,
        cursor: Option<&Position>,
    ) -> Result<Option<Page>, NativeBridgeError> {
        let Some(object) = snapshot
            .visible_objects
            .iter()
            .find(|o| &o.handle == source)
        else {
            return Ok(None);
        };
        let Some(mut position) = cursor.cloned().or_else(|| self.start(0)) else {
            return Ok(None);
        };
        let mut variants = Variants {
            scope,
            snapshot,
            object,
            zone: self.zone,
            mana_sources: &self.sources,
            targets: &self.targets,
            first: None,
            options: vec![],
            search: Search::default(),
        };
        let mut bytes = 0usize;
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
            scope.checked_probe()?;
            if variants.options.len() > before {
                let mut added_bytes = 0usize;
                for (offset, row) in variants.options[before..].iter_mut().enumerate() {
                    row.id = price_id(position.family, &position.values, offset);
                    added_bytes = added_bytes.saturating_add(price_bytes(row));
                }
                if bytes > 0
                    && (bytes.saturating_add(added_bytes) > BYTES || variants.options.len() > ROWS)
                {
                    variants.options.truncate(before);
                    break;
                }
                bytes = bytes.saturating_add(added_bytes);
            }
            if !family.advance(&mut position.values) {
                let Some(next) = self.start(position.family + 1) else {
                    return Ok(Some(Page {
                        options: variants.options,
                        cursor: None,
                    }));
                };
                position = next;
            }
            if variants.options.len() >= ROWS {
                break;
            }
        }
        Ok(Some(Page {
            options: variants.options,
            cursor: Some(position),
        }))
    }
}
