//! Mise à jour : au lancement, la dernière release GitHub est comparée à cette version. Un clic
//! télécharge l'exe, vérifie son SHA-256, prend la place de l'exe en cours (Windows permet de
//! renommer un exe qui tourne) et relance l'éditeur, qui restaure ses onglets.
// ponytail: curl.exe de Windows (10 1803 et plus) plutôt qu'une pile HTTP/TLS dans l'exe.

use std::path::{Path, PathBuf};
use std::process::Command;

const REPO: &str = "acotinier/notefast-plus-plus";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub exe_url: String,
    pub sha_url: String,
}

/// « v0.15.0 » est-elle plus récente que « 0.14.0 » ?
pub fn newer(current: &str, other: &str) -> bool {
    let nums = |v: &str| v.trim_start_matches('v').split('.').map(|n| n.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    nums(other) > nums(current)
}

fn parse_latest(json: &[u8]) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let url = |ok: &dyn Fn(&str) -> bool| {
        v["assets"].as_array()?.iter().find_map(|a| ok(a["name"].as_str()?).then(|| a["browser_download_url"].as_str().map(String::from))?)
    };
    // « notefast.exe » depuis la 0.19 ; avant, un nom avec la version (« notefast-0.18.0-windows-x64.exe »).
    let exe = url(&|n| n == "notefast.exe").or_else(|| url(&|n| n.ends_with("-windows-x64.exe")))?;
    let sha = url(&|n| n == "notefast.exe.sha256").or_else(|| url(&|n| n.ends_with("-windows-x64.exe.sha256")))?;
    Some(Release { version: v["tag_name"].as_str()?.trim_start_matches('v').into(), exe_url: exe, sha_url: sha })
}

fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    use std::os::windows::process::CommandExt;
    let exe = Path::new(&std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join(r"System32\curl.exe");
    let out = Command::new(exe)
        .args(["-sSfL", "--max-time", "300"])
        .args(args)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW : pas de console qui clignote
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() { Ok(out.stdout) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

/// La dernière release si elle est plus récente que `current`.
pub fn check(current: &str) -> Option<Release> {
    let json = curl(&["--max-time", "15", "-H", "Accept: application/vnd.github+json", &format!("https://api.github.com/repos/{REPO}/releases/latest")]).ok()?;
    parse_latest(&json).filter(|r| newer(current, &r.version))
}

fn sha256_hex(data: &[u8]) -> String {
    use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let mut out = [0u8; 32];
    let _ = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) };
    out.iter().map(|b| format!("{b:02x}")).collect()
}

/// Télécharge et vérifie la release, puis la met à la place de l'exe en cours.
/// L'ancien exe reste à côté (`.old`) jusqu'au prochain lancement.
pub fn install(r: &Release) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (new, old) = (exe.with_extension("new"), exe.with_extension("old"));
    let bin = curl(&[&r.exe_url])?;
    let want = String::from_utf8_lossy(&curl(&[&r.sha_url])?).split_whitespace().next().unwrap_or_default().to_lowercase();
    if want.len() != 64 || sha256_hex(&bin) != want {
        return Err("SHA-256".into());
    }
    std::fs::write(&new, &bin).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(e.to_string());
    }
    // Version installée par l'installeur : « Applications installées » affiche la nouvelle.
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6E2B8E3C-4F57-4C1E-9B7A-2F4E5D8A9C31}_is1";
    {
        use std::os::windows::process::CommandExt;
        let reg = |args: &[&str]| Command::new("reg").args(args).creation_flags(0x0800_0000).output().is_ok_and(|o| o.status.success());
        if reg(&["query", key]) {
            reg(&["add", key, "/v", "DisplayVersion", "/d", &r.version, "/f"]);
            reg(&["add", key, "/v", "DisplayName", "/d", "Notefast++", "/f"]);
        }
    }
    Ok(exe)
}

/// Lance le nouvel exe : il attend que celui-ci soit fermé (verrou d'instance unique libéré).
pub fn relaunch(exe: &Path) {
    let _ = Command::new(exe).env("NOTEFAST_WAIT_PID", std::process::id().to_string()).spawn();
}

/// Relance le même exe, avec les mêmes fichiers, sur le rendu sans carte graphique.
pub fn relaunch_software() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).args(std::env::args_os().skip(1)).env("NOTEFAST_WAIT_PID", std::process::id().to_string()).env("NOTEFAST_SOFTWARE", "1").spawn();
    }
}

/// Au démarrage : attend la fin de l'ancienne copie après une mise à jour, efface l'ancien exe.
pub fn on_start() {
    if let Some(pid) = std::env::var("NOTEFAST_WAIT_PID").ok().and_then(|p| p.parse().ok()) {
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                WaitForSingleObject(h, 15_000);
                let _ = windows::Win32::Foundation::CloseHandle(h);
            }
        }
        // SAFETY : un seul fil à ce stade.
        unsafe { std::env::remove_var("NOTEFAST_WAIT_PID") };
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("old"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_release_json() {
        assert!(newer("0.14.0", "v0.15.0") && newer("0.9.0", "0.10.0") && !newer("0.14.0", "0.14.0") && !newer("1.0.0", "0.99.0"));
        let json = br#"{"tag_name":"v0.15.0","assets":[
            {"name":"notefast-0.15.0-windows-x64.exe.sha256","browser_download_url":"https://x/s"},
            {"name":"notefast-0.15.0-windows-x64.exe","browser_download_url":"https://x/e"}]}"#;
        assert_eq!(parse_latest(json), Some(Release { version: "0.15.0".into(), exe_url: "https://x/e".into(), sha_url: "https://x/s".into() }));
        // Nom fixe, et un installeur à côté qui ne doit pas être pris pour l'exe.
        let json = br#"{"tag_name":"v0.19.0","assets":[
            {"name":"notefast-setup.exe","browser_download_url":"https://x/setup"},
            {"name":"notefast.exe.sha256","browser_download_url":"https://x/s"},
            {"name":"notefast.exe","browser_download_url":"https://x/e"}]}"#;
        assert_eq!(parse_latest(json), Some(Release { version: "0.19.0".into(), exe_url: "https://x/e".into(), sha_url: "https://x/s".into() }));
        assert_eq!(parse_latest(b"{}"), None);
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
