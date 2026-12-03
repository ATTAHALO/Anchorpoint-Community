// 空间诊断功能验证：空目录、重复文件、大文件榜、类型分布
//
// 这些函数的行为准则是"只读"——测试里也要证明这一点：
// 跑完之后所有源文件必须原样存在。

use anchorpoint_engine::finder::{by_extension, duplicates, empty_dirs, largest, walk};
use anchorpoint_engine::scan::CancelToken;
use std::fs;
use std::path::{Path, PathBuf};

fn tmp(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("ap-find-{}-{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn write(p: &Path, bytes: &[u8]) {
    if let Some(d) = p.parent() {
        fs::create_dir_all(d).unwrap();
    }
    fs::write(p, bytes).unwrap();
}

#[test]
fn empty_dirs_detects_nested_shells() {
    let d = tmp("empty");
    fs::create_dir_all(d.join("a/b/c")).unwrap(); // 三层空壳
    fs::create_dir_all(d.join("x")).unwrap();
    write(&d.join("x/keep.txt"), b"data"); // x 非空

    let v = empty_dirs(&d, &CancelToken::default()).unwrap();
    // 应只报最外层的 a（而不是 a/b、a/b/c 也各报一遍）
    assert!(
        v.iter().any(|p| p.ends_with("a")),
        "应检出空目录 a，实得 {:?}",
        v
    );
    assert!(
        !v.iter().any(|p| p.ends_with("x")),
        "x 有文件，不应被列为空"
    );
    assert!(
        !v.iter().any(|p| p.ends_with("c")),
        "c 被 a 包含，不应重复上报"
    );
}

#[test]
fn empty_dirs_ignores_dirs_with_deep_file() {
    let d = tmp("deepfile");
    fs::create_dir_all(d.join("l1/l2/l3")).unwrap();
    write(&d.join("l1/l2/l3/deep.bin"), b"x");
    let v = empty_dirs(&d, &CancelToken::default()).unwrap();
    assert!(
        !v.iter().any(|p| p.ends_with("l1")),
        "l1 深处有文件，整条链都不算空"
    );
}

#[test]
fn duplicates_finds_same_content() {
    let d = tmp("dup");
    let payload = vec![b'A'; 200 * 1024]; // 200KB，超过抽样阈值
    write(&d.join("one/a.bin"), &payload);
    write(&d.join("two/b.bin"), &payload);
    write(&d.join("three/c.bin"), &payload);
    write(&d.join("unique/d.bin"), vec![b'B'; 200 * 1024].as_slice());

    let groups = duplicates(&d, 1024, &CancelToken::default()).unwrap();
    assert_eq!(groups.len(), 1, "应只找到 1 组重复");
    assert_eq!(groups[0].files.len(), 3, "该组应含 3 个文件");
    assert_eq!(groups[0].size, 200 * 1024);
    assert_eq!(
        groups[0].wasted,
        200 * 1024 * 2,
        "三个文件留一个，可腾出两份"
    );
}

#[test]
fn duplicates_respects_min_size() {
    let d = tmp("dupsize");
    write(&d.join("a.txt"), b"same small content");
    write(&d.join("b.txt"), b"same small content");
    // 把阈值设得比文件大，应一个都不报
    let groups = duplicates(&d, 1024 * 1024, &CancelToken::default()).unwrap();
    assert!(groups.is_empty(), "小于阈值的文件不应参与比对");
}

#[test]
fn duplicates_distinguish_same_size_different_content() {
    let d = tmp("dupdiff");
    // 同尺寸但内容不同
    let a = vec![b'X'; 100 * 1024];
    let mut b = vec![b'X'; 100 * 1024];
    b[0] = b'Y';
    write(&d.join("a.bin"), &a);
    write(&d.join("b.bin"), &b);
    let groups = duplicates(&d, 1024, &CancelToken::default()).unwrap();
    assert!(groups.is_empty(), "同尺寸但内容不同，不应判为重复");
}

#[test]
fn largest_returns_sorted_top() {
    let d = tmp("largest");
    for (name, size) in [("small.bin", 100usize), ("big.bin", 9000), ("mid.bin", 3000)] {
        write(&d.join(name), vec![b'z'; size].as_slice());
    }
    let top = largest(&d, 2, &CancelToken::default()).unwrap();
    assert_eq!(top.len(), 2);
    assert_eq!(top[0].size, 9000, "最大的排第一");
    assert_eq!(top[1].size, 3000);
}

#[test]
fn by_extension_aggregates() {
    let d = tmp("byext");
    write(&d.join("a.bin"), vec![b'1'; 1000].as_slice());
    write(&d.join("b.bin"), vec![b'2'; 2000].as_slice());
    write(&d.join("c.txt"), vec![b'3'; 500].as_slice());
    let v = by_extension(&d, &CancelToken::default()).unwrap();
    let bin = v.iter().find(|b| b.ext == "bin").expect("应有 bin 分类");
    assert_eq!(bin.count, 2);
    assert_eq!(bin.size, 3000);
    assert_eq!(v[0].ext, "bin", "按体积降序，bin 应排第一");
}

#[test]
fn walk_skips_symlinks() {
    let d = tmp("walksym");
    write(&d.join("r/f.bin"), b"12345");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&d, d.join("loop")).unwrap();
        let w = walk(&d, 1000, &CancelToken::default());
        assert_eq!(w.files.len(), 1, "不应跟随符号链接");
    }
}

