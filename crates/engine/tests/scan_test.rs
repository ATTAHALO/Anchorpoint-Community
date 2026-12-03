// 扫描引擎行为验证：用真实文件系统构造已知形状，逐项对照预期。
// 这些测试不依赖 Windows，任何平台都能跑，是"扫描到底有没有用"的直接证据。

use anchorpoint_engine::scan::{scan_dir, scan_with_progress, CancelToken, ScanOptions};
use anchorpoint_engine::treemap::{layout_treemap, Rect};
use std::fs;
use std::path::{Path, PathBuf};

fn tmp(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("ap-scan-{}-{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn write(p: &Path, bytes: usize) {
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(p, vec![b'x'; bytes]).unwrap();
}

/// 构造一棵形状已知的树：
/// root/
///   a/      1.bin(1000) 2.txt(2000) b/
///                                   3.dat(3000) c/
///                                                4.log(4000)
///   x/      5.tmp(500)
/// 5 个文件，10500 字节，4 个子目录
fn sample_tree(name: &str) -> PathBuf {
    let d = tmp(name);
    write(&d.join("a/1.bin"), 1000);
    write(&d.join("a/2.txt"), 2000);
    write(&d.join("a/b/3.dat"), 3000);
    write(&d.join("a/b/c/4.log"), 4000);
    write(&d.join("x/5.tmp"), 500);
    d
}

#[test]
fn counts_match_reality() {
    let d = sample_tree("counts");
    let e = scan_dir(&d, &ScanOptions::default()).unwrap();
    assert_eq!(e.file_count, 5, "文件数应为 5");
    assert_eq!(e.logical_size, 10_500, "逻辑大小应为 10500");
    assert_eq!(e.physical_size, 10_500, "物理大小应与逻辑一致（未压缩）");
    assert_eq!(e.dir_count, 4, "子目录数应为 4：a, a/b, a/b/c, x");
    assert_eq!(e.children.len(), 2, "顶层应有两个子目录");
}

#[test]
fn children_sorted_by_size_desc() {
    let d = sample_tree("sort");
    let e = scan_dir(&d, &ScanOptions::default()).unwrap();
    // a 合计 10000，x 是 500
    assert_eq!(e.children[0].name, "a", "大的排前面");
    assert_eq!(e.children[0].logical_size, 10_000);
    assert_eq!(e.children[1].name, "x");
    assert_eq!(e.children[1].logical_size, 500);
    // 逐层也要有序
    let a = &e.children[0];
    assert_eq!(a.children[0].name, "b", "a 下面 b(7000) 应排在两个文件之前？");
}

#[test]
fn nested_aggregation_is_correct() {
    let d = sample_tree("nested");
    let e = scan_dir(&d, &ScanOptions::default()).unwrap();
    let a = e.children.iter().find(|c| c.name == "a").unwrap();
    assert_eq!(a.logical_size, 10_000, "a 应聚合 1000+2000+3000+4000");
    let b = a.children.iter().find(|c| c.name == "b").unwrap();
    assert_eq!(b.logical_size, 7_000);
    let c = b.children.iter().find(|c| c.name == "c").unwrap();
    assert_eq!(c.logical_size, 4_000);
    assert_eq!(c.file_count, 1);
}

#[test]
fn exclude_removes_subtree() {
    let d = sample_tree("exclude");
    let opts = ScanOptions {
        exclude: vec![d.join("a/b")],
        ..Default::default()
    };
    let e = scan_dir(&d, &opts).unwrap();
    // 排除了 a/b（内含 3000+4000），剩 1000+2000+500
    assert_eq!(e.logical_size, 3_500, "排除后应只剩 3500");
    assert_eq!(e.file_count, 3);
}

#[test]
fn max_depth_stops_recursion() {
    let d = sample_tree("depth");
    let opts = ScanOptions {
        max_depth: Some(0),
        ..Default::default()
    };
    let e = scan_dir(&d, &opts).unwrap();
    // depth 0 时，子目录仍会被枚举但不继续深入
    assert!(e.logical_size < 10_500, "限深后统计应不完整");
}

#[test]
fn symlink_not_followed_by_default() {
    let d = tmp("symlink");
    write(&d.join("real/file.bin"), 4096);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&d, d.join("loop")).unwrap();
        let e = scan_dir(&d, &ScanOptions::default()).unwrap();
        // 若跟随链接会无限递归；不跟随则只统计 real
        assert_eq!(e.logical_size, 4096, "不应跟随符号链接");
        assert_eq!(e.file_count, 1);
    }
}

