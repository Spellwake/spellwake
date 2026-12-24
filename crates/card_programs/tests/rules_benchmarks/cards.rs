use super::*;

pub(super) fn ri_i64(r: &RulesInteger) -> i64 {
    String::from(r.clone()).parse::<i64>().unwrap_or(0)
}

pub(super) fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

pub(super) fn benchmarks_root() -> PathBuf {
    repo_root().join("tests/domains/rules-engine/benchmarks")
}

pub(super) fn benchmark_vocab() -> Arc<CreatureTypeVocabulary> {
    static VOCAB: OnceLock<Arc<CreatureTypeVocabulary>> = OnceLock::new();
    VOCAB
        .get_or_init(|| {
            let path = benchmarks_root().join("reported-cards/creature-vocabulary-20261106.json");
            let base = test_vocabulary::load_vocabulary(&path)
                .expect("pinned benchmark creature vocabulary");
            Arc::new(vocabulary_with_extra_subtypes(&base))
        })
        .clone()
}

pub(super) fn oracle_faces_catalog() -> &'static BTreeMap<String, CustomCardCompileInput> {
    static CATALOG: OnceLock<BTreeMap<String, CustomCardCompileInput>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let path = benchmarks_root().join("benchmark-oracle-faces.json");
        let raw = std::fs::read_to_string(&path).expect("read benchmark-oracle-faces.json");
        serde_json::from_str(&raw).expect("parse benchmark-oracle-faces.json")
    })
}

