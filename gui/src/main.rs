// 使用 Windows 图形子系统：双击 exe 不再弹出 CMD 控制台窗口
#![windows_subsystem = "windows"]

use eframe::egui::{
    self, Align2, Button, Color32, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin,
    ProgressBar, RichText, Rounding, Shadow, Stroke, TextEdit, Vec2,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;

// ---------- 数据模型 ----------
#[derive(Debug, Clone, Deserialize)]
struct AppVersion {
    label: String,
    version: String,
    latest: bool,
    url: String,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    install_args: Vec<String>,
    #[serde(default)]
    notes: String,
}

#[derive(Debug, Clone, Deserialize)]
struct AppEntry {
    id: String,
    name: String,
    category: String,
    icon: String,
    color: String,
    #[serde(default)]
    description: String,
    version: Vec<AppVersion>,
}

#[derive(Deserialize)]
struct Manifest {
    app: Vec<AppEntry>,
}

enum InstallMsg {
    Progress { id: String, pct: u64, stage: String },
    Done { id: String },
    Error { id: String, text: String },
}

// ---------- 配色 ----------
fn c(hex: u32) -> Color32 {
    Color32::from_rgb(
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    )
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| -> u8 { ((x as f32) * (1.0 - t) + (y as f32) * t).round() as u8 };
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

const BG: u32 = 0x0b0f1a;
const PANEL: u32 = 0x111827;
const CARD: u32 = 0x171f30;
const BORDER: u32 = 0x2a3448;
const FG: u32 = 0xeef2fa;
const MUTED: u32 = 0x93a0b8;
const ACCENT: u32 = 0x6c8cff;
const ACCENT2: u32 = 0x9b7bff;
const GREEN: u32 = 0x4ade80;
const RED: u32 = 0xf87171;

fn app_color(name: &str) -> u32 {
    match name {
        "blue" => 0x4a9eff,
        "teal" => 0x2dd4bf,
        "purple" => 0xa78bfa,
        "amber" => 0xfbbf24,
        "green" => 0x4ade80,
        _ => ACCENT,
    }
}

// ---------- 通用绘制 ----------
fn paint_gradient(
    painter: &egui::Painter,
    rect: egui::Rect,
    top: Color32,
    bottom: Color32,
    rounding: Rounding,
) {
    let steps = 24usize;
    let h = rect.height() / steps as f32;
    for i in 0..steps {
        let t = i as f32 / (steps.saturating_sub(1)) as f32;
        let y0 = rect.top() + i as f32 * h;
        let y1 = if i == steps - 1 { rect.bottom() } else { y0 + h + 0.6 };
        let strip = egui::Rect::from_min_max(
            egui::pos2(rect.left(), y0),
            egui::pos2(rect.right(), y1),
        );
        painter.rect_filled(strip, Rounding::ZERO, mix(top, bottom, t));
    }
    painter.rect_stroke(rect, rounding, Stroke::new(1.0_f32, c(BORDER)));
}

fn chip(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    Frame::none()
        .fill(bg)
        .rounding(Rounding::same(5.0))
        .inner_margin(Margin::symmetric(6.0, 3.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.0).color(fg));
        });
}

fn card_shadow() -> Shadow {
    Shadow {
        offset: Vec2::new(0.0, 4.0),
        blur: 12.0,
        spread: -2.0,
        color: Color32::from_black_alpha(90),
    }
}

// ---------- 路径与清单 ----------
fn app_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn vault_path() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".cratedock").join("vault")
}

fn load_apps(base: &PathBuf) -> Vec<AppEntry> {
    let p = base.join("manifest").join("apps.toml");
    match fs::read_to_string(&p) {
        Ok(text) => match toml::from_str::<Manifest>(&text) {
            Ok(m) => m.app,
            Err(e) => {
                eprintln!("manifest 解析失败: {}", e);
                vec![]
            }
        },
        Err(e) => {
            eprintln!("manifest 读取失败 {:?}: {}", p, e);
            vec![]
        }
    }
}

