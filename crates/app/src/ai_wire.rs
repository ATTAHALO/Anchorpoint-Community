// AI 助手的业务接线：设置、技能书、会话、快捷键
// Copyright © 2026 attahalo (光明环星). All rights reserved.

use anchorpoint_ai::{provider::PROVIDERS, AiSettings, Session, SkillBook};
use anchorpoint_ui::slint::ComponentHandle;
use anchorpoint_ui::{
    set_ai_form, set_ai_hint, set_ai_messages, set_ai_notes, set_ai_providers, set_ai_skills,
    set_ai_status, MainWindow, ProviderRow, SkillRow,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

fn short_name(id: &str) -> &'static str {
    match id {
        "openai" => "OpenAI",
        "anthropic" => "Claude",
        "gemini" => "Gemini",
        "deepseek" => "DeepSeek",
        "dashscope" => "通义",
        "zhipu" => "GLM",
        "moonshot" => "Kimi",
        "siliconflow" => "硅基",
        "ollama" => "Ollama",
        _ => "自定义",
    }
}

fn refresh(ui: &MainWindow, s: &AiSettings, book: &SkillBook) {
    let provs: Vec<ProviderRow> = PROVIDERS
        .iter()
        .map(|p| ProviderRow {
            id: p.id.to_string(),
            name: short_name(p.id).to_string(),
            active: p.id == s.provider,
        })
        .collect();
    set_ai_providers(ui, provs);

    let skills: Vec<SkillRow> = book
        .skills
        .iter()
        .map(|k| SkillRow {
            id: k.id.clone(),
            name: k.name.clone(),
            icon: if k.icon.is_empty() { "·".into() } else { k.icon.clone() },
            desc: k.desc.clone(),
            active: k.id == s.skill,
            local: k.local,
        })
        .collect();
    set_ai_skills(ui, skills);

    let notes = match book.get(&s.skill) {
        Some(k) if !k.notes.is_empty() => k
            .notes
            .iter()
            .take(3)
            .enumerate()
            .map(|(i, n)| format!("{}. {}", i + 1, n))
            .collect::<Vec<_>>()
            .join("\n"),
        Some(_) => "这个技能没有额外注意事项。".into(),
        None => "未选择技能。".into(),
    };
    set_ai_notes(ui, &notes);

    set_ai_form(ui, &s.model, &s.key_of(&s.provider), &s.endpoint, &s.hotkey);
    set_ai_hint(ui, if s.hotkey.trim().is_empty() { "" } else { &s.hotkey });
}