pub(super) fn compiled_program_cache() -> &'static Mutex<BTreeMap<String, Result<Program, String>>>
{
    static CACHE: OnceLock<Mutex<BTreeMap<String, Result<Program, String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

pub(super) fn sanitize_token_type_line(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("Token ") {
        rest.to_owned()
    } else if let Some(rest) = trimmed.strip_prefix("Legendary Token ") {
        format!("Legendary {rest}")
    } else {
        trimmed.to_owned()
    }
}

pub(super) fn fnv1a64_bytes(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in data {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub(super) fn compile_benchmark_card(card_val: &Value) -> Result<Program, String> {
    let vocab = benchmark_vocab();
    let oid = card_val.get("oracle_id").and_then(Value::as_str);
    let requested_name = card_val.get("name").and_then(Value::as_str).unwrap_or("");
    let pinned_catalog = oid.and_then(|id| oracle_faces_catalog().get(id));
    let cache_key = if let Some(oid) = oid
        && pinned_catalog.is_some()
    {
        format!("oid:{oid}:{requested_name}")
    } else {
        // P0 #4: Hash inline card payload fields so two packs supplying different inline
        // text/stats/faces for the same oracle_id (not in oracle_faces_catalog) never collide.
        let payload = serde_json::json!([
            requested_name,
            card_val.get("layout"),
            card_val.get("mana_cost"),
            card_val.get("type_line"),
            card_val.get("oracle_text"),
            card_val.get("power"),
            card_val.get("toughness"),
            card_val.get("loyalty"),
            card_val.get("defense"),
            card_val.get("faces"),
        ]);
        let payload_hash = fnv1a64_bytes(payload.to_string().as_bytes());
        format!(
            "inline:{}:{requested_name}:{payload_hash:016x}",
            oid.unwrap_or("none")
        )
    };
    if let Ok(guard) = compiled_program_cache().lock()
        && let Some(cached) = guard.get(&cache_key)
    {
        return cached.clone();
    }

    let mut input: CustomCardCompileInput = if let Some(pinned) = pinned_catalog {
        if pinned.faces.len() == 2
            && !requested_name.is_empty()
            && pinned.faces[1].name.eq_ignore_ascii_case(requested_name)
        {
            CustomCardCompileInput {
                layout: "normal".to_owned(),
                faces: vec![pinned.faces[1].clone()],
                ..pinned.clone()
            }
        } else {
            pinned.clone()
        }
    } else if let Some(faces_arr) = card_val.get("faces").and_then(Value::as_array)
        && !faces_arr.is_empty()
    {
        let layout = card_val
            .get("layout")
            .and_then(Value::as_str)
            .unwrap_or("transform")
            .to_owned();
        let faces: Vec<CustomCardFaceRules> = faces_arr
            .iter()
            .map(|f| CustomCardFaceRules {
                name: f
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("Face")
                    .to_owned(),
                mana_cost: f
                    .get("mana_cost")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                type_line: sanitize_token_type_line(
                    f.get("type_line").and_then(Value::as_str).unwrap_or(""),
                ),
                oracle_text: f
                    .get("oracle_text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                power: f.get("power").and_then(Value::as_str).map(str::to_owned),
                toughness: f
                    .get("toughness")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                loyalty: f.get("loyalty").and_then(Value::as_str).map(str::to_owned),
                defense: f.get("defense").and_then(Value::as_str).map(str::to_owned),
                color_indicator: f
                    .get("color_indicator")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    }),
            })
            .collect();
        CustomCardCompileInput {
            layout,
            rarity: "common".to_owned(),
            faces,
            set_plugin: None,
        }
    } else {
        let name = card_val
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Token")
            .to_owned();
        let mana_cost = card_val
            .get("mana_cost")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let raw_type_line = card_val
            .get("type_line")
            .and_then(Value::as_str)
            .unwrap_or("");
        let type_line = sanitize_token_type_line(raw_type_line);
        let oracle_text = card_val
            .get("oracle_text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let power = card_val
            .get("power")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let toughness = card_val
            .get("toughness")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let loyalty = card_val
            .get("loyalty")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let defense = card_val
            .get("defense")
            .and_then(Value::as_str)
            .map(str::to_owned);
        CustomCardCompileInput {
            layout: "normal".to_owned(),
            rarity: "common".to_owned(),
            faces: vec![CustomCardFaceRules {
                name,
                mana_cost,
                type_line,
                oracle_text,
                power,
                toughness,
                loyalty,
                defense,
                color_indicator: card_val
                    .get("color_indicator")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    }),
            }],
            set_plugin: None,
        }
    };
    for face in &mut input.faces {
        face.type_line = sanitize_token_type_line(&face.type_line);
    }

    let compiled = compile_custom_card(&input, &vocab);
    let result = match compiled.program {
        Some(prog) => Ok(*prog),
        None => Err(format!(
            "compile failed for '{}': {:?}",
            card_val.get("name").and_then(Value::as_str).unwrap_or("?"),
            compiled.report.diagnostics
        )),
    };
    if let Ok(mut guard) = compiled_program_cache().lock() {
        guard.insert(cache_key, result.clone());
    }
    result
}

pub(super) fn program_casting_cost(prog: &Program) -> ManaCost {
    match &prog.kind {
        ProgramKind::Spell(s) => s.cost.clone(),
        ProgramKind::Permanent(p) => p.casting_cost.clone().unwrap_or_else(|| ManaCost {
            generic: 0.into(),
            required: BTreeMap::new(),
        }),
    }
}

pub(super) fn add_mana_costs(a: &ManaCost, b: &ManaCost) -> ManaCost {
    let mut required = a.required.clone();
    for (&mt, amt) in &b.required {
        let entry = required.entry(mt).or_insert_with(|| 0.into());
        *entry = entry.plus(amt);
    }
    ManaCost {
        generic: a.generic.plus(&b.generic),
        required,
    }
}

pub(super) fn conditional_cost_mana(cc: &ConditionalCastCost) -> Option<&ManaCost> {
    match cc {
        ConditionalCastCost::ExileHandCards { mana, .. }
        | ConditionalCastCost::TapPermanents { mana, .. }
        | ConditionalCastCost::EndStep { mana, .. }
        | ConditionalCastCost::EndStepExtra { mana, .. }
        | ConditionalCastCost::Emerge { mana, .. }
        | ConditionalCastCost::Overload { mana, .. }
        | ConditionalCastCost::Cleave { mana, .. }
        | ConditionalCastCost::CleaveHybrid { mana, .. }
        | ConditionalCastCost::Evoke(mana)
        | ConditionalCastCost::EvokeExtra { mana, .. }
        | ConditionalCastCost::CastTransformed(mana)
        | ConditionalCastCost::Sneak { mana, .. }
        | ConditionalCastCost::Mutate(mana)
        | ConditionalCastCost::Bestow { mana, .. }
        | ConditionalCastCost::Prowl(mana)
        | ConditionalCastCost::Freerunning { mana, .. }
        | ConditionalCastCost::Mayhem(mana)
        | ConditionalCastCost::WebSlinging(mana)
        | ConditionalCastCost::ControlsCommander(mana)
        | ConditionalCastCost::Surge { mana, .. }
        | ConditionalCastCost::Spectacle(mana)
        | ConditionalCastCost::Escape { mana, .. }
        | ConditionalCastCost::Condition { mana, .. }
        | ConditionalCastCost::Awaken { mana, .. }
        | ConditionalCastCost::Impending { mana, .. }
        | ConditionalCastCost::Harmonize(mana)
        | ConditionalCastCost::Offering { mana, .. }
        | ConditionalCastCost::Alternative { mana, .. } => Some(mana),
        ConditionalCastCost::MutateHybrid(costs) | ConditionalCastCost::MayhemHybrid(costs) => {
            costs.first()
        }
    }
}

pub(super) fn additional_cost_mana(ac: &AdditionalCastCost) -> &ManaCost {
    match ac {
        AdditionalCastCost::Entwine(c)
        | AdditionalCastCost::EntwineExtra { mana: c, .. }
        | AdditionalCastCost::Kicker(c)
        | AdditionalCastCost::KickerX(c)
        | AdditionalCastCost::KickerExtra { mana: c, .. }
        | AdditionalCastCost::Multikicker(c)
        | AdditionalCastCost::MultikickerExtra { mana: c, .. }
        | AdditionalCastCost::Replicate(c)
        | AdditionalCastCost::ReplicateExtra { mana: c, .. }
        | AdditionalCastCost::Buyback(c)
        | AdditionalCastCost::BuybackExtra { mana: c, .. } => c,
    }
}

pub(super) fn normalize_stack_alias(s: &str) -> &str {
    let base = s.split(':').next().unwrap_or(s);
    base.split_once("-trigger")
        .map_or(base, |(prefix, _)| prefix)
}

pub(super) fn parse_mode_indices_from_text(text_low: &str, total_modes: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let push_one_based = |n: usize, out: &mut Vec<usize>| {
        if (1..=total_modes).contains(&n) {
            out.push(n - 1);
        }
    };
    let bytes = text_low.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let rest = &text_low[i..];
        let matched_prefix = if rest.starts_with("modes ") || rest.starts_with("modes-") {
            Some(6usize)
        } else if rest.starts_with("mode ") || rest.starts_with("mode-") {
            Some(5usize)
        } else {
            None
        };
        if let Some(skip) = matched_prefix
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            let mut pos = i + skip;
            // Parse first number after "mode "/"modes "
            while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            let num_start = pos;
            while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                pos += 1;
            }
            if pos > num_start
                && let Ok(n) = text_low[num_start..pos].parse::<usize>()
            {
                push_one_based(n, &mut out);
                // If "modes ", continue scanning for comma / "and" separated numbers,
                // skipping any parenthetical explanations like "modes 2 (...) and 4 (...)".
                if skip == 6 {
                    let mut scan = pos;
                    let mut depth = 0usize;
                    while scan < bytes.len() {
                        match bytes[scan] {
                            b'(' => {
                                depth += 1;
                                scan += 1;
                            }
                            b')' => {
                                depth = depth.saturating_sub(1);
                                scan += 1;
                            }
                            _ if depth > 0 => {
                                scan += 1;
                            }
                            b',' | b' ' | b'\t' => {
                                scan += 1;
                            }
                            _ => {
                                let sub = &text_low[scan..];
                                if sub.starts_with("and ") {
                                    scan += 4;
                                    while scan < bytes.len() && bytes[scan].is_ascii_whitespace() {
                                        scan += 1;
                                    }
                                    if text_low[scan..].starts_with("mode ") {
                                        scan += 5;
                                    }
                                    let d0 = scan;
                                    while scan < bytes.len() && bytes[scan].is_ascii_digit() {
                                        scan += 1;
                                    }
                                    if scan > d0
                                        && let Ok(n2) = text_low[d0..scan].parse::<usize>()
                                    {
                                        push_one_based(n2, &mut out);
                                        continue;
                                    }
                                    break;
                                } else if bytes[scan].is_ascii_digit() {
                                    let d0 = scan;
                                    while scan < bytes.len() && bytes[scan].is_ascii_digit() {
                                        scan += 1;
                                    }
                                    if let Ok(n2) = text_low[d0..scan].parse::<usize>() {
                                        push_one_based(n2, &mut out);
                                        continue;
                                    }
                                    break;
                                } else {
                                    break;
                                }
                            }
                        }
                    }
                    i = scan;
                    continue;
                }
            }
            i = pos;
            continue;
        }
        i += 1;
    }
    if out.is_empty() {
        for (phrase, idx) in [
            ("first mode", 0usize),
            ("second mode", 1),
            ("third mode", 2),
            ("fourth mode", 3),
        ] {
            if idx < total_modes && text_low.contains(phrase) {
                out.push(idx);
            }
        }
    }
    out
}

