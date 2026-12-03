// 定锚 Anchorpoint — 主程序入口
// Copyright © 2026 attahalo (光明环星). All rights reserved.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai_wire;
mod selftest;

use anchorpoint_core::models::{LinkKind, MigrateProgress, MigrateRequest, MigrateState};
use anchorpoint_core::history::History;
use anchorpoint_core::Config;
use anchorpoint_engine::scan::CancelToken;
use anchorpoint_mover::Migrator;
use anchorpoint_ui::slint::{ComponentHandle, SharedString};
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    // 自检模式：不开窗口，验证内核能力，结果写 selftest-report.txt
    if std::env::args().any(|a| a == "--selftest") {
        std::process::exit(selftest::run());
    }

    if !anchorpoint_platform::acquire_single_instance("Anchorpoint") {
        eprintln!("定锚已经在运行了。");
        return Ok(());
    }

    init_logging();
    tracing::info!("Anchorpoint 启动，版本 {}", env!("CARGO_PKG_VERSION"));

    let cfg = Config::load().unwrap_or_else(|e| {
        tracing::warn!("配置读取失败，使用默认值: {e}");
        Config::default()
    });

    let ui = anchorpoint_ui::create(cfg.general.theme, cfg.general.scale)?;
    wire(&ui, cfg);
    ai_wire::wire(&ui, Config::dir());

    // 调试入口：设 ANCHORPOINT_PAGE=0..8 可直接打开指定页面，便于逐页截图与验收
    start_disk_scan(&ui);

    // 调试入口：设 ANCHORPOINT_DISK_VIEW=0..3 可指定磁盘地图初始视图
    if let Ok(v) = std::env::var("ANCHORPOINT_DISK_VIEW") {
        if let Ok(idx) = v.trim().parse::<i32>() {
            ui.set_disk_view(idx.clamp(0, 3));
        }
    }

    if let Ok(v) = std::env::var("ANCHORPOINT_PAGE") {
        if let Ok(idx) = v.trim().parse::<i32>() {
            anchorpoint_ui::goto(&ui, idx.clamp(0, 9));
        }
    }

    ui.run()?;
    tracing::info!("Anchorpoint 退出");
    Ok(())
}

/// 把所有界面回调接到业务层
fn wire(ui: &anchorpoint_ui::MainWindow, cfg: Config) {

    // 选择源目录
    let weak = ui.as_weak();
    ui.on_pick_source(move || {
        if let Some(p) = pick_folder() {
            if let Some(ui) = weak.upgrade() {
                ui.set_source_path(p.to_string_lossy().into_owned().into());
            }
        }
    });

    // 选择目标目录
    let weak = ui.as_weak();
    ui.on_pick_target(move || {
        if let Some(p) = pick_folder() {
            if let Some(ui) = weak.upgrade() {
                ui.set_target_path(p.to_string_lossy().into_owned().into());
            }
        }
    });

    // 干跑开关
    let weak = ui.as_weak();
    ui.on_set_dry_run(move |v| {
        if let Some(ui) = weak.upgrade() {
            ui.set_dry_run(v);
        }
    });

    // 开始迁移
    let weak = ui.as_weak();
    let cfg_m = cfg.migrate.clone();

    ui.on_start_migrate(move || {
        let Some(ui) = weak.upgrade() else { return };

        let src: PathBuf = ui.get_source_path().to_string().into();
        let dst: PathBuf = ui.get_target_path().to_string().into();
        let dry = ui.get_dry_run();

        if src.as_os_str().is_empty() || dst.as_os_str().is_empty() {
            ui.set_progress_text("请先选择源目录和目标位置".into());
            return;
        }

        ui.set_busy(true);
        ui.set_progress_text(if dry { "正在预演…" } else { "正在复制…" }.into());

        let req = MigrateRequest {
            source: src,
            target: dst,
            kind: LinkKind::Junction,
            verify: cfg_m.verify_level,
            keep_source_hours: cfg_m.keep_source_hours,
            dry_run: dry,
            rebuild_index: true,
        };
        let weak2 = weak.clone();
        let weak_thread = weak.clone();

        std::thread::spawn(move || {
            let history = match History::open_default() {
                Ok(h) => h,
                Err(e) => {
                    let msg = format!("无法打开历史数据库: {e}");
                    anchorpoint_ui::post(move || {
                        if let Some(ui) = weak2.upgrade() {
                            ui.set_busy(false);
                            ui.set_progress_text(msg.into());
                        }
                    });
                    return;
                }
            };
            let migrator = Migrator::new(history, CancelToken::default());

            let w = weak_thread.clone();
            let result = migrator.run(&req, move |p: MigrateProgress| {
                let text = format_progress(&p);
                let w = w.clone();
                anchorpoint_ui::post(move || {
                    if let Some(ui) = w.upgrade() {
                        ui.set_progress_text(text.into());
                    }
                });
            });

            let w = weak_thread.clone();
            anchorpoint_ui::post(move || {
                if let Some(ui) = w.upgrade() {
                    ui.set_busy(false);
                    match result {
                        Ok(o) => {
                            let msg = if o.dry_run {
                                format!(
                                    "预演完成：共 {} 个文件，{}，预计耗时 {} ms。未改动任何文件。",
                                    o.files,
                                    anchorpoint_engine::types::human_size(o.bytes),
                                    o.elapsed_ms
                                )
                            } else {
                                format!(
                                    "迁移完成：{} 个文件，{}，耗时 {} ms。原位置已留下目录联接。",
                                    o.files,
                                    anchorpoint_engine::types::human_size(o.bytes),
                                    o.elapsed_ms
                                )
                            };
                            ui.set_progress_text(msg.into());
                        }
                        Err(e) => {
                            ui.set_progress_text(format!("失败：{e}").into());
                        }
                    }
                }
            });
        });

    });
}

