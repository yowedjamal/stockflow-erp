use std::collections::HashMap;
use std::path::PathBuf;

use best_migrate::adapters::{CsvDir, HfsqlExport};
use best_migrate::{DryRunSink, EntityKind, Pipeline};

/// CLI: `best-migrate --source csv|hfsql --dir <path> [--entity client] [--apply]`
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut source = String::from("csv");
    let mut dir = PathBuf::from(".");
    let mut entity: Option<String> = None;
    let mut apply = false;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--source" => source = args.next().unwrap_or(source),
            "--dir" => dir = PathBuf::from(args.next().unwrap_or_default()),
            "--entity" => entity = args.next(),
            "--apply" => apply = true,
            _ => {}
        }
    }

    let adapter: Box<dyn best_migrate::SourceAdapter> = match source.as_str() {
        "csv" => Box::new(CsvDir {
            dir,
            delimiter: b',',
            map: HfsqlExport::entity_map(),
        }),
        "hfsql" => Box::new(HfsqlExport { dir }),
        other => {
            eprintln!("unknown source '{other}'. available: csv, hfsql");
            std::process::exit(2);
        }
    };

    let hint = entity.and_then(|e| serde_json::from_str::<EntityKind>(&format!("\"{e}\"")).ok());

    if !apply {
        let mut sink = DryRunSink { require_key: false };
        let mut pipe = Pipeline {
            source: &*adapter,
            sink: &mut sink,
        };
        let outcome = pipe.run(hint)?;
        println!("{}", serde_json::to_string_pretty(&outcome)?);
        println!("(dry run — pass --apply to write via server API sink)");
        return Ok(());
    }

    eprintln!("--apply requires the HTTP sink (next iteration); run without --apply for a dry run");
    Ok(())
}

#[allow(dead_code)]
fn _map(_m: HashMap<String, EntityKind>) {}
