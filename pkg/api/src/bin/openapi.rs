//! Print the OpenAPI document without starting a server, so the front end can be generated
//! at build time.

use clap::{Parser, ValueEnum};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Format {
    Json,
    Yaml,
}

#[derive(Parser, Debug)]
#[command(
    name = "amusic-openapi",
    version,
    about = "Print the amusic OpenAPI document"
)]
struct Args {
    #[arg(long, value_enum, default_value_t = Format::Json)]
    format: Format,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let doc = amusic_api::api::openapi();
    let text = match args.format {
        Format::Json => doc.to_pretty_json()?,
        Format::Yaml => doc.to_yaml()?,
    };
    println!("{text}");
    Ok(())
}
