//! Windows local-inference sidecar for oats.
//!
//! The Tauri host launches this executable through the shared `ariso-stt` CLI
//! contract. This entry point only parses and dispatches commands; the Windows
//! inference implementations live in the focused modules below. Model downloads
//! are owned by the Tauri host, matching the macOS sidecar boundary.

mod audio;
mod live;
mod models;
mod notes;
mod transcribe;

use anyhow::{Result, anyhow, bail};
use notes::run_notes;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;
use transcribe::transcribe;

/// Keeps the human-facing help text beside the compatibility boundary it
/// documents. The supported surface intentionally remains smaller than a
/// general inference CLI because the Tauri host is its only production caller.
fn usage() -> &'static str {
    "ariso-stt Windows local inference sidecar\n\n\
     Contract:\n\
       ariso-stt --audio <path> --models <dir> --format json\n\
       ariso-stt live --models <dir>   (see live.rs)\n\
       ariso-stt notes --transcript <path> --models <dir>\n\
       ariso-stt notes --summarize --transcript <path> --models <dir>\n\
       ariso-stt notes --summaries <json> --models <dir>\n"
}

/// Converts rich internal errors into the process contract expected by the
/// Tauri host: stdout is reserved for successful payloads, stderr for diagnosis,
/// and any failure is represented by a stable non-zero exit.
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err:#}");
            ExitCode::from(2)
        }
    }
}

/// Dispatches the shared `ariso-stt` contract without taking ownership of model
/// downloads or recording storage. Those lifecycle concerns remain in the host
/// so macOS and Windows present the same application workflow.
fn run() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{}", usage());
        return Ok(());
    }

    match parse_args(&args)? {
        SidecarCommand::Notes { models, mode } => run_notes(&models, &mode),
        SidecarCommand::Live { models } => live::run_live(&models),
        SidecarCommand::Transcribe {
            audio,
            models,
            format,
        } => {
            if format != "json" {
                bail!("unsupported format {format:?}; expected json");
            }
            let output = transcribe(&audio, &models)?;
            println!("{}", serde_json::to_string(&output)?);
            Ok(())
        }
    }
}

#[derive(Debug, PartialEq)]
/// Gives the tiny CLI a typed boundary before it reaches inference code. Paths
/// remain opaque here; existence and bundle completeness are validated by the
/// model-specific modules that understand those layouts.
enum SidecarCommand {
    Notes { models: PathBuf, mode: NotesMode },
    /// Long-running: pieces of audio on stdin, one JSON line each on stdout.
    Live {
        models: PathBuf,
    },
    Transcribe {
        audio: PathBuf,
        models: PathBuf,
        format: String,
    },
}

/// What one `notes` run produces. The two preview modes serve live notes
/// during a recording (issue #123): the host summarizes each new part of the
/// transcript once, keeps those summaries, and combines them into notes after
/// every checkpoint. Both emit an empty title; the host titles a recording once,
/// from the full notes, after it stops.
#[derive(Debug, PartialEq)]
enum NotesMode {
    /// Notes and a title for a whole transcript.
    Full { transcript: PathBuf },
    /// A short summary of one part of a meeting still in progress.
    Summarize { transcript: PathBuf },
    /// Notes from a JSON array of part summaries, in meeting order.
    Combine { summaries: PathBuf },
}

/// Preserves the argv shape already used by the macOS sidecar and Rust caller.
/// This is intentionally not a shell parser, which keeps paths as argv values
/// and avoids platform-specific quoting behavior.
fn parse_args(args: &[String]) -> Result<SidecarCommand> {
    if args.first().is_some_and(|arg| arg == "notes") {
        let rest = &args[1..];
        let has = |flag: &str| rest.iter().any(|arg| arg == flag);
        // The merge mode it names was retired: the notes model could not
        // update notes in place. Fail rather than quietly write fresh notes.
        if has("--previous-notes") {
            bail!("--previous-notes is no longer supported");
        }
        let mode = match (has("--summaries"), has("--summarize")) {
            (true, _) if has("--transcript") => {
                bail!("--summaries and --transcript cannot be combined")
            }
            (true, true) => bail!("--summaries and --summarize cannot be combined"),
            (true, false) => NotesMode::Combine {
                summaries: required_path_arg(rest, "--summaries")?,
            },
            (false, true) => NotesMode::Summarize {
                transcript: required_path_arg(rest, "--transcript")?,
            },
            (false, false) => NotesMode::Full {
                transcript: required_path_arg(rest, "--transcript")?,
            },
        };
        return Ok(SidecarCommand::Notes {
            models: required_path_arg(rest, "--models")?,
            mode,
        });
    }

    if args.first().is_some_and(|arg| arg == "live") {
        return Ok(SidecarCommand::Live {
            models: required_path_arg(&args[1..], "--models")?,
        });
    }

    if args.iter().any(|arg| arg == "--audio") {
        return Ok(SidecarCommand::Transcribe {
            audio: required_path_arg(args, "--audio")?,
            models: required_path_arg(args, "--models")?,
            format: required_string_arg(args, "--format")?,
        });
    }

    bail!("{}", usage())
}