pub(super) fn body_targets_stack_entry(bt: &BodyTarget) -> bool {
    use spellwake_engine::program::SingleTargetKind;
    match bt {
        BodyTarget::Spell { .. }
        | BodyTarget::StackEntry(_)
        | BodyTarget::Object {
            zone: TargetZone::Stack,
            ..
        } => true,
        BodyTarget::MultiTarget(spec) => spec.slots.iter().any(|slot| {
            matches!(
                &slot.kind,
                SingleTargetKind::Spell { .. }
                    | SingleTargetKind::StackEntry(_)
                    | SingleTargetKind::Object {
                        zone: TargetZone::Stack,
                        ..
                    }
            )
        }),
        _ => false,
    }
}

pub(super) fn program_targets_stack_entry(prog: &Program, desc_low: &str) -> bool {
    let check_spell = |s: &spellwake_engine::program::SpellDefinition| -> bool {
        if body_targets_stack_entry(&s.body.target) {
            return true;
        }
        if let Some(modes) = &s.modes
            && modes
                .additional
                .iter()
                .any(|m| body_targets_stack_entry(&m.target))
        {
            return true;
        }
        if matches!(*s.body.target, BodyTarget::SpellOrPermanent { .. })
            && (desc_low.contains("trigger")
                || desc_low.contains("ability")
                || desc_low.contains("stack"))
        {
            return true;
        }
        false
    };
    match &prog.kind {
        ProgramKind::Spell(s) => {
            if check_spell(s) {
                return true;
            }
        }
        ProgramKind::Permanent(_) => {}
    }
    if let Some(adv) = prog.adventure.as_deref()
        && let ProgramKind::Spell(s) = &adv.kind
        && check_spell(s)
    {
        return true;
    }
    if let Some(split) = prog.split.as_deref() {
        if let ProgramKind::Spell(s) = &split.left.kind
            && check_spell(s)
        {
            return true;
        }
        if let ProgramKind::Spell(s) = &split.right.kind
            && check_spell(s)
        {
            return true;
        }
    }
    false
}

pub(super) fn parse_step(phase: &str) -> Result<Step, String> {
    match phase {
        "UNTAP" => Ok(Step::Untap),
        "UPKEEP" => Ok(Step::Upkeep),
        "DRAW" => Ok(Step::Draw),
        "PRECOMBAT_MAIN" | "MAIN1" | "MAIN" => Ok(Step::PrecombatMain),
        "BEGIN_COMBAT" | "BEGINNING_OF_COMBAT" | "COMBAT_BEGIN" => Ok(Step::BeginningCombat),
        "DECLARE_ATTACKERS" | "COMBAT_DECLARE_ATTACKERS" => Ok(Step::DeclareAttackers),
        "DECLARE_BLOCKERS" | "COMBAT_DECLARE_BLOCKERS" => Ok(Step::DeclareBlockers),
        "COMBAT_DAMAGE" | "FIRST_STRIKE_COMBAT_DAMAGE" | "COMBAT_FIRST_STRIKE_DAMAGE" => {
            Ok(Step::CombatDamage)
        }
        "END_OF_COMBAT" | "COMBAT_END" => Ok(Step::EndCombat),
        "POSTCOMBAT_MAIN" | "MAIN2" => Ok(Step::PostcombatMain),
        "END_STEP" | "END" => Ok(Step::End),
        "CLEANUP" => Ok(Step::Cleanup),
        other => Err(format!("unknown phase '{other}'")),
    }
}

pub(super) fn parse_mana_type(symbol: &str) -> Option<ManaType> {
    match symbol.trim().to_ascii_uppercase().as_str() {
        "W" | "WHITE" => Some(ManaType::White),
        "U" | "BLUE" => Some(ManaType::Blue),
        "B" | "BLACK" => Some(ManaType::Black),
        "R" | "RED" => Some(ManaType::Red),
        "G" | "GREEN" => Some(ManaType::Green),
        "C" | "COLORLESS" | "COLOURLESS" => Some(ManaType::Colourless),
        _ => None,
    }
}

