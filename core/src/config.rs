use crate::error::FmError;

/// Declares a small enum with a numeric code (for the C ABI) and a text name (for storage/UI).
macro_rules! code_enum {
    ($(#[$m:meta])* $name:ident { $($var:ident = $code:literal => $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name { $($var),+ }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$var),+];
            pub fn from_code(c: u32) -> Option<Self> {
                match c { $($code => Some(Self::$var),)+ _ => None }
            }
            pub fn code(self) -> u32 {
                match self { $(Self::$var => $code),+ }
            }
            pub fn as_str(self) -> &'static str {
                match self { $(Self::$var => $s),+ }
            }
            pub fn parse(s: &str) -> Option<Self> {
                match s { $($s => Some(Self::$var),)+ _ => None }
            }
        }
    };
}

code_enum!(AndroidVersion {
    Android5 = 5 => "5",
    Android7 = 7 => "7",
    Android8 = 8 => "8",
    Android9 = 9 => "9",
    Android10 = 10 => "10",
    Android11 = 11 => "11",
    Android12 = 12 => "12",
    Android13 = 13 => "13",
});

impl AndroidVersion {
    /// Smallest sensible RAM for a guest of this version.
    pub fn min_ram_mb(self) -> u32 {
        match self {
            Self::Android5 | Self::Android7 => 512,
            Self::Android8 | Self::Android9 => 768,
            Self::Android10 | Self::Android11 => 1024,
            Self::Android12 | Self::Android13 => 1536,
        }
    }
}

code_enum!(Renderer { Auto = 0 => "auto", Vulkan = 1 => "vulkan", Gles = 2 => "gles", Software = 3 => "software" });
code_enum!(CpuPriority { Low = 0 => "low", Normal = 1 => "normal", High = 2 => "high" });
code_enum!(NetworkMode { Nat = 0 => "nat", Offline = 1 => "offline" });
code_enum!(GpsMode { Off = 0 => "off", Real = 1 => "real", Fake = 2 => "fake" });
code_enum!(Preset { Balanced = 0 => "balanced", Performance = 1 => "performance", BatterySaver = 2 => "battery_saver" });
code_enum!(Thermal { Normal = 0 => "normal", Warm = 1 => "warm", Hot = 2 => "hot" });

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmConfig {
    pub name: String,
    pub android: AndroidVersion,
    pub ram_mb: u32,
    pub storage_limit_mb: u32,
    pub max_fps: u32,
    pub renderer: Renderer,
    pub run_in_background: bool,
    pub cpu_cores: u32,
    pub cpu_priority: CpuPriority,
    pub screen_width: u32,
    pub screen_height: u32,
    pub dpi: u32,
    pub audio: bool,
    pub network: NetworkMode,
    pub gps: GpsMode,
    /// Fake position in millionths of a degree (used when `gps == Fake`).
    pub fake_lat_e6: i32,
    pub fake_lon_e6: i32,
    pub clipboard_share: bool,
    pub shared_folder: bool,
    pub auto_start: bool,
    /// Pause the VM after this many idle seconds; 0 = never.
    pub auto_pause_idle_secs: u32,
    /// Cap FPS when the host battery is below this percent and not charging; 0 = off.
    pub battery_saver_below_pct: u32,
    /// Lower FPS / cores when the phone reports it is hot.
    pub thermal_throttle: bool,
    /// Ask the engine to release memory when the VM is paused.
    pub trim_memory_when_paused: bool,
}

impl Default for VmConfig {
    fn default() -> Self {
        Self {
            name: "VM".to_string(),
            android: AndroidVersion::Android11,
            ram_mb: 1536,
            storage_limit_mb: 8192,
            max_fps: 60,
            renderer: Renderer::Auto,
            run_in_background: false,
            cpu_cores: 2,
            cpu_priority: CpuPriority::Normal,
            screen_width: 720,
            screen_height: 1280,
            dpi: 320,
            audio: true,
            network: NetworkMode::Nat,
            gps: GpsMode::Off,
            fake_lat_e6: 0,
            fake_lon_e6: 0,
            clipboard_share: false,
            shared_folder: false,
            auto_start: false,
            auto_pause_idle_secs: 0,
            battery_saver_below_pct: 0,
            thermal_throttle: true,
            trim_memory_when_paused: true,
        }
    }
}

/// True if the text has no control characters (tabs/newlines would break the
/// persistence format and are never wanted in a display name anyway).
pub(crate) fn is_clean_text(s: &str) -> bool {
    !s.chars().any(|c| c.is_control())
}

fn flag(v: bool) -> String {
    (if v { "1" } else { "0" }).to_string()
}

