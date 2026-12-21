mod autostart;
mod commands;
mod config;
mod crypto;
mod ctx;
mod daemon;
mod logs;
mod mcp;
mod panel;
mod network;
mod proc;
mod targets;
mod update;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "agentlink",
    version,
    about = "AgentLink CLI — 面向 AI Agent 的端到端加密远程控制客户端（Host / Agent / Relay / 本地管理面板）"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// 交互式可视化安装向导：绑定 Device Key、配置开机自启与中继贡献
    Setup {
        #[arg(long)]
        server: Option<String>,
        #[arg(long)]
        key: Option<String>,
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        relay: Option<bool>,
        #[arg(long)]
        limit: Option<String>,
    },
    /// 启动后台守护进程
    Start,
    /// 停止后台守护进程
    Stop,
    /// 重启后台守护进程
    Restart,
    /// 查看设备绑定、在线状态、链路与中继（可用 --target 查看同账号目标设备）
    Status {
        /// 同账号目标设备：设备名称、主机名、备注或 key_id
        #[arg(long)]
        target: Option<String>,
    },
    /// 列出同账号下允许当前设备操作的机器
    Devices {
        #[arg(long)]
        json: bool,
    },
    /// 前台运行守护进程（内部使用）
    #[command(hide = true)]
    Run,
    #[command(hide = true)]
    RestartWaiter { pid: u32 },
    /// 查看本地滚动日志（默认 system，可用 --type shell|acl|relay|system）
    Logs {
        #[arg(short, long)]
        follow: bool,
        #[arg(short = 'n', long, default_value_t = 100)]
        lines: usize,
        #[arg(long = "type")]
        log_type: Option<String>,
    },
    /// 中继贡献管理：status / limit <rate> / enable / disable / name <node_name>
    Relay {
        #[command(subcommand)]
        sub: Option<RelayCmd>,
    },
    /// 网络直连与公网入口配置：status / mode / test / public-endpoint
    Net {
        #[command(subcommand)]
        sub: Option<NetCmd>,
    },
    /// 已部署客户端时发起受 ACL 保护的远程命令调用（自动 Ed25519 签名）
    Exec {
        /// 目标设备：完整 Device Key、同账号设备名称 / 主机名 / 备注 / key_id；仅一台在线允许设备时可省略
        #[arg(long)]
        target: Option<String>,
        #[arg(long)]
        cmd: String,
        #[arg(long)]
        cwd: Option<String>,
        #[arg(long)]
        timeout: Option<i64>,
    },
    /// 启动并打开内置本地管理面板（默认 http://127.0.0.1:19800）
    Panel {
        #[arg(long)]
        open: bool,
        #[arg(long)]
        port: Option<u16>,
    },
    /// 启动本机 MCP（stdio）服务，向 AI 客户端提供远程执行工具
    Mcp {
        /// 可选默认目标：Device Key、同账号设备名称 / 主机名 / 备注 / key_id（也可用环境变量 AGENTLINK_TARGET）
        #[arg(long)]
        target: Option<String>,
        /// 覆盖控制面地址（默认使用本机配置）
        #[arg(long)]
        server: Option<String>,
    },
    /// 检查、下载并自动安装新版本（支持 --check 仅检查、--auto on|off 设置后台自动更新）
    Update {
        /// 仅检查是否有新版本，不下载安装
        #[arg(long)]
        check: bool,
        /// 开启或关闭后台自动更新：on / off
        #[arg(long, value_name = "on|off")]
        auto: Option<String>,
    },
    /// 内部使用：替换程序文件并清理旧版本
    #[command(hide = true, name = "__apply-update")]
    ApplyUpdate {
        #[arg(long)]
        job: String,
    },
    /// 内部使用：等待旧守护进程退出后启动新版本
    #[command(hide = true, name = "__apply-waiter")]
    ApplyWaiter {
        #[arg(long)]
        target: String,
        #[arg(long)]
        status: String,
        #[arg(long)]
        parent_pid: u32,
        #[arg(long)]
        version: String,
    },
}