// ---------- 中文字体 ----------
fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let candidates = [
        "C:/Windows/Fonts/msyh.ttc",
        "C:/Windows/Fonts/simhei.ttf",
        "C:/Windows/Fonts/deng.ttf",
        "C:/Windows/Fonts/simsun.ttc",
    ];
    for path in candidates {
        if let Ok(data) = fs::read(path) {
            let name = path.rsplit('/').next().unwrap_or("cn").to_string();
            let result = std::panic::catch_unwind(|| FontData::from_owned(data));
            if let Ok(fdata) = result {
                fonts.font_data.insert(name.clone(), fdata);
                fonts
                    .families
                    .entry(FontFamily::Proportional)
                    .or_default()
                    .insert(0, name.clone());
                fonts
                    .families
                    .entry(FontFamily::Monospace)
                    .or_default()
                    .insert(0, name);
                break;
            }
        }
    }
    ctx.set_fonts(fonts);
}

// ---------- 安装工作线程 ----------
fn install_worker(
    app: AppEntry,
    ver_idx: usize,
    vault: PathBuf,
    offline: bool,
    tx: Sender<InstallMsg>,
) {
    let ver = &app.version[ver_idx];
    let send = |pct: u64, stage: &str| {
        let _ = tx.send(InstallMsg::Progress {
            id: app.id.clone(),
            pct,
            stage: stage.into(),
        });
    };
    let fail = |text: String| {
        let _ = tx.send(InstallMsg::Error {
            id: app.id.clone(),
            text,
        });
    };

    if let Err(e) = fs::create_dir_all(&vault) {
        fail(format!("无法创建仓库目录: {}", e));
        return;
    }

    let file_name = ver
        .url
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("installer.exe");
    let dest = vault.join(file_name);

    if offline {
        if !dest.exists() {
            fail(format!("离线仓库中没有 {}，请先用在线模式下载", file_name));
            return;
        }
        send(100, "installing");
    } else {
        send(0, "connecting");
        let client = match reqwest::blocking::Client::builder()
            .user_agent("CrateDock/0.4")
            .build()
        {
            Ok(cl) => cl,
            Err(e) => {
                fail(format!("初始化下载客户端失败: {}", e));
                return;
            }
        };
        let mut resp = match client.get(&ver.url).send() {
            Ok(r) => match r.error_for_status() {
                Ok(r) => r,
                Err(e) => {
                    fail(format!("服务器错误: {}", e));
                    return;
                }
            },
            Err(e) => {
                fail(format!("下载失败: {}", e));
                return;
            }
        };
        let total = resp.content_length().unwrap_or(0);
        let mut file = match fs::File::create(&dest) {
            Ok(f) => f,
            Err(e) => {
                fail(format!("无法写入文件: {}", e));
                return;
            }
        };
        let mut buf = [0u8; 65536];
        let mut downloaded: u64 = 0;
        loop {
            let n = match resp.read(&mut buf) {
                Ok(n) => n,
                Err(e) => {
                    fail(format!("读取下载数据失败: {}", e));
                    return;
                }
            };
            if n == 0 {
                break;
            }
            if let Err(e) = file.write_all(&buf[..n]) {
                fail(format!("写入下载数据失败: {}", e));
                return;
            }
            downloaded += n as u64;
            let pct = if total > 0 {
                ((downloaded as f64 / total as f64) * 100.0) as u64
            } else {
                0
            };
            send(pct, "downloading");
        }
        drop(file);

        if !ver.sha256.is_empty() {
            let bytes = match fs::read(&dest) {
                Ok(b) => b,
                Err(e) => {
                    fail(format!("读取校验文件失败: {}", e));
                    return;
                }
            };
            let mut h = Sha256::new();
            h.update(&bytes);
            let digest = hex::encode(h.finalize());
            if digest != ver.sha256.to_lowercase() {
                let _ = fs::remove_file(&dest);
                fail(format!(
                    "SHA-256 校验失败：期望 {}, 得到 {}",
                    ver.sha256, digest
                ));
                return;
            }
        }
        send(100, "installing");
    }

    let mut cmd = std::process::Command::new(&dest);
    for arg in &ver.install_args {
        cmd.arg(arg);
    }
    match cmd.status() {
        Ok(status) if status.success() => {
            let _ = tx.send(InstallMsg::Done { id: app.id.clone() });
        }
        Ok(status) => fail(format!("安装程序退出码: {:?}", status.code())),
        Err(e) => fail(format!("启动安装失败: {}", e)),
    }
}

