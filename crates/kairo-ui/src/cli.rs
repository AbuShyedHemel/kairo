// SPDX-License-Identifier: GPL-3.0-or-later

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "kairo",
    version,
    about = "Kairo — Lightweight modular Linux top-bar monitor and utility suite"
)]
pub struct Cli {
    /// Open unified control panel to a specific tab (system, ai, clipboard, mixer, energy, tools, topbar, settings)
    #[arg(long, value_name = "TAB")]
    pub panel: Option<String>,

    /// Open Top Bar configuration tab directly
    #[arg(long)]
    pub topbar: bool,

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
    /// List, show, or hide top-bar items
    Topbar {
        #[command(subcommand)]
        action: TopbarAction,
    },
}

#[derive(Debug, Subcommand)]
pub enum TopbarAction {
    /// List all top-bar widget IDs and whether each is visible
    List,
    /// Show a widget on the top bar (e.g. cpu, memory, temperature, network-down, network-up, disk, battery, keep-awake, mic-mute, clipboard)
    Show { id: String },
    /// Hide a widget from the top bar
    Hide { id: String },
}
