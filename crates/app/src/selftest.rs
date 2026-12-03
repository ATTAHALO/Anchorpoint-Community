// 自检模式：不打开窗口，直接验证核心能力，结果写入文件。
//
// 存在理由：GUI 程序出问题时最难判断"是界面挂了还是内核挂了"。
// 这个模式把引擎、平台层、存储层逐项跑一遍，任何环境（含 Wine、CI、无显示器服务器）都能用。
// 运行：Anchorpoint.exe --selftest
// 输出：exe 同目录 selftest-report.txt，同时打印到 stdout（若有控制台）

use std::fmt::Write as _;
use std::path::PathBuf;

struct Report {
    buf: String,
    pass: u32,
    fail: u32,
}

impl Report {
    fn new() -> Self {
        Self { buf: String::new(), pass: 0, fail: 0 }
    }

    fn head(&mut self, s: &str) {
        let _ = writeln!(self.buf, "\n=== {s} ===");
    }

    fn ok(&mut self, name: &str, detail: impl AsRef<str>) {
        self.pass += 1;
        let _ = writeln!(self.buf, "[PASS] {name}: {}", detail.as_ref());
    }

    fn bad(&mut self, name: &str, detail: impl AsRef<str>) {
        self.fail += 1;
        let _ = writeln!(self.buf, "[FAIL] {name}: {}", detail.as_ref());
    }

    fn note(&mut self, s: &str) {
        let _ = writeln!(self.buf, "       {s}");
    }
}

pub fn run() -> i32 {
    let mut r = Report::new();
    let _ = writeln!(r.buf, "Anchorpoint 自检报告");
    let _ = writeln!(r.buf, "版本: {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(r.buf, "目标平台: {} / {}", std::env::consts::OS, std::env::consts::ARCH);
    let _ = writeln!(r.buf, "编译配置: {}", if cfg!(debug_assertions) { "debug" } else { "release" });

    check_env(&mut r);
    check_platform(&mut r);
    check_rules(&mut r);
    check_history(&mut r);
    check_scan(&mut r);
    check_link(&mut r);
    check_finder(&mut r);

    let _ = writeln!(r.buf, "\n--- 汇总 ---");
    let _ = writeln!(r.buf, "通过 {} 项，失败 {} 项", r.pass, r.fail);

    // 写到 exe 同目录，找不到就退到临时目录
    let path = report_path();
    let wrote = std::fs::write(&path, &r.buf).is_ok();
    if !wrote {
        let _ = std::fs::write(std::env::temp_dir().join("selftest-report.txt"), &r.buf);
    }
    println!("{}", r.buf);
    println!("报告已写入: {}", path.display());

    if r.fail > 0 { 1 } else { 0 }
}

fn report_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("selftest-report.txt")))
        .unwrap_or_else(|| std::env::temp_dir().join("selftest-report.txt"))
}

fn check_env(r: &mut Report) {
    r.head("运行环境");
    r.ok("当前目录", std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default());
    r.ok("临时目录", std::env::temp_dir().display().to_string());
    match std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        Ok(h) => r.ok("用户目录", h),
        Err(_) => r.note("用户目录环境变量缺失（Wine 下常见）"),
    }
    // 配置目录能否创建
    let dir = anchorpoint_core::config::Config::dir();
    match std::fs::create_dir_all(&dir) {
        Ok(_) => r.ok("配置目录可写", dir.display().to_string()),
        Err(e) => r.bad("配置目录可写", format!("{}: {e}", dir.display())),
    }
}

fn check_platform(r: &mut Report) {
    r.head("平台能力");
    r.ok("管理员权限", anchorpoint_platform::is_elevated().to_string());
    r.ok("符号链接权限", anchorpoint_platform::has_symlink_privilege().to_string());

    // 磁盘剩余空间：这是最容易在 Wine / 非 Windows 下失败的调用
    let sys = std::env::temp_dir();
    match anchorpoint_platform::free_space(&sys) {
        Ok(b) => {
            if b > 0 {
                r.ok("磁盘剩余空间", format!("{} ({})", b, anchorpoint_engine::types::human_size(b)))
            } else {
                r.bad("磁盘剩余空间", "返回 0，GetDiskFreeSpaceExW 可能未生效")
            }
        }
        Err(e) => r.bad("磁盘剩余空间", e.to_string()),
    }

    let procs = anchorpoint_platform::list_processes();
    if procs.is_empty() {
        r.bad("进程枚举", "返回空列表");
    } else {
        r.ok("进程枚举", format!("{} 个进程，例如 {}", procs.len(), procs.first().cloned().unwrap_or_default()));
    }
}

