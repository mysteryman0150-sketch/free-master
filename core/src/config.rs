use crate::error::FmError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AndroidVersion {
    Android7,
    Android9,
    Android11,
}

impl AndroidVersion {
    pub fn from_code(c: u32) -> Option<Self> {
        match c {
            7 => Some(Self::Android7),
            9 => Some(Self::Android9),
            11 => Some(Self::Android11),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Android7 => "7",
            Self::Android9 => "9",
            Self::Android11 => "11",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "7" => Some(Self::Android7),
            "9" => Some(Self::Android9),
            "11" => Some(Self::Android11),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renderer {
    Auto,
    Vulkan,
    Gles,
}

impl Renderer {
    pub fn from_code(c: u32) -> Option<Self> {
        match c {
            0 => Some(Self::Auto),
            1 => Some(Self::Vulkan),
            2 => Some(Self::Gles),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Vulkan => "vulkan",
            Self::Gles => "gles",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(Self::Auto),
            "vulkan" => Some(Self::Vulkan),
            "gles" => Some(Self::Gles),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmConfig {
    pub name: String,
    pub android: AndroidVersion,
    pub ram_mb: u32,
    pub storage_limit_mb: u32,
    pub max_fps: u32,
    pub renderer: Renderer,
    pub run_in_background: bool,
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
        }
    }
}

/// True if the text has no control characters (tabs/newlines would break the
/// persistence format and are never wanted in a display name anyway).
pub(crate) fn is_clean_text(s: &str) -> bool {
    !s.chars().any(|c| c.is_control())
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
        if !(1024..=65536).contains(&self.storage_limit_mb) {
            return bad("storage_limit_mb must be 1024-65536");
        }
        if !(15..=144).contains(&self.max_fps) {
            return bad("max_fps must be 15-144");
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
        let mut c = VmConfig::default();
        c.ram_mb = 100;
        assert!(c.validate().is_err());
        let mut c = VmConfig::default();
        c.name = "  ".into();
        assert!(c.validate().is_err());
        let mut c = VmConfig::default();
        c.name = "a\tb".into();
        assert!(c.validate().is_err());
        let mut c = VmConfig::default();
        c.max_fps = 240;
        assert!(c.validate().is_err());
    }

    #[test]
    fn enum_roundtrips() {
        for v in [AndroidVersion::Android7, AndroidVersion::Android9, AndroidVersion::Android11] {
            assert_eq!(AndroidVersion::parse(v.as_str()), Some(v));
        }
        for r in [Renderer::Auto, Renderer::Vulkan, Renderer::Gles] {
            assert_eq!(Renderer::parse(r.as_str()), Some(r));
        }
        assert_eq!(AndroidVersion::from_code(10), None);
    }
}
