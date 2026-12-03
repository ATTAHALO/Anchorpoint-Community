// 规则库：内置 + 用户自定义

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleSet {
    pub version: u32,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub vendor: String,
    #[serde(default)]
    pub detect: Detect,
    #[serde(default)]
    pub caches: Vec<CacheEntry>,
    /// 官方支持的环境变量（如 HF_HOME），优先于建链
    #[serde(default)]
    pub official_env: Option<OfficialEnv>,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Detect {
    #[serde(default)]
    pub process: Vec<String>,
    #[serde(default)]
    pub path: Vec<String>,
    #[serde(default)]
    pub registry: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheEntry {
    /// 支持 %LOCALAPPDATA% 等环境变量占位符
    pub path: String,
    #[serde(default = "default_kind")]
    pub kind: CacheKind,
    /// 为 true 时目录名不可改（程序硬编码）
    #[serde(default)]
    pub lock_name: bool,
    #[serde(default = "default_confidence")]
    pub confidence: Confidence,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CacheKind { Cache, Data, Model, Resource }

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Confidence { High, Medium, Low }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficialEnv {
    pub var: String,
    pub desc: String,
}

fn default_kind() -> CacheKind { CacheKind::Cache }
fn default_confidence() -> Confidence { Confidence::High }

impl Rule {
    pub fn is_ai(&self) -> bool {
        let n = self.name.to_lowercase();
        n.contains("ai") || n.contains("gpt") || n.contains("llm") || n.contains("model")
    }
}

impl CacheEntry {
    pub fn resolved(&self) -> Option<PathBuf> {
        expand_env(&self.path)
    }
}

/// 展开 %VAR% 占位符
pub fn expand_env(s: &str) -> Option<PathBuf> {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        let after = &rest[start + 1..];
        let end = after.find('%')?;
        let var = &after[..end];
        let val = std::env::var(var).ok()?;
        out.push_str(&rest[..start]);
        out.push_str(&val);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Some(PathBuf::from(out))
}

impl RuleSet {
    pub fn builtin() -> crate::Result<Self> {
        let s = include_str!("../../../rules/builtin.json");
        serde_json::from_str(s).map_err(|e| Error::Rule(e.to_string()).into())
    }

    pub fn load_user() -> Option<Self> {
        let p = Config::dir().join("rules.json");
        let s = std::fs::read_to_string(p).ok()?;
        serde_json::from_str(&s).ok()
    }

    /// 合并内置与用户规则，用户规则优先
    pub fn merged() -> crate::Result<Self> {
        let mut set = Self::builtin()?;
        if let Some(user) = Self::load_user() {
            for r in user.rules {
                set.rules.retain(|x| x.id != r.id);
                set.rules.push(r);
            }
        }
        Ok(set)
    }

    pub fn find(&self, id: &str) -> Option<&Rule> {
        self.rules.iter().find(|r| r.id == id)
    }
}

use crate::{config::Config, error::Error};
