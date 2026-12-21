use std::env;
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{CommandFactory, FromArgMatches};

use crate::args::{Cli, Command, OutputMode};
use crate::constants::{
    AUDIT_GROUP, AUDIT_LOG_SURFACE, PIN_GROUP, PINS_SURFACE, WEB_API_GROUPS, WEB_API_SURFACE,
};
use crate::error::{Failure, Result};

mod addressing;
mod args;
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
        Some(command) => commands::run(command, cli.namespace, cli.json, &matches)
            .await
            .and_then(|outcome| output::success(mode, outcome)),
        None => output::help(&help_command().render_help().to_string()).map(|()| 0),
    };
    finish(mode, result)
}

fn help_command() -> clap::Command {
    let mut command = Cli::command();
    let saved = credentials::Store::from_environment()
        .and_then(|store| store.read())
        .ok();
    let sign_in = saved.and_then(|saved| {
        saved
            .sign_ins
            .into_iter()
            .rev()
            .find(|entry| Some(&entry.bases.api) == saved.current_server.as_ref())
    });
    if sign_in.as_ref().is_some_and(|entry| {
        !entry
            .surfaces
            .iter()
            .any(|surface| surface == AUDIT_LOG_SURFACE)
    }) {
        command = command.mut_subcommand(AUDIT_GROUP, |command| command.hide(true));
    }
    if sign_in
        .as_ref()
        .is_some_and(|entry| !entry.surfaces.iter().any(|surface| surface == PINS_SURFACE))
    {
        command = command.mut_subcommand(PIN_GROUP, |command| command.hide(true));
    }
    if sign_in.is_some_and(|entry| {
        !entry
            .surfaces
            .iter()
            .any(|surface| surface == WEB_API_SURFACE)
    }) {
        WEB_API_GROUPS.into_iter().fold(command, |command, name| {
            command.mut_subcommand(name, |command| command.hide(true))
        })
    } else {
        command
    }
}

fn finish(mode: OutputMode, result: Result<u8>) -> ExitCode {
    match result {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            output::failure(mode, &error);
            ExitCode::from(error.exit_code())
        }
    }
}
