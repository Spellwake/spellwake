//! Emit release-review source metadata from the guarded Commander registry.
use spellwake_application::native_game::{NativeProgramPool, NativeProgramSource};
use std::{error::Error, fs, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (dynamic, metadata, snapshot, vocabulary) = match args.as_slice() {
        [flag, metadata, snapshot, vocabulary] if flag == "--dynamic" => {
            (true, metadata.clone(), snapshot.clone(), vocabulary.clone())
        }
        [metadata, snapshot, vocabulary] => (
            false,
            metadata.clone(),
            snapshot.clone(),
            vocabulary.clone(),
        ),
        _ => {
            return Err(
                "usage: commander_release_candidate [--dynamic] METADATA CATALOGUE VOCABULARY"
                    .into(),
            );
        }
    };
    let worker = std::thread::Builder::new()
        .name("commander-release-candidate".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || -> Result<String, String> {
            let pool = if dynamic {
                NativeProgramPool::DynamicCatalog
            } else {
                NativeProgramPool::KeywordGameplay
            };
            let source = NativeProgramSource::from_bytes(
                pool,
                &fs::read(Path::new(&metadata)).map_err(|e| e.to_string())?,
                fs::read(Path::new(&snapshot)).map_err(|e| e.to_string())?,
                &fs::read(Path::new(&vocabulary)).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            let output = if dynamic {
                source.commander_dynamic_catalog_source()
            } else {
                source.commander_pilot_source()
            }
            .map_err(|e| e.to_string())?;
            Ok(output.to_string())
        })?;
    let json = worker
        .join()
        .map_err(|_| "commander release candidate worker panicked")?
        .map_err(|e| -> Box<dyn Error> { e.into() })?;
    println!("{json}");
    Ok(())
}