// ---------- 卡片 ----------
// 返回是否点击了安装按钮
fn draw_card(
    ui: &mut egui::Ui,
    app: &AppEntry,
    sel_idx: &mut usize,
    (pct, stage, busy): (u64, String, bool),
    offline: bool,
) -> bool {
    let mut clicked = false;
    let accent = c(app_color(&app.color));

    ui.vertical(|ui| {
        // 图标 + 名称
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::hover());
            paint_gradient(
                ui.painter(),
                rect,
                accent,
                mix(accent, c(BG), 0.45),
                Rounding::same(11.0),
            );
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                &app.icon,
                FontId::proportional(15.0),
                Color32::WHITE,
            );
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.add_space(1.0);
                ui.label(RichText::new(&app.name).size(14.0).strong().color(c(FG)));
                ui.label(
                    RichText::new(&app.description)
                        .size(10.0)
                        .color(c(MUTED)),
                );
            });
        });

        ui.add_space(10.0);

        // 分类标签 + 版本选择
        ui.horizontal(|ui| {
            chip(ui, &app.category, mix(c(ACCENT), c(CARD), 0.86), mix(c(ACCENT), c(FG), 0.35));
            let gap = (ui.available_width() - 42.0).max(4.0);
            ui.add_space(gap);
            ui.label(RichText::new("版本").size(10.0).color(c(MUTED)));
        });
        ui.add_space(3.0);

        let selected_label = app
            .version
            .get(*sel_idx)
            .map(|v| v.label.clone())
            .unwrap_or_default();
        let mut new_idx = *sel_idx;
        egui::ComboBox::from_id_salt(format!("ver-{}", app.id))
            .selected_text(RichText::new(selected_label).size(11.5))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for (i, v) in app.version.iter().enumerate() {
                    ui.selectable_value(&mut new_idx, i, &v.label);
                }
            });
        *sel_idx = new_idx;

        ui.add_space(9.0);

        // 进度条
        if busy || stage == "done" {
            let bar_color = if stage == "done" {
                c(GREEN)
            } else if stage.starts_with("ERROR") {
                c(RED)
            } else {
                c(ACCENT)
            };
            ui.add(
                ProgressBar::new((pct as f32) / 100.0)
                    .fill(bar_color)
                    .desired_height(5.0),
            );
            ui.add_space(8.0);
        }

        // 状态 + 安装按钮
        ui.horizontal(|ui| {
            let (label, color): (String, Color32) = if stage == "idle" {
                ("等待安装".into(), c(MUTED))
            } else if stage == "connecting" {
                ("连接中".into(), c(ACCENT))
            } else if stage == "downloading" {
                (format!("下载 {}%", pct), c(ACCENT))
            } else if stage == "installing" {
                ("安装中".into(), c(ACCENT))
            } else if stage == "done" {
                ("安装完成".into(), c(GREEN))
            } else if stage.starts_with("ERROR") {
                ("安装失败".into(), c(RED))
            } else {
                (stage.clone(), c(MUTED))
            };
            chip(
                ui,
                &label,
                mix(color, c(CARD), 0.84),
                mix(color, c(FG), 0.25),
            );

            let gap = (ui.available_width() - 92.0).max(4.0);
            ui.add_space(gap);
            let btn = Button::new(
                RichText::new(if stage == "done" { "重新安装" } else { "一键安装" })
                    .size(11.5)
                    .strong()
                    .color(Color32::WHITE),
            )
            .fill(c(ACCENT))
            .rounding(Rounding::same(7.0))
            .min_size(Vec2::new(88.0, 28.0));
            if ui.add_enabled(!busy, btn).clicked() {
                clicked = true;
            }
        });

        // 备注
        let notes = app
            .version
            .get(*sel_idx)
            .map(|v| v.notes.clone())
            .unwrap_or_default();
        if !notes.is_empty() {
            ui.add_space(8.0);
            ui.label(
                RichText::new(if offline {
                    format!("{}\n离线模式将使用本地仓库中的安装包", notes)
                } else {
                    notes
                })
                .size(9.5)
                .color(c(MUTED)),
            );
        }
    });

    clicked
}