fn format_progress(p: &MigrateProgress) -> String {
    let stage = match p.state {
        MigrateState::Pending => "准备",
        MigrateState::Copying => "复制",
        MigrateState::Verifying => "校验",
        MigrateState::Linking => "建立链接",
        MigrateState::Done => "完成",
        MigrateState::Failed => "失败",
        MigrateState::RolledBack => "已回滚",
    };
    format!(
        "{}：{} / {}（{} / {} 个文件）",
        stage,
        anchorpoint_engine::types::human_size(p.bytes_copied),
        anchorpoint_engine::types::human_size(p.bytes_total),
        p.files_copied,
        p.files_total
    )
}

#[cfg(windows)]
fn pick_folder() -> Option<PathBuf> {
    rfd::FileDialog::new().pick_folder()
}

#[cfg(not(windows))]
fn pick_folder() -> Option<PathBuf> {
    // Linux 下无原生选择器，交由调用方处理
    None
}

fn init_logging() {
    use tracing_subscriber::EnvFilter;
    let dir = log_dir();
    let _ = std::fs::create_dir_all(&dir);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("anchorpoint.log"))
        .ok();

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    match file {
        Some(f) => {
            let _ = tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_writer(std::sync::Mutex::new(f))
                .with_ansi(false)
                .try_init();
        }
        None => {
            let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
        }
    }
}

fn log_dir() -> PathBuf {
    Config::dir().join("logs")
}

/// 供设置页调用：清理自身缓存（不动迁移记录）
pub fn clean_own_cache() -> u64 {
    let mut freed = 0u64;
    let cache = Config::dir().join("cache");
    if let Ok(rd) = std::fs::read_dir(&cache) {
        for f in rd.flatten() {
            if let Ok(md) = f.metadata() {
                if std::fs::remove_file(f.path()).is_ok() {
                    freed += md.len();
                }
            }
        }
    }
    freed
}


