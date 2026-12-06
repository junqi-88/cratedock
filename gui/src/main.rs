use eframe::egui::{self, Button, Color32, FontData, FontDefinitions, FontFamily, Frame, Margin, ProgressBar, Rounding, Stroke, Vec2};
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
const BG: u32 = 0x0f1115;
const PANEL: u32 = 0x161920;
const CARD: u32 = 0x1c2028;
const BORDER: u32 = 0x2a2f3a;
const FG: u32 = 0xe6e9ef;
const MUTED: u32 = 0x8b93a3;
const ACCENT: u32 = 0xe07b39;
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
            // ab_glyph 只接受单一字体，ttc 可能 panic，用 catch_unwind 保护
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
            .user_agent("CrateDock/0.3")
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

// ---------- 主应用 ----------
struct CrateDockApp {
    apps: Vec<AppEntry>,
    categories: Vec<String>,
    filter: String,
    selections: HashMap<String, usize>,
    status: HashMap<String, (u64, String, bool)>, // pct, stage, busy
    rx: Receiver<InstallMsg>,
    tx: Sender<InstallMsg>,
    offline: bool,
    vault: PathBuf,
    base: PathBuf,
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
        let footer = format!("离线仓库：{}", vault.display());
        Self {
            apps,
            categories,
            filter: "全部软件".into(),
            selections,
            status: HashMap::new(),
            rx,
            tx,
            offline: false,
            vault,
            base,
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
                    self.footer = "安装完成".into();
                }
                InstallMsg::Error { id, text } => {
                    self.status.insert(id, (0, format!("ERROR:{}", text), false));
                    self.footer = format!("失败: {}", text);
                }
            }
        }
    }

    fn start_install(&mut self, app: &AppEntry, ver_idx: usize) {
        self.status.insert(
            app.id.clone(),
            (0, "connecting".into(), true),
        );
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
        visuals.extreme_bg_color = c(BG);
        visuals.faint_bg_color = c(PANEL);
        visuals.widgets.noninteractive.bg_fill = c(CARD);
        visuals.widgets.inactive.bg_fill = c(CARD);
        visuals.widgets.hovered.bg_fill = c(BORDER);
        visuals.widgets.active.bg_fill = c(BORDER);
        visuals.override_text_color = Some(c(FG));
        visuals.selection.bg_fill = c(ACCENT);
        ctx.set_visuals(visuals);

        egui::CentralPanel::default().show(ctx, |ui| {
            // ---- 顶部 ----
            Frame::none()
                .fill(c(PANEL))
                .inner_margin(Margin::symmetric(12.0, 18.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        Frame::none()
                            .fill(c(ACCENT))
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::same(5.0))
                            .show(ui, |ui| {
                                ui.add(egui::Label::new(
                                    egui::RichText::new("箱").color(Color32::WHITE).strong(),
                                ));
                            });
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(
                                egui::RichText::new("CrateDock").size(15.0).strong(),
                            ));
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new("工具坞 · v0.3.0").size(11.0).color(c(MUTED)),
                                ),
                            );
                        });
                        ui.add_space(ui.available_width() - 190.0);
                        let online = Button::new("在线下载")
                            .fill(if !self.offline { c(ACCENT) } else { c(CARD) })
                            .rounding(Rounding::same(6.0));
                        if ui.add(online).clicked() {
                            self.offline = false;
                        }
                        let offline = Button::new("离线仓库")
                            .fill(if self.offline { c(ACCENT) } else { c(CARD) })
                            .rounding(Rounding::same(6.0));
                        if ui.add(offline).clicked() {
                            self.offline = true;
                        }
                    });
                });
            ui.add_space(2.0);

            // ---- 主体：侧栏 + 卡片区 ----
            ui.horizontal_top(|ui| {
                // 侧栏
                Frame::none()
                    .fill(c(PANEL))
                    .inner_margin(Margin::symmetric(12.0, 10.0))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(140.0);
                            for cat in &self.categories {
                                let selected = cat == &self.filter;
                                let btn = Button::new(cat.as_str())
                                    .fill(if selected { c(CARD) } else { c(PANEL) })
                                    .frame(false)
                                    .rounding(Rounding::same(8.0))
                                    .min_size(Vec2::new(126.0, 30.0));
                                if ui.add(btn).clicked() {
                                    self.filter = cat.clone();
                                }
                                ui.add_space(3.0);
                            }
                        });
                    });

                ui.add_space(10.0);

                // 卡片滚动区
                let apps = self.apps.clone();
                let filter = self.filter.clone();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.add_space(4.0);
                            let list: Vec<&AppEntry> = apps
                                .iter()
                                .filter(|a| filter == "全部软件" || a.category == filter)
                                .collect();
                            for app in list {
                                let (pct, stage, busy) = self
                                    .status
                                    .get(&app.id)
                                    .cloned()
                                    .unwrap_or((0, "idle".into(), false));
                                let sel_idx = *self.selections.get(&app.id).unwrap_or(&0);
                                let accent = c(app_color(&app.color));

                                Frame::none()
                                    .fill(c(CARD))
                                    .stroke(Stroke::new(1.0, c(BORDER)))
                                    .rounding(Rounding::same(12.0))
                                    .inner_margin(Margin::same(14.0))
                                    .show(ui, |ui| {
                                        ui.vertical(|ui| {
                                            // 图标 + 名称
                                            ui.horizontal(|ui| {
                                                let col = app_color(&app.color);
                                                Frame::none()
                                                    .fill(Color32::from_rgba_unmultiplied(
                                                        ((col >> 16) & 0xff) as u8,
                                                        ((col >> 8) & 0xff) as u8,
                                                        (col & 0xff) as u8,
                                                        40,
                                                    ))
                                                    .rounding(Rounding::same(10.0))
                                                    .inner_margin(Margin::symmetric(8.0, 9.0))
                                                    .show(ui, |ui| {
                                                        ui.add(
                                                            egui::Label::new(
                                                                egui::RichText::new(&app.icon)
                                                                    .color(accent)
                                                                    .strong(),
                                                            ),
                                                        );
                                                    });
                                                ui.add_space(8.0);
                                                ui.vertical(|ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(&app.name).size(14.0).strong(),
                                                        ),
                                                    );
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(&app.description)
                                                                .size(11.0)
                                                                .color(c(MUTED)),
                                                        ),
                                                    );
                                                });
                                            });
                                            ui.add_space(8.0);

                                            // 版本下拉
                                            let selected_label = app
                                                .version
                                                .get(sel_idx)
                                                .map(|v| v.label.clone())
                                                .unwrap_or_default();
                                            let mut new_idx = sel_idx;
                                            egui::ComboBox::from_id_salt(format!("ver-{}", app.id))
                                                .selected_text(selected_label)
                                                .show_ui(ui, |ui| {
                                                    for (i, v) in app.version.iter().enumerate() {
                                                        ui.selectable_value(&mut new_idx, i, &v.label);
                                                    }
                                                });
                                            if new_idx != sel_idx {
                                                self.selections.insert(app.id.clone(), new_idx);
                                            }
                                            ui.add_space(6.0);

                                            // 进度条
                                            if busy || stage == "done" {
                                                let frac = (pct as f32) / 100.0;
                                                ui.add(
                                                    ProgressBar::new(frac)
                                                        .fill(c(ACCENT))
                                                        .desired_height(5.0),
                                                );
                                                ui.add_space(6.0);
                                            }

                                            // 状态 + 按钮
                                            ui.horizontal(|ui| {
                                                let status_text = if stage == "idle" {
                                                    "未安装".to_string()
                                                } else if stage == "connecting" {
                                                    "连接中…".to_string()
                                                } else if stage == "downloading" {
                                                    format!("下载 {}%", pct)
                                                } else if stage == "installing" {
                                                    "安装中…".to_string()
                                                } else if stage == "done" {
                                                    "已安装".to_string()
                                                } else if stage.starts_with("ERROR") {
                                                    "失败".to_string()
                                                } else {
                                                    stage.clone()
                                                };
                                                let color = if stage == "done" {
                                                    c(GREEN)
                                                } else if stage.starts_with("ERROR") {
                                                    c(RED)
                                                } else {
                                                    c(MUTED)
                                                };
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(status_text).size(11.0).color(color),
                                                    ),
                                                );
                                                let gap = (ui.available_width() - 96.0).max(4.0);
                                                ui.add_space(gap);
                                                let btn = Button::new(if stage == "done" {
                                                    "重新安装"
                                                } else {
                                                    "一键安装"
                                                })
                                                .fill(c(ACCENT))
                                                .rounding(Rounding::same(8.0))
                                                .min_size(Vec2::new(88.0, 26.0));
                                                if ui.add_enabled(!busy, btn).clicked() {
                                                    self.start_install(app, sel_idx);
                                                }
                                            });

                                            // 备注
                                            let notes = app
                                                .version
                                                .get(sel_idx)
                                                .map(|v| v.notes.clone())
                                                .unwrap_or_default();
                                            if !notes.is_empty() {
                                                ui.add_space(6.0);
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(&notes).size(10.0).color(c(MUTED)),
                                                    )
                                                    .wrap(),
                                                );
                                            }
                                        });
                                    });
                                ui.add_space(12.0);
                            }
                        });
                    });
            });


            // ---- 底部 ----
            ui.add_space(6.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new("● 就绪")
                            .size(11.0)
                            .color(c(GREEN)),
                    ),
                );
                ui.add_space(ui.available_width() - 320.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&self.footer).size(11.0).color(c(MUTED)),
                    ),
                );
            });
        });

        // 有下载/安装任务时保持刷新
        if self.status.values().any(|(_, _, busy)| *busy) {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([980.0, 720.0])
            .with_min_inner_size([760.0, 560.0])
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
