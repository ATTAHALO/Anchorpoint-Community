// 技能书：每个技能 = 人设 + 输入提示 + 行为注意事项 + 可选本地执行器
// Copyright © 2026 attahalo (光明环星). All rights reserved.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillBook {
    pub version: u32,
    #[serde(default)]
    pub global_notes: Vec<String>,
    pub skills: Vec<Skill>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skill {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub desc: String,
    #[serde(default)]
    pub input_hint: String,
    #[serde(default)]
    pub system: String,
    /// 给模型看的硬约束，拼在 system 末尾。用户也能在界面展开查看。
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default = "default_temp")]
    pub temperature: f32,
    /// true = 不调 API 也能跑，避免用户没填 Key 时整个技能书是空的
    #[serde(default)]
    pub local: bool,
}

fn default_temp() -> f32 {
    0.3
}

impl SkillBook {
    pub fn builtin() -> Self {
        let raw = include_str!("../../../skills/builtin.json");
        serde_json::from_str(raw).unwrap_or_else(|e| {
            tracing::error!("技能书解析失败，退回空表: {e}");
            Self { version: 1, global_notes: Vec::new(), skills: Vec::new() }
        })
    }

    /// 用户目录下的覆盖版本优先（%APPDATA%\Anchorpoint\skills.json）
    pub fn load(dir: &Path) -> Self {
        let p = dir.join("skills.json");
        if let Ok(s) = std::fs::read_to_string(&p) {
            match serde_json::from_str::<SkillBook>(&s) {
                Ok(b) if !b.skills.is_empty() => return b,
                Ok(_) => tracing::warn!("{} 里没有技能，改用内置", p.display()),
                Err(e) => tracing::warn!("{} 解析失败: {e}", p.display()),
            }
        }
        Self::builtin()
    }

    pub fn get(&self, id: &str) -> Option<&Skill> {
        self.skills.iter().find(|s| s.id == id)
    }

    /// 拼出最终 system prompt：技能人设 → 全局铁律 → 本技能注意事项
    pub fn system_prompt(&self, skill: &Skill) -> String {
        let mut s = String::new();
        s.push_str("你是「定锚 Anchorpoint」内置的助手。定锚是一款 Windows 桌面工具，");
        s.push_str("把 C 盘上的缓存、AI 模型、大目录搬到其他盘，并在原位置留下目录联接（Junction），");
        s.push_str("让程序无感知继续工作。\n\n");

        if !skill.system.trim().is_empty() {
            s.push_str("【当前技能】");
            s.push_str(&skill.name);
            s.push('\n');
            s.push_str(skill.system.trim());
            s.push_str("\n\n");
        }

        if !self.global_notes.is_empty() {
            s.push_str("【不可违反的铁律】\n");
            for (i, n) in self.global_notes.iter().enumerate() {
                s.push_str(&format!("{}. {}\n", i + 1, n));
            }
            s.push('\n');
        }

        if !skill.notes.is_empty() {
            s.push_str("【本技能的注意事项】\n");
            for (i, n) in skill.notes.iter().enumerate() {
                s.push_str(&format!("{}. {}\n", i + 1, n));
            }
            s.push('\n');
        }

        s.push_str("输出要求：中文，直接给结论和可执行步骤，不要寒暄，不要说“作为 AI”。");
        s.push_str("涉及路径一律用 Windows 形式。不确定的事情明说不确定，不要编。");
        s
    }
}

/// 本地技能：不联网也能给出确定结论
pub fn run_local(id: &str, input: &str) -> Result<String> {
    let raw = input.trim().trim_matches('"');
    if raw.is_empty() {
        return Err(anyhow::anyhow!("请填一个目录或文件路径"));
    }
    let p = PathBuf::from(raw);
    if !p.exists() {
        return Err(anyhow::anyhow!("路径不存在：{}", p.display()));
    }

    match id {
        "local-check" => local_check(&p),
        "local-size" => local_size(&p),
        _ => Err(anyhow::anyhow!("没有名为 {id} 的本地技能")),
    }
}

