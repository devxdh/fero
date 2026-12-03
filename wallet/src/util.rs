use crate::core::{
    Config,
    FeeConfig,
    FeeType,
    Key,
    Recipient,
};
use anyhow::Result;
use std::panic;
use std::path::PathBuf;
use tracing::*;
use tracing_appender::rolling::{
    RollingFileAppender,
    Rotation,
};
use tracing_subscriber::{
    EnvFilter,
    fmt,
    prelude::*,
};

/// Initialize tracing to save logs into the data/logs/ folder
pub fn setup_tracing() -> Result<()> {
    std::fs::create_dir_all("data/logs")?;
    let file_appender =
        RollingFileAppender::new(Rotation::DAILY, "data/logs", "wallet.log");
    tracing_subscriber::registry()
        .with(fmt::layer().with_writer(file_appender))
        .with(
            EnvFilter::from_default_env()
                .add_directive(tracing::Level::TRACE.into()),
        )
        .init();
    Ok(())
}

/// Make sure tracing is able to log panics occurring in the wallet
pub fn setup_panic_hook() {
    panic::set_hook(Box::new(|panic_info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        error!("Application panicked!");
        error!("Panic info: {:?}", panic_info);
        error!("Backtrace: {:?}", backtrace);
    }));
}

/// Generate a dummy config
pub fn generate_dummy_config(path: &PathBuf) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let dummy_config = Config {
        my_keys: vec![Key {
            public: PathBuf::from("data/alice.pub.pem"),
            private: PathBuf::from("data/alice.priv.cbor"),
        }],
        contacts: vec![
            Recipient {
                name: "Alice".to_string(),
                key: PathBuf::from("data/alice.pub.pem"),
            },
            Recipient {
                name: "Bob".to_string(),
                key: PathBuf::from("data/bob.pub.pem"),
            },
        ],
        default_node: "127.0.0.1:9000".to_string(),
        fee_config: FeeConfig {
            fee_type: FeeType::Percent,
            value: 0.1,
        },
    };
    let config_str = toml::to_string_pretty(&dummy_config)?;
    std::fs::write(path, config_str)?;
    info!("Dummy config generated at: {}", path.display());
    Ok(())
}

/// Convert satoshis to a BTC string
pub fn sats_to_btc(sats: u64) -> String {
    let btc = sats as f64 / 100_000_000.0;
    format!("{:.8} BTC", btc)
}
