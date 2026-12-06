use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "cratedock", version, about = "CrateDock（工具坞）- Windows 软件离线/在线一键下载安装工具")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// 列出可用软件
    List,
    /// 下载软件安装包（在线）
    Fetch { name: String },
    /// 从离线仓库安装
    Install { name: String },
    /// 管理离线仓库
    Vault,
}

fn main() -> Result<()> {
    tracing_subscriber::fmt::init();
    let cli = Cli::parse();

    match cli.command {
        Some(Commands::List) => {
            println!("可用软件：VMware Workstation、Xshell、WinSCP、Navicat（示例清单见 apps/）");
        }
        Some(Commands::Fetch { name }) => {
            println!("在线下载 {}（待实现：从 manifest 解析下载地址并校验 SHA-256）", name);
        }
        Some(Commands::Install { name }) => {
            println!("离线安装 {}（待实现：调用静默安装参数）", name);
        }
        Some(Commands::Vault) => {
            println!("离线仓库：~/.cratedock/vault/");
        }
        None => {
            println!("CrateDock - 运行 `cratedock --help` 查看用法");
        }
    }
    Ok(())
}
