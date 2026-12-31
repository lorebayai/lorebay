use std::env;
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{ArgMatches, CommandFactory, FromArgMatches};

use crate::args::{Cli, Command, OutputMode};
use crate::constants::{GATED_COMMANDS, RUN_CREDENTIAL_ENV, SERVER_GROUP, SETUP_LINK_VERB};
use crate::error::{Failure, Result};
use crate::personal_token::TOKEN_ENV;

mod addressing;
mod agent_shell;
mod args;
mod cli_env;
mod commands;
mod constants;
mod credentials;
mod device;
mod error;
mod fresh;
mod http;
mod links;
mod login;
mod output;
mod personal_token;
mod unattended_run;
mod writes;

#[tokio::main]
async fn main() -> ExitCode {
    let arguments: Vec<_> = env::args_os().collect();
    let fallback = if arguments.iter().any(|arg| arg == "--json") {
        OutputMode::Json
    } else {
        OutputMode::Human
    };
    let (cli, matches) = match Cli::command()
        .try_get_matches_from(arguments.clone())
        .and_then(|matches| Cli::from_arg_matches(&matches).map(|cli| (cli, matches)))
    {
        Ok(parsed) => parsed,
        Err(error) if error.kind() == ErrorKind::DisplayHelp => {
            let error = match help_command().try_get_matches_from(arguments) {
                Err(help_error) => help_error,
                Ok(_) => error,
            };
            return finish(fallback, output::help(&error.to_string()).map(|()| 0));
        }
        Err(error) if error.kind() == ErrorKind::DisplayVersion => {
            return finish(fallback, output::help(&error.to_string()).map(|()| 0));
        }
        Err(error) => {
            return finish(fallback, Err(Failure::Usage(error.to_string())));
        }
    };
    let mode = if cli.json {
        OutputMode::Json
    } else {
        OutputMode::Human
    };
    let result = match cli.command {
        Some(Command::Unsupported(arguments)) => {
            return finish(fallback, Err(commands::unsupported(&arguments)));
        }
        Some(command) => run(mode, command, cli.namespace, cli.json, &matches).await,
        None => output::help(&help_command().render_help().to_string()).map(|()| 0),
    };
    finish(mode, result)
}

async fn run(
    mode: OutputMode,
    command: Command,
    namespace: Option<String>,
    json: bool,
    matches: &ArgMatches,
) -> Result<u8> {
    let mut outcome = commands::run(command, namespace, json, matches).await?;
    let ending = outcome.ending.take();
    let code = output::success(mode, outcome)?;
    if let Some(ending) = ending {
        ending.run().await?;
    }
    Ok(code)
}

fn help_command() -> clap::Command {
    let command = Cli::command();
    if env::var_os(RUN_CREDENTIAL_ENV).is_some()
        || env::var_os(TOKEN_ENV).is_some()
        || !matches!(agent_shell::read_pointer(), Ok(None))
    {
        return command;
    }
    let saved = credentials::Store::from_environment()
        .and_then(|store| store.read())
        .ok();
    let sign_in = saved.and_then(|saved| saved.on_current_server().first().copied().cloned());
    let Some(sign_in) = sign_in else {
        return command;
    };
    let gated: Vec<&str> = GATED_COMMANDS
        .iter()
        .filter(|(surfaces, _)| {
            !sign_in
                .surfaces
                .iter()
                .any(|listed| surfaces.contains(&listed.as_str()))
        })
        .flat_map(|(_, paths)| paths.iter().copied())
        .collect();
    command.mut_subcommands(|group| {
        let name = group.get_name().to_owned();
        let whole = gated.contains(&name.as_str())
            || (name == SERVER_GROUP && !sign_in.lists_command(SERVER_GROUP, SETUP_LINK_VERB));
        group
            .mut_subcommands(|verb| {
                let path = format!("{name} {}", verb.get_name());
                let hidden = whole || gated.contains(&path.as_str());
                verb.hide(hidden)
            })
            .hide(whole)
    })
}

fn finish(mode: OutputMode, result: Result<u8>) -> ExitCode {
    match result {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            let _ = output::failure(mode, &error);
            ExitCode::from(error.exit_code())
        }
    }
}
