//! Emit the validated native creature vocabulary for the current Wizards rules.
use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = spellwake_application::automation_sync::creature_rules::live_input()?;
    std::io::stdout().lock().write_all(&bytes)?;
    Ok(())
}
