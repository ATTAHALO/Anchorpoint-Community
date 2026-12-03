// AI 设置持久化：provider / 模型 / 各厂商 Key / 快捷键
// Copyright © 2026 attahalo (光明环星). All rights reserved.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiSettings {
    pub provider: String,
    pub model: String,
    /// 覆盖厂商默认端点（自建网关 / 代理），空则用内置
    #[serde(default)]
    pub endpoint: String,
    /// 各厂商 Key。存储时做了可逆混淆，防止误读，不是加密。
    #[serde(default)]
    pub keys: BTreeMap<String, String>,
    #[serde(default = "default_hotkey")]
    pub hotkey: String,
    #[serde(default = "yes")]
    pub hotkey_enabled: bool,
    #[serde(default = "default_skill")]
    pub skill: String,
    #[serde(default = "default_temp")]
    pub temperature: f32,
    #[serde(default = "default_tokens")]
    pub max_tokens: u32,
}

fn default_hotkey() -> String {
    "Ctrl+Alt+A".into()
}
fn yes() -> bool {
    true
}
fn default_skill() -> String {
    "migrate-advisor".into()
}
fn default_temp() -> f32 {
    0.3
}
fn default_tokens() -> u32 {
    1200
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            provider: "deepseek".into(),
            model: "deepseek-chat".into(),
            endpoint: String::new(),
            keys: BTreeMap::new(),
            hotkey: default_hotkey(),
            hotkey_enabled: true,
            skill: default_skill(),
            temperature: default_temp(),
            max_tokens: default_tokens(),
        }
    }
}

impl AiSettings {
    pub fn path(dir: &Path) -> PathBuf {
        dir.join("ai.json")
    }

    pub fn load(dir: &Path) -> Self {
        let p = Self::path(dir);
        let Ok(s) = std::fs::read_to_string(&p) else {
            return Self::default();
        };
        match serde_json::from_str::<AiSettings>(&s) {
            Ok(mut v) => {
                for (k, val) in v.keys.iter_mut() {
                    if !val.is_empty() {
                        *val = deobfuscate(val);
                    }
                }
                v
            }
            Err(e) => {
                tracing::warn!("ai.json 解析失败: {e}");
                Self::default()
            }
        }
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        let mut clone = self.clone();
        for (_, v) in clone.keys.iter_mut() {
            if !v.is_empty() {
                *v = obfuscate(v);
            }
        }
        let s = serde_json::to_string_pretty(&clone)?;
        std::fs::write(Self::path(dir), s)?;
        Ok(())
    }

    pub fn key_of(&self, provider: &str) -> String {
        self.keys.get(provider).cloned().unwrap_or_default()
    }
}

/// 简单的可逆变换：让 key 不会以明文出现在配置文件里。
/// 明确说清楚：这挡不住有心人，只是防止截图和误传时直接泄露。
fn obfuscate(s: &str) -> String {
    let bytes: Vec<u8> = s.bytes().map(|b| b ^ 0x5A).collect();
    format!("v1:{}", hex(&bytes))
}

fn deobfuscate(s: &str) -> String {
    let Some(rest) = s.strip_prefix("v1:") else {
        return s.to_string(); // 兼容用户手工填的明文
    };
    let bytes = unhex(rest);
    String::from_utf8_lossy(&bytes.iter().map(|b| b ^ 0x5A).collect::<Vec<u8>>()).into_owned()
}

fn hex(b: &[u8]) -> String {
    const T: &[u8] = b"0123456789abcdef";
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        s.push(T[(x >> 4) as usize] as char);
        s.push(T[(x & 0xF) as usize] as char);
    }
    s
}

fn unhex(s: &str) -> Vec<u8> {
    let cs: Vec<char> = s.chars().collect();
    let mut out = Vec::with_capacity(cs.len() / 2);
    let mut i = 0;
    while i + 1 < cs.len() {
        let hi = cs[i].to_digit(16).unwrap_or(0) as u8;
        let lo = cs[i + 1].to_digit(16).unwrap_or(0) as u8;
        out.push((hi << 4) | lo);
        i += 2;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_hides_plaintext() {
        let s = "sk-abcdef123456";
        let o = obfuscate(s);
        assert!(!o.contains("sk-"));
        assert_eq!(deobfuscate(&o), s);
    }

    #[test]
    fn accepts_plaintext() {
        assert_eq!(deobfuscate("sk-manual"), "sk-manual");
    }
}
