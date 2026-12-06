use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use tauri::{Emitter, Manager, State};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AppVersion {
    pub label: String,
    pub version: String,
    pub latest: bool,
    pub url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub install_args: Vec<String>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub category: String,
    pub icon: String,
    pub color: String,
    #[serde(default)]
    pub description: String,
    pub version: Vec<AppVersion>,
}

#[derive(Debug, serde::Deserialize)]
struct Manifest {
    app: Vec<AppEntry>,
}

struct AppState {
    manifest: Mutex<Vec<AppEntry>>,
    vault_dir: PathBuf,
}

fn vault_path() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".cratedock").join("vault")
}

fn load_manifest() -> Vec<AppEntry> {
    let candidates = [
        PathBuf::from("manifest/apps.toml"),
        std::env::current_dir()
            .unwrap_or_default()
            .join("manifest/apps.toml"),
    ];
    for p in candidates.iter() {
        if let Ok(text) = fs::read_to_string(p) {
            if let Ok(m) = toml::from_str::<Manifest>(&text) {
                return m.app;
            }
        }
    }
    Vec::new()
}

#[tauri::command]
fn list_apps(state: State<'_, AppState>) -> Vec<AppEntry> {
    state.manifest.lock().unwrap().clone()
}

#[tauri::command]
fn vault_dir(state: State<'_, AppState>) -> String {
    state.vault_dir.to_string_lossy().to_string()
}

#[tauri::command]
async fn download_and_install(
    app_id: String,
    version_label: String,
    window: tauri::Window,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let apps = state.manifest.lock().unwrap().clone();
    let app = apps
        .iter()
        .find(|a| a.id == app_id)
        .ok_or_else(|| format!("未找到软件: {}", app_id))?;
    let ver = app
        .version
        .iter()
        .find(|v| v.label == version_label)
        .ok_or_else(|| format!("未找到版本: {}", version_label))?;

    fs::create_dir_all(&state.vault_dir).map_err(|e| e.to_string())?;
    let file_name = ver
        .url
        .rsplit('/')
        .next()
        .unwrap_or("installer.exe")
        .to_string();
    let dest = state.vault_dir.join(&file_name);

    let _ = window.emit("progress", serde_json::json!({"app": &app_id, "pct": 0, "stage": "connecting"}));

    let client = reqwest::Client::builder()
        .user_agent("CrateDock/0.1")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(&ver.url)
        .send()
        .await
        .map_err(|e| format!("下载失败: {}", e))?;
    let resp = resp
        .error_for_status()
        .map_err(|e| format!("服务器返回错误: {}", e))?;
    let total = resp.content_length().unwrap_or(0);

    let mut file = fs::File::create(&dest).map_err(|e| e.to_string())?;
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;
    use futures_util::StreamExt;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        file.write_all(&chunk).map_err(|e| e.to_string())?;
        downloaded += chunk.len() as u64;
        let pct = if total > 0 {
            ((downloaded as f64 / total as f64) * 100.0).round() as u64
        } else {
            0
        };
        let _ = window.emit(
            "progress",
            serde_json::json!({"app": &app_id, "pct": pct, "stage": "downloading"}),
        );
    }
    drop(file);

    if !ver.sha256.is_empty() {
        let bytes = fs::read(&dest).map_err(|e| e.to_string())?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        let digest = hex::encode(hasher.finalize());
        if digest != ver.sha256.to_lowercase() {
            let _ = fs::remove_file(&dest);
            return Err(format!("SHA-256 校验失败: 期望 {}, 得到 {}", ver.sha256, digest));
        }
    }

    let _ = window.emit(
        "progress",
        serde_json::json!({"app": &app_id, "pct": 100, "stage": "installing"}),
    );

    let mut cmd = Command::new(&dest);
    for arg in &ver.install_args {
        cmd.arg(arg);
    }
    let status = cmd
        .status()
        .map_err(|e| format!("启动安装程序失败: {}", e))?;
    if !status.success() {
        return Err(format!("安装程序退出码: {:?}", status.code()));
    }

    Ok(format!("{} {} 安装完成", app.name, ver.version))
}

fn main() {
    tauri::Builder::default()
        .manage(AppState {
            manifest: Mutex::new(load_manifest()),
            vault_dir: vault_path(),
        })
        .invoke_handler(tauri::generate_handler![list_apps, vault_dir, download_and_install])
        .run(tauri::generate_context!())
        .expect("error while running CrateDock");
}
