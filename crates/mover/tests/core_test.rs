use anchorpoint_core::models::{LinkKind, VerifyLevel};
use std::fs;

fn tmp(name: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("ap_test_{}_{}", std::process::id(), name));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn verify_passes_on_identical_trees() {
    let root = tmp("verify_ok");
    let a = root.join("a");
    let b = root.join("b");
    fs::create_dir_all(a.join("sub")).unwrap();
    fs::create_dir_all(b.join("sub")).unwrap();
    fs::write(a.join("f1.bin"), vec![7u8; 100_000]).unwrap();
    fs::write(a.join("sub/f2.txt"), b"hello anchorpoint").unwrap();
    fs::write(b.join("f1.bin"), vec![7u8; 100_000]).unwrap();
    fs::write(b.join("sub/f2.txt"), b"hello anchorpoint").unwrap();

    for level in [VerifyLevel::Fast, VerifyLevel::Standard, VerifyLevel::Strict] {
        let r = anchorpoint_mover::verify::verify(&a, &b, level).unwrap();
        assert!(r.ok(), "level {:?} 应通过", level);
        assert_eq!(r.files, 2);
        assert_eq!(r.bytes, 100_000 + 17);
    }
}

#[test]
fn verify_catches_corruption() {
    let root = tmp("verify_bad");
    let a = root.join("a");
    let b = root.join("b");
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    fs::write(a.join("f.bin"), vec![1u8; 50_000]).unwrap();
    fs::write(b.join("f.bin"), vec![2u8; 50_000]).unwrap();

    let fast = anchorpoint_mover::verify::verify(&a, &b, VerifyLevel::Fast).unwrap();
    assert!(fast.ok(), "Fast 只比大小，同尺寸应通过");

    let strict = anchorpoint_mover::verify::verify(&a, &b, VerifyLevel::Strict).unwrap();
    assert!(!strict.ok(), "Strict 应发现内容不同");
}

#[test]
fn verify_catches_missing_file() {
    let root = tmp("verify_missing");
    let a = root.join("a");
    let b = root.join("b");
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    fs::write(a.join("only_in_a.txt"), b"x").unwrap();

    let r = anchorpoint_mover::verify::verify(&a, &b, VerifyLevel::Fast).unwrap();
    assert!(!r.ok());
    assert!(r.mismatches[0].contains("目标缺失"));
}

#[test]
fn manifest_roundtrip() {
    let root = tmp("manifest");
    let src = root.join("src");
    fs::create_dir_all(src.join("deep")).unwrap();
    fs::write(src.join("deep/x.dat"), b"12345").unwrap();

    let m = anchorpoint_mover::manifest::build(&src, &root.join("dst"), LinkKind::Junction).unwrap();
    assert_eq!(m.items.len(), 1);
    assert_eq!(m.items[0].size, 5);
    assert_eq!(m.items[0].rel_path.replace('\\', "/"), "deep/x.dat");

    let dst = root.join("dst");
    fs::create_dir_all(&dst).unwrap();
    anchorpoint_mover::manifest::write(&m, &dst).unwrap();
    let back = anchorpoint_mover::manifest::read(&dst).unwrap().unwrap();
    assert_eq!(back.items.len(), 1);
    assert_eq!(back.link_kind, LinkKind::Junction);
}

#[test]
fn treemap_areas_sum_to_canvas() {
    use anchorpoint_engine::treemap::{layout_treemap, Rect};
    let canvas = Rect { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };
    let items = vec![
        ("a".to_string(), std::path::PathBuf::from("a"), 500u64),
        ("b".to_string(), std::path::PathBuf::from("b"), 300),
        ("c".to_string(), std::path::PathBuf::from("c"), 200),
    ];
    let nodes = layout_treemap(&items, canvas, 1.0);
    assert_eq!(nodes.len(), 3);
    let total: f32 = nodes.iter().map(|n| n.rect.w * n.rect.h).sum();
    assert!((total - 480_000.0).abs() < 1000.0, "面积和应接近画布面积，实际 {total}");
}

#[test]
fn compressibility_judgement() {
    use anchorpoint_engine::types::{estimate_saving_ratio, is_compressible};
    assert!(!is_compressible("mp4"));
    assert!(!is_compressible("gguf"));
    assert!(is_compressible("txt"));
    assert!(estimate_saving_ratio("txt") > 0.6);
    assert!(estimate_saving_ratio("mp4") < 0.05);
}
