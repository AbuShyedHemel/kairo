// SPDX-License-Identifier: GPL-3.0-or-later

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "kairo",
    version,
    about = "Kairo — Lightweight modular Linux top-bar monitor and utility suite"
)]
pub struct Cli {
    /// Open unified control panel to a specific tab (system, clipboard, mixer, energy, tools)
    #[arg(long, value_name = "TAB")]
    pub panel: Option<String>,

    /// Open Features Hub & Settings directly
    #[arg(long)]
    pub settings: bool,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Print current live system telemetry snapshot
    Status {
        /// Output raw JSON
        #[arg(long)]
        json: bool,
    },
    /// Toggle Keep Awake (optional duration in minutes; 0 = indefinite)
    KeepAwake {
        #[arg(default_value_t = 30)]
        minutes: u32,
    },
    /// Toggle global microphone mute
    MicMute,
    /// Strip tracking parameters from a URL
    CleanUrl { url: String },
    /// Enable or disable a modular feature by ID
    Toggle { id: String, state: String },
}
