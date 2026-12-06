use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Deserialize)]
struct Manifest {
    app: Vec<AppEntry>,
}

#[derive(Clone, Serialize)]
struct Progress {
    app: String,
    pct: u64,
    stage: String,
}

type ProgressMap = Arc<Mutex<std::collections::HashMap<String, Progress>>>;

fn vault_path() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".cratedock").join("vault")
}

fn load_manifest(base: &Path) -> Vec<AppEntry> {
    let p = base.join("manifest").join("apps.toml");
    if let Ok(text) = fs::read_to_string(&p) {
        if let Ok(m) = toml::from_str::<Manifest>(&text) {
            return m.app;
        }
    }
    vec![]
}

fn do_install(
    apps: Vec<AppEntry>,
    app_id: String,
    version_label: String,
    vault: PathBuf,
    progress: ProgressMap,
) -> Result<String, String> {
    let app = apps
        .iter()
        .find(|a| a.id == app_id)
        .ok_or_else(|| format!("未找到软件: {}", app_id))?;
    let ver = app
        .version
        .iter()
        .find(|v| v.label == version_label)
        .ok_or_else(|| format!("未找到版本: {}", version_label))?;

    let set = |pct: u64, stage: &str| {
        progress.lock().unwrap().insert(
            app_id.clone(),
            Progress {
                app: app_id.clone(),
                pct,
                stage: stage.into(),
            },
        );
    };
    set(0, "connecting");

    fs::create_dir_all(&vault).map_err(|e| e.to_string())?;
    let file_name = ver.url.rsplit('/').next().unwrap_or("installer.exe");
    let dest = vault.join(file_name);

    let client = reqwest::blocking::Client::builder()
        .user_agent("CrateDock/0.2")
        .build()
        .map_err(|e| e.to_string())?;
    let mut resp = client
        .get(&ver.url)
        .send()
        .map_err(|e| format!("下载失败: {}", e))?
        .error_for_status()
        .map_err(|e| format!("服务器错误: {}", e))?;

    let total = resp.content_length().unwrap_or(0);
    let mut file = fs::File::create(&dest).map_err(|e| e.to_string())?;
    let mut buf = [0u8; 65536];
    let mut downloaded: u64 = 0;
    loop {
        let n = resp.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        downloaded += n as u64;
        let pct = if total > 0 {
            ((downloaded as f64 / total as f64) * 100.0) as u64
        } else {
            0
        };
        set(pct, "downloading");
    }
    drop(file);

    if !ver.sha256.is_empty() {
        let bytes = fs::read(&dest).map_err(|e| e.to_string())?;
        let mut h = Sha256::new();
        h.update(&bytes);
        let digest = hex::encode(h.finalize());
        if digest != ver.sha256.to_lowercase() {
            let _ = fs::remove_file(&dest);
            return Err(format!("SHA-256 校验失败: 期望 {}, 得到 {}", ver.sha256, digest));
        }
    }

    set(100, "installing");
    let mut cmd = std::process::Command::new(&dest);
    for arg in &ver.install_args {
        cmd.arg(arg);
    }
    let status = cmd.status().map_err(|e| format!("启动安装失败: {}", e))?;
    if !status.success() {
        return Err(format!("安装程序退出码: {:?}", status.code()));
    }
    set(100, "done");
    Ok(format!("{} {} 安装完成", app.name, ver.version))
}