pub(super) fn parse_zone_name(zone: &str) -> Option<&'static str> {
    match zone.trim().to_ascii_uppercase().as_str() {
        "LIBRARY" => Some("LIBRARY"),
        "HAND" => Some("HAND"),
        "BATTLEFIELD" => Some("BATTLEFIELD"),
        "GRAVEYARD" => Some("GRAVEYARD"),
        "STACK" => Some("STACK"),
        "EXILE" => Some("EXILE"),
        "COMMAND" => Some("COMMAND"),
        "OUTSIDE_THE_GAME" => Some("OUTSIDE_THE_GAME"),
        _ => None,
    }
}

pub(super) fn object_zone_label(zone: ObjectZone) -> &'static str {
    match zone {
        ObjectZone::Library(_) => "LIBRARY",
        ObjectZone::Hand(_) => "HAND",
        ObjectZone::Battlefield => "BATTLEFIELD",
        ObjectZone::Graveyard(_) => "GRAVEYARD",
        ObjectZone::Stack => "STACK",
        ObjectZone::Exile => "EXILE",
        ObjectZone::Command => "COMMAND",
        ObjectZone::Ante => "ANTE",
        ObjectZone::OutsideTheGame(_) => "OUTSIDE_THE_GAME",
        ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => "REMOVED_FOREVER",
    }
}

pub(super) fn parse_counter_kind(raw: &str) -> Option<CounterKind> {
    let lower = raw.trim().to_ascii_lowercase();
    let trimmed = lower.strip_suffix(" counter").unwrap_or(&lower);
    let trimmed = trimmed.strip_suffix(" counters").unwrap_or(trimmed);
    if !trimmed.contains('/') {
        let spaced = trimmed.replace('-', " ");
        if let Some(ck) = CounterKind::from_oracle_label(&spaced) {
            return Some(ck);
        }
    }
    CounterKind::from_oracle_label(trimmed)
}

pub(super) fn parse_mana_cost_str(raw: &str) -> Option<ManaCost> {
    let mut generic: i64 = 0;
    let mut required: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
    let mut rest = raw.trim();
    if rest.is_empty() || rest == "{0}" {
        return Some(ManaCost {
            generic: 0.into(),
            required,
        });
    }
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let close = after.find('}')?;
        let sym = &after[..close];
        if let Ok(n) = sym.parse::<i64>() {
            generic += n;
        } else if let Some(mt) = parse_mana_type(sym) {
            let entry = required.entry(mt).or_insert_with(|| 0.into());
            *entry = entry.plus(&RulesInteger::from(1));
        } else if let Some((left, _right)) = sym.split_once('/') {
            if let Some(mt) = parse_mana_type(left) {
                let entry = required.entry(mt).or_insert_with(|| 0.into());
                *entry = entry.plus(&RulesInteger::from(1));
            } else {
                generic += 1;
            }
        } else if sym.eq_ignore_ascii_case("X") {
            // X is accounted separately
        } else {
            return None;
        }
        rest = &after[close + 1..];
    }
    Some(ManaCost {
        generic: generic.into(),
        required,
    })
}

pub(super) fn mana_cost_matches_hybrid_str(got: &ManaCost, raw: &str) -> bool {
    let mut base_generic: i64 = 0;
    let mut base_req: BTreeMap<ManaType, i64> = BTreeMap::new();
    let mut hybrids: Vec<(Option<ManaType>, Option<ManaType>)> = Vec::new();
    let mut rest = raw.trim();
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            return false;
        };
        let sym = &after[..close];
        if let Ok(n) = sym.parse::<i64>() {
            base_generic += n;
        } else if let Some(mt) = parse_mana_type(sym) {
            *base_req.entry(mt).or_insert(0) += 1;
        } else if let Some((l, r)) = sym.split_once('/') {
            hybrids.push((parse_mana_type(l), parse_mana_type(r)));
        }
        rest = &after[close + 1..];
    }
    let got_total: i64 = ri_i64(&got.generic) + got.required.values().map(ri_i64).sum::<i64>();
    let mut want_total = base_generic + base_req.values().sum::<i64>();
    want_total += hybrids.len() as i64;
    if got_total != want_total {
        return false;
    }
    // Check if there exists a choice of left/right for each hybrid symbol matching `got`
    // (treating generic/required flexibly when hybrid side was folded into generic or required).
    let n = hybrids.len();
    if n > 12 {
        return true;
    }
    let got_gen = ri_i64(&got.generic);
    for mask in 0usize..(1usize << n) {
        let mut req = base_req.clone();
        let mut generic_amt = base_generic;
        for (i, &(l, r)) in hybrids.iter().enumerate() {
            let pick = if (mask & (1 << i)) == 0 { l } else { r };
            if let Some(mt) = pick {
                *req.entry(mt).or_insert(0) += 1;
            } else {
                generic_amt += 1;
            }
        }
        // Check exact match OR got.required is a subset of req with difference in got.generic
        let mut surplus = 0i64;
        let mut ok = true;
        for (mt, amt) in &got.required {
            let g = ri_i64(amt);
            let w = req.get(mt).copied().unwrap_or(0);
            if g > w {
                ok = false;
                break;
            }
            surplus += w - g;
        }
        if ok {
            for (mt, &w) in &req {
                if !got.required.contains_key(mt) {
                    surplus += w;
                }
            }
            if generic_amt + surplus == got_gen {
                return true;
            }
        }
    }
    false
}