fn parse_flag(v: &str) -> Option<bool> {
    match v {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

impl VmConfig {
    pub fn validate(&self) -> Result<(), FmError> {
        let bad = |m: &str| Err(FmError::InvalidConfig(m.to_string()));
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > 32 {
            return bad("name must be 1-32 characters");
        }
        if !is_clean_text(&self.name) {
            return bad("name contains control characters");
        }
        if !(512..=8192).contains(&self.ram_mb) {
            return bad("ram_mb must be 512-8192");
        }
        if self.ram_mb < self.android.min_ram_mb() {
            return Err(FmError::InvalidConfig(format!(
                "Android {} needs at least {} MB RAM",
                self.android.as_str(),
                self.android.min_ram_mb()
            )));
        }
        if !(1024..=65536).contains(&self.storage_limit_mb) {
            return bad("storage_limit_mb must be 1024-65536");
        }
        if !(15..=144).contains(&self.max_fps) {
            return bad("max_fps must be 15-144");
        }
        if !(1..=8).contains(&self.cpu_cores) {
            return bad("cpu_cores must be 1-8");
        }
        if !(320..=4096).contains(&self.screen_width) || !(320..=4096).contains(&self.screen_height) {
            return bad("screen size must be 320-4096 pixels");
        }
        if !(120..=640).contains(&self.dpi) {
            return bad("dpi must be 120-640");
        }
        if !(-90_000_000..=90_000_000).contains(&self.fake_lat_e6)
            || !(-180_000_000..=180_000_000).contains(&self.fake_lon_e6)
        {
            return bad("fake GPS position out of range");
        }
        if self.auto_pause_idle_secs != 0 && !(30..=86_400).contains(&self.auto_pause_idle_secs) {
            return bad("auto_pause_idle_secs must be 0 or 30-86400");
        }
        if self.battery_saver_below_pct != 0 && !(5..=50).contains(&self.battery_saver_below_pct) {
            return bad("battery_saver_below_pct must be 0 or 5-50");
        }
        Ok(())
    }

    /// All settings except the name, as (key, value) text pairs. Used for storage,
    /// the C ABI and JSON, so the three can never drift apart.
    pub fn to_pairs(&self) -> Vec<(&'static str, String)> {
        vec![
            ("android", self.android.as_str().to_string()),
            ("ram_mb", self.ram_mb.to_string()),
            ("storage_limit_mb", self.storage_limit_mb.to_string()),
            ("max_fps", self.max_fps.to_string()),
            ("renderer", self.renderer.as_str().to_string()),
            ("background", flag(self.run_in_background)),
            ("cpu_cores", self.cpu_cores.to_string()),
            ("cpu_priority", self.cpu_priority.as_str().to_string()),
            ("width", self.screen_width.to_string()),
            ("height", self.screen_height.to_string()),
            ("dpi", self.dpi.to_string()),
            ("audio", flag(self.audio)),
            ("network", self.network.as_str().to_string()),
            ("gps", self.gps.as_str().to_string()),
            ("fake_lat", self.fake_lat_e6.to_string()),
            ("fake_lon", self.fake_lon_e6.to_string()),
            ("clipboard", flag(self.clipboard_share)),
            ("shared_folder", flag(self.shared_folder)),
            ("auto_start", flag(self.auto_start)),
            ("auto_pause_idle_secs", self.auto_pause_idle_secs.to_string()),
            ("battery_saver_below_pct", self.battery_saver_below_pct.to_string()),
            ("thermal_throttle", flag(self.thermal_throttle)),
            ("trim_memory", flag(self.trim_memory_when_paused)),
        ]
    }

    pub fn to_kv(&self) -> String {
        self.to_pairs()
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(";")
    }

    /// Applies `key=value;key=value` settings on top of the current ones.
    /// Unknown keys and unparsable values are errors. Call `validate` afterwards.
    pub fn apply_kv(&mut self, kv: &str) -> Result<(), FmError> {
        for part in kv.split(';').filter(|p| !p.is_empty()) {
            let (k, v) = part
                .split_once('=')
                .ok_or_else(|| FmError::InvalidConfig(format!("bad setting '{part}'")))?;
            self.set(k, v)?;
        }
        Ok(())
    }

    fn set(&mut self, k: &str, v: &str) -> Result<(), FmError> {
        let bad = || FmError::InvalidConfig(format!("bad setting '{k}={v}'"));
        match k {
            "android" => self.android = AndroidVersion::parse(v).ok_or_else(bad)?,
            "ram_mb" => self.ram_mb = v.parse().map_err(|_| bad())?,
            "storage_limit_mb" => self.storage_limit_mb = v.parse().map_err(|_| bad())?,
            "max_fps" => self.max_fps = v.parse().map_err(|_| bad())?,
            "renderer" => self.renderer = Renderer::parse(v).ok_or_else(bad)?,
            "background" => self.run_in_background = parse_flag(v).ok_or_else(bad)?,
            "cpu_cores" => self.cpu_cores = v.parse().map_err(|_| bad())?,
            "cpu_priority" => self.cpu_priority = CpuPriority::parse(v).ok_or_else(bad)?,
            "width" => self.screen_width = v.parse().map_err(|_| bad())?,
            "height" => self.screen_height = v.parse().map_err(|_| bad())?,
            "dpi" => self.dpi = v.parse().map_err(|_| bad())?,
            "audio" => self.audio = parse_flag(v).ok_or_else(bad)?,
            "network" => self.network = NetworkMode::parse(v).ok_or_else(bad)?,
            "gps" => self.gps = GpsMode::parse(v).ok_or_else(bad)?,
            "fake_lat" => self.fake_lat_e6 = v.parse().map_err(|_| bad())?,
            "fake_lon" => self.fake_lon_e6 = v.parse().map_err(|_| bad())?,
            "clipboard" => self.clipboard_share = parse_flag(v).ok_or_else(bad)?,
            "shared_folder" => self.shared_folder = parse_flag(v).ok_or_else(bad)?,
            "auto_start" => self.auto_start = parse_flag(v).ok_or_else(bad)?,
            "auto_pause_idle_secs" => self.auto_pause_idle_secs = v.parse().map_err(|_| bad())?,
            "battery_saver_below_pct" => self.battery_saver_below_pct = v.parse().map_err(|_| bad())?,
            "thermal_throttle" => self.thermal_throttle = parse_flag(v).ok_or_else(bad)?,
            "trim_memory" => self.trim_memory_when_paused = parse_flag(v).ok_or_else(bad)?,
            _ => return Err(FmError::InvalidConfig(format!("unknown setting '{k}'"))),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_valid() {
        assert!(VmConfig::default().validate().is_ok());
    }

    #[test]
    fn rejects_bad_values() {
        let cases: Vec<Box<dyn Fn(&mut VmConfig)>> = vec![
            Box::new(|c| c.ram_mb = 100),
            Box::new(|c| c.name = "  ".into()),
            Box::new(|c| c.name = "a\tb".into()),
            Box::new(|c| c.max_fps = 240),
            Box::new(|c| c.cpu_cores = 0),
            Box::new(|c| c.cpu_cores = 9),
            Box::new(|c| c.screen_width = 100),
            Box::new(|c| c.dpi = 50),
            Box::new(|c| c.fake_lat_e6 = 91_000_000),
            Box::new(|c| c.auto_pause_idle_secs = 10),
            Box::new(|c| c.battery_saver_below_pct = 80),
            Box::new(|c| {
                c.android = AndroidVersion::Android13;
                c.ram_mb = 1024; // below the Android 13 minimum
            }),
        ];
        for (i, f) in cases.iter().enumerate() {
            let mut c = VmConfig::default();
            f(&mut c);
            assert!(c.validate().is_err(), "case {i} should be rejected");
        }
    }

    #[test]
    fn enum_roundtrips() {
        for v in AndroidVersion::ALL {
            assert_eq!(AndroidVersion::parse(v.as_str()), Some(*v));
            assert_eq!(AndroidVersion::from_code(v.code()), Some(*v));
        }
        for r in Renderer::ALL {
            assert_eq!(Renderer::parse(r.as_str()), Some(*r));
            assert_eq!(Renderer::from_code(r.code()), Some(*r));
        }
        assert_eq!(AndroidVersion::from_code(6), None);
        assert_eq!(AndroidVersion::ALL.len(), 8);
        assert!(AndroidVersion::parse("9").is_some());
    }

    #[test]
    fn kv_roundtrip_and_errors() {
        let c = VmConfig {
            name: "X".into(),
            android: AndroidVersion::Android9,
            ram_mb: 2048,
            renderer: Renderer::Software,
            cpu_priority: CpuPriority::High,
            network: NetworkMode::Offline,
            gps: GpsMode::Fake,
            fake_lat_e6: 52_229_676,
            fake_lon_e6: -21_012_229,
            clipboard_share: true,
            auto_pause_idle_secs: 120,
            battery_saver_below_pct: 25,
            thermal_throttle: false,
            ..VmConfig::default()
        };
        let mut d = VmConfig { name: "X".into(), ..VmConfig::default() };
        d.apply_kv(&c.to_kv()).unwrap();
        assert_eq!(c, d);

        let mut e = VmConfig::default();
        assert!(e.apply_kv("nope=1").is_err());
        assert!(e.apply_kv("ram_mb=abc").is_err());
        assert!(e.apply_kv("audio=yes").is_err());
        assert!(e.apply_kv("ram_mb").is_err());
        assert!(e.apply_kv("").is_ok());
        assert!(e.apply_kv("ram_mb=2048;;dpi=400").is_ok());
        assert_eq!((e.ram_mb, e.dpi), (2048, 400));
    }

    #[test]
    fn pairs_cover_every_setting_once() {
        let keys: Vec<_> = VmConfig::default().to_pairs().iter().map(|p| p.0).collect();
        let mut sorted = keys.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), keys.len());
        assert_eq!(keys.len(), 23);
    }
}
