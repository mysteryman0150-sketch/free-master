use crate::manager::VmState;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FmError {
    InvalidConfig(String),
    NotFound(u32),
    InvalidTransition { from: VmState, to: VmState },
    NotStopped(u32),
    LimitReached(usize),
    DuplicateName(String),
    DuplicateApp(String),
    RamBudget { needed: u32, available: u32 },
    QuotaExceeded { limit_mb: u32, wanted_mb: u32 },
    Engine(String),
    Parse(String),
}

impl fmt::Display for FmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FmError::InvalidConfig(m) => write!(f, "invalid config: {m}"),
            FmError::NotFound(id) => write!(f, "no VM with id {id}"),
            FmError::InvalidTransition { from, to } => {
                write!(f, "cannot go from {} to {}", from.as_str(), to.as_str())
            }
            FmError::NotStopped(id) => write!(f, "VM {id} must be stopped first"),
            FmError::LimitReached(n) => write!(f, "limit of {n} VMs reached"),
            FmError::DuplicateName(n) => write!(f, "a VM named '{n}' already exists"),
            FmError::DuplicateApp(p) => write!(f, "'{p}' is already cloned into this VM"),
            FmError::RamBudget { needed, available } => write!(
                f,
                "not enough RAM budget: need {needed} MB, {available} MB free"
            ),
            FmError::QuotaExceeded { limit_mb, wanted_mb } => {
                write!(f, "storage quota {limit_mb} MB exceeded (wanted {wanted_mb} MB)")
            }
            FmError::Engine(m) => write!(f, "engine error: {m}"),
            FmError::Parse(m) => write!(f, "state parse error: {m}"),
        }
    }
}

impl std::error::Error for FmError {}
