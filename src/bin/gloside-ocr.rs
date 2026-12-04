//! Dedicated OCR child. Input frames use a decimal byte length, newline,
//! then exactly that many BMP bytes. Neither file names nor images are logged.
#[path = "../ocr/pipeline.rs"]
mod pipeline;
#[path = "../ocr/runtime.rs"]
mod runtime;
use pipeline::Result;
use std::{
    env, fs,
    io::{self, BufRead, Read, Write},
    path::PathBuf,
};
fn run() -> Result<()> {
    let gpu = match env::args().nth(1).as_deref() {
        Some("cpu") => false,
        Some("gpu") => true,
        _ => return Err("choose cpu or gpu"),
    };
    let dir = env::var_os("GLOSIDE_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Gloside")))
        .ok_or("missing model directory")?
        .join("ocr");
    let dictionary =
        fs::read_to_string(dir.join("chars.txt")).map_err(|_| "missing OCR alphabet")?;
    let alphabet: Vec<char> = std::iter::once('\0')
        .chain(dictionary.chars())
        .chain([' '])
        .collect();
    let rt = runtime::Runtime::open(&dir)?;
    let detector = rt.session(&dir.join("models/small_det/inference.onnx"), gpu)?;
    let recognizer = rt.session(&dir.join("models/small_rec/inference.onnx"), gpu)?;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    output
        .write_all(b"READY\n")
        .and_then(|_| output.flush())
        .map_err(|_| "pipe closed")?;
    loop {
        let mut header = String::new();
        if input
            .by_ref()
            .take(16)
            .read_line(&mut header)
            .map_err(|_| "frame header")?
            == 0
        {
            break;
        }
        if !header.ends_with('\n') {
            return Err("invalid frame header");
        }
        let len = header
            .trim_end()
            .parse::<usize>()
            .map_err(|_| "invalid frame length")?;
        if len > 256 * 1024 * 1024 + 4096 {
            return Err("frame too large");
        }
        let mut frame = vec![0; len];
        input
            .read_exact(&mut frame)
            .map_err(|_| "incomplete frame")?;
        let reply = match pipeline::recognize(&frame, &detector, &recognizer, &alphabet) {
            Ok(blocks) => serde_json::Value::Array(blocks),
            Err(error) => serde_json::json!({"error":error}),
        };
        writeln!(output, "{reply}")
            .and_then(|_| output.flush())
            .map_err(|_| "pipe closed")?;
    }
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("OCR worker: {error}");
        std::process::exit(1)
    }
}
