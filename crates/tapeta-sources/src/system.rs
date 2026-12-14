//! System statistics: a thin adapter over [`sysinfo`] (CPU, memory, disks,
//! network, sensors, processes) and [`amdgpu_sysfs`] (AMD GPU).
//!
//! [`Sampler::sample`] is meant to be called every ~2 s; rates are computed
//! by the libraries from the previous refresh.

use std::path::PathBuf;
use std::time::Instant;

use amdgpu_sysfs::gpu_handle::GpuHandle;
use sysinfo::{
    Components, CpuRefreshKind, Disks, MemoryRefreshKind, Networks, ProcessRefreshKind,
    ProcessesToUpdate, RefreshKind, System, UpdateKind,
};

/// One snapshot of the system.
#[derive(Debug, Clone, Default)]
pub struct SystemSnapshot {
    /// Total CPU busy fraction, 0..=1.
    pub cpu_total: f64,
    /// Per-logical-core busy fraction.
    pub cpu_cores: Vec<f64>,
    /// Average core frequency in GHz.
    pub cpu_freq_ghz: f64,
    /// CPU temperature in °C.
    pub cpu_temp: Option<f64>,
    /// 1, 5 and 15 minute load averages.
    pub load: [f64; 3],
    /// Uptime in seconds.
    pub uptime_secs: u64,
    /// Number of processes.
    pub processes: usize,
    /// Memory in bytes: (used, total).
    pub mem: (u64, u64),
    /// Swap in bytes: (used, total).
    pub swap: (u64, u64),
    /// Hottest RAM module in °C.
    pub ram_temp: Option<f64>,
    /// Discrete AMD GPU, if found.
    pub gpu: Option<GpuSnapshot>,
    /// Network receive rate, bytes/s.
    pub net_rx: f64,
    /// Network transmit rate, bytes/s.
    pub net_tx: f64,
    /// Disk read rate, bytes/s.
    pub disk_read: f64,
    /// Disk write rate, bytes/s.
    pub disk_write: f64,
    /// Hottest `NVMe` drive in °C.
    pub nvme_temp: Option<f64>,
    /// Mounted filesystems.
    pub filesystems: Vec<FsUsage>,
    /// Processes using the most CPU.
    pub top: Vec<ProcessUsage>,
}

/// GPU statistics.
#[derive(Debug, Clone, Default)]
pub struct GpuSnapshot {
    /// Busy fraction, 0..=1.
    pub busy: f64,
    /// VRAM in bytes: (used, total).
    pub vram: (u64, u64),
    /// Edge temperature in °C.
    pub temp: Option<f64>,
    /// Junction (hotspot) temperature in °C.
    pub temp_hotspot: Option<f64>,
    /// Power draw in watts.
    pub power_w: Option<f64>,
    /// Fan speed in RPM.
    pub fan_rpm: Option<u32>,
}

/// Usage of one mounted filesystem.
#[derive(Debug, Clone)]
pub struct FsUsage {
    /// Mount point.
    pub mount: String,
    /// Bytes used.
    pub used: u64,
    /// Bytes total.
    pub total: u64,
}

/// CPU and memory use of one process.
#[derive(Debug, Clone)]
pub struct ProcessUsage {
    /// Process name.
    pub name: String,
    /// CPU use; 1.0 = one full core.
    pub cpu: f64,
    /// Resident memory in bytes.
    pub rss: u64,
}

/// Owns the library handles between samples.
pub struct Sampler {
    sys: System,
    components: Components,
    disks: Disks,
    networks: Networks,
    gpu: Option<GpuHandle>,
    last: Instant,
    slow_at: Option<Instant>,
}

/// How often processes and temperature sensors are refreshed.
const SLOW_EVERY: std::time::Duration = std::time::Duration::from_secs(10);

impl Sampler {
    /// Creates a sampler and discovers sensors, disks, interfaces and the GPU.
    ///
    /// # Errors
    ///
    /// Returns an error if `sysinfo` cannot initialize on this system.
    pub fn new() -> Result<Self, sysinfo::Error> {
        let sys = System::new_with_specifics(
            RefreshKind::nothing()
                .with_cpu(CpuRefreshKind::everything())
                .with_memory(MemoryRefreshKind::everything()),
        )?;
        Ok(Self {
            sys,
            components: Components::new_with_refreshed_list()?,
            disks: Disks::new_with_refreshed_list()?,
            networks: Networks::new_with_refreshed_list()?,
            gpu: find_gpu(),
            last: Instant::now(),
            slow_at: None,
        })
    }

    /// Refreshes everything and returns a snapshot.
    pub fn sample(&mut self) -> SystemSnapshot {
        let dt = self.last.elapsed().as_secs_f64().max(0.001);
        self.last = Instant::now();

        self.sys.refresh_cpu_all();
        self.sys.refresh_memory();
        self.disks.refresh(false);
        self.networks.refresh(false);
        // Processes (~35 ms for ~2000 of them) and hwmon sensors (~25 ms: RAM and
        // USB sensors are slow to read) are the expensive part, so refresh them
        // less often. Their last values are reused in between.
        if self.slow_at.is_none_or(|t| t.elapsed() >= SLOW_EVERY) {
            self.slow_at = Some(Instant::now());
            self.sys.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing()
                    .with_cpu()
                    .with_memory()
                    .with_exe(UpdateKind::Never),
            );
            self.components.refresh(false);
        }

