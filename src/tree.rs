//! Panneau dossier (à gauche) : l'arborescence d'un dossier, lue seulement quand on déplie.

use eframe::egui::{self, Color32, RichText};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub enum Act {
    Open(PathBuf),
    Reveal(PathBuf),
    CopyPath(PathBuf),
}

#[derive(Default)]
pub struct Tree {
    /// Contenu des dossiers déjà lus (dossiers d'abord) et l'heure de lecture.
    cache: HashMap<PathBuf, (f64, Vec<(String, bool)>)>,
}

/// Dossiers jamais utiles à parcourir dans un éditeur.
const SKIP: &[&str] = &[".git", ".hg", ".svn"];

pub fn list(dir: &Path) -> Vec<(String, bool)> {
    let mut v: Vec<(String, bool)> = std::fs::read_dir(dir)
        .map(|it| {
            it.flatten()
                .map(|e| (e.file_name().to_string_lossy().into_owned(), e.file_type().is_ok_and(|t| t.is_dir())))
                .filter(|(n, d)| !(*d && SKIP.contains(&n.as_str())))
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    v
}

impl Tree {
    pub fn refresh(&mut self) {
        self.cache.clear();
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, root: &Path, active: Option<&Path>, muted: Color32, accent: Color32) -> Option<Act> {
        let mut act = None;
        let now = ui.input(|i| i.time);
        self.dir(ui, root, active, muted, accent, now, &mut act);
        act
    }

    #[allow(clippy::too_many_arguments)]
    fn dir(&mut self, ui: &mut egui::Ui, dir: &Path, active: Option<&Path>, muted: Color32, accent: Color32, now: f64, act: &mut Option<Act>) {
        // Relu toutes les 3 s : les fichiers créés ailleurs apparaissent sans bouton « actualiser ».
        let stale = self.cache.get(dir).is_none_or(|(t, _)| now - t > 3.0);
        if stale {
            self.cache.insert(dir.to_owned(), (now, list(dir)));
        }
        let entries = self.cache[dir].1.clone();
        for (name, is_dir) in entries {
            let path = dir.join(&name);
            if is_dir {
                let open = active.is_some_and(|a| a.starts_with(&path));
                egui::CollapsingHeader::new(RichText::new(&name))
                    .id_salt(&path)
                    .default_open(open)
                    .show(ui, |ui| self.dir(ui, &path, active, muted, accent, now, act));
            } else {
                let is_active = active == Some(path.as_path());
                let text = if is_active { RichText::new(&name).color(accent) } else { RichText::new(&name) };
                let r = ui.add(egui::Button::selectable(is_active, text).frame_when_inactive(false));
                if r.clicked() {
                    *act = Some(Act::Open(path.clone()));
                }
                r.on_hover_text(RichText::new(path.display().to_string()).color(muted)).context_menu(|ui| {
                    if ui.button(crate::i18n::t("Afficher dans l'Explorateur")).clicked() {
                        *act = Some(Act::Reveal(path.clone()));
                        ui.close();
                    }
                    if ui.button(crate::i18n::t("Copier le chemin complet")).clicked() {
                        *act = Some(Act::CopyPath(path.clone()));
                        ui.close();
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn folders_first_then_names() {
        let dir = std::env::temp_dir().join(format!("notefast_tree_{}", std::process::id()));
        for d in ["b_dir", "A_dir", ".git"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        for f in ["z.txt", "a.txt"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let names: Vec<String> = super::list(&dir).into_iter().map(|e| e.0).collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(names, ["A_dir", "b_dir", "a.txt", "z.txt"]);
    }
}
