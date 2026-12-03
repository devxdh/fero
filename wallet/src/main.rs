use anyhow::Result;
use clap::{
    Parser,
    Subcommand,
};
use std::path::PathBuf;
use std::sync::Arc;
use tracing::{
    debug,
    info,
};

mod core;
mod tasks;
mod ui;
mod util;

use core::Core;
use tasks::{
    handle_transactions,
    update_utxos,
};
use ui::run_ui;
use util::{
    generate_dummy_config,
    setup_panic_hook,
    setup_tracing,
};

#[derive(Parser)]
#[command(author, version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
    #[arg(short, long, value_name = "FILE", default_value_os_t = PathBuf::from("data/wallet_config.toml"))]
    config: PathBuf,
    #[arg(short, long, value_name = "ADDRESS")]
    node: Option<String>,
}

#[derive(Subcommand)]
enum Commands {
    GenerateConfig {
        #[arg(short, long, value_name = "FILE", default_value_os_t = PathBuf::from("data/wallet_config.toml"))]
        output: PathBuf,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    setup_tracing()?;
    setup_panic_hook();
    info!("Starting wallet application");
    let cli = Cli::parse();
    match &cli.command {
        Some(Commands::GenerateConfig { output }) => {
            debug!("Generating dummy config at: {:?}", output);
            return generate_dummy_config(output);
        }
        None => (),
    }

    info!("Loading config from: {:?}", cli.config);
    let mut core = Core::load(cli.config.clone()).await?;
    if let Some(node) = cli.node {
        info!("Overriding default node with: {}", node);
        core.config.default_node = node;
    }

    let (tx_sender, tx_receiver) = kanal::bounded(10);
    core.tx_sender = tx_sender;
    let core = Arc::new(core);

    info!("Starting background tasks");
    tokio::select! {
        res = run_ui(core.clone()) => {
            if let Err(e) = res {
                eprintln!("Wallet UI error: {e}");
            }
        }
        _ = update_utxos(core.clone()).await => (),
        _ = handle_transactions(tx_receiver.clone_async(), core.clone()).await => (),
    }

    info!("Application shutting down");
    Ok(())
}
