//! Handing a device over to another program. Only validated addresses reach a command line, and no
//! shell is ever involved.

use crate::error::{AppError, Result};
use std::{net::IpAddr, process::Command};

pub fn validate_web_url(url: &str) -> Result<reqwest::Url> {
    let u = reqwest::Url::parse(url.trim()).map_err(|_| AppError::validation("Enter a full address, such as http://192.168.1.10"))?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return Err(AppError::validation("Only http and https addresses can be opened"));
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err(AppError::validation("Remove the user name and password from the address"));
    }
    Ok(u)
}

/// `user@address`. The user name has been reduced to safe characters by settings.
fn destination(user: &str, ip: IpAddr) -> String {
    if user.is_empty() { ip.to_string() } else { format!("{user}@{ip}") }
}

pub fn ssh(user: &str, ip: IpAddr, port: u16) -> Result<()> {
    let dest = destination(user, ip);
    let port = port.to_string();
    let failed = |_| AppError::new(crate::error::ErrorKind::Unsupported, "No terminal application could be started for SSH");
    if cfg!(target_os = "macos") {
        let host = if ip.is_ipv6() { format!("[{ip}]") } else { ip.to_string() };
        let url = if user.is_empty() { format!("ssh://{host}:{port}") } else { format!("ssh://{user}@{host}:{port}") };
        return Command::new("/usr/bin/open").arg(url).spawn().map(drop).map_err(failed);
    }
    let args = ["ssh", "-p", &port, "--", &dest];
    if cfg!(windows) {
        return Command::new("wt.exe")
            .args(args)
            .spawn()
            .or_else(|_| Command::new("conhost.exe").args(args).spawn())
            .map(drop)
            .map_err(failed);
    }
    let terminals: &[(&str, &[&str])] = &[
        ("xdg-terminal-exec", &[]),
        ("gnome-terminal", &["--"]),
        ("ptyxis", &["--"]),
        ("konsole", &["-e"]),
        ("xfce4-terminal", &["-x"]),
        ("x-terminal-emulator", &["-e"]),
        ("xterm", &["-e"]),
    ];
    terminals
        .iter()
        .find_map(|(t, flag)| Command::new(t).args(*flag).args(args).spawn().ok())
        .map(drop)
        .ok_or_else(|| failed(std::io::Error::other("none")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert!(validate_web_url("https://10.0.0.1:8443/x").is_ok());
        for bad in ["", "10.0.0.1", "file:///etc/passwd", "javascript:alert(1)", "http://u:p@h/", "ssh://h"] {
            assert!(validate_web_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn destinations() {
        let ip = "10.0.0.5".parse().unwrap();
        assert_eq!(destination("", ip), "10.0.0.5");
        assert_eq!(destination("admin", ip), "admin@10.0.0.5");
    }
}
