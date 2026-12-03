//! Resource policy. Pure functions: given what the phone reports, decide what
//! a VM should be allowed to use. The guest engine (not implemented yet) is
//! what will actually apply these numbers.

use crate::config::{AndroidVersion, CpuPriority, Preset, Renderer, Thermal, VmConfig};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostInfo {
    pub total_ram_mb: u32,
    pub cpu_cores: u32,
    pub battery_pct: u32,
    pub charging: bool,
    pub thermal: Thermal,
}

impl Default for HostInfo {
    fn default() -> Self {
        Self { total_ram_mb: 4096, cpu_cores: 4, battery_pct: 100, charging: true, thermal: Thermal::Normal }
    }
}

/// Half of the phone's RAM may go to VMs, so the host stays responsive.
pub fn recommended_ram_budget_mb(total_ram_mb: u32) -> u32 {
    (total_ram_mb / 2).clamp(512, 8192)
}

/// Settings tuned for this phone and the chosen preset. The name is left at the default.
pub fn recommend(host: &HostInfo, preset: Preset, android: AndroidVersion) -> VmConfig {
    let total = host.total_ram_mb.max(1024);
    let cores = host.cpu_cores.clamp(1, 16);

    // (ram divisor, ram cap, core divisor, fps, priority, idle pause s, battery %, trim, w, h, dpi)
    let (ram_div, ram_cap, core_div, fps, prio, idle, bat, trim, w, h, dpi) = match preset {
        Preset::Performance => (3, 4096, 2, 60, CpuPriority::High, 0, 0, false, 1080, 1920, 420),
        Preset::Balanced => (4, 3072, 4, 60, CpuPriority::Normal, 300, 20, true, 720, 1280, 320),
        Preset::BatterySaver => (6, 1536, 8, 30, CpuPriority::Low, 60, 40, true, 540, 960, 240),
    };

    VmConfig {
        android,
        ram_mb: (total / ram_div).min(ram_cap).clamp(android.min_ram_mb(), 8192),
        cpu_cores: (cores / core_div).clamp(1, 8),
        max_fps: fps,
        cpu_priority: prio,
        auto_pause_idle_secs: idle,
        battery_saver_below_pct: bat,
        trim_memory_when_paused: trim,
        screen_width: w,
        screen_height: h,
        dpi,
        renderer: Renderer::Auto,
        thermal_throttle: true,
        ..VmConfig::default()
    }
}

/// FPS cap after applying the heat and low-battery rules. Never below 15.
pub fn effective_fps(cfg: &VmConfig, host: &HostInfo) -> u32 {
    let mut fps = cfg.max_fps;
    if cfg.thermal_throttle {
        match host.thermal {
            Thermal::Warm => fps = fps.min(45),
            Thermal::Hot => fps = fps.min(30),
            Thermal::Normal => {}
        }
    }
    if cfg.battery_saver_below_pct > 0 && !host.charging && host.battery_pct < cfg.battery_saver_below_pct {
        fps = fps.min(30);
    }
    fps.max(15)
}

/// CPU cores after the heat rule: half (at least 1) when the phone is hot.
pub fn effective_cores(cfg: &VmConfig, host: &HostInfo) -> u32 {
    if cfg.thermal_throttle && host.thermal == Thermal::Hot {
        (cfg.cpu_cores / 2).max(1)
    } else {
        cfg.cpu_cores
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hosts() -> Vec<HostInfo> {
        let mut v = Vec::new();
        for ram in [1024, 2048, 3072, 4096, 6144, 8192, 16384] {
            for cores in [1, 2, 4, 6, 8, 12] {
                v.push(HostInfo { total_ram_mb: ram, cpu_cores: cores, ..HostInfo::default() });
            }
        }
        v
    }

    #[test]
    fn every_recommendation_is_valid() {
        for h in hosts() {
            for p in Preset::ALL {
                for a in AndroidVersion::ALL {
                    let c = recommend(&h, *p, *a);
                    assert!(c.validate().is_ok(), "{h:?} {p:?} {a:?}: {:?}", c.validate());
                }
            }
        }
    }

    #[test]
    fn presets_order_resources_sensibly() {
        let h = HostInfo { total_ram_mb: 8192, cpu_cores: 8, ..HostInfo::default() };
        let perf = recommend(&h, Preset::Performance, AndroidVersion::Android11);
        let bal = recommend(&h, Preset::Balanced, AndroidVersion::Android11);
        let sav = recommend(&h, Preset::BatterySaver, AndroidVersion::Android11);
        assert!(perf.ram_mb > bal.ram_mb && bal.ram_mb > sav.ram_mb);
        assert!(perf.cpu_cores >= bal.cpu_cores && bal.cpu_cores >= sav.cpu_cores);
        assert!(perf.max_fps > sav.max_fps);
        assert!(perf.screen_width > sav.screen_width);
        assert_eq!(perf.ram_mb, 2730);
    }

    #[test]
    fn effective_fps_rules() {
        let cfg = VmConfig { max_fps: 90, battery_saver_below_pct: 20, ..VmConfig::default() };
        let mut h = HostInfo::default();
        assert_eq!(effective_fps(&cfg, &h), 90);
        h.thermal = Thermal::Warm;
        assert_eq!(effective_fps(&cfg, &h), 45);
        h.thermal = Thermal::Hot;
        assert_eq!(effective_fps(&cfg, &h), 30);
        h.thermal = Thermal::Normal;
        h.battery_pct = 15;
        assert_eq!(effective_fps(&cfg, &h), 90); // charging: no cap
        h.charging = false;
        assert_eq!(effective_fps(&cfg, &h), 30);
        h.battery_pct = 20; // rule is "below"
        assert_eq!(effective_fps(&cfg, &h), 90);

        let off = VmConfig { max_fps: 90, thermal_throttle: false, ..VmConfig::default() };
        h.thermal = Thermal::Hot;
        assert_eq!(effective_fps(&off, &h), 90);
        let low = VmConfig { max_fps: 15, ..VmConfig::default() };
        assert_eq!(effective_fps(&low, &h), 15);
    }

    #[test]
    fn effective_cores_and_budget() {
        let cfg = VmConfig { cpu_cores: 4, ..VmConfig::default() };
        let mut h = HostInfo::default();
        assert_eq!(effective_cores(&cfg, &h), 4);
        h.thermal = Thermal::Hot;
        assert_eq!(effective_cores(&cfg, &h), 2);
        assert_eq!(effective_cores(&VmConfig { cpu_cores: 1, ..VmConfig::default() }, &h), 1);
        assert_eq!(recommended_ram_budget_mb(6000), 3000);
        assert_eq!(recommended_ram_budget_mb(500), 512);
        assert_eq!(recommended_ram_budget_mb(32000), 8192);
    }
}
