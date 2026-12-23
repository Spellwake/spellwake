use std::collections::BTreeMap;

/// Minimum picks satisfying every applicable target requirement across independent
/// groups, with the number of available positions in each group. The caller
/// supplies the engine's legal domains and fills any remaining mandatory positions.
/// Each step covers a previously uncovered requirement, so no object is reused.
/// The search retains one path and the domain memberships, never a power set.
pub fn required_target_witness<'a, T: Ord + Clone + 'a>(
    groups: impl IntoIterator<Item = (&'a [T], usize)>,
    requirements: &'a [Vec<T>],
) -> Option<Vec<Vec<T>>> {
    let groups: Vec<_> = groups.into_iter().collect();
    let mut result = vec![vec![]; groups.len()];
    if requirements.is_empty() {
        return Some(result);
    }
    let mut indices = BTreeMap::new();
    let mut targets = Vec::new();
    let mut covers: Vec<Vec<usize>> = Vec::new();
    let mut rows = Vec::new();
    for (index, row) in requirements.iter().enumerate() {
        let mut choices = Vec::new();
        for target in row {
            let id = *indices.entry(target).or_insert_with(|| {
                targets.push(target);
                covers.push(Vec::new());
                targets.len() - 1
            });
            if covers[id].last() != Some(&index) {
                covers[id].push(index);
                choices.push(id);
            }
        }
        rows.push(choices);
    }
    // Equal domains share capacity. Permuting their positions cannot unlock a
    // requirement, and expanding them would duplicate every search branch.
    let mut domains = BTreeMap::new();
    let mut free = Vec::<usize>::new();
    let mut group_ids = Vec::new();
    let mut owners = vec![Vec::new(); targets.len()];
    for &(candidates, count) in &groups {
        let group = *domains.entry(candidates).or_insert_with(|| {
            let group = free.len();
            free.push(0);
            for target in candidates {
                if let Some(&id) = indices.get(target)
                    && owners[id].last() != Some(&group)
                {
                    owners[id].push(group);
                }
            }
            group
        });
        group_ids.push(group);
        free[group] = free[group].saturating_add(count).min(rows.len());
    }
    for row in &mut rows {
        row.retain(|&id| !owners[id].is_empty());
        if row.is_empty() {
            return None;
        }
        row.sort_by_key(|&id| std::cmp::Reverse(covers[id].len()));
    }
    let mut order: Vec<_> = (0..rows.len()).collect();
    order.sort_by_key(|&r| rows[r].len());
    let widest = covers.iter().map(Vec::len).max()?;
    let capacity = free.iter().sum::<usize>().min(rows.len());
    let mut covered = vec![0usize; rows.len()];
    let mut remaining = rows.len();
    let mut path = Vec::<(usize, usize)>::new();
    let alternatives = |r: usize| {
        rows[r]
            .iter()
            .flat_map(|&id| owners[id].iter().map(move |&g| (id, g)))
    };
    for limit in rows.len().div_ceil(widest)..=capacity {
        let mut stack = vec![alternatives(order[0])];
        while let Some(choices) = stack.last_mut() {
            let Some((id, group)) = choices.find(|&(_, g)| free[g] > 0) else {
                stack.pop();
                if let Some((id, group)) = path.pop() {
                    free[group] += 1;
                    for &row in &covers[id] {
                        covered[row] -= 1;
                        remaining += usize::from(covered[row] == 0);
                    }
                }
                continue;
            };
            let gain = covers[id].iter().filter(|&&row| covered[row] == 0).count();
            if (remaining - gain).div_ceil(widest) >= limit - path.len() {
                continue;
            }
            free[group] -= 1;
            path.push((id, group));
            for &row in &covers[id] {
                covered[row] += 1;
            }
            remaining -= gain;
            if let Some(&row) = order.iter().find(|&&row| covered[row] == 0) {
                stack.push(alternatives(row));
                continue;
            }
            for (id, group) in path {
                let index = group_ids
                    .iter()
                    .enumerate()
                    .position(|(i, &g)| group == g && result[i].len() < groups[i].1)?;
                result[index].push(targets[id].clone());
            }
            return Some(result);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mandatory_targets_are_independent_of_integer_width_and_order() {
        let mut targets = (0..=80).collect::<Vec<_>>();
        let rules = (10..=80).map(|t| vec![t]).collect::<Vec<_>>();
        for _ in 0..2 {
            let offer = |count| required_target_witness([(targets.as_slice(), count)], &rules);
            assert_eq!(offer(71), Some(vec![(10..=80).collect()]));
            assert!(offer(70).is_none());
            targets.reverse();
        }
    }

    #[test]
    fn overlapping_requirements_use_the_minimum_available_groups() {
        let rows = vec![vec![1, 2], vec![2, 3], vec![3, 4]];
        let all = [1, 2, 3, 4];
        let narrow = [2];
        let choices = [(all.as_slice(), 1), (narrow.as_slice(), 1)];
        let picks = required_target_witness(choices, &rows).unwrap();
        assert_eq!(picks[1], [2]);
        assert_eq!(picks[0], [3]);
        assert!(required_target_witness([(all.as_slice(), 1)], &rows).is_none());
        assert_eq!(
            required_target_witness([(all.as_slice(), 3)], &rows[..2]),
            Some(vec![vec![2]])
        );
    }
}
