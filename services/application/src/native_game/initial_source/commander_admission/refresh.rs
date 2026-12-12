//! Dynamically compiled successors keep the approved format, profile, printing
//! and legality bindings. No pilot grants or historical roots are rewritten.
use super::*;
use crate::backend::BackendClient;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Addition {
    definition_revision_id: Uuid,
    printing_id: Uuid,
}

impl CommanderRelease {
    pub(in crate::native_game) fn refresh_dynamic(
        &mut self,
        backend: &BackendClient,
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
        if self.cards.len() == programs.len()
            && self
                .cards
                .iter()
                .all(|(id, card)| programs.get(id) == Some(&card.program))
        {
            return Ok(());
        }
        let additions: Vec<_> = programs
            .keys()
            .filter(|id| !self.cards.contains_key(id))
            .copied()
            .collect();
        for chunk in additions.chunks(500) {
            let matches: BTreeMap<Uuid, Addition> = backend
                .rpc("dynamic_commander_additions", &json!({"p_oracles":chunk}))
                .map_err(|_| "commander_additions_unavailable")?;
            for id in chunk {
                let binding = matches.get(id).ok_or("commander_definition_unpublished")?;
                self.cards.insert(
                    *id,
                    CardApproval {
                        definition_revision_id: binding.definition_revision_id,
                        printing_id: binding.printing_id,
                        program: programs.get(id).ok_or("missing_program")?.clone(),
                    },
                );
            }
        }
        for (id, proof) in programs {
            self.cards.get_mut(&id).ok_or("missing_approval")?.program = proof;
        }
        let seed = Sha256::digest(format!(
            "dynamic-commander-v1/{parent}/{evidence}/{}",
            source.identity().as_str()
        ));
        let mut id = [0; 16];
        id.copy_from_slice(&seed[..16]);
        self.release_id = uuid::Builder::from_custom_bytes(id).into_uuid();
        self.vocabulary = Some(
            std::str::from_utf8(source.vocabulary_input())
                .map_err(|_| "invalid_vocabulary_encoding")?
                .to_owned(),
        );
        let bytes = serde_json::to_vec(&self).map_err(|_| "invalid_manifest")?;
        let pin = digest(&bytes);
        let verified = Self::verified(&bytes, pin.as_str()).map_err(|_| "invalid_manifest")?;
        let result: String = backend
            .rpc(
                "register_dynamic_commander_release",
                &json!({
                    "p_parent":parent, "p_evidence":evidence,
                    "p_kernel":format!("sha256:{}",native_runtime_identity()),
                    "p_rules":hash_text(source.vocabulary.rules_sha256()),
                    "p_source":source.identity(),
                    "p_manifest":std::str::from_utf8(&bytes).map_err(|_|"invalid_manifest")?
                }),
            )
            .map_err(|_| "commander_registration_failed")?;
        if result != pin.as_str() {
            return Err("commander_evidence_mismatch");
        }
        *self = verified;
        Ok(())
    }
}