fn http_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        status,
        content_type,
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn handle_client(
    mut stream: TcpStream,
    base: PathBuf,
    apps: Vec<AppEntry>,
    vault: PathBuf,
    progress: ProgressMap,
    install_tx: Sender<(String, String)>,
) {
    let mut buf = [0u8; 8192];
    let n = match stream.read(&mut buf) {
        Ok(n) => n,
        Err(_) => return,
    };
    let req = String::from_utf8_lossy(&buf[..n]).to_string();
    let first = req.lines().next().unwrap_or("");
    let parts: Vec<&str> = first.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0];
    let path = parts[1].split('?').next().unwrap_or(parts[1]);

    match (method, path) {
        ("GET", "/api/apps") => {
            let json = serde_json::to_string(&apps).unwrap_or_default();
            http_response(&mut stream, "200 OK", "application/json; charset=utf-8", json.as_bytes());
        }
        ("GET", "/api/vault") => {
            let json = serde_json::to_string(&vault.to_string_lossy()).unwrap_or_default();
            http_response(&mut stream, "200 OK", "application/json; charset=utf-8", json.as_bytes());
        }
        ("GET", "/api/progress") => {
            let map = progress.lock().unwrap();
            let json = serde_json::to_string(&*map).unwrap_or_default();
            http_response(&mut stream, "200 OK", "application/json; charset=utf-8", json.as_bytes());
        }
        ("POST", "/api/install") => {
            // body: {"appId":"...","versionLabel":"..."}
            let body_start = req.find("\r\n\r\n").map(|i| i + 4).unwrap_or(0);
            let body = &req[body_start..];
            let body = body.trim_end_matches('\0').trim();
            #[derive(Deserialize)]
            struct Req { appId: String, versionLabel: String }
            match serde_json::from_str::<Req>(body) {
                Ok(r) => {
                    let _ = install_tx.send((r.appId, r.versionLabel));
                    http_response(&mut stream, "200 OK", "application/json", b"{\"ok\":true}");
                }
                Err(e) => {
                    let msg = format!("{{\"error\":\"{}\"}}", e);
                    http_response(&mut stream, "400 Bad Request", "application/json", msg.as_bytes());
                }
            }
        }
        ("GET", _) => {
            // 静态文件：path 去掉开头 /
            let rel = path.trim_start_matches('/');
            let rel = if rel.is_empty() { "index.html" } else { rel };
            let file = base.join("ui").join(rel);
            if file.exists() {
                match fs::read(&file) {
                    Ok(data) => {
                        let ct = if file.extension().and_then(|e| e.to_str()) == Some("html") {
                            "text/html; charset=utf-8"
                        } else {
                            "application/octet-stream"
                        };
                        http_response(&mut stream, "200 OK", ct, &data);
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        http_response(&mut stream, "500 Internal Server Error", "text/plain", msg.as_bytes());
                    }
                }
            } else {
                http_response(&mut stream, "404 Not Found", "text/plain", b"404 Not Found");
            }
        }
        _ => {
            http_response(&mut stream, "405 Method Not Allowed", "text/plain", b"405");
        }
    }
}

fn main() {
    let base = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let apps = load_manifest(&base);
    let vault = vault_path();
    let progress: ProgressMap = Arc::new(Mutex::new(std::collections::HashMap::new()));
    let (install_tx, install_rx): (Sender<(String, String)>, Receiver<(String, String)>) = channel();

    // 安装任务线程
    let apps_install = apps.clone();
    let vault_install = vault.clone();
    let progress_install = progress.clone();
    thread::spawn(move || {
        while let Ok((app_id, version_label)) = install_rx.recv() {
            let apps = apps_install.clone();
            let vault = vault_install.clone();
            let progress = progress_install.clone();
            thread::spawn(move || {
                if let Err(e) = do_install(apps, app_id.clone(), version_label, vault, progress.clone()) {
                    progress.lock().unwrap().insert(
                        app_id.clone(),
                        Progress { app: app_id, pct: 0, stage: format!("ERROR:{}", e) },
                    );
                }
            });
        }
    });

    let listener = TcpListener::bind("127.0.0.1:47821").expect("端口 47821 被占用");
    println!("CrateDock 服务已启动: http://127.0.0.1:47821");

    // 打开浏览器
    let url = "http://127.0.0.1:47821/";
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("cmd")
            .args(&["/C", "start", "", url])
            .spawn();
    }

    for stream in listener.incoming() {
        if let Ok(stream) = stream {
            let base = base.clone();
            let apps = apps.clone();
            let vault = vault.clone();
            let progress = progress.clone();
            let tx = install_tx.clone();
            thread::spawn(move || {
                handle_client(stream, base, apps, vault, progress, tx);
            });
        }
    }
}
