//! `union-ctl` — Management CLI for Union (Pure-Wayland Unity 7.8 Display Manager).

use std::path::Path;
use std::process::Command;

const PREFIX: &str = "/opt/unity-7.8";

fn dump_state_json() -> Option<serde_json::Value> {
    let dm = format!("{PREFIX}/sbin/union-dm");
    let out = Command::new(&dm).arg("--dump-state").output().ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

fn print_help() {
    println!("union-ctl 7.8.1 — Union Pure-Wayland Display Manager Control");
    println!();
    println!("USAGE:");
    println!("  union-ctl status         Show Union DM, Unite compositor, and systemd service status");
    println!("  union-ctl users          List discovered login-eligible users");
    println!("  union-ctl sessions       List Wayland & X11 desktop sessions (Unite prioritized)");
    println!("  union-ctl test-greeter   Launch Union MUA Greeter safely in --preview mode");
    println!("  union-ctl test-unite     Launch Unite Pure-Wayland compositor in a nested Smithay window");
    println!("  union-ctl enable         Enable Union as system display manager (requires root)");
    println!("  union-ctl disable        Disable Union systemd service (requires root)");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let sub = args.get(1).map(|s| s.as_str()).unwrap_or("status");

    match sub {
        "-h" | "--help" | "help" => print_help(),
        "-V" | "--version" => println!("union-ctl 7.8.1"),
        "status" => {
            println!("Union Pure-Wayland Display Manager (v7.8.1)");
            println!("  Daemon:     {}/sbin/union-dm ({})", PREFIX, if Path::new(&format!("{PREFIX}/sbin/union-dm")).exists() { "installed" } else { "missing" });
            println!("  Greeter:    {}/libexec/union-greeter ({})", PREFIX, if Path::new(&format!("{PREFIX}/libexec/union-greeter")).exists() { "installed" } else { "missing" });
            println!("  Compositor: {}/bin/unite ({})", PREFIX, if Path::new(&format!("{PREFIX}/bin/unite")).exists() { "installed" } else { "missing" });
            println!("  Config:     {}/etc/union.conf ({})", PREFIX, if Path::new(&format!("{PREFIX}/etc/union.conf")).exists() { "installed" } else { "default" });
            let active = Command::new("systemctl")
                .args(["is-active", "union.service"])
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_else(|| "inactive".into());
            let enabled = Command::new("systemctl")
                .args(["is-enabled", "union.service"])
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_else(|| "not-installed".into());
            println!("  Systemd:    active={active}, enabled={enabled}");
            if let Some(st) = dump_state_json() {
                let u_cnt = st.get("users").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
                let s_cnt = st.get("sessions").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
                println!("  Discovered: {u_cnt} user(s), {s_cnt} session(s)");
            }
        }
        "users" => {
            let Some(st) = dump_state_json() else {
                eprintln!("Error: unable to query {PREFIX}/sbin/union-dm --dump-state");
                std::process::exit(1);
            };
            println!("Union Login Users:");
            if let Some(arr) = st.get("users").and_then(|v| v.as_array()) {
                for u in arr {
                    let un = u.get("username").and_then(|v| v.as_str()).unwrap_or("?");
                    let rn = u.get("real_name").and_then(|v| v.as_str()).unwrap_or("");
                    let uid = u.get("uid").and_then(|v| v.as_u64()).unwrap_or(0);
                    let av = u.get("avatar").and_then(|v| v.as_str()).unwrap_or("");
                    println!("  - {un} (uid={uid}, name=\"{rn}\", avatar={})", if av.is_empty() { "initials" } else { av });
                }
            }
        }
        "sessions" => {
            let Some(st) = dump_state_json() else {
                eprintln!("Error: unable to query {PREFIX}/sbin/union-dm --dump-state");
                std::process::exit(1);
            };
            let def = st.get("default_session").and_then(|v| v.as_str()).unwrap_or("");
            println!("Union Desktop Sessions:");
            if let Some(arr) = st.get("sessions").and_then(|v| v.as_array()) {
                for s in arr {
                    let id = s.get("id").and_then(|v| v.as_str()).unwrap_or("?");
                    let name = s.get("name").and_then(|v| v.as_str()).unwrap_or("?");
                    let stype = s.get("type").and_then(|v| v.as_str()).unwrap_or("?");
                    let mark = if id == def { " [DEFAULT]" } else { "" };
                    println!("  - {name} ({id}, {stype}){mark}");
                }
            }
        }
        "test-greeter" => {
            let greeter = format!("{PREFIX}/libexec/union-greeter");
            let status = Command::new(&greeter).arg("--preview").status();
            if let Err(e) = status {
                eprintln!("Failed to launch {greeter}: {e}");
                std::process::exit(1);
            }
        }
        "test-unite" => {
            let unite = format!("{PREFIX}/bin/unite");
            let status = Command::new(&unite).args(["--nested", "--native-shell"]).status();
            if let Err(e) = status {
                eprintln!("Failed to launch {unite}: {e}");
                std::process::exit(1);
            }
        }
        "enable" => {
            let script = format!("{PREFIX}/share/union/enable-union.sh");
            if Path::new(&script).exists() {
                let status = Command::new(&script).status();
                if let Ok(st) = status {
                    if !st.success() {
                        std::process::exit(st.code().unwrap_or(1));
                    }
                }
            } else {
                println!("To enable Union as your pure-Wayland display manager, run as root:");
                println!("  sudo cp {PREFIX}/share/union/union.service /etc/systemd/system/union.service");
                println!("  sudo cp {PREFIX}/share/union/pam-union /etc/pam.d/union");
                println!("  sudo systemctl daemon-reload");
                println!("  sudo systemctl disable lightdm gdm3 sddm 2>/dev/null || true");
                println!("  sudo systemctl enable union.service");
            }
        }
        "disable" => {
            let _ = Command::new("systemctl").args(["disable", "union.service"]).status();
        }
        other => {
            eprintln!("Unknown subcommand: {other}");
            print_help();
            std::process::exit(2);
        }
    }
}
