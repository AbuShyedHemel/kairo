// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::{Result, bail};
use kairo_core::metrics::{ListeningPort, ProcessInfo};
use kairo_platform::ProcessBackend;
use std::collections::HashMap;
use std::fs;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::os::unix::fs::MetadataExt;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A previous sample older than this is too coarse to be meaningful as "current" CPU%.
const STALE_SAMPLE: Duration = Duration::from_secs(20);
/// Window used to establish a baseline when no recent sample exists.
const BASELINE_WINDOW: Duration = Duration::from_millis(350);

type TickSample = (Instant, u64, HashMap<i32, u64>);

#[derive(Default)]
pub struct LinuxProcessBackend {
    prev_proc_ticks: Mutex<Option<TickSample>>,
}

fn sample_all_ticks() -> HashMap<i32, u64> {
    let mut map = HashMap::new();
    let Ok(dir) = fs::read_dir("/proc") else {
        return map;
    };
    for entry in dir.filter_map(Result::ok) {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<i32>().ok())
        else {
            continue;
        };
        if let Ok(raw) = fs::read_to_string(entry.path().join("stat"))
            && let Some((_, _, ticks, _)) = parse_pid_stat(&raw)
        {
            map.insert(pid, ticks);
        }
    }
    map
}

/// `comm` is truncated to 15 bytes by the kernel; recover the real executable name
/// from `cmdline` when it looks cut off (e.g. "gnome-shell-cal" → "gnome-shell-calendar-server").
fn full_process_name(pid: i32, comm: String) -> String {
    if comm.len() < 15 {
        return comm;
    }
    let Ok(raw) = fs::read(format!("/proc/{pid}/cmdline")) else {
        return comm;
    };
    let argv0 = raw.split(|b| *b == 0).next().unwrap_or_default();
    let base = String::from_utf8_lossy(argv0);
    let base = base.rsplit('/').next().unwrap_or_default();
    if base.starts_with(&comm) {
        base.to_string()
    } else {
        comm
    }
}

impl LinuxProcessBackend {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ProcessBackend for LinuxProcessBackend {
    fn top_processes(&self, limit: usize) -> Result<Vec<ProcessInfo>> {
        let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64;
        let total_cpu_ticks = read_total_cpu_ticks().unwrap_or(1);

        let mut guard = self.prev_proc_ticks.lock().unwrap();
        // Without a recent previous sample every process would read 0% CPU (the old
        // behaviour on first open). Take a short baseline so the very first list is real.
        let mut total_cpu_ticks = total_cpu_ticks;
        if guard
            .as_ref()
            .is_none_or(|(at, _, _)| at.elapsed() > STALE_SAMPLE)
        {
            *guard = Some((Instant::now(), total_cpu_ticks, sample_all_ticks()));
            std::thread::sleep(BASELINE_WINDOW);
            total_cpu_ticks = read_total_cpu_ticks().unwrap_or(1);
        }
        let (_, prev_total, prev_map) = guard.take().unwrap_or((Instant::now(), 0, HashMap::new()));
        let cpu_delta = total_cpu_ticks.saturating_sub(prev_total).max(1);

        let mut next_map = HashMap::new();
        let mut procs = Vec::new();
        let num_cpus = std::thread::available_parallelism()
            .map(|n| n.get() as f32)
            .unwrap_or(1.0);

        for entry in fs::read_dir("/proc")? {
            let Ok(entry) = entry else { continue };
            let fname = entry.file_name();
            let Some(pid_str) = fname.to_str() else {
                continue;
            };
            let Ok(pid) = pid_str.parse::<i32>() else {
                continue;
            };

            let stat_path = entry.path().join("stat");
            let Ok(stat_raw) = fs::read_to_string(&stat_path) else {
                continue;
            };
            let Some((name, state, proc_ticks, rss_pages)) = parse_pid_stat(&stat_raw) else {
                continue;
            };

            next_map.insert(pid, proc_ticks);
            let cpu_pct = if prev_total > 0
                && let Some(&old_ticks) = prev_map.get(&pid)
            {
                let d = proc_ticks.saturating_sub(old_ticks) as f32;
                (d / cpu_delta as f32) * 100.0 * num_cpus
            } else {
                0.0
            };

            procs.push(ProcessInfo {
                pid,
                name,
                cpu_pct: cpu_pct.clamp(0.0, 100.0 * num_cpus),
                memory_bytes: rss_pages.saturating_mul(page_size),
                state,
            });
        }

        *guard = Some((Instant::now(), total_cpu_ticks, next_map));
        drop(guard);

        procs.sort_by(|a, b| {
            b.cpu_pct
                .partial_cmp(&a.cpu_pct)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.memory_bytes.cmp(&a.memory_bytes))
        });
        procs.truncate(limit);
        for p in &mut procs {
            p.name = full_process_name(p.pid, std::mem::take(&mut p.name));
        }
        Ok(procs)
    }

    fn kill_process(&self, pid: i32, force: bool) -> Result<()> {
        if pid <= 1 {
            bail!("Refusing to signal PID {pid}");
        }
        let my_uid = unsafe { libc::getuid() };
        let proc_meta = fs::metadata(format!("/proc/{pid}"))?;
        if proc_meta.uid() != my_uid {
            bail!(
                "Refusing to signal process owned by UID {}",
                proc_meta.uid()
            );
        }
        let sig = if force { libc::SIGKILL } else { libc::SIGTERM };
        let rc = unsafe { libc::kill(pid, sig) };
        if rc != 0 {
            bail!(
                "kill({pid}, {sig}) failed: {}",
                std::io::Error::last_os_error()
            );
        }
        Ok(())
    }

