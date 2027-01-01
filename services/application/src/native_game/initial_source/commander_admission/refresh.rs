//! Dynamically compiled successors keep the approved format, profile, printing
//! and legality bindings. No pilot grants or historical roots are rewritten.
use super::*;
use crate::native_game::dynamic_boot::DynamicBoot;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Addition {
    definition_revision_id: Uuid,
    printing_id: Uuid,
}

impl CommanderRelease {
    pub(in crate::native_game) fn refresh_dynamic(
        &mut self,
        backend: &DynamicBoot<'_>,
        source: &NativeProgramSource,
    ) -> Result<(), &'static str> {
        if source.pool != NativeProgramPool::DynamicCatalog {
            return Err("not_a_dynamic_catalog");
        }
        let parent = self.release_id;
        let evidence = self
            .pin
            .as_ref()
            .ok_or("unverified_parent")?
            .as_str()
            .to_owned();
        let inventory = source
            .commander_inventory
            .as_ref()
            .ok_or("missing_inventory")?;
        let mut programs = BTreeMap::new();
        for card in &inventory.cards {
            let Some(raw) = card.oracle_id.as_ref() else {
                continue;
            };
            let oracle = OracleId::try_from(raw.clone()).map_err(|_| "invalid_oracle")?;
            if source.registry.resolve(&oracle).is_some() {
                let id = Uuid::parse_str(raw).map_err(|_| "invalid_oracle")?;
                programs.insert(id, source.commander_program_ref(&oracle));
            }
        }
        if programs.len() > 50_000 || self.cards.keys().any(|id| !programs.contains_key(id)) {
            return Err("commander_program_loss");
        }
        let latest_legality: Option<Uuid> = backend
            .rpc("latest_commander_legality_revision", &json!({}))
            .map_err(|err| {
                tracing::error!(
                    error = %err.safe_tag(),
                    parent = %parent,
                    "latest_commander_legality_revision RPC failed"
                );
                "commander_legality_unavailable"
            })?;
        let target_legality = latest_legality
            .filter(|id| !id.is_nil())
            .unwrap_or(self.legality_revision_id);
        let legality_changed = target_legality != self.legality_revision_id;
        let additions: Vec<_> = programs
            .keys()
            .filter(|id| !self.cards.contains_key(id))
            .copied()
            .collect();
        let mut resolved_additions: BTreeMap<Uuid, Addition> = BTreeMap::new();
        for chunk in additions.chunks(500) {
            let matches: BTreeMap<Uuid, Addition> = backend
                .rpc("dynamic_commander_additions", &json!({"p_oracles":chunk}))
                .map_err(|err| {
                    tracing::error!(
                        error = %err.safe_tag(),
                        parent = %parent,
                        "dynamic_commander_additions RPC failed for Commander"
                    );
                    "commander_additions_unavailable"
                })?;
            for id in chunk {
                if let Some(binding) = matches.get(id) {
                    resolved_additions.insert(
                        *id,
                        Addition {
                            definition_revision_id: binding.definition_revision_id,
                            printing_id: binding.printing_id,
                        },
                    );
                }
            }
        }
        let programs_changed = !resolved_additions.is_empty()
            || self
                .cards
                .iter()
                .any(|(id, card)| programs.get(id) != Some(&card.program));
        if !programs_changed && !legality_changed {
            return Ok(());
        }
        for (id, binding) in resolved_additions {
            self.cards.insert(
                id,
                CardApproval {
                    definition_revision_id: binding.definition_revision_id,
                    printing_id: binding.printing_id,
                    program: programs.get(&id).ok_or("missing_program")?.clone(),
                },
            );
        }
        for (id, card) in &mut self.cards {
            card.program = programs.get(id).ok_or("missing_approval")?.clone();
        }
        self.legality_revision_id = target_legality;
        let kernel = format!("sha256:{}", native_runtime_identity());
        let rules = hash_text(source.vocabulary.rules_sha256());
        let source_id = source.identity();
        self.release_id = dynamic_commander_release_id(
            parent,
            &evidence,
            &kernel,
            rules.as_str(),
            source_id.as_str(),
            self.legality_revision_id,
        );
        self.vocabulary = Some(
            std::str::from_utf8(source.vocabulary_input())
                .map_err(|_| "invalid_vocabulary_encoding")?
                .to_owned(),
        );
        let bytes = serde_json::to_vec(&self).map_err(|_| "invalid_manifest")?;
        let pin = digest(&bytes);
        let verified = Self::verified(&bytes, pin.as_str()).map_err(|_| "invalid_manifest")?;
        let result: String = backend
            .register(
                "register_dynamic_commander_release",
                &json!({
                    "p_parent": parent,
                    "p_evidence": evidence,
                    "p_kernel": kernel,
                    "p_rules": rules,
                    "p_source": source_id,
                    "p_manifest": std::str::from_utf8(&bytes).map_err(|_| "invalid_manifest")?
                }),
            )
            .map_err(|err| {
                tracing::error!(
                    error = %err.safe_tag(),
                    parent = %parent,
                    successor = %self.release_id,
                    legality_revision_id = %self.legality_revision_id,
                    "register_dynamic_commander_release RPC failed"
                );
                "commander_registration_failed"
            })?;
        if result != pin.as_str() {
            return Err("commander_evidence_mismatch");
        }
        *self = verified;
        Ok(())
    }
}

fn dynamic_commander_release_id(
    parent: Uuid,
    evidence: &str,
    kernel: &str,
    rules: &str,
    source: &str,
    legality_revision_id: Uuid,
) -> Uuid {
    let seed = Sha256::digest(format!(
        "dynamic-commander-v2/{parent}/{evidence}/{kernel}/{rules}/{source}/{legality_revision_id}"
    ));
    let mut id = [0; 16];
    id.copy_from_slice(&seed[..16]);
    uuid::Builder::from_custom_bytes(id).into_uuid()
}

#[cfg(test)]
mod tests {
    use super::dynamic_commander_release_id;
    use uuid::Uuid;

    #[test]
    fn dynamic_commander_release_id_varies_with_kernel_and_rules() {
        let parent = Uuid::nil();
        let legality = Uuid::from_u128(1);
        let base = dynamic_commander_release_id(
            parent,
            "sha256:ev",
            "sha256:kernel-a",
            "sha256:rules-a",
            "sha256:source-a",
            legality,
        );
        let same = dynamic_commander_release_id(
            parent,
            "sha256:ev",
            "sha256:kernel-a",
            "sha256:rules-a",
            "sha256:source-a",
            legality,
        );
        let different_kernel = dynamic_commander_release_id(
            parent,
            "sha256:ev",
            "sha256:kernel-b",
            "sha256:rules-a",
            "sha256:source-a",
            legality,
        );
        let different_rules = dynamic_commander_release_id(
            parent,
            "sha256:ev",
            "sha256:kernel-a",
            "sha256:rules-b",
            "sha256:source-a",
            legality,
        );
        assert_eq!(base, same);
        assert_ne!(base, different_kernel);
        assert_ne!(base, different_rules);
    }
}