fn check_rules(r: &mut Report) {
    r.head("规则库");
    match anchorpoint_core::rule::RuleSet::builtin() {
        Ok(rb) => {
            let n = rb.rules.len();
            if n >= 30 {
                r.ok("内建规则加载", format!("{n} 条"));
            } else {
                r.bad("内建规则加载", format!("仅 {n} 条，疑似缺失"));
            }
            // 抽查一条 AI 规则
            let has_ollama = rb.rules.iter().any(|x| x.id.contains("ollama"));
            if has_ollama {
                r.ok("AI 规则存在", "ollama");
            } else {
                r.bad("AI 规则存在", "未找到 ollama 规则");
            }
        }
        Err(e) => r.bad("内建规则加载", e.to_string()),
    }
}

fn check_history(r: &mut Report) {
    r.head("历史存储（JSONL）");
    let dir = std::env::temp_dir().join("anchorpoint-selftest");
    let _ = std::fs::create_dir_all(&dir);
    let db = dir.join("t.db");
    let _ = std::fs::remove_file(dir.join("t.jsonl"));

    match anchorpoint_core::history::History::open(&db) {
        Ok(h) => {
            let rec = anchorpoint_core::models::LinkRecord {
                id: 0,
                original: PathBuf::from("C:/selftest/src"),
                target: PathBuf::from("D:/selftest/dst"),
                kind: anchorpoint_core::models::LinkKind::Junction,
                created_at: anchorpoint_core::history::now_rfc3339(),
                size_bytes: 4096,
                healthy: true,
            };
            match h.add_link(&rec, None) {
                Ok(id) => {
                    r.ok("写入链接记录", format!("id={id}"));
                    match h.list_links() {
                        Ok(v) if v.len() == 1 => r.ok("读回链接记录", format!("{} 条", v.len())),
                        Ok(v) => r.bad("读回链接记录", format!("期望 1 条，实得 {}", v.len())),
                        Err(e) => r.bad("读回链接记录", e.to_string()),
                    }
                    // 重开验证持久化
                    match anchorpoint_core::history::History::open(&db) {
                        Ok(h2) => match h2.list_links() {
                            Ok(v) if v.len() == 1 => r.ok("重开后持久化", "1 条"),
                            Ok(v) => r.bad("重开后持久化", format!("期望 1 条，实得 {}", v.len())),
                            Err(e) => r.bad("重开后持久化", e.to_string()),
                        },
                        Err(e) => r.bad("重开后持久化", e.to_string()),
                    }
                }
                Err(e) => r.bad("写入链接记录", e.to_string()),
            }
        }
        Err(e) => r.bad("打开历史文件", e.to_string()),
    }
}

fn check_scan(r: &mut Report) {
    r.head("扫描引擎");
    let d = std::env::temp_dir().join("anchorpoint-selftest-scan");
    let _ = std::fs::remove_dir_all(&d);
    let _ = std::fs::create_dir_all(d.join("a/b"));

    let mut expected: u64 = 0;
    for (p, sz) in [("a/1.bin", 1000usize), ("a/2.txt", 2000), ("a/b/3.dat", 3000)] {
        let full = d.join(p);
        let _ = std::fs::write(&full, vec![b'x'; sz]);
        expected += sz as u64;
    }

    match anchorpoint_engine::scan::scan_dir(&d, &anchorpoint_engine::scan::ScanOptions::default()) {
        Ok(e) => {
            if e.file_count == 3 {
                r.ok("文件计数", "3");
            } else {
                r.bad("文件计数", format!("期望 3，实得 {}", e.file_count));
            }
            if e.logical_size == expected {
                r.ok("字节统计", format!("{expected}"));
            } else {
                r.bad("字节统计", format!("期望 {expected}，实得 {}", e.logical_size));
            }
            if e.dir_count == 2 {
                r.ok("目录计数", "2");
            } else {
                r.bad("目录计数", format!("期望 2，实得 {}", e.dir_count));
            }
        }
        Err(e) => r.bad("扫描临时目录", e.to_string()),
    }

    // 树图
    let items: Vec<(String, PathBuf, u64)> = vec![
        ("a".into(), PathBuf::from("/a"), 500),
        ("b".into(), PathBuf::from("/b"), 300),
        ("c".into(), PathBuf::from("/c"), 200),
    ];
    let canvas = anchorpoint_engine::treemap::Rect { x: 0.0, y: 0.0, w: 640.0, h: 480.0 };
    let nodes = anchorpoint_engine::treemap::layout_treemap(&items, canvas, 2.0);
    let area: f32 = nodes.iter().map(|n| n.rect.w * n.rect.h).sum();
    let ratio = area / (640.0 * 480.0);
    if ratio > 0.9 {
        r.ok("树图布局", format!("覆盖 {:.1}%", ratio * 100.0));
    } else {
        r.bad("树图布局", format!("覆盖率仅 {:.1}%", ratio * 100.0));
    }
}

