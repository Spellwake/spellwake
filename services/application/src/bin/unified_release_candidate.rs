//! Report exact Constructed and Limited program inputs from the unified profile,
//! or emit a cryptographically verified Standard Constructed AdmissionManifest + SQL seed.
use spellwake_application::native_game::{
    NativeProgramPool, export_local_standard_admission, inspect_release_candidate,
};
use std::{io, path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().and_then(|s| s.to_str()) == Some("--export-standard") {
        let paths: Vec<PathBuf> = args.into_iter().skip(1).map(PathBuf::from).collect();
        let [metadata, snapshot, vocabulary, cards_json, out_dir] = paths.as_slice() else {
            eprintln!(
                "usage: unified_release_candidate --export-standard METADATA SNAPSHOT VOCABULARY CARDS_JSON OUT_DIR"
            );
            return ExitCode::FAILURE;
        };
        let (metadata, snapshot, vocabulary, cards_json, out_dir) = (
            metadata.clone(),
            snapshot.clone(),
            vocabulary.clone(),
            cards_json.clone(),
            out_dir.clone(),
        );
        let handle = std::thread::Builder::new()
            .name("standard-manifest-export".to_owned())
            .stack_size(64 * 1024 * 1024)
            .spawn(move || {
                export_local_standard_admission(
                    &metadata,
                    &snapshot,
                    &vocabulary,
                    &cards_json,
                    &out_dir,
                )
                .map_err(|e| e.to_string())
            });
        return match handle.and_then(|h| h.join().map_err(|_| io::Error::other("export panicked")))
        {
            Ok(Ok(summary)) => {
                if serde_json::to_writer_pretty(io::stdout().lock(), &summary).is_ok() {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                }
            }
            Ok(Err(error)) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    let paths: Vec<_> = args.into_iter().map(PathBuf::from).collect();
    let [metadata, snapshot, vocabulary, rules, deck] = paths.as_slice() else {
        eprintln!("usage: unified_release_candidate METADATA SNAPSHOT VOCABULARY RULES DECK");
        return ExitCode::FAILURE;
    };
    match inspect_release_candidate(
        NativeProgramPool::KeywordGameplay,
        metadata,
        snapshot,
        vocabulary,
        rules,
        deck,
    ) {
        Ok(report) => {
            if serde_json::to_writer_pretty(io::stdout().lock(), &report).is_err()
                || report["deckConstruction"].get("Err").is_some()
            {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