// ---------- 主应用 ----------
struct CrateDockApp {
    apps: Vec<AppEntry>,
    categories: Vec<String>,
    filter: String,
    search: String,
    selections: HashMap<String, usize>,
    status: HashMap<String, (u64, String, bool)>, // pct, stage, busy
    rx: Receiver<InstallMsg>,
    tx: Sender<InstallMsg>,
    offline: bool,
    vault: PathBuf,
    footer: String,
}

impl CrateDockApp {
    fn new() -> Self {
        let (tx, rx) = channel();
        let base = app_dir();
        let apps = load_apps(&base);
        let mut categories: Vec<String> = vec!["全部软件".into()];
        for a in &apps {
            if !categories.contains(&a.category) {
                categories.push(a.category.clone());
            }
        }
        let mut selections = HashMap::new();
        for a in &apps {
            let idx = a.version.iter().position(|v| v.latest).unwrap_or(0);
            selections.insert(a.id.clone(), idx);
        }
        let vault = vault_path();
        let footer = format!("离线仓库  {}", vault.display());
        Self {
            apps,
            categories,
            filter: "全部软件".into(),
            search: String::new(),
            selections,
            status: HashMap::new(),
            rx,
            tx,
            offline: false,
            vault,
            footer,
        }
    }

    fn drain_messages(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                InstallMsg::Progress { id, pct, stage } => {
                    self.status.insert(id, (pct, stage, true));
                }
                InstallMsg::Done { id } => {
                    self.status.insert(id, (100, "done".into(), false));
                    self.footer = "全部操作已完成".into();
                }
                InstallMsg::Error { id, text } => {
                    self.status.insert(id, (0, format!("ERROR:{}", text), false));
                    self.footer = format!("失败：{}", text);
                }
            }
        }
    }

    fn start_install(&mut self, app: &AppEntry, ver_idx: usize) {
        self.status
            .insert(app.id.clone(), (0, "connecting".into(), true));
        let app = app.clone();
        let vault = self.vault.clone();
        let tx = self.tx.clone();
        let offline = self.offline;
        thread::spawn(move || install_worker(app, ver_idx, vault, offline, tx));
    }
}

