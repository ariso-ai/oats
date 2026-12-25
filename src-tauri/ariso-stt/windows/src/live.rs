//! `ariso-stt live`: transcribe many short pieces of one recording without
//! reloading the model for each. The host decides where to cut the audio.
//!
//! stdin:  repeated frames of [u32 LE byte count][i16 LE mono 16 kHz samples]
//! stdout: one JSON line per event: `{"ready":true}` once the model is loaded,
//!         then exactly one `{"text":"..."}` or `{"error":"..."}` per frame
//!
//! EOF on stdin ends the process, so it can never outlive the host. Output is
//! text only: speaker labels come from the full pass after Stop.

use crate::transcribe::{create_recognizer, recognize_text};
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::io::{ErrorKind, Read, Write};
use std::path::Path;

const SAMPLE_RATE: i32 = 16_000;
/// Larger than any piece the host sends; a bigger count means a corrupt stream.
const MAX_FRAME_BYTES: usize = 16_000 * 2 * 120;

pub(crate) fn run_live(models: &Path) -> Result<()> {
    let recognizer = create_recognizer(models)?;
    serve(std::io::stdin().lock(), std::io::stdout().lock(), |samples| {
        recognize_text(&recognizer, SAMPLE_RATE, samples)
    })
}

fn serve(
    mut input: impl Read,
    mut output: impl Write,
    mut transcribe: impl FnMut(&[f32]) -> Result<Option<String>>,
) -> Result<()> {
    send(&mut output, json!({ "ready": true }))?;
    while let Some(samples) = read_frame(&mut input)? {
        let reply = match transcribe(&samples) {
            Ok(text) => json!({ "text": text.unwrap_or_default() }),
            Err(error) => json!({ "error": format!("{error:#}") }),
        };
        send(&mut output, reply)?;
    }
    Ok(())
}

fn send(output: &mut impl Write, reply: Value) -> Result<()> {
    writeln!(output, "{reply}")?;
    output.flush()?;
    Ok(())
}

/// The next frame's samples, or `None` once the host has closed stdin.
fn read_frame(input: &mut impl Read) -> Result<Option<Vec<f32>>> {
    let mut header = [0; 4];
    match input.read_exact(&mut header) {
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Ok(None),
        result => result?,
    }
    let count = u32::from_le_bytes(header) as usize;
    if count > MAX_FRAME_BYTES || count % 2 != 0 {
        bail!("invalid live frame of {count} bytes");
    }
    let mut body = vec![0; count];
    input.read_exact(&mut body)?;
    Ok(Some(
        body.chunks_exact(2)
            .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0)
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;

    #[test]
    fn answers_every_frame_in_order_until_stdin_closes() {
        let input = [&[2, 0, 0, 0, 0, 0x40][..], &[4, 0, 0, 0, 0, 0, 0, 0x80][..]].concat();
        let mut output = Vec::new();
        let mut seen = Vec::new();
        serve(&input[..], &mut output, |samples| {
            seen.push(samples.to_vec());
            if seen.len() == 1 {
                Ok(Some("hi".to_string()))
            } else {
                Err(anyhow!("boom"))
            }
        })
        .unwrap();
        assert_eq!(seen, [vec![0.5], vec![0.0, -1.0]]);
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "{\"ready\":true}\n{\"text\":\"hi\"}\n{\"error\":\"boom\"}\n"
        );
    }

    #[test]
    fn rejects_an_oversized_frame() {
        assert!(read_frame(&mut &[0xFF, 0xFF, 0xFF, 0x7F][..]).is_err());
    }
}
