use crate::core::Core;
use crate::util::sats_to_btc;
use anyhow::Result;
use colored::Colorize;
use std::io::{
    self,
    Write,
};
use std::sync::Arc;
use tokio::io::{
    AsyncBufReadExt,
    BufReader,
};

#[derive(Clone, Copy)]
enum Unit {
    Btc,
    Sats,
}

fn parse_unit(s: &str) -> Option<Unit> {
    match s.trim().to_ascii_lowercase().as_str() {
        "" | "btc" | "b" => Some(Unit::Btc),
        "sats" | "sat" | "s" => Some(Unit::Sats),
        _ => None,
    }
}

fn to_sats(
    amount: f64,
    unit: Unit,
) -> u64 {
    match unit {
        Unit::Btc => (amount * 100_000_000.0).round() as u64,
        Unit::Sats => amount.round() as u64,
    }
}

fn print_banner(core: &Core) {
    println!();
    println!(
        "{}",
        "=========================================="
            .bright_cyan()
            .bold()
    );
    println!("{}", "          FERO BITCOIN WALLET".bright_cyan().bold());
    println!(
        "{}",
        "=========================================="
            .bright_cyan()
            .bold()
    );
    println!(
        "  {} {}",
        "Node:".dimmed(),
        core.config.default_node.bright_white()
    );
    println!(
        "  {} {}",
        "Keys loaded:".dimmed(),
        core.config.my_keys.len().to_string().bright_white()
    );
    println!(
        "  {} {}",
        "Contacts:".dimmed(),
        core.config.contacts.len().to_string().bright_white()
    );
    print_balance(core);
    println!();
    print_help();
}

fn print_balance(core: &Core) {
    let sats = core.get_balance();
    println!(
        "  {} {} {}",
        "Balance:".dimmed(),
        sats_to_btc(sats).bright_green().bold(),
        format!("({} sats)", sats).dimmed()
    );
}

fn print_help() {
    println!("{}", "Commands:".bright_yellow().bold());
    println!(
        "  {:<28} {}",
        "balance (b)".bright_cyan(),
        "Refresh UTXOs and show current balance"
    );
    println!(
        "  {:<28} {}",
        "send [name] [amt] [unit]".bright_cyan(),
        "Send coins (e.g. 'send Bob 10' or 'send Bob 50000 sats')"
    );
    println!(
        "  {:<28} {}",
        "contacts (c)".bright_cyan(),
        "List configured contacts"
    );
    println!(
        "  {:<28} {}",
        "keys (k)".bright_cyan(),
        "List configured key files"
    );
    println!(
        "  {:<28} {}",
        "refresh (r)".bright_cyan(),
        "Sync UTXOs from the node"
    );
    println!(
        "  {:<28} {}",
        "help (h)".bright_cyan(),
        "Show this help message"
    );
    println!(
        "  {:<28} {}",
        "quit (q)".bright_cyan(),
        "Exit the wallet"
    );
    println!();
}

fn print_contacts(core: &Core) {
    if core.config.contacts.is_empty() {
        println!("{}", "No contacts configured in wallet_config.toml.".yellow());
        return;
    }
    println!("{}", "Contacts:".bright_yellow().bold());
    for (idx, contact) in core.config.contacts.iter().enumerate() {
        println!(
            "  {}. {} {}",
            (idx + 1).to_string().bright_cyan(),
            contact.name.bright_white().bold(),
            format!("({})", contact.key.display()).dimmed()
        );
    }
}

fn print_keys(core: &Core) {
    if core.config.my_keys.is_empty() {
        println!("{}", "No keys configured in wallet_config.toml.".yellow());
        return;
    }
    println!("{}", "Your Keys:".bright_yellow().bold());
    for (idx, key) in core.config.my_keys.iter().enumerate() {
        println!(
            "  {}. {} {}",
            (idx + 1).to_string().bright_cyan(),
            key.public.display().to_string().bright_white(),
            format!("(priv: {})", key.private.display()).dimmed()
        );
    }
}

fn resolve_recipient<'a>(
    core: &'a Core,
    input: &str,
) -> Option<&'a str> {
    if let Ok(index) = input.parse::<usize>()
        && index >= 1
        && index <= core.config.contacts.len()
    {
        return Some(core.config.contacts[index - 1].name.as_str());
    }
    core.config
        .contacts
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case(input))
        .map(|c| c.name.as_str())
}

async fn read_prompt(
    reader: &mut BufReader<tokio::io::Stdin>,
    prompt: &str,
) -> Result<Option<String>> {
    print!("{}", prompt);
    io::stdout().flush()?;
    let mut line = String::new();
    let n = reader.read_line(&mut line).await?;
    if n == 0 {
        return Ok(None);
    }
    Ok(Some(line.trim().to_string()))
}

