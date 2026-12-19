use std::process::Command;

pub fn apply(enabled: bool) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法定位可执行文件: {}", e))?;
    let exe_str = exe.to_string_lossy().to_string();
    #[cfg(target_os = "windows")]
    {
        if enabled {
            let cmdline = format!("\"{}\" run", exe_str);
            let status = Command::new("reg")
                .args([
                    "add",
                    "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                    "/v",
                    "AgentLink",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &cmdline,
                    "/f",
                ])
                .status()
                .map_err(|e| format!("注册表写入失败: {}", e))?;
            if status.success() {
                Ok("已注册开机自启（当前用户注册表 Run 项 AgentLink），后台保活由守护进程自动重连实现".to_string())
            } else {
                Err("注册表写入失败".to_string())
            }
        } else {
            let _ = Command::new("reg")
                .args([
                    "delete",
                    "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run",
                    "/v",
                    "AgentLink",
                    "/f",
                ])
                .status();
            Ok("已取消 Windows 开机自启".to_string())
        }
    }
    #[cfg(target_os = "linux")]
    {
        let home = dirs::home_dir().ok_or_else(|| "无法获取 home 目录".to_string())?;
        let unit_dir = home.join(".config/systemd/user");
        let unit_path = unit_dir.join("agentlink.service");
        if enabled {
            std::fs::create_dir_all(&unit_dir).map_err(|e| e.to_string())?;
            let unit = format!(
                "[Unit]\nDescription=AgentLink Daemon\nAfter=network-online.target\n\n[Service]\nExecStart={} run\nRestart=always\nRestartSec=3\n\n[Install]\nWantedBy=default.target\n",
                exe_str
            );
            std::fs::write(&unit_path, unit).map_err(|e| e.to_string())?;
            let st = Command::new("systemctl")
                .args(["--user", "daemon-reload"])
                .status();
            let st2 = Command::new("systemctl")
                .args(["--user", "enable", "--now", "agentlink.service"])
                .status();
            match (st, st2) {
                (Ok(a), Ok(b)) if a.success() && b.success() => {
                    Ok("已注册并启用 systemd 用户服务 agentlink.service（Restart=always）".to_string())
                }
                _ => Ok(format!("已写入 {}，但 systemctl --user 不可用；请手动执行 systemctl --user enable --now agentlink 或将其加入 cron/supervisord", unit_path.display())),
            }
        } else {
            let _ = Command::new("systemctl").args(["--user", "disable", "--now", "agentlink.service"]).status();
            let _ = std::fs::remove_file(&unit_path);
            Ok("已取消 Linux systemd 用户服务自启".to_string())
        }
    }
    #[cfg(target_os = "macos")]
    {
        let home = dirs::home_dir().ok_or_else(|| "无法获取 home 目录".to_string())?;
        let dir = home.join("Library/LaunchAgents");
        let path = dir.join("com.agentlink.daemon.plist");
        if enabled {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n<key>Label</key><string>com.agentlink.daemon</string>\n<key>ProgramArguments</key><array><string>{}</string><string>run</string></array>\n<key>RunAtLoad</key><true/>\n<key>KeepAlive</key><true/>\n<key>StandardOutPath</key><string>{}/Library/Logs/agentlink.out.log</string>\n<key>StandardErrorPath</key><string>{}/Library/Logs/agentlink.err.log</string>\n</dict></plist>\n",
                exe_str, home.display(), home.display()
            );
            std::fs::write(&path, plist).map_err(|e| e.to_string())?;
            let _ = Command::new("launchctl").args(["unload", path.to_string_lossy().as_ref()]).status();
            let _ = Command::new("launchctl").args(["load", "-w", path.to_string_lossy().as_ref()]).status();
            Ok("已注册 macOS LaunchAgent（KeepAlive=true / RunAtLoad=true）".to_string())
        } else {
            let _ = Command::new("launchctl").args(["unload", "-w", path.to_string_lossy().as_ref()]).status();
            let _ = std::fs::remove_file(&path);
            Ok("已取消 macOS LaunchAgent 自启".to_string())
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let _ = (enabled, exe_str);
        Err("当前平台暂不支持自动注册开机自启".to_string())
    }
}