pub fn wire(ui: &MainWindow, dir: PathBuf) {
    let mut settings = AiSettings::load(&dir);
    let book = SkillBook::load(&dir);
    if book.get(&settings.skill).is_none() {
        settings.skill = book.skills.first().map(|k| k.id.clone()).unwrap_or_default();
    }

    let session = Arc::new(Mutex::new(Session::new(settings.clone(), book.clone())));
    let msgs: Arc<Mutex<Vec<(bool, String)>>> = Arc::new(Mutex::new(Vec::new()));

    refresh(ui, &settings, &book);
    let boot = if anchorpoint_ai::client::curl_available() {
        format!("就绪 · {} 个技能 · {} 家厂商", book.skills.len(), PROVIDERS.len())
    } else {
        "找不到 curl，联网技能不可用；本地技能仍可使用".into()
    };
    set_ai_status(ui, &boot, false);

    // ── 选厂商 ──
    {
        let w = ui.as_weak();
        let session = session.clone();
        let book = book.clone();
        let dir = dir.clone();
        ui.on_ai_pick_provider(move |id| {
            let id = id.to_string();
            let (snap, name) = {
                let mut s = session.lock().unwrap();
                s.settings.provider = id.clone();
                let p = anchorpoint_ai::provider::find(&id);
                s.settings.model = p.models.first().copied().unwrap_or("").to_string();
                s.settings.endpoint.clear();
                (s.settings.clone(), p.name.to_string())
            };
            let _ = snap.save(&dir);
            if let Some(u) = w.upgrade() {
                refresh(&u, &snap, &book);
                set_ai_status(&u, &format!("已切到 {name}"), false);
            }
        });
    }

    // ── 选技能 ──
    {
        let w = ui.as_weak();
        let session = session.clone();
        let book = book.clone();
        let dir = dir.clone();
        ui.on_ai_pick_skill(move |id| {
            let id = id.to_string();
            let snap = {
                let mut s = session.lock().unwrap();
                s.settings.skill = id;
                s.settings.clone()
            };
            let _ = snap.save(&dir);
            if let Some(u) = w.upgrade() {
                refresh(&u, &snap, &book);
            }
        });
    }

    // ── 四个输入 ──
    {
        let session = session.clone();
        let dir = dir.clone();
        ui.on_ai_edit_model(move |v| {
            let mut s = session.lock().unwrap();
            s.settings.model = v.to_string();
            let snap = s.settings.clone();
            drop(s);
            let _ = snap.save(&dir);
        });
    }
    {
        let session = session.clone();
        let dir = dir.clone();
        ui.on_ai_edit_key(move |v| {
            let mut s = session.lock().unwrap();
            let p = s.settings.provider.clone();
            s.settings.keys.insert(p, v.to_string());
            let snap = s.settings.clone();
            drop(s);
            let _ = snap.save(&dir);
        });
    }
    {
        let session = session.clone();
        let dir = dir.clone();
        ui.on_ai_edit_endpoint(move |v| {
            let mut s = session.lock().unwrap();
            s.settings.endpoint = v.to_string();
            let snap = s.settings.clone();
            drop(s);
            let _ = snap.save(&dir);
        });
    }
    {
        let session = session.clone();
        let dir = dir.clone();
        ui.on_ai_edit_hotkey(move |v| {
            let mut s = session.lock().unwrap();
            s.settings.hotkey = v.to_string();
            let snap = s.settings.clone();
            drop(s);
            let _ = snap.save(&dir);
        });
    }

    // ── 发送 ──
    {
        let w = ui.as_weak();
        let session = session.clone();
        let msgs = msgs.clone();
        ui.on_ai_send(move |t| {
            let text = t.trim().to_string();
            if text.is_empty() {
                return;
            }
            msgs.lock().unwrap().push((true, text.clone()));
            let snapshot = msgs.lock().unwrap().clone();
            if let Some(u) = w.upgrade() {
                set_ai_messages(&u, snapshot);
                set_ai_status(&u, "请求中…", true);
            }

            let session = session.clone();
            let msgs = msgs.clone();
            let w2 = w.clone();
            thread::spawn(move || {
                let r = {
                    let mut s = session.lock().unwrap();
                    s.ask(&text)
                };
                let ok = r.is_ok();
                let body = match r {
                    Ok(x) => x,
                    Err(e) => format!("出错了：{e}"),
                };
                msgs.lock().unwrap().push((false, body));
                let snapshot = msgs.lock().unwrap().clone();
                anchorpoint_ui::post(move || {
                    if let Some(u) = w2.upgrade() {
                        set_ai_messages(&u, snapshot);
                        set_ai_status(&u, if ok { "完成" } else { "失败" }, false);
                    }
                });
            });
        });
    }

    // ── 清空 ──
    {
        let w = ui.as_weak();
        let session = session.clone();
        let msgs = msgs.clone();
        ui.on_ai_clear(move || {
            msgs.lock().unwrap().clear();
            session.lock().unwrap().clear();
            if let Some(u) = w.upgrade() {
                set_ai_messages(&u, Vec::new());
                set_ai_status(&u, "已清空", false);
            }
        });
    }

    // ── 测试连接 ──
    {
        let w = ui.as_weak();
        let session = session.clone();
        ui.on_ai_test(move || {
            let snap = session.lock().unwrap().settings.clone();
            if let Some(u) = w.upgrade() {
                set_ai_status(&u, "正在测试…", true);
            }
            let w2 = w.clone();
            thread::spawn(move || {
                let r = anchorpoint_ai::test_connection(&snap);
                let (msg, ok) = match r {
                    Ok(t) => (format!("通了：{t}"), true),
                    Err(e) => (format!("{e}"), false),
                };
                anchorpoint_ui::post(move || {
                    if let Some(u) = w2.upgrade() {
                        set_ai_status(&u, &msg, false);
                        if !ok {
                            let _ = &u;
                        }
                    }
                });
            });
        });
    }

    // ── 绑定热键 ──
    {
        let w = ui.as_weak();
        let session = session.clone();
        let dir = dir.clone();
        ui.on_ai_apply_hotkey(move || {
            let snap = {
                let s = session.lock().unwrap();
                s.settings.clone()
            };
            match anchorpoint_ai::hotkey::parse(&snap.hotkey) {
                Ok(hk) => {
                    let w2 = w.clone();
                    let h = anchorpoint_ai::hotkey::register(hk, move || {
                        let w3 = w2.clone();
                        anchorpoint_ui::post(move || {
                            if let Some(u) = w3.upgrade() {
                                u.set_page(1);
                            }
                        });
                    });
                    let _ = snap.save(&dir);
                    if let Some(u) = w.upgrade() {
                        set_ai_status(&u, &h.message, !h.ok);
                        set_ai_hint(&u, &snap.hotkey);
                    }
                }
                Err(e) => {
                    if let Some(u) = w.upgrade() {
                        set_ai_status(&u, &format!("{e}"), false);
                    }
                }
            }
        });
    }

    // 启动时自动注册
    if settings.hotkey_enabled {
        if let Ok(hk) = anchorpoint_ai::hotkey::parse(&settings.hotkey) {
            let w = ui.as_weak();
            let h = anchorpoint_ai::hotkey::register(hk, move || {
                let w2 = w.clone();
                anchorpoint_ui::post(move || {
                    if let Some(u) = w2.upgrade() {
                        u.set_page(1);
                    }
                });
            });
            if !h.ok {
                tracing::warn!("热键未生效：{}", h.message);
            }
        }
    }
}