fn check_link(r: &mut Report) {
    r.head("链接能力（关键项）");
    let root = std::env::temp_dir().join("anchorpoint-selftest-link");
    let real = root.join("real");
    let mount = root.join("mount");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::create_dir_all(&real);
    let _ = std::fs::write(real.join("probe.txt"), b"anchorpoint-probe");

    match anchorpoint_platform::create_link(
        &mount,
        &real,
        anchorpoint_core::models::LinkKind::Junction,
    ) {
        Ok(_) => {
            r.ok("创建目录联接", "成功");
            // 通过链接读文件，验证真的通了
            match std::fs::read(mount.join("probe.txt")) {
                Ok(b) if b == b"anchorpoint-probe" => r.ok("经链接读取文件", "内容一致"),
                Ok(b) => r.bad("经链接读取文件", format!("内容不符，{} 字节", b.len())),
                Err(e) => r.bad("经链接读取文件", e.to_string()),
            }
            match anchorpoint_platform::check_link_health(&mount) {
                Ok(true) => r.ok("链接健康检查", "正常"),
                Ok(false) => r.bad("链接健康检查", "判定为不健康"),
                Err(e) => r.bad("链接健康检查", e.to_string()),
            }
            match anchorpoint_platform::remove_link(&mount) {
                Ok(_) => r.ok("移除链接", "成功"),
                Err(e) => r.bad("移除链接", e.to_string()),
            }
            // 移除后真实目录必须还在——这是"不删数据"的底线
            if real.join("probe.txt").exists() {
                r.ok("移除后数据完好", "原始目录未受影响");
            } else {
                r.bad("移除后数据完好", "原始文件丢失！");
            }
        }
        Err(e) => {
            r.bad("创建目录联接", e.to_string());
            r.note("若在 Wine / 非 NTFS 下运行，此项失败属预期");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

fn check_finder(r: &mut Report) {
    r.head("空间诊断（只读）");
    let d = std::env::temp_dir().join("anchorpoint-selftest-finder");
    let _ = std::fs::remove_dir_all(&d);
    let _ = std::fs::create_dir_all(d.join("dupa"));
    let _ = std::fs::create_dir_all(d.join("dupb"));
    let _ = std::fs::create_dir_all(d.join("hollow/x/y"));
    let payload = vec![b'Z'; 128 * 1024];
    let _ = std::fs::write(d.join("dupa/one.bin"), &payload);
    let _ = std::fs::write(d.join("dupb/two.bin"), &payload);

    let tok = anchorpoint_engine::scan::CancelToken::default();

    match anchorpoint_engine::finder::duplicates(&d, 1024, &tok) {
        Ok(g) => {
            if g.len() == 1 && g[0].files.len() == 2 {
                r.ok("重复文件识别", format!("{} 组，可省 {} 字节", g.len(), g[0].wasted));
            } else {
                r.bad("重复文件识别", format!("期望 1 组 2 文件，实得 {} 组", g.len()));
            }
        }
        Err(e) => r.bad("重复文件识别", e.to_string()),
    }

    match anchorpoint_engine::finder::empty_dirs(&d, &tok) {
        Ok(v) => {
            if v.iter().any(|p| p.ends_with("hollow")) {
                r.ok("空目录识别", format!("{} 个", v.len()));
            } else {
                r.bad("空目录识别", "未检出 hollow");
            }
        }
        Err(e) => r.bad("空目录识别", e.to_string()),
    }

    match anchorpoint_engine::finder::largest(&d, 1, &tok) {
        Ok(v) if v.len() == 1 && v[0].size == 128 * 1024 => {
            r.ok("大文件榜", format!("{} 字节", v[0].size))
        }
        Ok(v) => r.bad("大文件榜", format!("实得 {} 项", v.len())),
        Err(e) => r.bad("大文件榜", e.to_string()),
    }

    match anchorpoint_engine::finder::by_extension(&d, &tok) {
        Ok(v) => {
            let bin = v.iter().find(|b| b.ext == "bin");
            match bin {
                Some(b) if b.count >= 2 => r.ok("类型分布", format!("bin: {} 个", b.count)),
                _ => r.bad("类型分布", "未统计到 bin"),
            }
        }
        Err(e) => r.bad("类型分布", e.to_string()),
    }

    // 只读校验
    if d.join("dupa/one.bin").exists() && d.join("hollow").exists() {
        r.ok("只读保证", "诊断后源文件与空目录均未被改动");
    } else {
        r.bad("只读保证", "有文件被删除");
    }
    let _ = std::fs::remove_dir_all(&d);
}