#[test]
fn empty_dir_returns_zero() {
    let d = tmp("empty");
    let e = scan_dir(&d, &ScanOptions::default()).unwrap();
    assert_eq!(e.file_count, 0);
    assert_eq!(e.logical_size, 0);
    assert!(e.children.is_empty());
}

#[test]
fn nonexistent_path_is_error() {
    let p = std::env::temp_dir().join("ap-scan-does-not-exist-xyz");
    let r = scan_dir(&p, &ScanOptions::default());
    assert!(r.is_err(), "不存在的路径应返回错误而不是 panic");
}

#[test]
fn file_as_root_is_error() {
    let d = tmp("fileroot");
    write(&d.join("f.bin"), 10);
    let r = scan_dir(&d.join("f.bin"), &ScanOptions::default());
    assert!(r.is_err(), "传文件而非目录应报错");
}

#[test]
fn progress_is_monotonic() {
    let d = sample_tree("progress");
    let mut seen: Vec<u64> = vec![];
    let e = scan_with_progress(&d, &ScanOptions::default(), CancelToken::default(), |p| {
        seen.push(p.files_done);
    })
    .unwrap();
    assert_eq!(e.file_count, 5);
    // 进度必须单调不减
    for w in seen.windows(2) {
        assert!(w[0] <= w[1], "进度出现回退: {} -> {}", w[0], w[1]);
    }
}

#[test]
fn cancel_stops_early() {
    let d = tmp("cancel");
    for i in 0..2000 {
        write(&d.join(format!("d{}/f{}.bin", i % 40, i)), 64);
    }
    let token = CancelToken::default();
    token.cancel(); // 进入前就取消
    let r = scan_with_progress(&d, &ScanOptions::default(), token, |_| {});
    // 取消后要么返回 Err(Cancelled)，要么返回不完整结果，但不能 panic
    match r {
        Ok(e) => assert!(e.file_count < 2000, "取消后不应扫完 2000 个文件"),
        Err(_) => {}
    }
}

#[test]
fn large_tree_performance() {
    let d = tmp("perf");
    for i in 0..5000 {
        write(&d.join(format!("d{}/f{}.bin", i % 50, i)), 128);
    }
    let t0 = std::time::Instant::now();
    let e = scan_dir(&d, &ScanOptions::default()).unwrap();
    let dt = t0.elapsed();
    assert_eq!(e.file_count, 5000);
    assert_eq!(e.logical_size, 5000 * 128);
    assert!(
        dt.as_secs_f64() < 10.0,
        "5000 个文件单线程扫描耗时 {:.2}s，超预期",
        dt.as_secs_f64()
    );
    println!("5000 文件单线程扫描耗时 {:.0}ms", dt.as_secs_f64() * 1000.0);
}

#[test]
fn treemap_covers_canvas() {
    let items: Vec<(String, PathBuf, u64)> = vec![
        ("a".into(), PathBuf::from("/a"), 500),
        ("b".into(), PathBuf::from("/b"), 300),
        ("c".into(), PathBuf::from("/c"), 150),
        ("d".into(), PathBuf::from("/d"), 50),
    ];
    let canvas = Rect { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    let (cw, ch) = (canvas.w, canvas.h);
    let nodes = layout_treemap(&items, canvas, 4.0);
    assert!(!nodes.is_empty(), "应产出布局节点");

    // 每个节点都要落在画布内
    for n in &nodes {
        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5, "节点越界: {:?}", n.rect);
        assert!(
            n.rect.x + n.rect.w <= cw + 0.5,
            "节点右侧越界: {:?}",
            n.rect
        );
        assert!(
            n.rect.y + n.rect.h <= ch + 0.5,
            "节点下方越界: {:?}",
            n.rect
        );
    }

    // 面积总和应接近画布面积（允许最小像素阈值造成的损耗）
    let area: f32 = nodes.iter().map(|n| n.rect.w * n.rect.h).sum();
    let ratio = area / (cw * ch);
    assert!(
        ratio > 0.95,
        "面积覆盖率仅 {:.1}%，树图有空洞",
        ratio * 100.0
    );
    println!("树图面积覆盖率 {:.1}%", ratio * 100.0);
}

#[test]
fn treemap_zero_total_no_panic() {
    let items: Vec<(String, PathBuf, u64)> = vec![("z".into(), PathBuf::from("/z"), 0)];
    let canvas = Rect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 };
    let nodes = layout_treemap(&items, canvas, 2.0);
    // 总量为 0 时不应 panic，可以返回空
    let _ = nodes;
}
