# CrateDock（工具坞）

Rust 编写的 Windows 软件一键下载安装工具，支持在线下载、离线包管理、静默安装。

- GitHub: https://github.com/junqi-88/cratedock
- 版本: 0.9.0（宝塔面板风格 · 无 CMD 控制台窗口）

## 快速开始（原生桌面版，推荐）

进入 `dist3/` 目录，双击 **`cratedock-gui.exe`** —— 这是真正的 Windows 桌面程序，
不依赖浏览器、不需要 WebView2。v0.4 起编译为 Windows GUI 子系统，
双击运行不会再弹出 CMD 黑色命令窗口。

> 为什么改成原生版：早期 Tauri 桌面版在当前环境因 WebView2 初始化卡死而白屏，
> 浏览器模式（dist2）虽能用但要走浏览器。v0.3 用 Rust + eframe/egui 重写，
> 界面由原生窗口直接绘制，彻底绕开 WebView2，是真正开箱即用的 exe。

注意：`manifest/` 文件夹必须与 exe 放在同一目录。

## 功能

- 5 款软件一键下载安装：VMware Workstation（17.6.4 / 26H1 可选）、Xshell 8 免费版、WinSCP 6.7.1（含 SourceForge 镜像）、Navicat Premium Lite 18/17、Notepad++ 8.3.3
- 宝塔面板风格：左侧深色菜单栏 + 右侧浅色内容区 + 宝塔绿主色 + 白色圆角卡片
- 白色顶栏（v0.9 徽标 + 放大镜搜索框，Ctrl+F 聚焦）+ 数据概览（软件总数 / 本地已缓存 / 安装完成）
- 双列卡片界面，分类侧栏带彩色图标、右对齐数量角标与「快捷入口」分组
- 卡片顶部彩色标识线、本地已缓存徽标、悬停描边、版本数与 SHA-256 配置状态、
  安装完成绿色高亮、版本标签与下拉同行、独立底部状态栏；搜索无结果时显示空状态插图
- 右侧「快速上手」信息卡与 SHA-256 安全提示；侧栏和 info 卡均可一键打开离线仓库文件夹
- 顶部关键词搜索（名称 / 描述 / 分类）
- 左侧分类筛选（虚拟机 / 终端 / 文件传输 / 数据库 / 编辑器）
- 版本下拉选择
- 下载进度实时显示、SHA-256 校验（Notepad++ 8.3.3 有校验值）
- 静默安装（自动调用安装程序参数）
- 离线包仓库：`~/.cratedock/vault/`
- 在线 / 离线模式切换
- 自动加载系统中文字体（微软雅黑 / 黑体）

## 软件清单

编辑 `manifest/apps.toml` 可增删软件、改版本和下载链接。

## 源码结构

- `gui/` — **主力**：原生桌面版（eframe/egui + 下载引擎 + 校验 + 静默安装）
- `server/` + `ui/` — 浏览器模式（备选，本地 HTTP 服务 + fetch 前端）
- `src-tauri/` — Tauri 桌面版（备选，当前环境 WebView2 白屏）
- `manifest/apps.toml` — 软件清单
- `dist3/` — 原生桌面版交付目录（开箱即用）

## 从源码编译

需要 Rust + MinGW-w64（Windows GNU 工具链）：

```bash
# Git Bash 下先准备 GNU 工具链（按本机实际路径调整）
export PATH="/c/Users/Administrator/WorkBuddy/2026-12-06-20-50-16/mingw64/bin:/c/Users/Administrator/.cargo/bin:$PATH"
export RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu
cd gui && cargo build --release
# 产物: gui/target/release/cratedock-gui.exe（约 20MB，Windows GUI 子系统）
```

编译环境备忘：本机用 `stable-x86_64-pc-windows-gnu` 工具链 + winlibs MinGW-w64，
Cargo 镜像 rsproxy.cn。egui 依赖系统 OpenGL（MinGW 自带），无需 WebView2 运行时。
