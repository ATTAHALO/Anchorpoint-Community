// 配置模型：对应 config.toml

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub migrate: Migrate,
    pub link: Link,
    pub compress: Compress,
    pub scan: Scan,
    pub safety: Safety,
    pub storage: Storage,
    pub developer: Developer,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct General {
    pub language: String,
    pub theme: Theme,
    pub scale: f32,
    pub start_minimized: bool,
    pub close_to_tray: bool,
    pub autostart: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Theme { Dark, Light, Vivid }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Migrate {
    pub default_target: PathBuf,
    pub verify_level: VerifyLevel,
    pub concurrency: usize,
    pub speed_limit_mbps: u64,
    pub keep_source_hours: u32,
    pub dry_run_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Link {
    pub default_type: LinkKind,
    pub allow_symlink: bool,
    pub lock_cache_name: bool,
    pub confirm_before_remove: bool,
    pub patrol_hours: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Compress {
    pub default_level: CompressLevel,
    pub skip_compressed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Scan {
    pub engine: Engine,
    pub exclude: Vec<PathBuf>,
    pub use_cache: bool,
    pub cache_hours: u32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Engine { Auto, Mft, Walk }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Safety {
    pub protected: Vec<PathBuf>,
    pub write_manifest: bool,
    pub advanced_mode: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Storage {
    pub log_retention_days: u32,
    pub db_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Developer {
    pub enabled: bool,
    pub debug_log: bool,
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: "zh-CN".into(),
            theme: Theme::Dark,
            scale: 1.0,
            start_minimized: false,
            close_to_tray: true,
            autostart: false,
        }
    }
}

impl Default for Migrate {
    fn default() -> Self {
        Self {
            default_target: PathBuf::from("D:\\Anchorpoint"),
            verify_level: VerifyLevel::Standard,
            concurrency: 4,
            speed_limit_mbps: 0,
            keep_source_hours: 24,
            dry_run_default: false,
        }
    }
}

impl Default for Link {
    fn default() -> Self {
        Self {
            default_type: LinkKind::Junction,
            allow_symlink: false,
            lock_cache_name: true,
            confirm_before_remove: true,
            patrol_hours: 24,
        }
    }
}

impl Default for Compress {
    fn default() -> Self {
        Self { default_level: CompressLevel::Balanced, skip_compressed: true }
    }
}

impl Default for Scan {
    fn default() -> Self {
        Self {
            engine: Engine::Auto,
            exclude: vec![
                PathBuf::from("C:\\Windows"),
                PathBuf::from("C:\\ProgramData\\Package Cache"),
            ],
            use_cache: true,
            cache_hours: 12,
        }
    }
}

impl Default for Safety {
    fn default() -> Self {
        Self {
            protected: vec![
                PathBuf::from("C:\\Windows"),
                PathBuf::from("C:\\Program Files"),
                PathBuf::from("C:\\Program Files (x86)"),
                PathBuf::from("C:\\ProgramData\\Microsoft"),
            ],
            write_manifest: true,
            advanced_mode: false,
        }
    }
}

impl Default for Storage {
    fn default() -> Self {
        Self { log_retention_days: 30, db_path: None }
    }
}

impl Default for Developer {
    fn default() -> Self {
        Self { enabled: false, debug_log: false }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            general: General::default(),
            migrate: Migrate::default(),
            link: Link::default(),
            compress: Compress::default(),
            scan: Scan::default(),
            safety: Safety::default(),
            storage: Storage::default(),
            developer: Developer::default(),
        }
    }
}

impl Config {
    pub fn dir() -> PathBuf {
        if let Ok(v) = std::env::var("APPDATA") {
            return Path::new(&v).join("Anchorpoint");
        }
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    }

    pub fn path() -> PathBuf {
        Self::dir().join("config.toml")
    }

    pub fn load() -> crate::Result<Self> {
        let p = Self::path();
        if !p.exists() {
            let c = Self::default();
            c.save()?;
            return Ok(c);
        }
        let s = std::fs::read_to_string(&p)?;
        toml::from_str(&s).map_err(|e| Error::Config(e.to_string()).into())
    }

    pub fn save(&self) -> crate::Result<()> {
        let dir = Self::dir();
        std::fs::create_dir_all(&dir)?;
        let s = toml::to_string_pretty(self).map_err(|e| Error::Config(e.to_string()))?;
        std::fs::write(Self::path(), s)?;
        Ok(())
    }
}

use crate::error::Error;
pub use crate::models::{CompressLevel, LinkKind, VerifyLevel};