pub(super) fn parse_x_from_text(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    for i in 0..bytes.len() {
        if (bytes[i] == b'X' || bytes[i] == b'x')
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            let mut k = i + 1;
            while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            if k < bytes.len() && bytes[k] == b'=' {
                k += 1;
                let mut last_val = None;
                let mut cur = k;
                loop {
                    while cur < bytes.len() && bytes[cur].is_ascii_whitespace() {
                        cur += 1;
                    }
                    let start = cur;
                    while cur < bytes.len() && bytes[cur].is_ascii_digit() {
                        cur += 1;
                    }
                    if cur > start
                        && let Ok(val) = text[start..cur].parse::<i64>()
                    {
                        last_val = Some(val);
                    }
                    // Continue scanning arithmetic chains like "X = 2 + 3 = 5" to pick the final "= 5".
                    let mut scan = cur;
                    while scan < bytes.len()
                        && (bytes[scan].is_ascii_whitespace()
                            || bytes[scan] == b'+'
                            || bytes[scan] == b'-'
                            || bytes[scan].is_ascii_digit())
                    {
                        scan += 1;
                    }
                    if scan < bytes.len() && bytes[scan] == b'=' {
                        cur = scan + 1;
                        continue;
                    }
                    break;
                }
                if last_val.is_some() {
                    return last_val;
                }
            }
        }
    }
    None
}

pub(super) fn roman_chapter(n: u8) -> &'static str {
    match n {
        1 => "I",
        2 => "II",
        3 => "III",
        4 => "IV",
        5 => "V",
        6 => "VI",
        _ => "?",
    }
}

pub(super) fn land_subtype_name(lt: LandType) -> &'static str {
    match lt {
        LandType::Plains => "Plains",
        LandType::Island => "Island",
        LandType::Swamp => "Swamp",
        LandType::Mountain => "Mountain",
        LandType::Forest => "Forest",
        LandType::Desert => "Desert",
        LandType::Gate => "Gate",
        LandType::Lair => "Lair",
        LandType::Locus => "Locus",
        LandType::Cave => "Cave",
        LandType::Sphere => "Sphere",
        LandType::Town => "Town",
        LandType::Urzas => "Urza's",
        LandType::Mine => "Mine",
        LandType::PowerPlant => "Power-Plant",
        LandType::Tower => "Tower",
        LandType::Planet => "Planet",
        LandType::Dimension => "Dimension",
    }
}

pub(super) fn collect_object_subtypes(
    view: &ObjectCharacteristics,
    vocab: &CreatureTypeVocabulary,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for &ct in &view.current_creature_subtypes {
        if let Some(name) = vocab.label(ct) {
            out.insert(name.to_owned());
        }
    }
    for &lt in &view.current_land_subtypes {
        out.insert(land_subtype_name(lt).to_owned());
    }
    for &at in &view.current_artifact_subtypes {
        out.insert(format!("{at:?}"));
    }
    for &et in &view.current_enchantment_subtypes {
        out.insert(format!("{et:?}"));
    }
    for &st in &view.current_spell_subtypes {
        out.insert(format!("{st:?}"));
    }
    for &pw in &view.current_planeswalker_subtypes {
        out.insert(format!("{pw:?}"));
    }
    if let Some(kind) = &view.attachment_kind {
        match kind {
            AttachmentKind::Aura(_) => {
                out.insert("Aura".to_owned());
            }
            AttachmentKind::Equipment => {
                out.insert("Equipment".to_owned());
            }
            AttachmentKind::Fortification => {
                out.insert("Fortification".to_owned());
            }
        }
    }
    out
}

pub(super) fn mana_output_is_any_or_commander_color(out: &ManaOutput) -> bool {
    match out {
        ManaOutput::ChooseColor { colors, .. } => colors.len() >= 5,
        ManaOutput::ChooseColorHalf { .. } | ManaOutput::TwoColors { .. } => true,
        ManaOutput::SpecialColor(
            SpecialColorYield::CommanderColorIdentity
            | SpecialColorYield::OpponentsLandColors
            | SpecialColorYield::ColorsAmong(_)
            | SpecialColorYield::ExiledWithSource,
        ) => true,
        ManaOutput::Modified { output, .. } => mana_output_is_any_or_commander_color(output),
        _ => false,
    }
}

pub(super) fn mana_output_produces(out: &ManaOutput, want: ManaType, min_amount: i64) -> bool {
    match out {
        ManaOutput::Fixed(map) => map.get(&want).is_some_and(|amt| ri_i64(amt) >= min_amount),
        ManaOutput::ChooseColor { amount, colors } => {
            colors.contains(&want) && ri_i64(amount) >= min_amount
        }
        ManaOutput::ChooseColorHalf { half_amount, .. } => {
            want != ManaType::Colourless && ri_i64(half_amount) >= min_amount * 2
        }
        ManaOutput::TwoColors { .. } => want != ManaType::Colourless && min_amount <= 2,
        ManaOutput::Counted { mana_type, .. } => {
            mana_type.is_none_or(|mt| mt == want) && min_amount <= 1
        }
        ManaOutput::SpecialColor(_) => want != ManaType::Colourless && min_amount <= 1,
        ManaOutput::Modified { output, .. } => mana_output_produces(output, want, min_amount),
        _ => false,
    }
}