async fn handle_send(
    core: &Core,
    args: &[&str],
    reader: &mut BufReader<tokio::io::Stdin>,
) -> Result<()> {
    if let Err(e) = core.fetch_utxos().await {
        println!(
            "{} {}",
            "Warning: could not refresh UTXOs before sending:".yellow(),
            e
        );
    }

    let recipient_input = if let Some(arg) = args.first() {
        (*arg).to_string()
    } else {
        print_contacts(core);
        let Some(input) = read_prompt(
            reader,
            &format!("{} ", "Recipient (name or #):".bright_cyan()),
        )
        .await?
        else {
            return Ok(());
        };
        if input.is_empty() {
            println!("{}", "Cancelled.".yellow());
            return Ok(());
        }
        input
    };

    let Some(recipient) = resolve_recipient(core, &recipient_input) else {
        println!(
            "{} '{}'. Use '{}' to see valid names.",
            "✗ Unknown recipient".bright_red().bold(),
            recipient_input,
            "contacts".bright_cyan()
        );
        return Ok(());
    };

    let amount_str = if let Some(arg) = args.get(1) {
        (*arg).to_string()
    } else {
        let Some(input) =
            read_prompt(reader, &format!("{} ", "Amount:".bright_cyan())).await?
        else {
            return Ok(());
        };
        input
    };

    let Ok(amount) = amount_str.parse::<f64>() else {
        println!(
            "{} '{}'",
            "✗ Invalid amount:".bright_red().bold(),
            amount_str
        );
        return Ok(());
    };
    if amount <= 0.0 {
        println!("{}", "✗ Amount must be greater than 0.".bright_red().bold());
        return Ok(());
    }

    let unit = if let Some(arg) = args.get(2) {
        match parse_unit(arg) {
            Some(u) => u,
            None => {
                println!(
                    "{} '{}' (use 'btc' or 'sats')",
                    "✗ Invalid unit:".bright_red().bold(),
                    arg
                );
                return Ok(());
            }
        }
    } else if args.len() >= 2 {
        Unit::Btc
    } else {
        let Some(unit_input) = read_prompt(
            reader,
            &format!("{} ", "Unit [btc/sats] (default btc):".bright_cyan()),
        )
        .await?
        else {
            return Ok(());
        };
        match parse_unit(&unit_input) {
            Some(u) => u,
            None => {
                println!(
                    "{} '{}' (use 'btc' or 'sats')",
                    "✗ Invalid unit:".bright_red().bold(),
                    unit_input
                );
                return Ok(());
            }
        }
    };

    let amount_sats = to_sats(amount, unit);
    println!(
        "{} {} {} {}...",
        "-> Sending".bright_yellow(),
        sats_to_btc(amount_sats).bright_green().bold(),
        format!("({} sats)", amount_sats).dimmed(),
        format!("to {}", recipient).bright_white()
    );

    match core.send_transaction_async(recipient, amount_sats) {
        Ok(()) => {
            println!(
                "{}",
                "✓ Transaction created and submitted to node!"
                    .bright_green()
                    .bold()
            );
        }
        Err(e) => {
            println!("{} {}", "✗ Failed to send transaction:".bright_red().bold(), e);
        }
    }
    Ok(())
}

/// Initialize and run the colored interactive text-based wallet interface.
pub async fn run_ui(core: Arc<Core>) -> Result<()> {
    if let Err(e) = core.fetch_utxos().await {
        println!(
            "{} {}",
            "Warning: initial UTXO sync failed:".yellow(),
            e
        );
    }

    print_banner(&core);

    let mut reader = BufReader::new(tokio::io::stdin());
    loop {
        let Some(line) = read_prompt(
            &mut reader,
            &format!("{} ", "wallet>".bright_cyan().bold()),
        )
        .await?
        else {
            break;
        };

        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.is_empty() {
            continue;
        }

        match parts[0].to_ascii_lowercase().as_str() {
            "balance" | "b" => {
                if let Err(e) = core.fetch_utxos().await {
                    println!("{} {}", "✗ Refresh failed:".bright_red().bold(), e);
                }
                print_balance(&core);
            }
            "refresh" | "r" => match core.fetch_utxos().await {
                Ok(()) => {
                    println!("{}", "✓ UTXOs synced from node.".bright_green());
                    print_balance(&core);
                }
                Err(e) => {
                    println!("{} {}", "✗ Refresh failed:".bright_red().bold(), e);
                }
            },
            "send" | "s" => {
                handle_send(&core, &parts[1..], &mut reader).await?;
            }
            "contacts" | "c" => print_contacts(&core),
            "keys" | "k" => print_keys(&core),
            "help" | "h" | "?" => print_help(),
            "quit" | "exit" | "q" => {
                println!("{}", "Goodbye!".bright_cyan());
                break;
            }
            other => {
                println!(
                    "{} '{}'. Type '{}' for commands.",
                    "Unknown command:".red(),
                    other,
                    "help".bright_cyan()
                );
            }
        }
    }

    Ok(())
}
