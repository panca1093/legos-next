use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use crate::node::Config;

fn args(config: &Config) -> Vec<String> {
    let mut args = vec![
        "serve".into(),
        "--data".into(),
        config.data.display().to_string(),
    ];
    if config.bind != "loopback" {
        args.extend(["--bind".into(), config.bind.clone()]);
    }
    if let Some(addr) = &config.addr {
        args.extend(["--addr".into(), addr.clone()]);
    }
    if let Some(web) = &config.web_dir {
        args.extend(["--web".into(), web.display().to_string()]);
    }
    args
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn plist(exe: &Path, config: &Config) -> String {
    let argv: String = std::iter::once(exe.display().to_string())
        .chain(args(config))
        .map(|a| format!("    <string>{}</string>\n", xml(&a)))
        .collect();
    let log = xml(&config.data.join("daemon.log").display().to_string());
    // launchd gives only the system folders, where neither git tools nor engines of the user are.
    let path = xml(&std::env::var("PATH").unwrap_or_default());
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>dev.legos.studio</string>\n  <key>ProgramArguments</key>\n  <array>\n{argv}  </array>\n  <key>EnvironmentVariables</key>\n  <dict>\n    <key>PATH</key>\n    <string>{path}</string>\n  </dict>\n  <key>AssociatedBundleIdentifiers</key>\n  <string>com.legos.studio</string>\n  <key>RunAtLoad</key>\n  <true/>\n  <key>KeepAlive</key>\n  <dict>\n    <key>SuccessfulExit</key>\n    <false/>\n  </dict>\n  <key>StandardOutPath</key>\n  <string>{log}</string>\n  <key>StandardErrorPath</key>\n  <string>{log}</string>\n</dict>\n</plist>\n"
    )
}

fn systemd_escape(text: &str) -> String {
    text.replace('%', "%%").replace('$', "$$")
}

pub fn unit(exe: &Path, config: &Config) -> Result<String> {
    let log = config.data.join("daemon.log").display().to_string();
    if std::iter::once(exe.display().to_string())
        .chain(args(config))
        .chain([log.clone()])
        .any(|a| a.contains(['\n', '\r', '\0']))
    {
        bail!("service paths and arguments must not contain newlines or NUL");
    }
    let quote = |a: String| {
        format!(
            "\"{}\"",
            systemd_escape(&a)
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
        )
    };
    let exec: Vec<String> = std::iter::once(exe.display().to_string())
        .chain(args(config))
        .map(quote)
        .collect();
    Ok(format!(
        "[Unit]\nDescription=Legos Studio daemon\nAfter=network-online.target\n\n[Service]\nExecStart={}\nRestart=always\nStandardOutput=append:{log}\nStandardError=append:{log}\n\n[Install]\nWantedBy=default.target\n",
        exec.join(" "),
        log = systemd_escape(&log)
    ))
}

pub fn install(config: &Config, exe: &Path, home: &Path, macos: bool, force: bool) -> Result<()> {
    let (path, body, load): (PathBuf, String, String) = if macos {
        let path = home.join("Library/LaunchAgents/dev.legos.studio.plist");
        let load = format!("launchctl bootstrap gui/$(id -u) {}", path.display());
        (path, plist(exe, config), load)
    } else {
        let path = home.join(".config/systemd/user/studio.service");
        (
            path,
            unit(exe, config)?,
            "systemctl --user daemon-reload && systemctl --user enable --now studio".into(),
        )
    };
    match std::fs::read_to_string(&path) {
        Ok(existing) if existing == body => {}
        Ok(_) if !force => bail!(
            "{} exists and differs from the unit to write; review it and rerun with --force to replace",
            path.display()
        ),
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err.into()),
        _ => {
            std::fs::create_dir_all(path.parent().expect("unit path has a parent"))?;
            std::fs::write(&path, body)?;
        }
    }
    println!("service unit: {}\nload it with: {load}", path.display());
    Ok(())
}