pub(super) fn parse_loyalty_slug(ab: &str) -> Option<i32> {
    let rest = if let Some(r) = ab.strip_prefix("loyalty-") {
        r
    } else if ab.starts_with("plus-") || ab.starts_with("minus-") {
        // Reject P/T modifier slugs like "plus-1-1-per-artifact" or "minus-2-2" where a
        // second numeric segment follows the first number.
        let tail = ab
            .strip_prefix("plus-")
            .or_else(|| ab.strip_prefix("minus-"))
            .unwrap_or("");
        let mut parts = tail.split('-');
        let first_is_num = parts.next().is_some_and(|p| p.parse::<i32>().is_ok());
        let second_is_num = parts.next().is_some_and(|p| p.parse::<i32>().is_ok());
        if first_is_num && second_is_num {
            return None;
        }
        ab
    } else {
        return None;
    };
    if let Some(n) = rest.strip_prefix("plus-") {
        n.split('-').next()?.parse::<i32>().ok()
    } else if let Some(n) = rest.strip_prefix("minus-") {
        n.split('-').next()?.parse::<i32>().ok().map(|v| -v)
    } else {
        let head = rest.replace('\u{2212}', "-");
        if let Some(neg) = head.strip_prefix('-') {
            neg.split('-').next()?.parse::<i32>().ok().map(|v| -v)
        } else {
            head.split('-').next()?.parse::<i32>().ok()
        }
    }
}

