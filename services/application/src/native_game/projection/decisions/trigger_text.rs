use super::{NativeProjectionError, Projection};
use spellwake_engine::occurrence::TriggerInstanceId;

impl Projection<'_, '_> {
    /// Only the printed modes of this exact visible ability are displayable.
    /// The legal offer can omit modes, so index the complete printed list.
    pub(super) fn trigger_text(
        &self,
        id: TriggerInstanceId,
    ) -> Result<Vec<String>, NativeProjectionError> {
        let execution = self.scope.source.execution();
        let Some(instance) = execution.waiting_triggers().find(|item| item.id == id) else {
            return Ok(Vec::new());
        };
        let object = &instance.source.object;
        if object.face_down().is_some()
            || instance.granting_effect.is_some()
            || !self.visible.contains(&object.id())
        {
            return Ok(Vec::new());
        }
        let Some(program) = execution.copiable_program(object.id()) else {
            return Ok(Vec::new());
        };
        let Some(ability) = program
            .triggered
            .iter()
            .find(|ability| ability.id == instance.definition && ability.body == instance.body)
        else {
            return Ok(Vec::new());
        };
        let Some(modal) = ability.body.triggered_modes() else {
            return Ok(Vec::new());
        };
        let card = self.display.object(object, program)?;
        Ok(printed_modes(
            &card.characteristics.rules_text,
            modal.options.len(),
        ))
    }
}

fn printed_modes(rules: &str, count: usize) -> Vec<String> {
    let mut lines = rules.lines().map(str::trim);
    let mut labels = Vec::new();
    while let Some(line) = lines.next() {
        if let Some(body) = line.strip_prefix('•') {
            let text = body.trim();
            if text.is_empty() || text.len() > 1024 || text.contains('\0') {
                return Vec::new();
            }
            labels.push(text.to_owned());
        } else if !labels.is_empty() {
            if lines.any(|line| line.starts_with('•')) {
                return Vec::new();
            }
            break;
        }
    }
    if labels.len() == count {
        labels
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::printed_modes;

    #[test]
    fn printed_modes_preserve_indices_and_reject_ambiguous_lists() {
        let rules = "Choose one —\n• Draw.\n• Scry 2.\nFlying";
        assert_eq!(printed_modes(rules, 2), ["Draw.", "Scry 2."]);
        assert!(printed_modes(rules, 1).is_empty());
        assert!(printed_modes("• A\nOther ability\n• B", 2).is_empty());
        assert!(printed_modes("• \n• B", 2).is_empty());
    }
}
