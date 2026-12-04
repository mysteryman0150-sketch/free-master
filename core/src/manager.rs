use crate::config::{is_clean_text, VmConfig};
use crate::error::FmError;
use crate::json;
use crate::optimize::{self, HostInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmState {
    Stopped,
    Starting,
    Running,
    Paused,
    Error,
}

impl VmState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Error => "error",
        }
    }
}

/// What a guest app is NOT allowed to see. Enforcement belongs to the engine;
/// this is the policy that gets handed to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IsolationProfile {
    pub hide_contacts: bool,
    pub hide_sms: bool,
    pub hide_device_id: bool,
    pub block_network: bool,
}

impl IsolationProfile {
    pub fn from_flags(f: u32) -> Self {
        Self {
            hide_contacts: f & 1 != 0,
            hide_sms: f & 2 != 0,
            hide_device_id: f & 4 != 0,
            block_network: f & 8 != 0,
        }
    }
    pub fn to_flags(self) -> u32 {
        (self.hide_contacts as u32)
            | (self.hide_sms as u32) << 1
            | (self.hide_device_id as u32) << 2
            | (self.block_network as u32) << 3
    }
}

impl Default for IsolationProfile {
    fn default() -> Self {
        Self { hide_contacts: true, hide_sms: true, hide_device_id: true, block_network: false }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClonedApp {
    pub vm_id: u32,
    pub package: String,
    pub label: String,
    pub isolation: IsolationProfile,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vm {
    pub id: u32,
    pub config: VmConfig,
    pub state: VmState,
    pub used_mb: u32,
    pub last_error: Option<String>,
    /// Last time (seconds, caller's clock) the user touched this VM; drives auto-pause.
    pub last_active_secs: Option<u64>,
}

/// The piece that really runs a guest Android. Not implemented in this repo.
pub trait GuestEngine {
    fn boot(&mut self, id: u32, cfg: &VmConfig) -> Result<(), String>;
    fn pause(&mut self, id: u32) -> Result<(), String>;
    fn resume(&mut self, id: u32) -> Result<(), String>;
    fn shutdown(&mut self, id: u32) -> Result<(), String>;
    /// Release memory of a paused VM. Called after a successful pause when the VM's
    /// `trim_memory_when_paused` is on. Failures are ignored.
    fn trim_memory(&mut self, _id: u32) -> Result<(), String> {
        Ok(())
    }
}

/// Placeholder engine: always refuses, with an honest message.
pub struct UnsupportedEngine;

const NOT_IMPL: &str = "guest engine not implemented yet";

impl GuestEngine for UnsupportedEngine {
    fn boot(&mut self, _: u32, _: &VmConfig) -> Result<(), String> {
        Err(NOT_IMPL.into())
    }
    fn pause(&mut self, _: u32) -> Result<(), String> {
        Err(NOT_IMPL.into())
    }
    fn resume(&mut self, _: u32) -> Result<(), String> {
        Err(NOT_IMPL.into())
    }
    fn shutdown(&mut self, _: u32) -> Result<(), String> {
        Err(NOT_IMPL.into())
    }
}

/// Android package name: >=2 dot-separated segments, each `[A-Za-z][A-Za-z0-9_]*`.
pub fn validate_package(p: &str) -> Result<(), FmError> {
    let bad = || Err(FmError::InvalidConfig(format!("bad package name '{p}'")));
    if p.len() > 200 {
        return bad();
    }
    let segs: Vec<&str> = p.split('.').collect();
    if segs.len() < 2 {
        return bad();
    }
    for s in segs {
        let mut ch = s.chars();
        match ch.next() {
            Some(c) if c.is_ascii_alphabetic() => {}
            _ => return bad(),
        }
        if !ch.all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return bad();
        }
    }
    Ok(())
}

fn validate_label(l: &str) -> Result<(), FmError> {
    if l.trim().is_empty() || l.chars().count() > 40 || !is_clean_text(l) {
        return Err(FmError::InvalidConfig("label must be 1-40 printable characters".into()));
    }
    Ok(())
}

pub struct Manager {
    engine: Box<dyn GuestEngine>,
    vms: Vec<Vm>,
    apps: Vec<ClonedApp>,
    next_id: u32,
    max_vms: usize,
    ram_budget_mb: u32,
    host: HostInfo,
}

impl Manager {
    pub fn new(engine: Box<dyn GuestEngine>, max_vms: usize, ram_budget_mb: u32) -> Self {
        Self {
            engine,
            vms: Vec::new(),
            apps: Vec::new(),
            next_id: 1,
            max_vms,
            ram_budget_mb,
            host: HostInfo::default(),
        }
    }

    pub fn vms(&self) -> &[Vm] {
        &self.vms
    }

    pub fn apps(&self) -> &[ClonedApp] {
        &self.apps
    }

    pub fn host(&self) -> &HostInfo {
        &self.host
    }

    /// Latest battery / heat / RAM readings from the phone.
    pub fn set_host(&mut self, host: HostInfo) {
        self.host = host;
    }

    fn idx(&self, id: u32) -> Result<usize, FmError> {
        self.vms.iter().position(|v| v.id == id).ok_or(FmError::NotFound(id))
    }

    /// RAM held by VMs that are up (paused ones still hold their memory).
    pub fn ram_in_use_mb(&self) -> u32 {
        self.vms
            .iter()
            .filter(|v| matches!(v.state, VmState::Starting | VmState::Running | VmState::Paused))
            .map(|v| v.config.ram_mb)
            .sum()
    }

    pub fn create_vm(&mut self, cfg: VmConfig) -> Result<u32, FmError> {
        cfg.validate()?;
        if self.vms.len() >= self.max_vms {
            return Err(FmError::LimitReached(self.max_vms));
        }
        let name = cfg.name.trim().to_string();
        if self.vms.iter().any(|v| v.config.name.eq_ignore_ascii_case(&name)) {
            return Err(FmError::DuplicateName(name));
        }
        let id = self.next_id;
        self.next_id += 1;
        self.vms.push(Vm {
            id,
            config: VmConfig { name, ..cfg },
            state: VmState::Stopped,
            used_mb: 0,
            last_error: None,
            last_active_secs: None,
        });
        Ok(id)
    }

    /// Creates a VM from defaults plus `key=value;...` settings.
    pub fn create_vm_kv(&mut self, name: &str, kv: &str) -> Result<u32, FmError> {
        let mut cfg = VmConfig { name: name.to_string(), ..VmConfig::default() };
        cfg.apply_kv(kv)?;
        self.create_vm(cfg)
    }

    /// Changes settings of a stopped VM (name stays). All-or-nothing.
    pub fn update_vm_kv(&mut self, id: u32, kv: &str) -> Result<(), FmError> {
        let i = self.idx(id)?;
        if !matches!(self.vms[i].state, VmState::Stopped | VmState::Error) {
            return Err(FmError::NotStopped(id));
        }
        let mut cfg = self.vms[i].config.clone();
        cfg.apply_kv(kv)?;
        cfg.validate()?;
        let used = self.vms[i].used_mb;
        if used > cfg.storage_limit_mb {
            return Err(FmError::QuotaExceeded { limit_mb: cfg.storage_limit_mb, wanted_mb: used });
        }
        self.vms[i].config = cfg;
        Ok(())
    }

    pub fn delete_vm(&mut self, id: u32) -> Result<(), FmError> {
        let i = self.idx(id)?;
        if !matches!(self.vms[i].state, VmState::Stopped | VmState::Error) {
            return Err(FmError::NotStopped(id));
        }
        self.vms.remove(i);
        self.apps.retain(|a| a.vm_id != id);
        Ok(())
    }

    pub fn start(&mut self, id: u32) -> Result<(), FmError> {
        let i = self.idx(id)?;
        let from = self.vms[i].state;
        if !matches!(from, VmState::Stopped | VmState::Error) {
            return Err(FmError::InvalidTransition { from, to: VmState::Starting });
        }
        let need = self.vms[i].config.ram_mb;
        let used = self.ram_in_use_mb();
        if used.saturating_add(need) > self.ram_budget_mb {
            return Err(FmError::RamBudget {
                needed: need,
                available: self.ram_budget_mb.saturating_sub(used),
            });
        }
        self.vms[i].state = VmState::Starting;
        self.vms[i].last_active_secs = None;
        let cfg = self.vms[i].config.clone();
        match self.engine.boot(id, &cfg) {
            Ok(()) => {
                self.vms[i].state = VmState::Running;
                self.vms[i].last_error = None;
                Ok(())
            }
            Err(e) => {
                self.vms[i].state = VmState::Error;
                self.vms[i].last_error = Some(e.clone());
                Err(FmError::Engine(e))
            }
        }
    }

    pub fn pause(&mut self, id: u32) -> Result<(), FmError> {
        self.transition(id, &[VmState::Running], VmState::Paused, |e, id| e.pause(id))?;
        let i = self.idx(id)?;
        if self.vms[i].config.trim_memory_when_paused {
            let _ = self.engine.trim_memory(id);
        }
        Ok(())
    }

    pub fn resume(&mut self, id: u32) -> Result<(), FmError> {
        self.transition(id, &[VmState::Paused], VmState::Running, |e, id| e.resume(id))?;
        let i = self.idx(id)?;
        self.vms[i].last_active_secs = None;
        Ok(())
    }

    pub fn stop(&mut self, id: u32) -> Result<(), FmError> {
        self.transition(id, &[VmState::Running, VmState::Paused], VmState::Stopped, |e, id| {
            e.shutdown(id)
        })
    }

    fn transition(
        &mut self,
        id: u32,
        allowed: &[VmState],
        to: VmState,
        op: impl FnOnce(&mut dyn GuestEngine, u32) -> Result<(), String>,
    ) -> Result<(), FmError> {
        let i = self.idx(id)?;
        let from = self.vms[i].state;
        if !allowed.contains(&from) {
            return Err(FmError::InvalidTransition { from, to });
        }
        match op(self.engine.as_mut(), id) {
            Ok(()) => {
                self.vms[i].state = to;
                Ok(())
            }
            Err(e) => {
                self.vms[i].last_error = Some(e.clone());
                Err(FmError::Engine(e))
            }
        }
    }

    /// The user interacted with this VM at `now_secs`; restarts its idle timer.
    pub fn touch(&mut self, id: u32, now_secs: u64) -> Result<(), FmError> {
        let i = self.idx(id)?;
        self.vms[i].last_active_secs = Some(now_secs);
        Ok(())
    }

    /// Call every few seconds. Pauses running VMs that have been idle longer than their
    /// `auto_pause_idle_secs` (VMs that run in the background are never auto-paused).
    /// Returns the ids that were paused.
    pub fn tick(&mut self, now_secs: u64) -> Vec<u32> {
        let candidates: Vec<(u32, u64)> = self
            .vms
            .iter()
            .filter(|v| {
                v.state == VmState::Running
                    && v.config.auto_pause_idle_secs > 0
                    && !v.config.run_in_background
            })
            .map(|v| (v.id, v.config.auto_pause_idle_secs as u64))
            .collect();

        let mut paused = Vec::new();
        for (id, limit) in candidates {
            let Ok(i) = self.idx(id) else { continue };
            match self.vms[i].last_active_secs {
                None => self.vms[i].last_active_secs = Some(now_secs), // start the idle timer
                Some(t) if now_secs.saturating_sub(t) >= limit => {
                    if self.pause(id).is_ok() {
                        paused.push(id);
                    }
                }
                Some(_) => {}
            }
        }
        paused
    }

    /// Record disk usage of a VM; refuses to go above its quota.
    pub fn set_usage(&mut self, id: u32, used_mb: u32) -> Result<(), FmError> {
        let i = self.idx(id)?;
        let limit = self.vms[i].config.storage_limit_mb;
        if used_mb > limit {
            return Err(FmError::QuotaExceeded { limit_mb: limit, wanted_mb: used_mb });
        }
        self.vms[i].used_mb = used_mb;
        Ok(())
    }

    pub fn clone_app(
        &mut self,
        vm_id: u32,
        package: &str,
        label: &str,
        isolation: IsolationProfile,
    ) -> Result<(), FmError> {
        self.idx(vm_id)?;
        validate_package(package)?;
        validate_label(label)?;
        if self.apps.iter().any(|a| a.vm_id == vm_id && a.package == package) {
            return Err(FmError::DuplicateApp(package.to_string()));
        }
        self.apps.push(ClonedApp {
            vm_id,
            package: package.to_string(),
            label: label.trim().to_string(),
            isolation,
        });
        Ok(())
    }

    pub fn remove_app(&mut self, vm_id: u32, package: &str) -> Result<(), FmError> {
        self.idx(vm_id)?;
        let before = self.apps.len();
        self.apps.retain(|a| !(a.vm_id == vm_id && a.package == package));
        if self.apps.len() == before {
            return Err(FmError::InvalidConfig(format!("'{package}' is not cloned in VM {vm_id}")));
        }
        Ok(())
    }

    /// Replaces the privacy policy of an already imported app.
    pub fn set_app_isolation(
        &mut self,
        vm_id: u32,
        package: &str,
        isolation: IsolationProfile,
    ) -> Result<(), FmError> {
        self.idx(vm_id)?;
        let app = self
            .apps
            .iter_mut()
            .find(|a| a.vm_id == vm_id && a.package == package)
            .ok_or_else(|| FmError::InvalidConfig(format!("'{package}' is not cloned in VM {vm_id}")))?;
        app.isolation = isolation;
        Ok(())
    }

    // ---- JSON for the UI -------------------------------------------------

    pub fn to_json(&self) -> String {
        let mut o = String::new();
        o.push_str(&format!(
            "{{\"ram_budget_mb\":{},\"ram_used_mb\":{},\"vms\":[",
            self.ram_budget_mb,
            self.ram_in_use_mb()
        ));
        for (n, v) in self.vms.iter().enumerate() {
            if n > 0 {
                o.push(',');
            }
            o.push_str(&format!("{{\"id\":{},\"name\":", v.id));
            json::push_string(&mut o, &v.config.name);
            o.push_str(&format!(
                ",\"android\":\"{}\",\"ram_mb\":{},\"storage_limit_mb\":{},\"used_mb\":{},\"max_fps\":{},\"renderer\":\"{}\",\"run_in_background\":{},\"state\":\"{}\",\"last_error\":",
                v.config.android.as_str(),
                v.config.ram_mb,
                v.config.storage_limit_mb,
                v.used_mb,
                v.config.max_fps,
                v.config.renderer.as_str(),
                v.config.run_in_background,
                v.state.as_str()
            ));
            match &v.last_error {
                Some(e) => json::push_string(&mut o, e),
                None => o.push_str("null"),
            }
            o.push_str(&format!(
                ",\"effective_fps\":{},\"effective_cores\":{},\"settings\":{{",
                optimize::effective_fps(&v.config, &self.host),
                optimize::effective_cores(&v.config, &self.host)
            ));
            for (k, (key, val)) in v.config.to_pairs().iter().enumerate() {
                if k > 0 {
                    o.push(',');
                }
                json::push_string(&mut o, key);
                o.push(':');
                json::push_string(&mut o, val);
            }
            o.push_str("},\"apps\":[");
            let mut first = true;
            for a in self.apps.iter().filter(|a| a.vm_id == v.id) {
                if !first {
                    o.push(',');
                }
                first = false;
                o.push_str("{\"package\":");
                json::push_string(&mut o, &a.package);
                o.push_str(",\"label\":");
                json::push_string(&mut o, &a.label);
                o.push_str(&format!(
                    ",\"hide_contacts\":{},\"hide_sms\":{},\"hide_device_id\":{},\"block_network\":{}}}",
                    a.isolation.hide_contacts,
                    a.isolation.hide_sms,
                    a.isolation.hide_device_id,
                    a.isolation.block_network
                ));
            }
            o.push_str("]}");
        }
        o.push_str("]}");
        o
    }

    // ---- Persistence (tab-separated lines; running state is not saved) ----

    pub fn save(&self) -> String {
        let mut s = String::from("freemaster-state\tv2\n");
        s.push_str(&format!("next_id\t{}\n", self.next_id));
        for v in &self.vms {
            s.push_str(&format!(
                "vm\t{}\t{}\t{}\t{}\n",
                v.id,
                v.config.name,
                v.used_mb,
                v.config.to_kv()
            ));
        }
        for a in &self.apps {
            s.push_str(&format!(
                "app\t{}\t{}\t{}\t{}\n",
                a.vm_id,
                a.package,
                a.label,
                a.isolation.to_flags()
            ));
        }
        s
    }

    pub fn load(
        text: &str,
        engine: Box<dyn GuestEngine>,
        max_vms: usize,
        ram_budget_mb: u32,
    ) -> Result<Self, FmError> {
        let perr = |m: &str| FmError::Parse(m.to_string());
        let mut lines = text.lines();
        if lines.next() != Some("freemaster-state\tv2") {
            return Err(perr("missing or unknown header"));
        }
        let mut m = Manager::new(engine, max_vms, ram_budget_mb);
        let mut next_id = 1u32;
        for line in lines.filter(|l| !l.is_empty()) {
            let f: Vec<&str> = line.split('\t').collect();
            match f.as_slice() {
                ["next_id", n] => next_id = n.parse().map_err(|_| perr("bad next_id"))?,
                ["vm", id, name, used, kv] => {
                    let mut cfg = VmConfig { name: name.to_string(), ..VmConfig::default() };
                    cfg.apply_kv(kv)?;
                    cfg.validate()?;
                    let used_mb: u32 = used.parse().map_err(|_| perr("bad used"))?;
                    if used_mb > cfg.storage_limit_mb {
                        return Err(perr("used exceeds quota"));
                    }
                    let id: u32 = id.parse().map_err(|_| perr("bad id"))?;
                    if m.vms.iter().any(|v| v.id == id) || m.vms.len() >= max_vms {
                        return Err(perr("duplicate id or too many VMs"));
                    }
                    m.vms.push(Vm {
                        id,
                        config: cfg,
                        state: VmState::Stopped,
                        used_mb,
                        last_error: None,
                        last_active_secs: None,
                    });
                }
                ["app", vm_id, package, label, flags] => {
                    let vm_id: u32 = vm_id.parse().map_err(|_| perr("bad app vm id"))?;
                    let flags: u32 = flags.parse().map_err(|_| perr("bad flags"))?;
                    m.clone_app(vm_id, package, label, IsolationProfile::from_flags(flags))?;
                }
                _ => return Err(perr("unrecognised line")),
            }
        }
        let max_seen = m.vms.iter().map(|v| v.id).max().unwrap_or(0);
        m.next_id = next_id.max(max_seen + 1);
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AndroidVersion, Renderer, Thermal};

    #[derive(Default)]
    struct Mock {
        fail_boot: bool,
    }
    impl GuestEngine for Mock {
        fn boot(&mut self, _: u32, _: &VmConfig) -> Result<(), String> {
            if self.fail_boot { Err("boom".into()) } else { Ok(()) }
        }
        fn pause(&mut self, _: u32) -> Result<(), String> { Ok(()) }
        fn resume(&mut self, _: u32) -> Result<(), String> { Ok(()) }
        fn shutdown(&mut self, _: u32) -> Result<(), String> { Ok(()) }
    }

    fn mgr() -> Manager {
        Manager::new(Box::new(Mock::default()), 4, 4096)
    }
    fn cfg(name: &str, ram: u32) -> VmConfig {
        VmConfig { name: name.into(), ram_mb: ram, ..VmConfig::default() }
    }

    #[test]
    fn lifecycle() {
        let mut m = mgr();
        let id = m.create_vm(cfg("Work", 1024)).unwrap();
        m.start(id).unwrap();
        assert_eq!(m.vms()[0].state, VmState::Running);
        m.pause(id).unwrap();
        m.resume(id).unwrap();
        assert_eq!(m.delete_vm(id), Err(FmError::NotStopped(id)));
        m.stop(id).unwrap();
        m.delete_vm(id).unwrap();
        assert!(m.vms().is_empty());
    }

    #[test]
    fn invalid_transitions() {
        let mut m = mgr();
        let id = m.create_vm(cfg("A", 1024)).unwrap();
        assert!(matches!(m.pause(id), Err(FmError::InvalidTransition { .. })));
        m.start(id).unwrap();
        assert!(matches!(m.start(id), Err(FmError::InvalidTransition { .. })));
        assert_eq!(m.start(99), Err(FmError::NotFound(99)));
    }

    #[test]
    fn ram_budget_enforced_and_released() {
        let mut m = mgr(); // budget 4096
        let a = m.create_vm(cfg("A", 2048)).unwrap();
        let b = m.create_vm(cfg("B", 2048)).unwrap();
        let c = m.create_vm(cfg("C", 1024)).unwrap();
        m.start(a).unwrap();
        m.start(b).unwrap();
        assert_eq!(m.ram_in_use_mb(), 4096);
        assert!(matches!(m.start(c), Err(FmError::RamBudget { needed: 1024, available: 0 })));
        m.pause(a).unwrap(); // paused still holds RAM
        assert!(m.start(c).is_err());
        m.stop(a).unwrap();
        m.start(c).unwrap();
    }

    #[test]
    fn boot_failure_goes_to_error_and_can_retry() {
        let mut m = Manager::new(Box::new(Mock { fail_boot: true }), 4, 4096);
        let id = m.create_vm(cfg("A", 1024)).unwrap();
        assert_eq!(m.start(id), Err(FmError::Engine("boom".into())));
        assert_eq!(m.vms()[0].state, VmState::Error);
        assert_eq!(m.vms()[0].last_error.as_deref(), Some("boom"));
        assert_eq!(m.ram_in_use_mb(), 0);
        m.delete_vm(id).unwrap(); // error VMs can be deleted
    }

    #[test]
    fn unsupported_engine_is_honest() {
        let mut m = Manager::new(Box::new(UnsupportedEngine), 4, 4096);
        let id = m.create_vm(cfg("A", 1024)).unwrap();
        let e = m.start(id).unwrap_err();
        assert_eq!(e, FmError::Engine("guest engine not implemented yet".into()));
    }

    #[test]
    fn limits_and_duplicates() {
        let mut m = Manager::new(Box::new(Mock::default()), 2, 4096);
        m.create_vm(cfg("A", 1024)).unwrap();
        assert!(matches!(m.create_vm(cfg("a ", 1024)), Err(FmError::DuplicateName(_))));
        m.create_vm(cfg("B", 1024)).unwrap();
        assert_eq!(m.create_vm(cfg("C", 1024)), Err(FmError::LimitReached(2)));
    }

    #[test]
    fn quota() {
        let mut m = mgr();
        let id = m.create_vm(cfg("A", 1024)).unwrap();
        m.set_usage(id, 8192).unwrap();
        assert!(matches!(m.set_usage(id, 8193), Err(FmError::QuotaExceeded { .. })));
    }

    #[test]
    fn package_validation() {
        for ok in ["com.whatsapp", "org.a.b_c.D9"] {
            assert!(validate_package(ok).is_ok(), "{ok}");
        }
        for bad in ["whatsapp", "com..x", "com.1x", "com.x y", "", ".com.x", "com.x."] {
            assert!(validate_package(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn apps() {
        let mut m = mgr();
        let id = m.create_vm(cfg("A", 1024)).unwrap();
        m.clone_app(id, "com.whatsapp", "WhatsApp", IsolationProfile::default()).unwrap();
        assert!(matches!(
            m.clone_app(id, "com.whatsapp", "WA", IsolationProfile::default()),
            Err(FmError::DuplicateApp(_))
        ));
        assert!(m.clone_app(7, "com.x.y", "X", IsolationProfile::default()).is_err());
        m.remove_app(id, "com.whatsapp").unwrap();
        assert!(m.remove_app(id, "com.whatsapp").is_err());
        m.clone_app(id, "com.a.b", "AB", IsolationProfile::default()).unwrap();
        m.delete_vm(id).unwrap();
        assert!(m.apps().is_empty());
    }

    #[test]
    fn app_isolation_can_be_changed() {
        let mut m = mgr();
        let id = m.create_vm(cfg("A", 1024)).unwrap();
        m.clone_app(id, "com.roblox.client", "Roblox", IsolationProfile::default()).unwrap();
        let all = IsolationProfile::from_flags(15);
        m.set_app_isolation(id, "com.roblox.client", all).unwrap();
        assert_eq!(m.apps()[0].isolation, all);
        assert!(m.set_app_isolation(id, "com.nope.app", all).is_err());
        assert!(m.set_app_isolation(9, "com.roblox.client", all).is_err());
        assert!(m.to_json().contains("\"block_network\":true"));
    }

    #[test]
    fn isolation_flags_roundtrip() {
        for f in 0..16 {
            assert_eq!(IsolationProfile::from_flags(f).to_flags(), f);
        }
    }

    #[test]
    fn create_and_update_from_kv() {
        let mut m = mgr();
        let id = m.create_vm_kv("Gry", "android=9;ram_mb=1024;renderer=vulkan;gps=real").unwrap();
        let c = &m.vms()[0].config;
        assert_eq!((c.android, c.ram_mb, c.renderer), (AndroidVersion::Android9, 1024, Renderer::Vulkan));
        // bad kv creates nothing
        assert!(m.create_vm_kv("X", "ram_mb=10").is_err());
        assert!(m.create_vm_kv("Y", "bogus=1").is_err());
        assert_eq!(m.vms().len(), 1);

        m.update_vm_kv(id, "android=12;ram_mb=2048;max_fps=90").unwrap();
        assert_eq!(m.vms()[0].config.android, AndroidVersion::Android12);
        // all-or-nothing: Android 13 with 1024 MB is invalid, so nothing changes
        let before = m.vms()[0].config.clone();
        assert!(m.update_vm_kv(id, "android=13;ram_mb=1024;max_fps=30").is_err());
        assert_eq!(m.vms()[0].config, before);
        // quota
        m.set_usage(id, 5000).unwrap();
        assert!(matches!(m.update_vm_kv(id, "storage_limit_mb=2048"), Err(FmError::QuotaExceeded { .. })));
        // not while running
        m.start(id).unwrap();
        assert_eq!(m.update_vm_kv(id, "max_fps=30"), Err(FmError::NotStopped(id)));
    }

    #[test]
    fn idle_auto_pause() {
        let mut m = mgr();
        let a = m
            .create_vm(VmConfig { name: "A".into(), auto_pause_idle_secs: 60, ..VmConfig::default() })
            .unwrap();
        let bg = m
            .create_vm(VmConfig {
                name: "B".into(),
                auto_pause_idle_secs: 60,
                run_in_background: true,
                ..VmConfig::default()
            })
            .unwrap();
        let never = m.create_vm(cfg("C", 1024)).unwrap();
        for id in [a, bg, never] {
            m.start(id).unwrap();
        }
        assert!(m.tick(1000).is_empty()); // starts the idle timers
        assert!(m.tick(1059).is_empty());
        m.touch(a, 1050).unwrap();
        assert!(m.tick(1100).is_empty()); // only 50 s since the touch
        assert_eq!(m.tick(1110), vec![a]);
        assert_eq!(m.vms()[0].state, VmState::Paused);
        assert_eq!(m.vms()[1].state, VmState::Running); // background VM is never auto-paused
        assert_eq!(m.vms()[2].state, VmState::Running); // idle pause is off
        assert!(m.tick(5000).is_empty());
        m.resume(a).unwrap();
        assert_eq!(m.vms()[0].last_active_secs, None); // timer restarts after resume
    }

    #[test]
    fn trim_is_called_only_when_enabled() {
        use std::cell::Cell;
        use std::rc::Rc;
        struct Trimmer(Rc<Cell<u32>>);
        impl GuestEngine for Trimmer {
            fn boot(&mut self, _: u32, _: &VmConfig) -> Result<(), String> { Ok(()) }
            fn pause(&mut self, _: u32) -> Result<(), String> { Ok(()) }
            fn resume(&mut self, _: u32) -> Result<(), String> { Ok(()) }
            fn shutdown(&mut self, _: u32) -> Result<(), String> { Ok(()) }
            fn trim_memory(&mut self, _: u32) -> Result<(), String> {
                self.0.set(self.0.get() + 1);
                Ok(())
            }
        }
        let n = Rc::new(Cell::new(0));
        let mut m = Manager::new(Box::new(Trimmer(n.clone())), 4, 8192);
        let on = m.create_vm(cfg("On", 1024)).unwrap();
        let off = m
            .create_vm(VmConfig { name: "Off".into(), trim_memory_when_paused: false, ..VmConfig::default() })
            .unwrap();
        m.start(on).unwrap();
        m.start(off).unwrap();
        m.pause(on).unwrap();
        m.pause(off).unwrap();
        assert_eq!(n.get(), 1);
    }

    #[test]
    fn host_state_changes_effective_values_in_json() {
        let mut m = mgr();
        m.create_vm_kv("A", "max_fps=60;cpu_cores=4").unwrap();
        assert!(m.to_json().contains("\"effective_fps\":60,\"effective_cores\":4"));
        m.set_host(HostInfo { thermal: Thermal::Hot, ..HostInfo::default() });
        assert!(m.to_json().contains("\"effective_fps\":30,\"effective_cores\":2"));
    }

    #[test]
    fn save_load_roundtrip() {
        let mut m = mgr();
        let a = m
            .create_vm(VmConfig {
                name: "Gry ąę".into(),
                renderer: Renderer::Vulkan,
                run_in_background: true,
                android: AndroidVersion::Android9,
                ram_mb: 1024,
                gps: crate::config::GpsMode::Fake,
                fake_lat_e6: 52_000_000,
                auto_pause_idle_secs: 90,
                ..VmConfig::default()
            })
            .unwrap();
        m.create_vm(cfg("Praca", 1024)).unwrap();
        m.set_usage(a, 300).unwrap();
        m.clone_app(a, "com.x.game", "Gra X", IsolationProfile { block_network: true, ..Default::default() }).unwrap();
        m.start(a).unwrap();
        let text = m.save();
        let m2 = Manager::load(&text, Box::new(Mock::default()), 4, 4096).unwrap();
        assert_eq!(m2.vms().len(), 2);
        assert!(m2.vms().iter().all(|v| v.state == VmState::Stopped));
        assert_eq!(m2.vms()[0].config, m.vms()[0].config);
        assert_eq!(m2.vms()[1].config, m.vms()[1].config);
        assert_eq!(m2.vms()[0].used_mb, 300);
        assert_eq!(m2.apps(), m.apps());
        assert_eq!(m2.save(), text);
        // ids keep increasing after load
        let mut m2 = m2;
        assert_eq!(m2.create_vm(cfg("Nowy", 1024)).unwrap(), 3);
    }

    #[test]
    fn load_rejects_garbage() {
        let l = |t: &str| Manager::load(t, Box::new(Mock::default()), 4, 4096);
        let h = "freemaster-state\tv2\n";
        assert!(l("nope").is_err());
        assert!(l("freemaster-state\tv1\n").is_err()); // old format is not silently accepted
        assert!(l(&format!("{h}vm\t1\tA\t0\tandroid=99")).is_err());
        assert!(l(&format!("{h}vm\t1\tA\t0\tram_mb=10")).is_err());
        assert!(l(&format!("{h}vm\t1\tA\t0\tbogus=1")).is_err());
        assert!(l(&format!("{h}vm\t1\tA\t99999\tstorage_limit_mb=2048")).is_err());
        assert!(l(&format!("{h}wat\n")).is_err());
        assert!(l(&format!("{h}app\t5\tcom.a.b\tX\t0\n")).is_err());
        assert!(l(&format!("{h}vm\t1\tA\t0\t")).is_ok()); // empty kv = defaults
    }

    #[test]
    fn json_shape() {
        let mut m = mgr();
        let id = m.create_vm(cfg("Q\"uote", 1024)).unwrap();
        m.clone_app(id, "com.a.b", "AB", IsolationProfile::default()).unwrap();
        let j = m.to_json();
        assert!(j.starts_with("{\"ram_budget_mb\":4096,\"ram_used_mb\":0,\"vms\":[{\"id\":1,\"name\":\"Q\\\"uote\""));
        assert!(j.contains("\"state\":\"stopped\""));
        assert!(j.contains("\"last_error\":null"));
        assert!(j.contains("\"settings\":{\"android\":\"11\",\"ram_mb\":\"1024\""));
        assert!(j.contains("\"package\":\"com.a.b\""));
        assert!(j.ends_with("}]}]}"));
    }
}
