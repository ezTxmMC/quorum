use quorum_core::threed::{BbModelInput, compile_bbmodel};
use std::io::{self, Read, Write};

fn main() {
    let mut input = String::new();
    if let Err(error) = io::stdin().read_to_string(&mut input) {
        eprintln!("Failed to read bbmodel stdin: {error}");
        std::process::exit(1);
    }
    let model: BbModelInput = match serde_json::from_str(&input) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("Invalid bbmodel JSON: {error}");
            std::process::exit(1);
        }
    };
    let compiled = compile_bbmodel(&model);
    let json = match serde_json::to_vec(&compiled) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("Failed to serialize compiled mesh: {error}");
            std::process::exit(1);
        }
    };
    if let Err(error) = io::stdout().write_all(&json) {
        eprintln!("Failed to write stdout: {error}");
        std::process::exit(1);
    }
}
