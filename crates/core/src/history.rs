// 历史记录：追加式 JSONL 日志 + 内存回放
//
// 设计取舍：历史是只追加的审计流，不需要事务和并发查询。
// 用 JSONL 替代 SQLite 有三个实际收益：
//   1. 零 C 依赖 —— 任意 target 都能编，交叉编译不需要 C 工具链
//   2. 崩溃安全 —— 每次写完 sync，坏也只坏最后一行
//   3. 用户可直接用记事本打开、grep、备份
// 代价是查询要全量回放。历史量级在几千条，回放耗时 < 10ms，可接受。

use crate::models::{LinkKind, LinkRecord, Manifest};
use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// 一行日志。用 tag 区分事件类型，tag 取最短以压体积。
#[derive(Serialize, Deserialize)]
#[serde(tag = "t")]
enum Event {
    /// 建立一个链接
    #[serde(rename = "L")]
    Link {
        id: i64,
        original: String,
        target: String,
        kind: String,
        created_at: String,
        #[serde(default)]
        size_bytes: u64,
        #[serde(default = "yes")]
        healthy: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        manifest: Option<serde_json::Value>,
    },
    /// 健康状态翻转
    #[serde(rename = "H")]
    Health { id: i64, healthy: bool },
    /// 移除链接记录
    #[serde(rename = "R")]
    Remove { id: i64 },
    /// 一次迁移
    #[serde(rename = "M")]
    Migration {
        id: i64,
        source: String,
        target: String,
        kind: String,
        state: String,
        bytes_total: u64,
        started_at: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        finished_at: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
}

fn yes() -> bool {
    true
}

#[derive(Clone)]
struct StoredLink {
    rec: LinkRecord,
    manifest: Option<serde_json::Value>,
}

#[derive(Default)]
struct State {
    next_link_id: i64,
    next_mig_id: i64,
    links: Vec<StoredLink>,
    migrations: Vec<Event>,
}

impl State {
    fn replay(lines: impl Iterator<Item = String>) -> Self {
        let mut s = State {
            next_link_id: 1,
            next_mig_id: 1,
            ..Default::default()
        };
        for line in lines {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let ev: Event = match serde_json::from_str(line) {
                Ok(v) => v,
                // 单行损坏不应让整个历史不可用：跳过并继续
                Err(_) => continue,
            };
            match ev {
                Event::Link {
                    id,
                    original,
                    target,
                    kind,
                    created_at,
                    size_bytes,
                    healthy,
                    manifest,
                } => {
                    s.next_link_id = s.next_link_id.max(id + 1);
                    s.links.push(StoredLink {
                        rec: LinkRecord {
                            id,
                            original: PathBuf::from(original),
                            target: PathBuf::from(target),
                            kind: if kind.contains("ymlink") {
                                LinkKind::Symlink
                            } else {
                                LinkKind::Junction
                            },
                            created_at,
                            size_bytes,
                            healthy,
                        },
                        manifest,
                    });
                }
                Event::Health { id, healthy } => {
                    if let Some(l) = s.links.iter_mut().find(|l| l.rec.id == id) {
                        l.rec.healthy = healthy;
                    }
                }
                Event::Remove { id } => {
                    s.links.retain(|l| l.rec.id != id);
                }
                Event::Migration { id, .. } => {
                    s.next_mig_id = s.next_mig_id.max(id + 1);
                    s.migrations.push(ev);
                }
            }
        }
        s
    }
}

pub struct History {
    path: PathBuf,
    state: Mutex<State>,
}

impl History {
    /// 打开历史文件。文件不存在时创建空文件。
    /// 传 `anchorpoint.db` 之类的名字时，实际写入 `<同名>.jsonl`，以便与旧版本路径兼容。
    pub fn open(path: &Path) -> crate::Result<Self> {
        let path = normalize_path(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        drop(file);

        let lines = BufReader::new(std::fs::File::open(&path)?)
            .lines()
            .map_while(|l| l.ok());
        let state = State::replay(lines);
        Ok(Self {
            path,
            state: Mutex::new(state),
        })
    }

    pub fn open_default() -> crate::Result<Self> {
        let p = crate::config::Config::dir().join("anchorpoint.db");
        Self::open(&p)
    }

    fn append(&self, ev: &Event) -> crate::Result<()> {
        let mut line = serde_json::to_string(ev)
            .map_err(|e| crate::error::Error::Other(e.to_string()))?;
        line.push('\n');
        let mut f = OpenOptions::new().create(true).append(true).open(&self.path)?;
        f.write_all(line.as_bytes())?;
        f.sync_data()?;
        Ok(())
    }

    pub fn add_link(&self, r: &LinkRecord, manifest: Option<&Manifest>) -> crate::Result<i64> {
        let mut st = self.state.lock().unwrap();
        let id = st.next_link_id;
        st.next_link_id += 1;
        let mj = manifest
            .map(serde_json::to_value)
            .transpose()
            .map_err(|e| crate::error::Error::Other(e.to_string()))?;
        let ev = Event::Link {
            id,
            original: r.original.to_string_lossy().into_owned(),
            target: r.target.to_string_lossy().into_owned(),
            kind: format!("{:?}", r.kind),
            created_at: r.created_at.clone(),
            size_bytes: r.size_bytes,
            healthy: r.healthy,
            manifest: mj.clone(),
        };
        drop(st);
        self.append(&ev)?;
        let mut st = self.state.lock().unwrap();
        st.links.push(StoredLink {
            rec: LinkRecord {
                id,
                ..r.clone()
            },
            manifest: mj,
        });
        Ok(id)
    }

    pub fn list_links(&self) -> crate::Result<Vec<LinkRecord>> {
        let st = self.state.lock().unwrap();
        let mut v: Vec<LinkRecord> = st.links.iter().map(|l| l.rec.clone()).collect();
        v.sort_by(|a, b| b.id.cmp(&a.id));
        Ok(v)
    }

    pub fn get_manifest(&self, link_id: i64) -> crate::Result<Option<Manifest>> {
        let st = self.state.lock().unwrap();
        let raw = st
            .links
            .iter()
            .find(|l| l.rec.id == link_id)
            .and_then(|l| l.manifest.clone());
        match raw {
            Some(v) => serde_json::from_value(v)
                .map(Some)
                .map_err(|e| crate::error::Error::Other(e.to_string())),
            None => Ok(None),
        }
    }

    pub fn mark_unhealthy(&self, link_id: i64) -> crate::Result<()> {
        self.append(&Event::Health {
            id: link_id,
            healthy: false,
        })?;
        let mut st = self.state.lock().unwrap();
        if let Some(l) = st.links.iter_mut().find(|l| l.rec.id == link_id) {
            l.rec.healthy = false;
        }
        Ok(())
    }

    pub fn remove_link(&self, link_id: i64) -> crate::Result<()> {
        self.append(&Event::Remove { id: link_id })?;
        let mut st = self.state.lock().unwrap();
        st.links.retain(|l| l.rec.id != link_id);
        Ok(())
    }

    pub fn log_migration(
        &self,
        source: &Path,
        target: &Path,
        kind: LinkKind,
        state: &str,
        bytes: u64,
        error: Option<&str>,
    ) -> crate::Result<i64> {
        let now = now_rfc3339();
        let mut st = self.state.lock().unwrap();
        let id = st.next_mig_id;
        st.next_mig_id += 1;
        drop(st);
        let ev = Event::Migration {
            id,
            source: source.to_string_lossy().into_owned(),
            target: target.to_string_lossy().into_owned(),
            kind: format!("{:?}", kind),
            state: state.to_string(),
            bytes_total: bytes,
            started_at: now.clone(),
            finished_at: if state == "done" || state == "failed" {
                Some(now)
            } else {
                None
            },
            error: error.map(|s| s.to_string()),
        };
        self.append(&ev)?;
        let mut st = self.state.lock().unwrap();
        st.migrations.push(ev);
        Ok(id)
    }

    /// 清理 N 天前的迁移记录。需要重写整个文件，因此只在用户主动清理时调用。
    pub fn purge_older_than(&self, days: u32) -> crate::Result<usize> {
        let cutoff = now_rfc3339();
        let cutoff = subtract_days(&cutoff, days);
        let mut st = self.state.lock().unwrap();
        let before = st.migrations.len();
        st.migrations.retain(|e| match e {
            Event::Migration { started_at, .. } => started_at.as_str() >= cutoff.as_str(),
            _ => true,
        });
        let removed = before - st.migrations.len();
        if removed == 0 {
            return Ok(0);
        }
        // 重写：保留所有链接事件 + 未过期的迁移事件
        let mut buf = String::new();
        for l in &st.links {
            let ev = Event::Link {
                id: l.rec.id,
                original: l.rec.original.to_string_lossy().into_owned(),
                target: l.rec.target.to_string_lossy().into_owned(),
                kind: format!("{:?}", l.rec.kind),
                created_at: l.rec.created_at.clone(),
                size_bytes: l.rec.size_bytes,
                healthy: l.rec.healthy,
                manifest: l.manifest.clone(),
            };
            buf.push_str(&serde_json::to_string(&ev).unwrap_or_default());
            buf.push('\n');
        }
        for m in &st.migrations {
            buf.push_str(&serde_json::to_string(m).unwrap_or_default());
            buf.push('\n');
        }
        let tmp = self.path.with_extension("jsonl.tmp");
        {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(buf.as_bytes())?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, &self.path)?;
        Ok(removed)
    }
}

/// 把 `foo.db` 归一为 `foo.jsonl`；已经是 .jsonl 的原样返回。
fn normalize_path(p: &Path) -> PathBuf {
    match p.extension().and_then(|e| e.to_str()) {
        Some("jsonl") => p.to_path_buf(),
        _ => p.with_extension("jsonl"),
    }
}

/// 不依赖 chrono 的 RFC3339 时间戳
pub fn now_rfc3339() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    from_unix(secs as i64)
}

pub fn from_unix(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        y,
        m,
        d,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// 从 RFC3339 里减去天数，用于过期判定
fn subtract_days(ts: &str, days: u32) -> String {
    let secs = parse_rfc3339(ts).unwrap_or(0);
    from_unix(secs - days as i64 * 86_400)
}

fn parse_rfc3339(s: &str) -> Option<i64> {
    // 形如 2026-12-03T16:00:00Z
    let b = s.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<i64> { s.get(r)?.parse().ok() };
    let y = num(0..4)?;
    let m = num(5..7)?;
    let d = num(8..10)?;
    let hh = num(11..13)?;
    let mm = num(14..16)?;
    let ss = num(17..19)?;
    let days = days_from_civil(y, m as u32, d as u32);
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

/// Howard Hinnant 的 civil→days
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Howard Hinnant 的 days→civil 算法
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir() -> PathBuf {
        let p = std::env::temp_dir().join(format!("ap-hist-{}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn rec(id_ignored: i64, orig: &str) -> LinkRecord {
        let _ = id_ignored;
        LinkRecord {
            id: 0,
            original: PathBuf::from(orig),
            target: PathBuf::from("/mnt/d/x"),
            kind: LinkKind::Junction,
            created_at: now_rfc3339(),
            size_bytes: 1024,
            healthy: true,
        }
    }

    #[test]
    fn append_and_replay() {
        let dir = tmpdir();
        let f = dir.join("h.db");
        let _ = std::fs::remove_file(dir.join("h.jsonl"));
        {
            let h = History::open(&f).unwrap();
            h.add_link(&rec(0, "C:/a"), None).unwrap();
            h.add_link(&rec(0, "C:/b"), None).unwrap();
        }
        let h2 = History::open(&f).unwrap();
        let v = h2.list_links().unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].original, PathBuf::from("C:/b"));
    }

    #[test]
    fn remove_persists() {
        let dir = tmpdir();
        let f = dir.join("r.db");
        let _ = std::fs::remove_file(dir.join("r.jsonl"));
        let id = {
            let h = History::open(&f).unwrap();
            let id = h.add_link(&rec(0, "C:/a"), None).unwrap();
            h.remove_link(id).unwrap();
            id
        };
        let h2 = History::open(&f).unwrap();
        assert!(h2.list_links().unwrap().is_empty(), "移除应持久化，id={id}");
    }

    #[test]
    fn corrupt_line_skipped() {
        let dir = tmpdir();
        let f = dir.join("c.db");
        let j = dir.join("c.jsonl");
        let _ = std::fs::remove_file(&j);
        std::fs::write(&j, "not json\n").unwrap();
        let h = History::open(&f).unwrap();
        h.add_link(&rec(0, "C:/a"), None).unwrap();
        assert_eq!(h.list_links().unwrap().len(), 1);
    }

    #[test]
    fn time_roundtrip() {
        let t = "2026-12-03T16:00:00Z";
        let s = parse_rfc3339(t).unwrap();
        assert_eq!(from_unix(s), t);
    }
}