fn local_check(p: &Path) -> Result<String> {
    use anchorpoint_engine::finder;
    use anchorpoint_engine::scan::CancelToken;
    use anchorpoint_engine::types::human_size;

    let mut out = String::new();
    out.push_str(&format!("路径：{}\n\n", p.display()));

    // 1. 体积
    let tok = CancelToken::default();
    let (bytes, nfiles) = if p.is_dir() {
        let w = finder::walk(p, 200_000, &tok);
        (w.files.iter().map(|(_, s)| *s).sum::<u64>(), w.files.len() as u64)
    } else {
        (std::fs::metadata(p).map(|m| m.len()).unwrap_or(0), 1)
    };
    out.push_str(&format!("体积：{}，{} 个文件\n\n", human_size(bytes), nfiles));

    // 2. 系统目录判定
    let sys = is_system_path(p);
    // 3. 规则库匹配
    let hit = match_rule(p);

    out.push_str("判定：\n");
    if sys {
        out.push_str("  ✗ 不建议搬。这是 Windows 系统目录，改动会让系统更新、驱动或 UWP 应用出错。\n");
    } else if nfiles == 0 {
        out.push_str("  · 空目录。可以直接在资源管理器里删掉，不需要建链。\n");
    } else if bytes < 50 * 1024 * 1024 {
        out.push_str("  · 太小（小于 50MB）。搬过去省不了多少空间，还要多一层链接，不划算。\n");
    } else {
        out.push_str("  ✓ 可以搬。建议先退出占用它的程序，再用「链接工坊」建链。\n");
    }

    if let Some((name, lock)) = hit {
        out.push_str(&format!("\n命中内置规则：{name}\n"));
        if lock {
            out.push_str("  该目录名由程序硬编码，迁移后必须保留原目录名，否则程序会当成首次启动。\n");
        }
    }

    // 4. 是否已经在别的盘
    if let Some(root) = p.components().next() {
        let r = root.as_os_str().to_string_lossy().to_string();
        out.push_str(&format!("\n所在卷：{r}\n"));
        if !r.eq_ignore_ascii_case("C:") && !r.eq_ignore_ascii_case("C:\\") {
            out.push_str("  已经不在 C 盘，二次迁移通常没有收益。\n");
        }
    }

    // 5. 是否已经是链接
    if std::fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
        out.push_str("\n注意：这个路径本身已经是符号链接/联接，不要重复迁移。\n");
    }

    out.push_str("\n以上为本地规则判定，未上传任何数据。");
    Ok(out)
}

fn local_size(p: &Path) -> Result<String> {
    use anchorpoint_engine::types::human_size;

    if !p.is_dir() {
        return Err(anyhow::anyhow!("这不是目录：{}", p.display()));
    }
    let mut items: Vec<(String, u64)> = Vec::new();
    for e in std::fs::read_dir(p)?.flatten() {
        let path = e.path();
        let sz = if path.is_dir() {
            dir_size_shallow(&path)
        } else {
            e.metadata().map(|m| m.len()).unwrap_or(0)
        };
        items.push((e.file_name().to_string_lossy().into_owned(), sz));
    }
    items.sort_by(|a, b| b.1.cmp(&a.1));
    let total: u64 = items.iter().map(|x| x.1).sum();

    let mut out = format!("{} 合计 {}\n\n前 12 项：\n", p.display(), human_size(total));
    for (name, sz) in items.iter().take(12) {
        let pct = if total > 0 { *sz as f64 / total as f64 * 100.0 } else { 0.0 };
        out.push_str(&format!("  {:>9}  {:>5.1}%  {}\n", human_size(*sz), pct, name));
    }
    if items.len() > 12 {
        out.push_str(&format!("  …另 {} 项\n", items.len() - 12));
    }
    out.push_str("\n浅层统计，只累加子目录第一层的文件，不深入递归，很快。");
    Ok(out)
}

fn dir_size_shallow(p: &Path) -> u64 {
    let mut n = 0u64;
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            if let Ok(md) = e.metadata() {
                if md.is_file() {
                    n += md.len();
                }
            }
        }
    }
    n
}

fn is_system_path(p: &Path) -> bool {
    let s = p.to_string_lossy().to_lowercase().replace('/', "\\");
    let sys = [
        "c:\\windows",
        "c:\\program files\\windowsapps",
        "c:\\programdata\\microsoft",
        "c:\\$",
        "c:\\system volume information",
        "c:\\recovery",
        "c:\\boot",
        "c:\\perflogs",
    ];
    if sys.iter().any(|x| s == *x || s.starts_with(&format!("{x}\\"))) {
        return true;
    }
    // 盘符根
    let t = s.trim_end_matches('\\');
    t.len() == 2 && t.ends_with(':')
}

fn match_rule(p: &Path) -> Option<(String, bool)> {
    use anchorpoint_core::rule::RuleSet;
    let raw = include_str!("../../../rules/builtin.json");
    let set: RuleSet = serde_json::from_str(raw).ok()?;
    let target = p.to_string_lossy().to_lowercase().replace('/', "\\");
    for r in &set.rules {
        for c in &r.caches {
            let pat = expand_env(&c.path).to_lowercase().replace('/', "\\");
            if !pat.is_empty() && target.ends_with(&pat) {
                return Some((r.name.clone(), c.lock_name));
            }
        }
    }
    None
}

fn expand_env(s: &str) -> String {
    let mut out = s.to_string();
    for (k, v) in std::env::vars() {
        let ph = format!("%{}%", k.to_uppercase());
        if out.to_uppercase().contains(&ph) {
            out = out.replace(&ph, &v);
        }
    }
    out
}
