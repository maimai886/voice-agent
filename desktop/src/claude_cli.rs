//! 找 claude 指令。Windows 上不走 .cmd／.bat：那會經過 cmd.exe，講的話可能被當成指令執行，
//! 所以改用 claude.exe，或直接用 node 跑 npm 套件裡的程式。

use std::path::{Path, PathBuf};

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

/// 回傳要執行的指令開頭（例如 ["/…/claude"] 或 ["node", "…/cli.js"]）；找不到回 None。
pub fn argv() -> Option<Vec<String>> {
    argv_with(cfg!(windows), &which, &crate::paths::home())
}

pub fn argv_with(windows: bool, which: &dyn Fn(&str) -> Option<PathBuf>, home: &Path) -> Option<Vec<String>> {
    let s = |p: PathBuf| p.to_string_lossy().to_string();
    if !windows {
        let p = which("claude").unwrap_or_else(|| home.join(".nodebrew/current/bin/claude"));
        return Some(vec![s(p)]);
    }
    if let Some(exe) = which("claude.exe").or_else(|| Some(home.join(".local").join("bin").join("claude.exe")).filter(|p| p.is_file())) {
        return Some(vec![s(exe)]);
    }
    let shim = which("claude.cmd")?;
    let pkg = shim.parent()?.join("node_modules").join("@anthropic-ai").join("claude-code");
    let native = pkg.join("bin").join("claude.exe");
    if native.is_file() {
        return Some(vec![s(native)]);
    }
    let cli = pkg.join("cli.js");
    let node = which("node.exe")?;
    cli.is_file().then(|| vec![s(node), s(cli)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_uses_path_or_nodebrew() {
        let a = argv_with(false, &|_| None, Path::new("/Users/me")).unwrap();
        assert_eq!(a, vec!["/Users/me/.nodebrew/current/bin/claude"]);
        let a = argv_with(false, &|n| Some(PathBuf::from(format!("/usr/bin/{n}"))), Path::new("/x")).unwrap();
        assert_eq!(a, vec!["/usr/bin/claude"]);
    }

    #[test]
    fn windows_never_uses_cmd_shim() {
        let dir = std::env::temp_dir().join(format!("vc-cli-{}", std::process::id()));
        let pkg = dir.join("node_modules/@anthropic-ai/claude-code");
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::write(pkg.join("cli.js"), "").unwrap();
        let d2 = dir.clone();
        let which = move |n: &str| match n {
            "claude.cmd" => Some(d2.join("claude.cmd")),
            "node.exe" => Some(PathBuf::from("C:/node/node.exe")),
            _ => None,
        };
        let a = argv_with(true, &which, Path::new("/nohome")).unwrap();
        assert_eq!(a[0], "C:/node/node.exe");
        assert!(a[1].ends_with("cli.js"));
        assert!(argv_with(true, &|n| (n == "claude.cmd").then(|| PathBuf::from("/none/claude.cmd")), Path::new("/nohome")).is_none());
        std::fs::create_dir_all(pkg.join("bin")).unwrap();
        std::fs::write(pkg.join("bin/claude.exe"), "").unwrap();
        assert!(argv_with(true, &which, Path::new("/nohome")).unwrap()[0].ends_with("claude.exe"));
    }
}
