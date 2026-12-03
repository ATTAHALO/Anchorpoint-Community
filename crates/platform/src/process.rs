// 进程枚举：Toolhelp32 快照

pub fn list_processes() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        };
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_err() { return out; }
        let snap = snap.unwrap();
        let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                let exe = String::from_utf16_lossy(&pe.szExeFile)
                    .trim_end_matches('\0').to_string();
                if !exe.is_empty() { out.push(exe); }
                if Process32NextW(snap, &mut pe).is_err() { break; }
            }
        }
        let _ = windows::Win32::Foundation::CloseHandle(snap);
    }
    out.sort();
    out.dedup();
    out
}

/// 某进程名是否正在运行（不区分大小写）
pub fn is_process_running(exe: &str) -> bool {
    let target = exe.to_ascii_lowercase();
    list_processes().iter().any(|p| p.to_ascii_lowercase() == target)
}