#[derive(Subcommand)]
enum RelayCmd {
    Status,
    Limit { rate: String },
    Enable,
    Disable,
    Name { name: String },
}

#[derive(Subcommand)]
enum NetCmd {
    Status,
    Mode {
        mode: String,
        #[arg(long)]
        proxy: Option<String>,
        #[arg(long)]
        bind: Option<String>,
    },
    Test,
    PublicEndpoint {
        #[command(subcommand)]
        sub: PublicEndpointCmd,
    },
}

#[derive(Subcommand)]
enum PublicEndpointCmd {
    Set {
        #[arg(long)]
        host: String,
        #[arg(long)]
        external_port: u16,
        #[arg(long)]
        local_port: Option<u16>,
        #[arg(long)]
        proto: Option<String>,
    },
    Clear,
    Verify,
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let result: Result<(), String> = match cli.command {
        Commands::Setup { server, key, yes, relay, limit } => {
            commands::cmd_setup(commands::SetupOpts { server, key, yes, relay, limit }).await
        }
        Commands::Start => commands::cmd_start(),
        Commands::Stop => commands::cmd_stop(),
        Commands::Restart => {
            if let Err(e) = commands::cmd_stop() {
                eprintln!("错误: {}", e);
                std::process::exit(1);
            }
            std::thread::sleep(std::time::Duration::from_millis(600));
            commands::cmd_start()
        }
        Commands::Status { target } => commands::cmd_status(target).await,
        Commands::Devices { json } => commands::cmd_devices(json).await,
        Commands::Run => commands::cmd_run().await,
        Commands::RestartWaiter { pid } => {
            commands::restart_after_exit(pid);
            Ok(())
        }
        Commands::Logs { follow, lines, log_type } => {
            commands::cmd_logs(follow, lines, log_type);
            Ok(())
        }
        Commands::Relay { sub } => match sub.unwrap_or(RelayCmd::Status) {
            RelayCmd::Status => commands::cmd_relay_status().await,
            RelayCmd::Limit { rate } => commands::cmd_relay_limit(&rate),
            RelayCmd::Enable => commands::cmd_relay_toggle(true).await,
            RelayCmd::Disable => commands::cmd_relay_toggle(false).await,
            RelayCmd::Name { name } => commands::cmd_relay_name(&name),
        },
        Commands::Net { sub } => match sub.unwrap_or(NetCmd::Status) {
            NetCmd::Status => {
                commands::cmd_net_status();
                Ok(())
            }
            NetCmd::Mode { mode, proxy, bind } => commands::cmd_net_mode(&mode, proxy, bind),
            NetCmd::Test => commands::cmd_net_test().await,
            NetCmd::PublicEndpoint { sub } => match sub {
                PublicEndpointCmd::Set { host, external_port, local_port, proto } => {
                    commands::cmd_public_endpoint("set", Some(host), Some(external_port), local_port, proto).await
                }
                PublicEndpointCmd::Clear => commands::cmd_public_endpoint("clear", None, None, None, None).await,
                PublicEndpointCmd::Verify => commands::cmd_public_endpoint("verify", None, None, None, None).await,
            },
        },
        Commands::Exec { target, cmd, cwd, timeout } => commands::cmd_exec(target, cmd, cwd, timeout).await,
        Commands::Panel { open, port } => commands::cmd_panel(open, port),
        Commands::Mcp { target, server } => mcp::run(target, server).await,
        Commands::Update { check, auto } => commands::cmd_update(commands::UpdateOpts { check, auto }).await,
        Commands::ApplyUpdate { job } => update::run_apply_helper(std::path::Path::new(&job)),
        Commands::ApplyWaiter { target, status, parent_pid, version } => {
            update::run_apply_waiter(
                std::path::PathBuf::from(target),
                std::path::PathBuf::from(status),
                parent_pid,
                version,
            );
            Ok(())
        }
    };
    if let Err(e) = result {
        eprintln!("错误: {}", e);
        std::process::exit(1);
    }
}
