// 文件类型工具：扩展名提取、可压缩性判断

/// 取小写扩展名（无点），无扩展名返回 "none"，目录返回 "dir"
pub fn ext_of(path: &std::path::Path) -> String {
    if path.is_dir() { return "dir".into(); }
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_else(|| "none".into())
}

/// 已压缩格式：再压几乎无效
const ALREADY_COMPRESSED: &[&str] = &[
    "zip", "rar", "7z", "gz", "bz2", "xz", "zst", "tar",
    "jpg", "jpeg", "png", "gif", "webp", "heic", "avif", "bmp",
    "mp3", "aac", "ogg", "opus", "flac", "m4a", "wav",
    "mp4", "mkv", "mov", "avi", "webm", "wmv", "flv",
    "gguf", "safetensors", "ckpt", "pt", "pth", "onnx", "bin",
    "pdf", "docx", "xlsx", "pptx", "epub",
    "iso", "img", "vhd", "vhdx", "wim", "cab", "msi",
    "jar", "war", "class", "apk", "ipa", "dmg",
];

/// 高可压缩：文本、日志、未压缩数据库、源码
const HIGHLY_COMPRESSIBLE: &[&str] = &[
    "txt", "log", "md", "json", "xml", "csv", "tsv", "ini", "cfg", "conf", "yaml", "yml", "toml",
    "rs", "c", "cpp", "h", "hpp", "py", "js", "ts", "go", "java", "kt", "swift", "rb", "php",
    "html", "css", "scss", "sql", "sh", "bat", "ps1", "reg",
    "db", "sqlite", "sqlite3", "mdb", "accdb",
];

pub fn is_compressible(ext: &str) -> bool {
    !ALREADY_COMPRESSED.contains(&ext)
}

/// 返回 0.0 ~ 1.0 的预估压缩比（可节省比例）
pub fn estimate_saving_ratio(ext: &str) -> f32 {
    if ALREADY_COMPRESSED.contains(&ext) { return 0.02; }
    if HIGHLY_COMPRESSIBLE.contains(&ext) { return 0.70; }
    // 可执行文件、dll、资源
    match ext {
        "exe" | "dll" | "sys" | "ocx" | "node" => 0.45,
        "ttf" | "otf" | "woff" | "woff2" => 0.35,
        _ => 0.30,
    }
}

/// 格式化字节数为人读形式
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes == 0 { return "0 B".into(); }
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 { v /= 1024.0; i += 1; }
    if i == 0 { format!("{bytes} B") } else { format!("{v:.1} {}", UNITS[i]) }
}