/// 最重要的一条：所有诊断函数必须是只读的
#[test]
fn all_finders_are_read_only() {
    let d = tmp("readonly");
    write(&d.join("a/x.bin"), vec![b'Q'; 5000].as_slice());
    write(&d.join("b/y.bin"), vec![b'Q'; 5000].as_slice());
    fs::create_dir_all(d.join("shell")).unwrap();

    let before: Vec<(PathBuf, u64)> = vec![
        (d.join("a/x.bin"), 5000),
        (d.join("b/y.bin"), 5000),
    ];

    let _ = empty_dirs(&d, &CancelToken::default()).unwrap();
    let _ = duplicates(&d, 1, &CancelToken::default()).unwrap();
    let _ = largest(&d, 100, &CancelToken::default()).unwrap();
    let _ = by_extension(&d, &CancelToken::default()).unwrap();

    for (p, sz) in before {
        assert!(p.exists(), "只读检查：{} 被删了！", p.display());
        assert_eq!(
            fs::metadata(&p).unwrap().len(),
            sz,
            "只读检查：{} 被改了！",
            p.display()
        );
    }
    assert!(d.join("shell").exists(), "空目录本身也不能被删");
}

#[test]
fn cancel_token_stops_walk() {
    let d = tmp("cancelwalk");
    for i in 0..500 {
        write(&d.join(format!("d{}/f.bin", i % 20)), b"x");
    }
    let t = CancelToken::default();
    t.cancel();
    let w = walk(&d, 1000, &t);
    assert!(w.files.len() < 500, "取消后不应遍历完全部文件");
}

#[test]
fn piles_detect_many_small_files() {
    use anchorpoint_engine::finder::file_piles;
    let d = tmp("piles");
    // 模拟 node_modules：单个目录下 180 个 8KB 小文件，约 1.4MB
    for i in 0..180 {
        write(
            &d.join(format!("node_modules/lib/f{i}.js")),
            vec![b'j'; 8 * 1024].as_slice(),
        );
    }
    // 对照：一个 2MB 大文件，不应算作"堆"
    write(&d.join("big/video.bin"), vec![b'V'; 2 * 1024 * 1024].as_slice());

    let piles = file_piles(
        &d,
        100,              // 至少 100 个文件
        1024 * 1024,      // 平均不超过 1MB
        100 * 1024,       // 合计至少 100KB
        &CancelToken::default(),
    )
    .unwrap();

    assert!(!piles.is_empty(), "应检出小文件堆");
    let top = piles
        .iter()
        .find(|p| p.dir.ends_with("node_modules"))
        .expect("应检出 node_modules 这个堆");
    assert_eq!(top.file_count, 180, "node_modules 应聚合 180 个文件");
    assert!(top.total_size >= 180 * 8 * 1024 - 1024);
    assert!(top.avg_size < 1024 * 1024, "平均大小应小于 1MB");
    // big 目录只有一个 2MB 文件，平均 2MB，应被排除
    assert!(
        !piles.iter().any(|p| p.dir.ends_with("big")),
        "单个大文件不应被判为小文件堆"
    );
}

#[test]
fn piles_respect_thresholds() {
    use anchorpoint_engine::finder::file_piles;
    let d = tmp("pilethr");
    for i in 0..10 {
        write(&d.join(format!("f{i}.txt")), vec![b'x'; 1000].as_slice());
    }
    // 只有 10 个文件，低于 min_files=100
    let piles = file_piles(&d, 100, 1024 * 1024, 1, &CancelToken::default()).unwrap();
    assert!(piles.is_empty(), "文件数不足阈值不应上报");
}

#[test]
fn piles_and_largest_are_complementary() {
    use anchorpoint_engine::finder::{file_piles, largest};
    let d = tmp("complement");
    // 大文件
    write(&d.join("huge/model.gguf"), vec![b'M'; 4 * 1024 * 1024].as_slice());
    // 小文件堆
    for i in 0..150 {
        write(&d.join(format!("cache/t{i}.tmp")), vec![b'c'; 16 * 1024].as_slice());
    }

    let top = largest(&d, 3, &CancelToken::default()).unwrap();
    assert_eq!(top[0].size, 4 * 1024 * 1024, "大文件榜第一应是 model.gguf");

    let piles = file_piles(&d, 100, 1024 * 1024, 100 * 1024, &CancelToken::default()).unwrap();
    assert!(
        piles.iter().any(|p| p.dir.ends_with("cache")),
        "小文件堆应独立检出 cache"
    );
    // 两者回答不同问题，结论可以并存
    assert!(piles[0].total_size > 2 * 1024 * 1024);
}

/// 手动基准：扫真实的 .cargo 目录，判断瓶颈在引擎还是在界面。
/// 运行：cargo test -p anchorpoint-engine --test finder_test bench_real -- --ignored --nocapture
#[test]
#[ignore]
fn bench_real() {
    use anchorpoint_engine::finder::analyze_all;
    let root = std::path::PathBuf::from(std::env::var("BENCH_ROOT").unwrap_or("/home/user/.cargo".into()));
    use anchorpoint_engine::finder::walk;
    let t_walk = std::time::Instant::now();
    let w = walk(&root, 150_000, &CancelToken::default());
    println!("  纯遍历 {} 文件/{} 目录 耗时 {:.2}s", w.files.len(), w.dirs.len(), t_walk.elapsed().as_secs_f64());

    let t0 = std::time::Instant::now();
    let f = analyze_all(&root, 150_000, 8 * 1024 * 1024, &CancelToken::default());
    let dt = t0.elapsed();
    println!(
        "扫描 {} 耗时 {:.2}s：{} 文件 / {} 大文件 / {} 堆 / {} 空壳 / {} 重复",
        root.display(),
        dt.as_secs_f64(),
        f.total_files,
        f.largest.len(),
        f.piles.len(),
        f.empties.len(),
        f.dups.len()
    );
}
