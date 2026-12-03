// 规则匹配：按进程名与路径识别应用

use anchorpoint_core::rule::{CacheEntry, Confidence};
use anchorpoint_core::rule::{Rule, RuleSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct RuleHit {
    pub rule_id: String,
    pub rule_name: String,
    pub vendor: String,
    pub confidence: Confidence,
    pub caches: Vec<CacheEntry>,
    pub note: String,
}

/// 按正在运行的进程名匹配
pub fn identify_by_process(processes: &[String]) -> Vec<RuleHit> {
    let Ok(set) = RuleSet::merged() else { return vec![] };
    let lower: Vec<String> = processes.iter().map(|p| p.to_ascii_lowercase()).collect();
    set.rules.iter()
        .filter(|r| {
            r.detect.process.iter().any(|p| {
                let pl = p.to_ascii_lowercase();
                lower.iter().any(|x| *x == pl)
            })
        })
        .map(|r| to_hit(r, Confidence::High))
        .collect()
}

/// 按路径匹配：找到最具体的规则（路径前缀最长）
pub fn identify_by_path(path: &Path) -> Option<RuleHit> {
    let set = RuleSet::merged().ok()?;
    let target = path.to_string_lossy().to_lowercase();
    let mut best: Option<(usize, &Rule, Confidence)> = None;

    for r in &set.rules {
        for c in &r.caches {
            let Some(resolved) = c.resolved() else { continue };
            let rs = resolved.to_string_lossy().to_lowercase();
            if target.starts_with(&rs) && rs.len() > best.as_ref().map(|b| b.0).unwrap_or(0) {
                best = Some((rs.len(), r, c.confidence));
            }
        }
    }
    best.map(|(_, r, conf)| to_hit(r, conf))
}

/// 该路径是否属于受保护的缓存目录（禁止改名）
pub fn is_name_locked(path: &Path) -> bool {
    let set = match RuleSet::merged() { Ok(s) => s, Err(_) => return false };
    let target = path.to_string_lossy().to_lowercase();
    set.rules.iter().any(|r| {
        r.caches.iter().any(|c| {
            if !c.lock_name { return false; }
            c.resolved()
                .map(|p| target.starts_with(p.to_string_lossy().to_lowercase().as_str()))
                .unwrap_or(false)
        })
    })
}

/// 列出所有 AI 类应用规则
pub fn ai_rules() -> Vec<RuleHit> {
    let Ok(set) = RuleSet::merged() else { return vec![] };
    set.rules.iter().filter(|r| r.is_ai()).map(|r| to_hit(r, Confidence::High)).collect()
}

/// 该规则的最佳迁移方式建议
pub fn suggest_approach(r: &Rule) -> Approach {
    if r.official_env.is_some() {
        return Approach::OfficialSetting;
    }
    if r.id == "steam" || r.id == "wechat" || r.id == "qq" {
        return Approach::OfficialSetting;
    }
    Approach::Junction
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approach {
    /// 应用自身提供路径设置，优先用官方
    OfficialSetting,
    /// 无官方支持，建 Junction
    Junction,
}

fn to_hit(r: &Rule, confidence: Confidence) -> RuleHit {
    RuleHit {
        rule_id: r.id.clone(),
        rule_name: r.name.clone(),
        vendor: r.vendor.clone(),
        confidence,
        caches: r.caches.clone(),
        note: r.note.clone(),
    }
}

/// 把规则里的占位符路径展开成实际路径列表
pub fn resolved_cache_paths(r: &RuleHit) -> Vec<(PathBuf, CacheEntry)> {
    r.caches.iter()
        .filter_map(|c| c.resolved().map(|p| (p, c.clone())))
        .filter(|(p, _)| p.exists())
        .collect()
}