/// Marks path-valued arguments at the parsing boundary while leaving filesystem
/// policy to the command implementation. A transcript or model path may be
/// relative in tests even though production callers send absolute paths.
fn required_path_arg(args: &[String], flag: &str) -> Result<PathBuf> {
    Ok(PathBuf::from(required_string_arg(args, flag)?))
}

/// Centralizes required-value validation so both commands fail in the same
/// shape and the host can surface one consistent sidecar error contract.
fn required_string_arg(args: &[String], flag: &str) -> Result<String> {
    let pos = args
        .iter()
        .position(|arg| arg == flag)
        .ok_or_else(|| anyhow!("missing required {flag} argument"))?;
    args.get(pos + 1)
        .filter(|value| !value.starts_with("--"))
        .cloned()
        .ok_or_else(|| anyhow!("missing value for {flag}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_transcribe_contract() {
        let args = vec![
            "--audio".to_string(),
            "meeting.mp3".to_string(),
            "--models".to_string(),
            "models".to_string(),
            "--format".to_string(),
            "json".to_string(),
        ];
        assert_eq!(
            parse_args(&args).unwrap(),
            SidecarCommand::Transcribe {
                audio: PathBuf::from("meeting.mp3"),
                models: PathBuf::from("models"),
                format: "json".to_string(),
            }
        );
    }

    #[test]
    fn parses_live_contract() {
        let args = ["live", "--models", "models"].map(String::from);
        assert_eq!(
            parse_args(&args).unwrap(),
            SidecarCommand::Live {
                models: PathBuf::from("models"),
            }
        );
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn parses_notes_contract() {
        let args = args(&["notes", "--transcript", "transcript.md", "--models", "models"]);
        assert_eq!(
            parse_args(&args).unwrap(),
            SidecarCommand::Notes {
                models: PathBuf::from("models"),
                mode: NotesMode::Full {
                    transcript: PathBuf::from("transcript.md"),
                },
            }
        );
    }

    #[test]
    fn parses_the_summarize_contract() {
        let args = args(&[
            "notes", "--summarize", "--transcript", "part.md", "--models", "models",
        ]);
        assert_eq!(
            parse_args(&args).unwrap(),
            SidecarCommand::Notes {
                models: PathBuf::from("models"),
                mode: NotesMode::Summarize {
                    transcript: PathBuf::from("part.md"),
                },
            }
        );
    }

    #[test]
    fn parses_the_combine_contract() {
        let args = args(&["notes", "--summaries", "summaries.json", "--models", "models"]);
        assert_eq!(
            parse_args(&args).unwrap(),
            SidecarCommand::Notes {
                models: PathBuf::from("models"),
                mode: NotesMode::Combine {
                    summaries: PathBuf::from("summaries.json"),
                },
            }
        );
    }

    #[test]
    fn summaries_and_a_transcript_together_are_rejected() {
        // Ambiguous input must fail, not silently pick one mode.
        let args = args(&[
            "notes", "--summaries", "s.json", "--transcript", "t.md", "--models", "models",
        ]);
        assert!(parse_args(&args).is_err());
    }

    #[test]
    fn the_retired_merge_flag_is_rejected() {
        let args = args(&[
            "notes", "--transcript", "t.md", "--models", "models", "--previous-notes", "p.md",
        ]);
        assert!(parse_args(&args).is_err());
    }
}
