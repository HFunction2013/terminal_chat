use anyhow::Result;
use base64::{Engine as _, engine::general_purpose};
use clap::Command;
use clap_complete::engine::complete;
use cli_core_types::{
    GetAllPluginsFn, GetCurrentLangFn, IsInCmdFn, IsNamespaceActiveFn, LoadPluginFn,
    MountNamespaceFn, PluginMetadata, RunCommandFn, SetInterruptedFn,
    plugin_fn_types::ListRemoteDirFn,
};
#[cfg(not(debug_assertions))]
use crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    execute,
};
use figlet_rs::FIGlet;
use indicatif::{ProgressBar, ProgressStyle};
#[cfg(unix)]
use libc::{SIGTSTP, signal};
use libloading::{Library, Symbol};
use lolcat::{Config, Printer, choose_color_mode, initial_offset};
use rand::Rng;
use rustyline::{
    Context, Editor, ExternalPrinter, Helper,
    completion::{Completer, Pair},
    error::ReadlineError,
    highlight::Highlighter,
    hint::Hinter,
    validate::Validator,
};
use safer_ffi::prelude::*;
use sha2::{Digest, Sha256};
use shell_words::split;
use std::{
    ffi::OsString,
    io::{self, IsTerminal, stdout},
    mem::ManuallyDrop,
    path::Path,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::Duration,
};
use which_dylib::{FindError, FindLibBuilder};

include!("main_core.rs");
include!("main_repl.rs");
include!("main_entry.rs");

#[cfg(test)]
mod tests;