        let cpus = self.sys.cpus();
        let temp = |pred: &dyn Fn(&str) -> bool| -> Option<f64> {
            self.components
                .iter()
                .filter(|c| pred(c.label()))
                .filter_map(sysinfo::Component::temperature)
                .map(f64::from)
                .reduce(f64::max)
        };

        let (rx, tx) = self
            .networks
            .iter()
            .filter(|(name, _)| is_physical_iface(&name.to_string_lossy()))
            .fold((0, 0), |(r, t), (_, n)| {
                (r + n.received(), t + n.transmitted())
            });
        let (rd, wr) = self.disks.iter().fold((0, 0), |(r, w), d| {
            let u = d.usage();
            (r + u.read_bytes, w + u.written_bytes)
        });

        let mut top: Vec<ProcessUsage> = self
            .sys
            .processes()
            .values()
            .map(|p| ProcessUsage {
                name: p.name().to_string_lossy().into_owned(),
                cpu: f64::from(p.cpu_usage()) / 100.0,
                rss: p.memory(),
            })
            .collect();
        top.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        top.truncate(6);

        let load = System::load_average().unwrap_or(sysinfo::LoadAvg {
            one: 0.0,
            five: 0.0,
            fifteen: 0.0,
        });

        SystemSnapshot {
            cpu_total: f64::from(self.sys.global_cpu_usage()) / 100.0,
            cpu_cores: cpus.iter().map(|c| f64::from(c.usage()) / 100.0).collect(),
            cpu_freq_ghz: average(cpus.iter().map(|c| to_f64(c.frequency()))) / 1000.0,
            cpu_temp: temp(&|l| l.starts_with("k10temp") || l.starts_with("coretemp")),
            load: [load.one, load.five, load.fifteen],
            uptime_secs: System::uptime().unwrap_or(0),
            processes: self.sys.processes().len(),
            mem: (self.sys.used_memory(), self.sys.total_memory()),
            swap: (self.sys.used_swap(), self.sys.total_swap()),
            ram_temp: temp(&|l| l.starts_with("spd5118") || l.starts_with("jc42")),
            gpu: self.gpu.as_ref().map(read_gpu),
            net_rx: to_f64(rx) / dt,
            net_tx: to_f64(tx) / dt,
            disk_read: to_f64(rd) / dt,
            disk_write: to_f64(wr) / dt,
            nvme_temp: temp(&|l| l.starts_with("nvme")),
            filesystems: filesystems(&self.disks),
            top,
        }
    }
}

/// Wired/wireless hardware interfaces only (skips lo, docker, veth, bridges, VPNs).
fn is_physical_iface(name: &str) -> bool {
    std::path::Path::new("/sys/class/net")
        .join(name)
        .join("device")
        .exists()
}

/// One entry per device, skipping /boot and duplicate mounts of the same partition.
fn filesystems(disks: &Disks) -> Vec<FsUsage> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for d in disks {
        let mount = d.mount_point().to_string_lossy().into_owned();
        if mount.starts_with("/boot") || seen.contains(&d.name()) || d.total_space() == 0 {
            continue;
        }
        seen.push(d.name());
        out.push(FsUsage {
            mount,
            used: d.total_space().saturating_sub(d.available_space()),
            total: d.total_space(),
        });
    }
    out
}

/// The AMD GPU with the most VRAM (the discrete card).
fn find_gpu() -> Option<GpuHandle> {
    std::fs::read_dir("/sys/class/drm")
        .ok()?
        .flatten()
        .map(|e| e.path().join("device"))
        .filter(|p| p.join("gpu_busy_percent").exists())
        .filter_map(|p: PathBuf| GpuHandle::new_from_path(p).ok())
        .max_by_key(|g| g.get_total_vram().unwrap_or(0))
}

fn read_gpu(gpu: &GpuHandle) -> GpuSnapshot {
    let hw = gpu.hw_monitors.first();
    let temps = hw.map_or_else(Default::default, amdgpu_sysfs::hw_mon::HwMon::get_temps);
    let t = |k: &str| temps.get(k).and_then(|t| t.current).map(f64::from);
    GpuSnapshot {
        busy: gpu.get_busy_percent().map_or(0.0, |v| f64::from(v) / 100.0),
        vram: (
            gpu.get_used_vram().unwrap_or(0),
            gpu.get_total_vram().unwrap_or(0),
        ),
        temp: t("edge"),
        temp_hotspot: t("junction"),
        power_w: hw.and_then(|h| h.get_power_average().or_else(|_| h.get_power_input()).ok()),
        fan_rpm: hw.and_then(|h| h.get_fan_current().ok()),
    }
}

fn average(it: impl Iterator<Item = f64>) -> f64 {
    let (sum, n) = it.fold((0.0, 0_u32), |(s, n), v| (s + v, n + 1));
    if n == 0 { 0.0 } else { sum / f64::from(n) }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "counters converted for display only"
)]
fn to_f64(v: u64) -> f64 {
    v as f64
}
