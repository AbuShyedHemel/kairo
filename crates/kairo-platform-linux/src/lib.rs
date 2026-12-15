// SPDX-License-Identifier: GPL-3.0-or-later

pub mod audio;
pub mod display;
pub mod processes;
pub mod telemetry;
pub mod tools;

pub use audio::LinuxAudioBackend;
pub use display::LinuxDisplayBackend;
pub use processes::LinuxProcessBackend;
pub use telemetry::LinuxTelemetry;
pub use tools::LinuxPowerAndTools;
