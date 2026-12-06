# CrateDock（工具坞）

Rust 编写的 Windows 软件一键下载安装工具，支持在线下载、离线包管理、静默安装。

- GitHub: https://github.com/junqi-88/cratedock
- 版本: 0.2.0

## 快速开始（推荐：浏览器模式）

进入 `dist2/` 目录，双击 **`启动 CrateDock.bat`**，浏览器会自动打开界面。

> 为什么用浏览器模式：Tauri 桌面版在当前环境因 WebView2 初始化卡住会白屏，
> 因此改用「本地 HTTP 服务 + 系统浏览器」架构，界面由 Edge/Chrome 渲染，
> 功能完全一致且更稳定。Tauri 代码保留在 `src-tauri/` 作为备选方案。

手动启动：

```bash
cd dist2
cratedock-server.exe
# 浏览器打开 http://127.0.0.1:47821/
```

停止服务：关闭运行 `cratedock-server.exe` 的窗口即可。

## 功能

- 5 款软件一键下载安装：VMware Workstation（17.6.4 / 26H1 可选）、Xshell 8 免费版、WinSCP 6.7.1、Navicat Premium Lite 18/17、Notepad++ 8.3.3
- 版本下拉选择
- 下载进度实时显示、SHA-256 校验
- 静默安装（自动调用安装程序参数）
- 离线包仓库：`~/.cratedock/vault/`
- 在线/离线模式切换（界面）

## 软件清单

编辑 `manifest/apps.toml` 可增删软件、改版本和下载链接。

## 源码结构

- `server/` — 浏览器模式的 Rust 后端（HTTP 服务 + 下载引擎 + 校验 + 静默安装），零额外 Web 框架依赖
- `ui/index.html` — 前端界面（fetch 调用后端 API）
- `src-tauri/` — Tauri 桌面版代码（备选，当前环境 WebView2 白屏）
- `manifest/apps.toml` — 软件清单
- `dist2/` — 浏览器模式交付目录（开箱即用）

## 从源码编译

需要 Rust + MinGW-w64（Windows GNU 工具链）：

```bash
# 编译浏览器模式后端
cd server && cargo build --release
# 产物: server/target/release/cratedock-server.exe
```

编译环境备忘：本机用 `stable-x86_64-pc-windows-gnu` 工具链 + winlibs MinGW-w64，
Cargo 镜像 rsproxy.cn。
