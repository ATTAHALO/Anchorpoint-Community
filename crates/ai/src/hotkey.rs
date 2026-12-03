// 全局快捷键：解析 "Ctrl+Alt+A" 并注册系统级热键
// Copyright © 2026 attahalo (光明环星). All rights reserved.

use anyhow::{anyhow, Result};
use std::sync::atomic::AtomicBool;
#[cfg(windows)]
use std::sync::atomic::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub vk: u32,
}

impl Hotkey {
    pub fn label(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.win {
            parts.push("Win");
        }
        let k = vk_name(self.vk);
        parts.push(k.as_str());
        parts.join("+")
    }
}

fn vk_name(vk: u32) -> String {
    match vk {
        0x20 => "Space".into(),
        0x0D => "Enter".into(),
        0x1B => "Esc".into(),
        0x09 => "Tab".into(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        v if (0x41..=0x5A).contains(&v) => ((v as u8) as char).to_string(),
        v if (0x30..=0x39).contains(&v) => ((v as u8) as char).to_string(),
        v => format!("VK{v:02X}"),
    }
}

/// 解析用户输入的组合键。没有修饰键的一律拒绝 —— 那会把正常打字吃掉。
pub fn parse(s: &str) -> Result<Hotkey> {
    let raw = s.trim();
    if raw.is_empty() {
        return Err(anyhow!("快捷键为空"));
    }
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut win = false;
    let mut key: Option<String> = None;

    for part in raw.split('+') {
        let p = part.trim();
        let low = p.to_ascii_lowercase();
        match low.as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            "win" | "windows" | "super" | "meta" => win = true,
            _ => {
                if key.is_some() {
                    return Err(anyhow!("一次只能绑一个主键：{raw}"));
                }
                key = Some(p.to_string());
            }
        }
    }

    let key = key.ok_or_else(|| anyhow!("缺少主键，例如 Ctrl+Alt+A"))?;
    if !(ctrl || alt || shift || win) {
        return Err(anyhow!("至少要带一个修饰键（Ctrl / Alt / Shift / Win）"));
    }

    let vk = key_to_vk(&key)?;
    Ok(Hotkey { ctrl, alt, shift, win, vk })
}

fn key_to_vk(k: &str) -> Result<u32> {
    let u = k.to_ascii_uppercase();
    if u.len() == 1 {
        let c = u.chars().next().unwrap();
        if c.is_ascii_uppercase() {
            return Ok(c as u32);
        }
        if c.is_ascii_digit() {
            return Ok(c as u32);
        }
    }
    if let Some(n) = u.strip_prefix('F') {
        if let Ok(v) = n.parse::<u32>() {
            if (1..=24).contains(&v) {
                return Ok(0x6F + v);
            }
        }
    }
    Ok(match u.as_str() {
        "SPACE" => 0x20,
        "ENTER" | "RETURN" => 0x0D,
        "ESC" | "ESCAPE" => 0x1B,
        "TAB" => 0x09,
        "BACKSPACE" => 0x08,
        "DELETE" | "DEL" => 0x2E,
        "INSERT" | "INS" => 0x2D,
        "HOME" => 0x24,
        "END" => 0x23,
        "PAGEUP" | "PGUP" => 0x21,
        "PAGEDOWN" | "PGDN" => 0x22,
        "UP" => 0x26,
        "DOWN" => 0x28,
        "LEFT" => 0x25,
        "RIGHT" => 0x27,
        "`" | "~" => 0xC0,
        "." => 0xBE,
        "," => 0xBC,
        "/" => 0xBF,
        "-" => 0xBD,
        "=" => 0xBB,
        _ => return Err(anyhow!("认不出这个键：{k}")),
    })
}

static REGISTERED: AtomicBool = AtomicBool::new(false);

/// 热键监听句柄。drop 时不会注销线程（进程退出自然失效），
/// 但会置标志位让线程自行退出。
pub struct HotkeyHandle {
    pub ok: bool,
    pub message: String,
    pub hotkey: Hotkey,
}

/// 在独立线程里注册热键。
/// 必须独立线程：RegisterHotKey 把 WM_HOTKEY 投递到调用它的线程队列，
/// 混进 Slint 的事件循环会被 winit 吞掉。
#[cfg(windows)]
pub fn register(hk: Hotkey, notify: impl Fn() + Send + 'static) -> HotkeyHandle {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN,
    };
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

    if REGISTERED.swap(true, Ordering::SeqCst) {
        return HotkeyHandle { ok: false, message: "已经注册过一个热键".into(), hotkey: hk };
    }

    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    let label = hk.label();

    std::thread::spawn(move || unsafe {
        let mut mods = windows::Win32::UI::Input::KeyboardAndMouse::HOT_KEY_MODIFIERS(0);
        if hk.ctrl {
            mods |= MOD_CONTROL;
        }
        if hk.alt {
            mods |= MOD_ALT;
        }
        if hk.shift {
            mods |= MOD_SHIFT;
        }
        if hk.win {
            mods |= MOD_WIN;
        }

        let id = 0xA17;
        let r = RegisterHotKey(HWND(std::ptr::null_mut()), id, mods, hk.vk);
        if r.is_err() {
            let _ = tx.send(Err(format!(
                "{label} 注册失败，可能已被别的程序占用（QQ、微信、输入法都常占组合键）"
            )));
            REGISTERED.store(false, Ordering::SeqCst);
            return;
        }
        let _ = tx.send(Ok(()));

        let mut msg = MSG::default();
        loop {
            let ret = GetMessageW(&mut msg, HWND(std::ptr::null_mut()), 0, 0);
            if ret.0 <= 0 {
                break;
            }
            if msg.message == WM_HOTKEY && msg.wParam.0 as i32 == id {
                notify();
            }
        }
    });

    match rx.recv_timeout(std::time::Duration::from_secs(3)) {
        Ok(Ok(())) => HotkeyHandle { ok: true, message: format!("{label} 已生效"), hotkey: hk },
        Ok(Err(e)) => HotkeyHandle { ok: false, message: e, hotkey: hk },
        Err(_) => HotkeyHandle {
            ok: false,
            message: "注册超时".into(),
            hotkey: hk,
        },
    }
}

#[cfg(not(windows))]
pub fn register(_hk: Hotkey, _notify: impl Fn() + Send + 'static) -> HotkeyHandle {
    HotkeyHandle {
        ok: false,
        message: "全局热键仅 Windows 支持".into(),
        hotkey: _hk,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_combos() {
        let a = parse("Ctrl+Alt+A").unwrap();
        assert!(a.ctrl && a.alt && !a.shift);
        assert_eq!(a.vk, 0x41);
        assert_eq!(a.label(), "Ctrl+Alt+A");

        let b = parse("ctrl + shift + F9").unwrap();
        assert!(b.ctrl && b.shift);
        assert_eq!(b.vk, 0x78);
    }

    #[test]
    fn rejects_bare_keys() {
        assert!(parse("A").is_err());
        assert!(parse("F5").is_err());
        assert!(parse("").is_err());
    }

    #[test]
    fn rejects_two_main_keys() {
        assert!(parse("Ctrl+A+B").is_err());
    }
}
