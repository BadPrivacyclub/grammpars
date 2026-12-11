use clap::{Parser, Subcommand, ValueEnum};
use grammpars::api::{read_session, write_session, SessionFormat};
use grammpars::td::tdesktop::MAX_ACCOUNTS;
use grammpars::td::TDesktop;
use std::path::{Path, PathBuf};

#[derive(Debug, Parser)]
#[command(
    version,
    about = "Convert Telegram Desktop, Telethon, Pyrogram, and grammers sessions"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Export an account from a Telegram Desktop tdata directory.
    Export {
        #[arg(long, value_name = "DIRECTORY")]
        tdata: PathBuf,
        #[arg(long, value_enum)]
        format: Format,
        /// Output file, or output directory with --all.
        #[arg(short, long, value_name = "PATH")]
        output: PathBuf,
        #[arg(long, default_value_t = 0, conflicts_with = "all")]
        account: u32,
        /// Export every account into its own file named after the user ID.
        #[arg(long)]
        all: bool,
        /// Environment variable containing the local tdata passcode.
        #[arg(long, default_value = "GRAMMPARS_PASSCODE")]
        passcode_env: String,
        /// API ID stored in a Pyrogram session.
        #[arg(long)]
        api_id: Option<i32>,
    },
    /// Import a Telethon, Pyrogram, or grammers session into a new tdata directory.
    Import {
        /// Session file; repeat to place several accounts into one tdata.
        #[arg(long, value_name = "FILE", required = true)]
        session: Vec<PathBuf>,
        #[arg(long, value_enum)]
        format: Format,
        #[arg(short, long, value_name = "DIRECTORY")]
        output: PathBuf,
        /// Telegram user ID, one per --session in the same order; optional when
        /// the sessions store it (Pyrogram).
        #[arg(long)]
        user_id: Vec<u64>,
        /// Allow writing into a non-empty output directory.
        #[arg(long)]
        force: bool,
        /// Environment variable containing the new local tdata passcode.
        #[arg(long, default_value = "GRAMMPARS_PASSCODE")]
        passcode_env: String,
    },
    /// Convert a session file between Telethon, Pyrogram, and grammers formats.
    Convert {
        #[arg(long, value_name = "FILE")]
        input: PathBuf,
        #[arg(long, value_enum)]
        from: Format,
        #[arg(short, long, value_name = "FILE")]
        output: PathBuf,
        #[arg(long, value_enum)]
        to: Format,
        /// API ID stored in a Pyrogram session.
        #[arg(long)]
        api_id: Option<i32>,
        /// Telegram user ID stored in a Pyrogram session.
        #[arg(long)]
        user_id: Option<u64>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum Format {
    Telethon,
    Pyrogram,
    Grammers,
}

impl From<Format> for SessionFormat {
    /// Converts the command line format selector into the library format type.
    fn from(value: Format) -> Self {
        match value {
            Format::Telethon => Self::Telethon,
            Format::Pyrogram => Self::Pyrogram,
            Format::Grammers => Self::Grammers,
        }
    }
}

/// Parses command line arguments, runs the requested conversion, and reports errors.
fn main() {
    if let Err(error) = run(Cli::parse()) {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

/// Executes a parsed command line request.
fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    match cli.command {
        Command::Export {
            tdata,
            format,
            output,
            account,
            all,
            passcode_env,
            api_id,
        } => {
            let passcode = std::env::var(passcode_env).unwrap_or_default();
            let mut desktop = TDesktop::new(tdata)?.with_passcode(passcode);
            desktop.load_tdata()?;
            if all {
                std::fs::create_dir_all(&output)?;
                for loaded in desktop.accounts() {
                    let mut data = desktop.session_data(loaded.index())?;
                    data.api_id = api_id;
                    let name = match data.user_id {
                        Some(id) => format!("{id}.session"),
                        None => format!("account{}.session", loaded.index()),
                    };
                    let path = output.join(name);
                    write_session(&path, format.into(), &data)?;
                    println!("exported account {} to {}", loaded.index(), path.display());
                }
            } else {
                let mut data = desktop.session_data(account)?;
                data.api_id = api_id;
                write_session(&output, format.into(), &data)?;
                println!("exported account {account} to {}", output.display());
            }
        }
        Command::Import {
            session,
            format,
            output,
            user_id,
            force,
            passcode_env,
        } => {
            if session.len() > MAX_ACCOUNTS {
                return Err(format!(
                    "{} sessions given, but Telegram Desktop supports at most {MAX_ACCOUNTS} accounts in one tdata",
                    session.len()
                )
                .into());
            }
            if !user_id.is_empty() && user_id.len() != session.len() {
                return Err("pass either no --user-id or one per --session".into());
            }
            ensure_output_directory(&output, force)?;
            let passcode = std::env::var(passcode_env).unwrap_or_default();
            let mut desktop = TDesktop::new(&output)?.with_passcode(passcode);
            for (position, path) in session.iter().enumerate() {
                let data = read_session(path, format.into())?;
                let id = match user_id.get(position).copied().or(data.user_id) {
                    Some(id) => id,
                    None => {
                        return Err(format!(
                            "{} does not store a user ID; pass --user-id",
                            path.display()
                        )
                        .into())
                    }
                };
                desktop.add_account(&data, id)?;
            }
            desktop.save_tdata()?;
            println!(
                "created tdata directory at {} with {} account(s)",
                output.display(),
                session.len()
            );
        }
        Command::Convert {
            input,
            from,
            output,
            to,
            api_id,
            user_id,
        } => {
            if input == output {
                return Err("input and output paths must differ".into());
            }
            if from == to && api_id.is_none() && user_id.is_none() {
                return Err("source and target formats are the same".into());
            }
            let mut data = read_session(&input, from.into())?;
            if api_id.is_some() {
                data.api_id = api_id;
            }
            if user_id.is_some() {
                data.user_id = user_id;
            }
            write_session(&output, to.into(), &data)?;
            println!("converted {} to {}", input.display(), output.display());
        }
    }
    Ok(())
}

/// Ensures that an import destination is safe to use under the selected policy.
fn ensure_output_directory(path: &Path, force: bool) -> Result<(), Box<dyn std::error::Error>> {
    if !path.exists() {
        return Ok(());
    }
    if !path.is_dir() {
        return Err(format!("output path {} is not a directory", path.display()).into());
    }
    if !force && path.read_dir()?.next().transpose()?.is_some() {
        return Err(format!(
            "output directory {} is not empty; pass --force to update it",
            path.display()
        )
        .into());
    }
    Ok(())
}