impl eframe::App for CrateDockApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_messages();

        let mut visuals = egui::Visuals::dark();
        visuals.window_fill = c(BG);
        visuals.panel_fill = c(BG);
        visuals.extreme_bg_color = c(CARD);
        visuals.faint_bg_color = c(PANEL);
        visuals.widgets.noninteractive.bg_fill = c(CARD);
        visuals.widgets.inactive.bg_fill = c(CARD);
        visuals.widgets.hovered.bg_fill = mix(c(ACCENT), c(CARD), 0.75);
        visuals.widgets.active.bg_fill = mix(c(ACCENT), c(CARD), 0.65);
        visuals.widgets.inactive.fg_stroke.color = c(FG);
        visuals.widgets.hovered.fg_stroke.color = c(FG);
        visuals.widgets.active.fg_stroke.color = c(FG);
        visuals.override_text_color = Some(c(FG));
        visuals.selection.bg_fill = mix(c(ACCENT), c(CARD), 0.45);
        ctx.set_visuals(visuals);

        let mut search = self.search.clone();
        let mut pending: Option<(String, usize)> = None;

        egui::CentralPanel::default().show(ctx, |ui| {
            // ---- 顶部渐变栏 ----
            let (header_rect, _) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), 84.0),
                egui::Sense::hover(),
            );
            paint_gradient(
                ui.painter(),
                header_rect,
                c(0x1a2440),
                c(0x111827),
                Rounding::ZERO,
            );
            ui.painter().line_segment(
                [
                    egui::pos2(header_rect.left(), header_rect.bottom() - 0.5),
                    egui::pos2(header_rect.right(), header_rect.bottom() - 0.5),
                ],
                Stroke::new(1.0_f32, mix(c(ACCENT), c(PANEL), 0.55)),
            );

            ui.allocate_new_ui(
                egui::UiBuilder::new().max_rect(header_rect.shrink2(Vec2::new(22.0, 12.0))),
                |ui| {
                ui.horizontal(|ui| {
                    // 品牌标识
                    let (logo, _) =
                        ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::hover());
                    paint_gradient(
                        ui.painter(),
                        logo,
                        c(ACCENT),
                        c(ACCENT2),
                        Rounding::same(11.0),
                    );
                    ui.painter().text(
                        logo.center(),
                        Align2::CENTER_CENTER,
                        "箱",
                        FontId::proportional(19.0),
                        Color32::WHITE,
                    );
                    ui.add_space(11.0);
                    ui.vertical(|ui| {
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new("CrateDock")
                                .size(18.0)
                                .strong()
                                .color(c(FG)),
                        );
                        ui.label(
                            RichText::new("工具坞  ·  一键下载与校验")
                                .size(10.0)
                                .color(c(MUTED)),
                        );
                    });

                    let spacer = (ui.available_width() - 404.0).max(12.0);
                    ui.add_space(spacer);

                    // 搜索
                    ui.add(
                        TextEdit::singleline(&mut search)
                            .hint_text("搜索软件…")
                            .desired_width(178.0),
                    );
                    ui.add_space(10.0);

                    // 模式切换
                    let online = Button::new(
                        RichText::new("在线下载")
                            .size(11.0)
                            .color(if !self.offline { Color32::WHITE } else { c(MUTED) }),
                    )
                    .fill(if !self.offline {
                        c(ACCENT)
                    } else {
                        c(CARD)
                    })
                    .rounding(Rounding::same(7.0))
                    .min_size(Vec2::new(78.0, 30.0));
                    if ui.add(online).clicked() {
                        self.offline = false;
                    }
                    let offline_btn = Button::new(
                        RichText::new("离线仓库")
                            .size(11.0)
                            .color(if self.offline { Color32::WHITE } else { c(MUTED) }),
                    )
                    .fill(if self.offline {
                        c(ACCENT)
                    } else {
                        c(CARD)
                    })
                    .rounding(Rounding::same(7.0))
                    .min_size(Vec2::new(78.0, 30.0));
                    if ui.add(offline_btn).clicked() {
                        self.offline = true;
                    }
                });
                },
            );

            ui.add_space(8.0);

            // ---- 主体：侧栏 + 双列卡片 ----
            ui.horizontal_top(|ui| {
                Frame::none()
                    .fill(c(PANEL))
                    .rounding(Rounding::same(12.0))
                    .inner_margin(Margin::symmetric(12.0, 12.0))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(158.0);
                            ui.label(
                                RichText::new("软件分类")
                                    .size(10.0)
                                    .strong()
                                    .color(c(MUTED)),
                            );
                            ui.add_space(9.0);
                            for cat in &self.categories {
                                let selected = cat == &self.filter;
                                let count = if cat == "全部软件" {
                                    self.apps.len()
                                } else {
                                    self.apps.iter().filter(|a| &a.category == cat).count()
                                };
                                let label = format!("{}   {}", cat, count);
                                let btn = Button::new(
                                    RichText::new(label)
                                        .size(11.5)
                                        .color(if selected { c(FG) } else { c(MUTED) }),
                                )
                                .fill(if selected {
                                    mix(c(ACCENT), c(PANEL), 0.78)
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .frame(false)
                                .rounding(Rounding::same(8.0))
                                .min_size(Vec2::new(158.0, 32.0));
                                let resp = ui.add(btn);
                                if selected {
                                    let bar = egui::Rect::from_min_size(
                                        resp.rect.left_top(),
                                        Vec2::new(3.0, resp.rect.height()),
                                    );
                                    ui.painter()
                                        .rect_filled(bar, Rounding::same(2.0), c(ACCENT));
                                }
                                ui.add_space(3.0);
                            }
                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("下载文件保存在\n用户目录 .cratedock/vault")
                                    .size(9.0)
                                    .color(c(MUTED)),
                            );
                        });
                    });

                ui.add_space(10.0);

                // 卡片滚动区
                let apps = self.apps.clone();
                let filter = self.filter.clone();
                let q = search.trim().to_lowercase();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            let list: Vec<&AppEntry> = apps
                                .iter()
                                .filter(|a| {
                                    let cat_ok = filter == "全部软件" || a.category == filter;
                                    let q_ok = q.is_empty()
                                        || a.name.to_lowercase().contains(&q)
                                        || a.description.to_lowercase().contains(&q)
                                        || a.category.to_lowercase().contains(&q);
                                    cat_ok && q_ok
                                })
                                .collect();

                            if list.is_empty() {
                                ui.add_space(80.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new("没有匹配的软件")
                                            .size(14.0)
                                            .color(c(MUTED)),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("试试其他关键词或分类")
                                            .size(10.0)
                                            .color(c(MUTED)),
                                    );
                                });
                                return;
                            }

                            let mid = (list.len() + 1) / 2;
                            let (left, right) = list.split_at(mid);

                            ui.columns(2, |columns| {
                                for (col, items) in [(0usize, left), (1usize, right)] {
                                    columns[col].vertical(|ui| {
                                        for app in items {
                                            let mut sel = *self
                                                .selections
                                                .get(&app.id)
                                                .unwrap_or(&0);
                                            let old_sel = sel;
                                            let st = self
                                                .status
                                                .get(&app.id)
                                                .cloned()
                                                .unwrap_or((0, "idle".into(), false));
                                            let offline = self.offline;

                                            Frame::none()
                                                .fill(c(CARD))
                                                .stroke(Stroke::new(1.0_f32, c(BORDER)))
                                                .shadow(card_shadow())
                                                .rounding(Rounding::same(12.0))
                                                .inner_margin(Margin::same(14.0))
                                                .show(ui, |ui| {
                                                    if draw_card(ui, app, &mut sel, st, offline) {
                                                        pending = Some((app.id.clone(), sel));
                                                    }
                                                });

                                            if sel != old_sel {
                                                self.selections.insert(app.id.clone(), sel);
                                            }
                                            ui.add_space(12.0);
                                        }
                                    });
                                }
                            });
                        });
                    });
            });

            // ---- 底部状态栏 ----
            ui.add_space(8.0);
            ui.separator();
            ui.horizontal(|ui| {
                let busy = self.status.values().any(|(_, _, b)| *b);
                let (dot, text) = if busy {
                    (c(ACCENT), "正在处理任务")
                } else {
                    (c(GREEN), "就绪")
                };
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 4.0, dot);
                ui.add_space(4.0);
                ui.label(RichText::new(text).size(10.5).color(dot));
                ui.add_space(10.0);
                ui.label(
                    RichText::new(format!("共 {} 款软件", self.apps.len()))
                        .size(10.0)
                        .color(c(MUTED)),
                );
                let gap = (ui.available_width() - 360.0).max(4.0);
                ui.add_space(gap);
                ui.label(RichText::new(&self.footer).size(10.0).color(c(MUTED)));
            });
        });

        if let Some((id, idx)) = pending {
            if let Some(app) = self.apps.iter().find(|a| a.id == id).cloned() {
                self.start_install(&app, idx);
            }
        }
        self.search = search;

        if self.status.values().any(|(_, _, busy)| *busy) {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 780.0])
            .with_min_inner_size([860.0, 620.0])
            .with_title("CrateDock - 工具坞"),
        ..Default::default()
    };
    eframe::run_native(
        "CrateDock - 工具坞",
        options,
        Box::new(|cc| {
            configure_fonts(&cc.egui_ctx);
            Ok(Box::new(CrateDockApp::new()))
        }),
    )
}