pub(super) fn evaluate_ability_slug(
    view: &ObjectCharacteristics,
    ab_raw: &str,
) -> Result<bool, String> {
    let ab = ab_raw.trim().to_ascii_lowercase();
    if let Some(kw) = parse_keyword_label(&ab) {
        return Ok(view.keywords.contains(&kw));
    }
    // Special keyword abilities represented outside `KeywordAbility`.
    if let Some(rest) = ab.strip_prefix("toxic") {
        let min_n = rest
            .trim_start_matches(['-', ' '])
            .parse::<i64>()
            .unwrap_or(1);
        return Ok(view
            .toxic_value
            .as_ref()
            .is_some_and(|v| ri_i64(v) >= min_n));
    }
    if ab == "poisonous" || ab.starts_with("poisonous-") || ab.starts_with("poisonous ") {
        let has_granted = view
            .granted_combat_keywords
            .values()
            .flatten()
            .any(|kw| matches!(kw, CombatTriggerKeyword::Poisonous(_)));
        let has_printed = view.abilities.triggered.iter().any(|id| {
            view.printed_text
                .triggered
                .iter()
                .find(|t| t.id == *id)
                .is_some_and(|t| format!("{t:?}").to_ascii_lowercase().contains("poison"))
        }) || view
            .granted_triggers
            .values()
            .flatten()
            .any(|t| format!("{t:?}").to_ascii_lowercase().contains("poison"));
        return Ok(has_granted || has_printed);
    }
    if ab == "ward" || ab.starts_with("ward-") || ab.starts_with("ward ") {
        let has_ward = view.abilities.triggered.iter().any(|id| {
            view.printed_text
                .triggered
                .iter()
                .find(|t| t.id == *id)
                .is_some_and(|t| t.body.is_ward_trigger())
        }) || view
            .granted_triggers
            .values()
            .flatten()
            .any(|t| t.body.is_ward_trigger());
        return Ok(has_ward);
    }
    if ab == "morph" || ab.starts_with("morph-") || ab.starts_with("morph ") {
        return Ok(!view.abilities.face_up.is_empty());
    }
    if ab == "station" || ab.starts_with("station-") || ab.starts_with("station ") {
        let has_station = view.abilities.activated.iter().any(|id| {
            view.printed_text
                .activated
                .iter()
                .find(|a| a.id == *id)
                .is_some_and(|a| {
                    matches!(
                        a.source_cost,
                        SourceCost::Power {
                            kind: PowerAbility::Station,
                            ..
                        }
                    )
                })
        }) || view.granted_activated.values().any(|a| {
            matches!(
                a.source_cost,
                SourceCost::Power {
                    kind: PowerAbility::Station,
                    ..
                }
            )
        });
        return Ok(has_station);
    }
    if ab == "crew" || ab.starts_with("crew-") || ab.starts_with("crew ") {
        let has_crew = view.abilities.activated.iter().any(|id| {
            view.printed_text
                .activated
                .iter()
                .find(|a| a.id == *id)
                .is_some_and(|a| {
                    matches!(
                        a.source_cost,
                        SourceCost::Power {
                            kind: PowerAbility::Crew,
                            ..
                        }
                    )
                })
        }) || view.granted_activated.values().any(|a| {
            matches!(
                a.source_cost,
                SourceCost::Power {
                    kind: PowerAbility::Crew,
                    ..
                }
            )
        });
        return Ok(has_crew);
    }
    // Loyalty abilities (`loyalty-plus-1`, `loyalty-minus-3`, etc.).
    if let Some(want_delta) = parse_loyalty_slug(&ab) {
        let has_loyalty = view.abilities.activated.iter().any(|id| {
            view.printed_text.activation_tables.loyalty_costs.get(id) == Some(&want_delta)
        });
        return Ok(has_loyalty);
    }
    // Intrinsic basic land mana abilities.
    if let Some(sym) = ab.strip_prefix("intrinsic-tap-add-") {
        let blt = match sym {
            "w" | "white" => Some(BasicLandType::Plains),
            "u" | "blue" => Some(BasicLandType::Island),
            "b" | "black" => Some(BasicLandType::Swamp),
            "r" | "red" => Some(BasicLandType::Mountain),
            "g" | "green" => Some(BasicLandType::Forest),
            _ => None,
        };
        if let Some(blt) = blt {
            return Ok(view.intrinsic_mana.contains(&blt));
        }
    }
    // Mana abilities via `view.mana_abilities()`.
    if ab == "tap-add-any-color" || ab == "command-tower-mana" {
        let has_any =
            !view.granted_any_color_mana.is_empty()
                || view.mana_abilities().iter().any(|mref| match mref {
                    ManaAbilityRef::GrantedAnyColor(_) => true,
                    ManaAbilityRef::Inherited(ek) => view
                        .inherited_mana
                        .get(ek)
                        .is_some_and(mana_output_is_any_or_commander_color),
                    ManaAbilityRef::Printed(mid) => view.printed_text.mana.iter().any(|ma| {
                        ma.id == *mid && mana_output_is_any_or_commander_color(&ma.output)
                    }),
                    _ => false,
                });
        return Ok(has_any);
    }
    if let Some(sym_part) = ab
        .strip_prefix("tap-add-")
        .or_else(|| ab.strip_prefix("chapter-1-tap-add-"))
    {
        let parsed: Option<(ManaType, i64)> = match sym_part {
            "c" | "colorless" | "colourless" => Some((ManaType::Colourless, 1)),
            "cc" => Some((ManaType::Colourless, 2)),
            "w" | "white" => Some((ManaType::White, 1)),
            "u" | "blue" => Some((ManaType::Blue, 1)),
            "b" | "black" => Some((ManaType::Black, 1)),
            "r" | "red" => Some((ManaType::Red, 1)),
            "g" | "green" => Some((ManaType::Green, 1)),
            _ => None,
        };
        if let Some((want_mt, min_amt)) = parsed {
            let has_mana =
                view.mana_abilities().iter().any(|mref| match mref {
                    ManaAbilityRef::BasicLand(blt) => blt.mana_type() == want_mt && min_amt <= 1,
                    ManaAbilityRef::GrantedFixedColor(_, mt) => *mt == want_mt && min_amt <= 1,
                    ManaAbilityRef::GrantedAnyColor(_) => {
                        want_mt != ManaType::Colourless && min_amt <= 1
                    }
                    ManaAbilityRef::Inherited(ek) => view
                        .inherited_mana
                        .get(ek)
                        .is_some_and(|out| mana_output_produces(out, want_mt, min_amt)),
                    ManaAbilityRef::Printed(mid) => view.printed_text.mana.iter().any(|ma| {
                        ma.id == *mid && mana_output_produces(&ma.output, want_mt, min_amt)
                    }),
                    _ => false,
                });
            return Ok(has_mana);
        }
    }
    if ab.starts_with("triggered-mana-") {
        let has_trig_mana = view.abilities.mana.iter().any(|mid| {
            view.printed_text
                .mana
                .iter()
                .any(|ma| ma.id == *mid && ma.output.is_triggered())
        });
        return Ok(has_trig_mana);
    }
    // Text-rewriting / outlaw batching assertions.
    if ab == "outlaw-includes-elf" || ab == "double-tokens-for-elf" {
        let vocab = benchmark_vocab();
        let elf_id = vocab
            .resolve_label("Elf")
            .ok_or_else(|| "vocabulary missing Elf".to_owned())?;
        let elf_token = format!("{elf_id:?}");
        let triggered_dbg = format!("{:?}", view.printed_text.triggered);
        return Ok(triggered_dbg.contains(&elf_token));
    }
    // Surviving activated / triggered / continuous / replacement abilities inspected structurally.
    let surviving_activated = || {
        view.printed_text
            .activated
            .iter()
            .filter(|a| view.abilities.activated.contains(&a.id))
            .chain(view.granted_activated.values())
    };
    let surviving_triggered = || {
        view.printed_text
            .triggered
            .iter()
            .filter(|t| view.abilities.triggered.contains(&t.id))
            .chain(view.granted_triggers.values().flatten())
    };
    if ab.contains("construct") || ab == "create-construct-token" {
        let has_token_ab = surviving_activated().any(|a| {
            a.body
                .instructions
                .iter()
                .any(|ins| matches!(ins, Instruction::CreateTokens { .. }))
        });
        return Ok(has_token_ab);
    }
    if ab.contains("search-legendary") || ab.contains("-search-") {
        let has_search = surviving_activated().any(|a| {
            a.body
                .instructions
                .iter()
                .any(|ins| matches!(ins, Instruction::SearchLibrary { .. }))
        });
        return Ok(has_search);
    }
    if ab == "sacrifice-others-draw" {
        let has_draw_ab = surviving_activated().any(|a| {
            a.body
                .instructions
                .iter()
                .any(|ins| matches!(ins, Instruction::DrawCards(_)))
        });
        return Ok(has_draw_ab);
    }
    if ab == "adagia-copy-artifact-or-enchantment" {
        let has_copy_ab = surviving_activated().any(|a| {
            !matches!(
                a.source_cost,
                spellwake_engine::activated::SourceCost::Power { .. }
            ) && a.body.instructions.iter().any(|ins| {
                matches!(ins, Instruction::CreateTokens { .. })
                    || format!("{ins:?}").contains("CreateCopy")
            })
        });
        return Ok(has_copy_ab);
    }
    if ab == "destroy-land" || ab == "destroy-nonbasic-land" || ab == "thespians-stage-copy" {
        return Ok(surviving_activated().next().is_some());
    }
    if ab.starts_with("upkeep-") {
        let has_upkeep = surviving_triggered().any(|t| {
            matches!(
                *t.condition.event,
                TriggerEvent::StepBegan {
                    step: Step::Upkeep,
                    ..
                }
            )
        });
        return Ok(has_upkeep);
    }
    if ab.starts_with("attack-") {
        let has_attack = surviving_triggered()
            .any(|t| matches!(*t.condition.event, TriggerEvent::Attacks { .. }));
        return Ok(has_attack);
    }
    if ab.starts_with("etb-") {
        let has_etb = surviving_triggered()
            .any(|t| matches!(*t.condition.event, TriggerEvent::Enters { .. }));
        return Ok(has_etb);
    }
    if ab.starts_with("mutate-") {
        let has_mutate = surviving_triggered().any(|t| {
            matches!(
                *t.condition.event,
                TriggerEvent::PlayerAugmentsEnchantsOrMutates { .. }
                    | TriggerEvent::StatusChanged {
                        kind: spellwake_engine::program::StatusTriggerKind::Mutated,
                        ..
                    }
            )
        });
        return Ok(has_mutate);
    }
    if ab.starts_with("damage-") || ab.starts_with("whenever this creature is dealt damage") {
        let has_dmg = surviving_triggered().any(|t| {
            matches!(
                *t.condition.event,
                TriggerEvent::DealtDamage { .. } | TriggerEvent::DealsDamage { .. }
            )
        });
        return Ok(has_dmg);
    }
    if ab == "discard-a-card" {
        return Ok(surviving_activated().next().is_some() || surviving_triggered().next().is_some());
    }
    if ab.starts_with("enter-as-copy") {
        let has_entry_copy =
            !view.abilities.zone_replacements.is_empty() || view.abilities.continuous.is_some();
        return Ok(has_entry_copy);
    }
    if ab == "all-lands-are-swamps"
        || ab == "humility-static"
        || ab.starts_with("cda-")
        || ab.starts_with("plus-1-1-")
        || ab == "nonland-permanents-and-permanent-spells-are-enchantments"
    {
        return Ok(view.abilities.continuous.is_some()
            || !view.abilities.additional_battlefield_abilities.is_empty());
    }
    Err(format!("unsupported ability label '{ab_raw}'"))
}

