// Slint 界面层：只负责界面，业务由 app 层注入

pub use slint;

slint::include_modules!();

use anchorpoint_core::config::Theme as AppTheme;

/// 创建窗口并注入主题
pub fn create(theme: AppTheme, scale: f32) -> anyhow::Result<MainWindow> {
    let ui = MainWindow::new()?;
    apply_theme(&ui, theme, scale);
    Ok(ui)
}

/// 把语义 token 注入到 Slint 全局 Theme
pub fn apply_theme(ui: &MainWindow, theme: AppTheme, scale: f32) {
    let t = ui.global::<crate::Theme>();
    match theme {
        AppTheme::Dark => {
            t.set_bg(hex(0x0F1115));
            t.set_sidebar(hex(0x0B0D11));
            t.set_card(hex(0x171A21));
            t.set_card_hover(hex(0x1E222B));
            t.set_border(hex(0x262B36));
            t.set_accent(hex(0x4C8DFF));
            t.set_accent_soft(hex(0x1A2740));
            t.set_text_primary(hex(0xE8EBF0));
            t.set_text_secondary(hex(0xA0A8B8));
            t.set_text_muted(hex(0x6B7385));
        }
        AppTheme::Light => {
            t.set_bg(hex(0xF7F8FA));
            t.set_sidebar(hex(0xFFFFFF));
            t.set_card(hex(0xFFFFFF));
            t.set_card_hover(hex(0xF1F3F7));
            t.set_border(hex(0xE2E6EE));
            t.set_accent(hex(0x2563EB));
            t.set_accent_soft(hex(0xE8EFFE));
            t.set_text_primary(hex(0x14181F));
            t.set_text_secondary(hex(0x4A5262));
            t.set_text_muted(hex(0x8A93A6));
        }
        AppTheme::Vivid => {
            t.set_bg(hex(0x120B2E));
            t.set_sidebar(hex(0x0C0722));
            t.set_card(hex(0x1B0B3A));
            t.set_card_hover(hex(0x241048));
            t.set_border(hex(0x3A2070));
            t.set_accent(hex(0x00E5FF));
            t.set_accent_soft(hex(0x2A0F5C));
            t.set_text_primary(hex(0xF0E9FF));
            t.set_text_secondary(hex(0xB9A8DC));
            t.set_text_muted(hex(0x7C6BA8));
            t.set_success(hex(0x4ADE80));
            t.set_warning(hex(0xFDE047));
            t.set_danger(hex(0xFF6B9D));
        }
    }
    t.set_font_body(13.0 * scale);
    t.set_font_title(18.0 * scale);
    t.set_font_h1(24.0 * scale);
    t.set_radius(10.0 * scale);
    t.set_gap(12.0 * scale);
    t.set_pad(16.0 * scale);
}

fn hex(v: u32) -> slint::Color {
    slint::Color::from_rgb_u8(
        ((v >> 16) & 0xFF) as u8,
        ((v >> 8) & 0xFF) as u8,
        (v & 0xFF) as u8,
    )
}

/// 从任意线程安全地更新界面
pub fn post<F: FnOnce() + Send + 'static>(f: F) {
    let _ = slint::invoke_from_event_loop(f);
}

/// 切换页面
/// 接线：仪表盘的两个入口
pub fn wire_dashboard(ui: &MainWindow) {
    let w = ui.as_weak();
    ui.on_goto_page(move |p| {
        if let Some(u) = w.upgrade() {
            u.set_page(p);
        }
    });
}

pub fn goto(ui: &MainWindow, page: i32) {
    ui.set_page(page);
}

// ── 磁盘地图数据注入 ──
// 用一个扁平结构传入，避免上层依赖 Slint 的类型命名。

pub struct Row {
    pub name: String,
    pub detail: String,
    pub size: String,
    pub ratio: f32,
}

fn to_model(rows: Vec<Row>) -> slint::ModelRc<crate::RowItem> {
    let v: Vec<crate::RowItem> = rows
        .into_iter()
        .map(|r| crate::RowItem {
            name: r.name.into(),
            detail: r.detail.into(),
            size_text: r.size.into(),
            ratio: r.ratio,
        })
        .collect();
    slint::ModelRc::new(slint::VecModel::from(v))
}

pub fn set_disk_rows(
    ui: &MainWindow,
    big: Vec<Row>,
    piles: Vec<Row>,
    shells: Vec<Row>,
    dups: Vec<Row>,
) {
    ui.set_big_files(to_model(big));
    ui.set_piles(to_model(piles));
    ui.set_shells(to_model(shells));
    ui.set_dups(to_model(dups));
}

pub fn set_scan_status(ui: &MainWindow, scanning: bool, text: &str) {
    ui.set_scanning(scanning);
    ui.set_scan_status(text.into());
}

// ── AI 助手数据注入 ──

pub struct ProviderRow {
    pub id: String,
    pub name: String,
    pub active: bool,
}

pub struct SkillRow {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub desc: String,
    pub active: bool,
    pub local: bool,
}

pub fn set_ai_providers(ui: &MainWindow, list: Vec<ProviderRow>) {
    let v: Vec<crate::ProviderItem> = list
        .into_iter()
        .map(|p| crate::ProviderItem {
            id: p.id.into(),
            name: p.name.into(),
            active: p.active,
        })
        .collect();
    ui.set_ai_providers(slint::ModelRc::new(slint::VecModel::from(v)));
}

pub fn set_ai_skills(ui: &MainWindow, list: Vec<SkillRow>) {
    let v: Vec<crate::SkillItem> = list
        .into_iter()
        .map(|s| crate::SkillItem {
            id: s.id.into(),
            name: s.name.into(),
            icon: s.icon.into(),
            desc: s.desc.into(),
            active: s.active,
            local: s.local,
        })
        .collect();
    ui.set_ai_skills(slint::ModelRc::new(slint::VecModel::from(v)));
}

pub fn set_ai_messages(ui: &MainWindow, list: Vec<(bool, String)>) {
    let v: Vec<crate::ChatMsg> = list
        .into_iter()
        .map(|(user, text)| crate::ChatMsg {
            role: if user { "user".into() } else { "assistant".into() },
            text: text.into(),
        })
        .collect();
    ui.set_ai_messages(slint::ModelRc::new(slint::VecModel::from(v)));
}

pub fn set_ai_status(ui: &MainWindow, text: &str, busy: bool) {
    ui.set_ai_status(text.into());
    ui.set_ai_busy(busy);
}

pub fn set_ai_notes(ui: &MainWindow, text: &str) {
    ui.set_ai_notes(text.into());
}

pub fn set_ai_form(ui: &MainWindow, model: &str, key: &str, endpoint: &str, hotkey: &str) {
    ui.set_ai_model(model.into());
    ui.set_ai_key(key.into());
    ui.set_ai_endpoint(endpoint.into());
    ui.set_ai_hotkey(hotkey.into());
}

pub fn set_ai_hint(ui: &MainWindow, hint: &str) {
    ui.set_ai_hint(hint.into());
}