    fn listening_ports(&self) -> Result<Vec<ListeningPort>> {
        let inode_map = build_user_socket_inode_map();
        let mut ports = Vec::new();

        for (proto, path, is_tcp, is_v6) in [
            ("TCP", "/proc/net/tcp", true, false),
            ("TCP6", "/proc/net/tcp6", true, true),
            ("UDP", "/proc/net/udp", false, false),
            ("UDP6", "/proc/net/udp6", false, true),
        ] {
            if let Ok(raw) = fs::read_to_string(path) {
                parse_proc_net_sockets(&raw, proto, is_tcp, is_v6, &inode_map, &mut ports);
            }
        }

        ports.sort_by_key(|p| (p.port, p.protocol.clone()));
        Ok(ports)
    }
}

fn read_total_cpu_ticks() -> Option<u64> {
    let raw = fs::read_to_string("/proc/stat").ok()?;
    let line = raw.lines().next()?;
    let sum: u64 = line
        .split_whitespace()
        .skip(1)
        .filter_map(|s| s.parse::<u64>().ok())
        .take(8)
        .sum();
    Some(sum)
}

fn parse_pid_stat(raw: &str) -> Option<(String, String, u64, u64)> {
    let open = raw.find('(')?;
    let close = raw.rfind(')')?;
    if close <= open {
        return None;
    }
    let name = raw[open + 1..close].to_string();
    let rest: Vec<&str> = raw[close + 2..].split_whitespace().collect();
    if rest.len() < 22 {
        return None;
    }
    let state = rest[0].to_string();
    let utime: u64 = rest[11].parse().ok()?;
    let stime: u64 = rest[12].parse().ok()?;
    let rss_pages: u64 = rest[21].parse().ok()?;
    Some((name, state, utime + stime, rss_pages))
}

fn build_user_socket_inode_map() -> HashMap<u64, (i32, String)> {
    let mut map = HashMap::new();
    let my_uid = unsafe { libc::getuid() };
    let Ok(entries) = fs::read_dir("/proc") else {
        return map;
    };

    for entry in entries.filter_map(Result::ok) {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<i32>() else {
            continue;
        };
        let Ok(meta) = entry.metadata() else { continue };
        if meta.uid() != my_uid {
            continue;
        }
        let comm = fs::read_to_string(entry.path().join("comm"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| pid.to_string());

        let Ok(fds) = fs::read_dir(entry.path().join("fd")) else {
            continue;
        };
        for fd in fds.filter_map(Result::ok) {
            if let Ok(target) = fs::read_link(fd.path())
                && let Some(s) = target.to_str()
                && let Some(inner) = s.strip_prefix("socket:[").and_then(|v| v.strip_suffix(']'))
                && let Ok(inode) = inner.parse::<u64>()
            {
                map.insert(inode, (pid, comm.clone()));
            }
        }
    }
    map
}

fn parse_proc_net_sockets(
    raw: &str,
    proto: &str,
    is_tcp: bool,
    is_v6: bool,
    inode_map: &HashMap<u64, (i32, String)>,
    out: &mut Vec<ListeningPort>,
) {
    for line in raw.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 10 {
            continue;
        }
        let state = cols[3];
        if is_tcp && state != "0A" {
            continue;
        }
        let Some((addr_hex, port_hex)) = cols[1].split_once(':') else {
            continue;
        };
        let Ok(port) = u16::from_str_radix(port_hex, 16) else {
            continue;
        };
        if port == 0 {
            continue;
        }
        let local_addr = decode_hex_addr(addr_hex, is_v6);
        let inode = cols[9].parse::<u64>().unwrap_or(0);
        let (pid, process_name) = match inode_map.get(&inode) {
            Some((p, n)) => (Some(*p), Some(n.clone())),
            None => (None, None),
        };
        out.push(ListeningPort {
            protocol: proto.to_string(),
            local_addr,
            port,
            pid,
            process_name,
        });
    }
}

fn decode_hex_addr(hex: &str, is_v6: bool) -> String {
    if !is_v6 && hex.len() == 8 {
        if let Ok(raw) = u32::from_str_radix(hex, 16) {
            // /proc/net/tcp stores little-endian on x86_64/arm64 LE
            let ip = Ipv4Addr::from(u32::from_be(raw));
            return ip.to_string();
        }
    } else if is_v6 && hex.len() == 32 {
        let mut bytes = [0u8; 16];
        let mut ok = true;
        for (i, chunk) in hex.as_bytes().chunks(8).enumerate() {
            if let Ok(s) = std::str::from_utf8(chunk)
                && let Ok(word) = u32::from_str_radix(s, 16)
            {
                bytes[i * 4..(i + 1) * 4].copy_from_slice(&word.to_le_bytes());
            } else {
                ok = false;
                break;
            }
        }
        if ok {
            return Ipv6Addr::from(bytes).to_string();
        }
    }
    hex.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_net_tcp_listening_sockets() {
        let sample = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 424242 1 00000000 100 0 0 10 0\n   1: 0100007F:0050 0100007F:9999 01 00000000:00000000 00:00000000 00000000  1000        0 111111 1 00000000 100 0 0 10 0\n";
        let mut inodes = HashMap::new();
        inodes.insert(424242, (1234, "python3".to_string()));
        let mut out = Vec::new();
        parse_proc_net_sockets(sample, "TCP", true, false, &inodes, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].port, 8080);
        assert_eq!(out[0].local_addr, "127.0.0.1");
        assert_eq!(out[0].pid, Some(1234));
    }
}
