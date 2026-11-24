mod cli;
mod config;
mod history;
mod inventory;
mod picker;
mod search;
mod selection;
mod ssh_config;
mod sync;

use std::env;
use std::error::Error;
use std::io::{self, IsTerminal};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

use clap::Parser;

use cli::Cli;
use config::Settings;
use history::History;
use selection::Choice;

const SSH_CONFIG: &str = ".ssh/config";
const INCLUDE_LINE: &str = "Include config.d/*";
const HISTORY: &str = "hop/history";

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("hop: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn Error>> {
    let home = home();
    let settings = config::load(&home)?;
    match cli.command {
        Some(cli::Command::Sync) => sync_profiles(&settings, &home),
        None => connect(&settings, &home, &cli.words, cli.all),
    }
}

fn connect(
    settings: &Settings,
    home: &Path,
    words: &[String],
    all_profiles: bool,
) -> Result<(), Box<dyn Error>> {
    let hosts = ssh_config::hosts(&home.join(SSH_CONFIG), home)?;
    let history_path = history_path(home);
    let mut history = History::load(&history_path).unwrap_or_else(|error| {
        eprintln!(
            "hop: ignoring the history in {}: {error}",
            history_path.display()
        );
        History::default()
    });
    let now = unix_time();

    let host = match selection::choose(&hosts, settings, words, all_profiles)? {
        Choice::Connect(host) => {
            eprintln!("hop: ssh {}", host.name);
            host
        }
        Choice::Pick { mut hosts, filter } => {
            history.rank(&mut hosts, now);
            if !io::stdin().is_terminal() {
                return Err("picking a host needs a terminal".into());
            }
            let Some(host) = picker::pick(&hosts, &filter)? else {
                return Ok(());
            };
            host
        }
    };

    history.record(&host.name, now);
    if let Err(error) = history.save(&history_path) {
        eprintln!(
            "hop: could not remember this visit in {}: {error}",
            history_path.display()
        );
    }
    Err(replace_with_ssh(&host.name).into())
}

fn history_path(home: &Path) -> PathBuf {
    env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/state"))
        .join(HISTORY)
}

fn unix_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn sync_profiles(settings: &Settings, home: &Path) -> Result<(), Box<dyn Error>> {
    let mut written = Vec::new();
    for (name, profile, inventories) in settings.synced_profiles() {
        let synced = sync::collect(name, inventories)?;
        sync::write(&profile.synced_file, &synced.text)?;
        println!(
            "{name}: {} hosts written to {}",
            synced.host_count,
            shortened(&profile.synced_file, home)
        );
        written.push(profile.synced_file.clone());
    }
    if written.is_empty() {
        return Err("no profile has inventories to sync; see hop --help".into());
    }

    let config = home.join(SSH_CONFIG);
    let included_sources: Vec<PathBuf> = ssh_config::hosts(&config, home)?
        .into_iter()
        .map(|host| host.source)
        .collect();
    if written.iter().any(|file| !included_sources.contains(file)) {
        eprintln!(
            "\n{} does not include these files yet. Add this line at the top:\n  {INCLUDE_LINE}",
            shortened(&config, home)
        );
    }
    Ok(())
}

fn shortened(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(inside_home) => format!("~/{}", inside_home.display()),
        Err(_) => path.display().to_string(),
    }
}

fn replace_with_ssh(host: &str) -> io::Error {
    Command::new("ssh").arg(host).exec()
}

fn home() -> PathBuf {
    env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}