pub(super) fn parse_keyword_label(raw: &str) -> Option<KeywordAbility> {
    let norm = raw.trim().to_ascii_lowercase().replace('-', " ");
    Some(match norm.as_str() {
        "flying" => KeywordAbility::Flying,
        "first strike" => KeywordAbility::FirstStrike,
        "double strike" => KeywordAbility::DoubleStrike,
        "deathtouch" => KeywordAbility::Deathtouch,
        "haste" => KeywordAbility::Haste,
        "hexproof" => KeywordAbility::Hexproof,
        "hexproof from white" => KeywordAbility::HexproofFrom(HexproofQuality::Color(Color::White)),
        "hexproof from blue" => KeywordAbility::HexproofFrom(HexproofQuality::Color(Color::Blue)),
        "hexproof from black" => KeywordAbility::HexproofFrom(HexproofQuality::Color(Color::Black)),
        "hexproof from red" => KeywordAbility::HexproofFrom(HexproofQuality::Color(Color::Red)),
        "hexproof from green" => KeywordAbility::HexproofFrom(HexproofQuality::Color(Color::Green)),
        "protection from white" => KeywordAbility::ProtectionFromWhite,
        "protection from blue" => KeywordAbility::ProtectionFromBlue,
        "protection from black" => KeywordAbility::ProtectionFromBlack,
        "protection from red" => KeywordAbility::ProtectionFromRed,
        "protection from green" => KeywordAbility::ProtectionFromGreen,
        "protection from multicolored" => KeywordAbility::ProtectionFromMulticolored,
        "indestructible" => KeywordAbility::Indestructible,
        "lifelink" => KeywordAbility::Lifelink,
        "menace" => KeywordAbility::Menace,
        "reach" => KeywordAbility::Reach,
        "trample" => KeywordAbility::Trample,
        "trample over planeswalkers" => KeywordAbility::TrampleOverPlaneswalkers,
        "vigilance" => KeywordAbility::Vigilance,
        "defender" => KeywordAbility::Defender,
        "flash" => KeywordAbility::Flash,
        "shroud" => KeywordAbility::Shroud,
        "wither" => KeywordAbility::Wither,
        "infect" => KeywordAbility::Infect,
        "skulk" => KeywordAbility::Skulk,
        "fear" => KeywordAbility::Fear,
        "intimidate" => KeywordAbility::Intimidate,
        "shadow" => KeywordAbility::Shadow,
        "horsemanship" => KeywordAbility::Horsemanship,
        "plainswalk" => KeywordAbility::Plainswalk,
        "islandwalk" => KeywordAbility::Islandwalk,
        "swampwalk" => KeywordAbility::Swampwalk,
        "mountainwalk" => KeywordAbility::Mountainwalk,
        "forestwalk" => KeywordAbility::Forestwalk,
        "desertwalk" => KeywordAbility::Desertwalk,
        "nonbasic landwalk" => KeywordAbility::NonbasicLandwalk,
        "legendary landwalk" => KeywordAbility::LegendaryLandwalk,
        "snow landwalk" => KeywordAbility::SnowLandwalk,
        "artifact landwalk" => KeywordAbility::ArtifactLandwalk,
        "phasing" => KeywordAbility::Phasing,
        "flanking" => KeywordAbility::Flanking,
        "ingest" => KeywordAbility::Ingest,
        "decayed" => KeywordAbility::Decayed,
        "convoke" => KeywordAbility::Convoke,
        "improvise" => KeywordAbility::Improvise,
        "delve" => KeywordAbility::Delve,
        "bargain" => KeywordAbility::Bargain,
        "retrace" => KeywordAbility::Retrace,
        "jump start" => KeywordAbility::JumpStart,
        "rebound" => KeywordAbility::Rebound,
        "banding" => KeywordAbility::Banding,
        "changeling" => KeywordAbility::Changeling,
        "devoid" => KeywordAbility::Devoid,
        "split second" => KeywordAbility::SplitSecond,
        "umbra armor" => KeywordAbility::UmbraArmor,
        "dethrone" => KeywordAbility::Dethrone,
        "myriad" => KeywordAbility::Myriad,
        "undaunted" => KeywordAbility::Undaunted,
        "sunburst" => KeywordAbility::Sunburst,
        "daybound" => KeywordAbility::Daybound,
        "nightbound" => KeywordAbility::Nightbound,
        "partner" => KeywordAbility::Partner,
        "daunt" => KeywordAbility::Daunt,
        "start your engines" => KeywordAbility::StartYourEngines,
        _ => return None,
    })
}