/// 后台扫描并填充磁盘地图四类结果。
/// 只读：整个过程不创建、不修改、不删除任何用户文件。
fn start_disk_scan(ui: &anchorpoint_ui::MainWindow) {
    use anchorpoint_engine::finder;
    use anchorpoint_engine::scan::CancelToken;
    use anchorpoint_engine::types::human_size;

    let w = ui.as_weak();
    anchorpoint_ui::set_scan_status(ui, true, "正在扫描…");

    std::thread::spawn(move || {
        // 扫描根：可用 ANCHORPOINT_SCAN_ROOT 指定；否则取用户目录
        let root = std::env::var("ANCHORPOINT_SCAN_ROOT")
            .map(PathBuf::from)
            .or_else(|_| std::env::var("USERPROFILE").map(PathBuf::from))
            .or_else(|_| std::env::var("HOME").map(PathBuf::from))
            .unwrap_or_else(|_| PathBuf::from("C:\\"));

        let tok = CancelToken::default();

        // 一次遍历算出全部结论，避免把 HOME 扫四遍。
        // 扫描期间每 4096 个文件回传一次计数，界面不会看起来像卡死。
        let w_prog = w.clone();
        let mut ticker = |n: u64| {
            if n > 0 && n % 20_000 == 0 {
                let msg: SharedString = format!("已扫描 {n} 个文件…").into();
                let w2 = w_prog.clone();
                // Weak 可以跨线程，MainWindow 本体只能在事件循环里 upgrade
                anchorpoint_ui::post(move || {
                    if let Some(u) = w2.upgrade() {
                        u.set_scan_status(msg.clone());
                    }
                });
            }
        };
        let f = finder::analyze_all_with_progress(&root, 150_000, 8 * 1024 * 1024, &tok, &mut ticker);

        let max_big = f.largest.first().map(|b| b.size).unwrap_or(1).max(1);
        let big: Vec<anchorpoint_ui::Row> = f
            .largest
            .iter()
            .map(|b| anchorpoint_ui::Row {
                name: b.path.file_name().map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| b.path.display().to_string()),
                detail: shorten(&b.path),
                size: human_size(b.size),
                ratio: b.size as f32 / max_big as f32,
            })
            .collect();

        let max_pile = f.piles.first().map(|p| p.total_size).unwrap_or(1).max(1);
        let piles: Vec<anchorpoint_ui::Row> = f
            .piles
            .iter()
            .take(40)
            .map(|p| anchorpoint_ui::Row {
                name: p.dir.file_name().map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p.dir.display().to_string()),
                detail: format!("{} 个文件 · 平均 {}", p.file_count, human_size(p.avg_size)),
                size: human_size(p.total_size),
                ratio: p.total_size as f32 / max_pile as f32,
            })
            .collect();

        let shells: Vec<anchorpoint_ui::Row> = f
            .empties
            .iter()
            .take(80)
            .map(|p| anchorpoint_ui::Row {
                name: p.file_name().map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p.display().to_string()),
                detail: shorten(p),
                size: "0 B".into(),
                ratio: 0.0,
            })
            .collect();

        let dups: Vec<anchorpoint_ui::Row> = f
            .dups
            .iter()
            .take(40)
            .map(|g| anchorpoint_ui::Row {
                name: g.files[0].file_name().map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| g.files[0].display().to_string()),
                detail: format!("{} 份相同 · 每份 {}", g.files.len(), human_size(g.size)),
                size: human_size(g.wasted),
                ratio: (g.wasted as f32) / (g.wasted.max(1) as f32),
            })
            .collect();

        let status = format!(
            "{} 个文件 · {} · {} 空壳 · {} 组重复",
            f.total_files,
            human_size(f.total_size),
            shells.len(),
            dups.len()
        );
        let text: SharedString = status.into();

        anchorpoint_ui::post(move || {
            if let Some(u) = w.upgrade() {
                anchorpoint_ui::set_disk_rows(&u, big, piles, shells, dups);
                anchorpoint_ui::set_scan_status(&u, false, &text);
            }
        });
    });
}

/// 路径过长时保留尾部，前面用省略号
fn shorten(p: &std::path::Path) -> String {
    let s = p.display().to_string();
    if s.chars().count() <= 64 {
        s
    } else {
        let tail: String = s.chars().rev().take(60).collect::<Vec<_>>().into_iter().rev().collect();
        format!("…{tail}")
    }
}
