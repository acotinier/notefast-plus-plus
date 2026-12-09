//! Intégration à l'Explorateur, pour l'utilisateur courant (HKCU : pas de droits administrateur) :
//! « Modifier avec Notefast++ » dans le clic droit, et Notefast++ dans « Ouvrir avec » des
//! fichiers texte et code. Windows ne laisse pas un programme se choisir comme application par
//! défaut : on ouvre la page des Paramètres prévue pour ça.
// ponytail: reg.exe plutôt que l'API du registre, quelques lancements à la demande seulement.

use std::process::Command;

const MENU: &str = r"HKCU\Software\Classes\*\shell\Notefast++";
const PROGID: &str = r"HKCU\Software\Classes\Notefast++.File";
pub const EXTS: &[&str] = &[
    "txt", "log", "md", "markdown", "json", "xml", "yaml", "yml", "toml", "ini", "cfg", "conf", "csv", "tsv", "rs", "py", "js", "mjs", "ts", "tsx",
    "jsx", "html", "htm", "css", "scss", "c", "h", "cpp", "hpp", "cc", "cs", "java", "kt", "go", "rb", "php", "lua", "sh", "bat", "cmd", "ps1", "sql",
    "diff", "patch", "gitignore", "env", "properties", "nfo",
];

fn reg(args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    Command::new("reg").args(args).creation_flags(0x0800_0000).output().is_ok_and(|o| o.status.success())
}

/// Commande enregistrée dans le menu contextuel, s'il y en a une.
fn menu_command() -> Option<String> {
    use std::os::windows::process::CommandExt;
    let o = Command::new("reg").args(["query", &format!(r"{MENU}\command"), "/ve"]).creation_flags(0x0800_0000).output().ok()?;
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    out.lines().find_map(|l| l.split_once("REG_SZ").map(|(_, v)| v.trim().to_string()))
}

fn command_line() -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    format!("\"{}\" \"%1\"", exe.display())
}

fn icon() -> String {
    format!("{},0", std::env::current_exe().unwrap_or_default().display())
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct State {
    pub menu: bool,
    pub open_with: bool,
}

pub fn state() -> State {
    State { menu: menu_command().is_some(), open_with: reg(&["query", &format!(r"{PROGID}\shell\open\command")]) }
}

pub fn set_menu(on: bool, label: &str) -> bool {
    if !on {
        return reg(&["delete", MENU, "/f"]);
    }
    reg(&["add", MENU, "/ve", "/d", label, "/f"]) && reg(&["add", MENU, "/v", "Icon", "/d", &icon(), "/f"]) && reg(&["add", &format!(r"{MENU}\command"), "/ve", "/d", &command_line(), "/f"])
}

pub fn set_open_with(on: bool) -> bool {
    let mut ok = true;
    for e in EXTS {
        let key = format!(r"HKCU\Software\Classes\.{e}\OpenWithProgids");
        ok &= if on { reg(&["add", &key, "/v", "Notefast++.File", "/t", "REG_NONE", "/d", "", "/f"]) } else { reg(&["delete", &key, "/v", "Notefast++.File", "/f"]) || true };
    }
    if !on {
        return reg(&["delete", PROGID, "/f"]) && ok;
    }
    ok && reg(&["add", PROGID, "/ve", "/d", "Notefast++", "/f"])
        && reg(&["add", &format!(r"{PROGID}\DefaultIcon"), "/ve", "/d", &icon(), "/f"])
        && reg(&["add", &format!(r"{PROGID}\shell\open\command"), "/ve", "/d", &command_line(), "/f"])
}

/// Au démarrage (fil à part) : si l'exe a changé de dossier ou de langue, les entrées suivent.
pub fn refresh(label: &str) {
    // Réécrit aussi le libellé : il suit la langue de l'interface (l'installeur ne la connaît pas).
    if menu_command().is_some() {
        set_menu(true, label);
    }
    if reg(&["query", &format!(r"{PROGID}\shell\open\command")]) {
        let _ = reg(&["add", &format!(r"{PROGID}\shell\open\command"), "/ve", "/d", &command_line(), "/f"]);
        let _ = reg(&["add", &format!(r"{PROGID}\DefaultIcon"), "/ve", "/d", &icon(), "/f"]);
    }
}

/// Page « Applications par défaut » des Paramètres de Windows.
pub fn open_default_apps() {
    let _ = Command::new("explorer").arg("ms-settings:defaultapps").spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Écrit puis efface de vraies clés dans HKCU : lancé à la main (`--ignored`).
    #[test]
    #[ignore]
    fn register_and_unregister() {
        let before = state();
        assert!(set_menu(true, "Modifier avec Notefast++") && set_open_with(true));
        assert_eq!(state(), State { menu: true, open_with: true });
        assert_eq!(menu_command().unwrap(), command_line());
        assert!(set_menu(false, "") && set_open_with(false));
        assert_eq!(state(), State::default());
        set_menu(before.menu, "Modifier avec Notefast++");
        set_open_with(before.open_with);
    }
}
