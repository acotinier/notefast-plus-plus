//! Interface en français ou en anglais. Le texte français du source sert de clé : `t("Fermer")`
//! donne « Close » en anglais. Les messages formatés passent par `tf!` (deux modèles).

use std::sync::atomic::{AtomicBool, Ordering};

static EN: AtomicBool = AtomicBool::new(false);

/// `pref` : "fr", "en" ou "" (langue de Windows).
pub fn set(pref: &str) {
    let en = match pref {
        "fr" => false,
        "en" => true,
        _ => !system_is_french(),
    };
    EN.store(en, Ordering::Relaxed);
}

pub fn en() -> bool {
    EN.load(Ordering::Relaxed)
}

#[cfg(windows)]
fn system_is_french() -> bool {
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // Identifiant de langue principal : 0x0C = français.
    (unsafe { GetUserDefaultUILanguage() } & 0x3FF) == 0x0C
}

#[cfg(not(windows))]
fn system_is_french() -> bool {
    std::env::var("LANG").is_ok_and(|l| l.starts_with("fr"))
}

pub fn lookup(fr: &str) -> Option<&'static str> {
    PAIRS.iter().find(|p| p.0 == fr).map(|p| p.1)
}

pub fn t(fr: &'static str) -> &'static str {
    if en() { lookup(fr).unwrap_or(fr) } else { fr }
}

/// `format!` bilingue : `tf!("{n} lignes", "{n} lines", n = 3)`.
#[macro_export]
macro_rules! tf {
    ($fr:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::i18n::en() { format!($en $(, $a)*) } else { format!($fr $(, $a)*) }
    };
}

const PAIRS: &[(&str, &str)] = &[
    ("Nouveau", "New"),
    ("Ouvrir…", "Open…"),
    ("Enregistrer", "Save"),
    ("Enregistrer sous…", "Save As…"),
    ("Tout enregistrer", "Save All"),
    ("Recharger depuis le disque", "Reload from Disk"),
    ("Fermer", "Close"),
    ("Tout fermer", "Close All"),
    ("Rouvrir le dernier fermé", "Reopen Closed Tab"),
    ("Onglet suivant", "Next Tab"),
    ("Onglet précédent", "Previous Tab"),
    ("Rechercher…", "Find…"),
    ("Remplacer…", "Replace…"),
    ("Rechercher dans les fichiers…", "Find in Files…"),
    ("Rechercher le suivant", "Find Next"),
    ("Rechercher le précédent", "Find Previous"),
    ("Aller à la ligne…", "Go to Line…"),
    ("Aller à un fichier ouvert ou récent…", "Go to Open or Recent File…"),
    ("Annuler", "Undo"),
    ("Rétablir", "Redo"),
    ("Tout sélectionner", "Select All"),
    ("Dupliquer la ligne", "Duplicate Line"),
    ("Supprimer la ligne", "Delete Line"),
    ("Monter la ligne", "Move Line Up"),
    ("Descendre la ligne", "Move Line Down"),
    ("Commenter / décommenter", "Toggle Comment"),
    ("MAJUSCULES", "UPPERCASE"),
    ("minuscules", "lowercase"),
    ("Majuscule En Début De Mot", "Title Case"),
    ("iNVERSER lA cASSE", "iNVERT cASE"),
    ("Supprimer les espaces de fin", "Trim Trailing Spaces"),
    ("Zoom +", "Zoom In"),
    ("Zoom -", "Zoom Out"),
    ("Zoom par défaut", "Reset Zoom"),
    ("Retour automatique à la ligne", "Word Wrap"),
    ("Numéros de ligne", "Line Numbers"),
    ("Fermeture automatique des parenthèses et guillemets", "Auto-Close Brackets and Quotes"),
    ("Ajouter l'occurrence suivante à la sélection", "Add Next Occurrence to Selection"),
    ("Sélectionner toutes les occurrences", "Select All Occurrences"),
    ("Ajouter un curseur au-dessus", "Add Cursor Above"),
    ("Ajouter un curseur en dessous", "Add Cursor Below"),
    ("Poser / retirer un signet", "Toggle Bookmark"),
    ("Signet suivant", "Next Bookmark"),
    ("Signet précédent", "Previous Bookmark"),
    ("Effacer tous les signets", "Clear All Bookmarks"),
    ("Plier le bloc", "Fold Block"),
    ("Déplier le bloc", "Unfold Block"),
    ("Tout plier", "Fold All"),
    ("Tout déplier", "Unfold All"),
    ("Vue scindée (deux onglets côte à côte)", "Split View (Two Tabs Side by Side)"),
    ("Aller à l'autre vue", "Go to Other View"),
    ("Macro : démarrer / arrêter l'enregistrement", "Macro: Start / Stop Recording"),
    ("Macro : rejouer", "Macro: Play"),
    ("Macro : rejouer jusqu'à la fin du fichier", "Macro: Play to End of File"),
    ("Palette de commandes…", "Command Palette…"),
    ("Fermer le dialogue", "Close Dialog"),
    ("Trier les lignes (A → Z)", "Sort Lines (A → Z)"),
    ("Trier les lignes (Z → A)", "Sort Lines (Z → A)"),
    ("Trier les lignes (sans tenir compte de la casse)", "Sort Lines (Case-Insensitive)"),
    ("Trier les lignes (ordre naturel : 2 avant 10)", "Sort Lines (Natural Order: 2 before 10)"),
    ("Supprimer les lignes en double", "Remove Duplicate Lines"),
    ("Supprimer les lignes vides", "Remove Empty Lines"),
    ("Inverser l'ordre des lignes", "Reverse Line Order"),
    ("Joindre les lignes", "Join Lines"),
    ("Tabulations → espaces", "Tabs → Spaces"),
    ("Espaces de début → tabulations", "Leading Spaces → Tabs"),
    ("Supprimer les espaces de début et de fin", "Trim Leading and Trailing Spaces"),
    ("Fichier", "File"),
    ("Fichiers récents", "Recent Files"),
    ("(aucun)", "(none)"),
    ("Vider la liste", "Clear List"),
    ("Quitter", "Exit"),
    ("Édition", "Edit"),
    ("Multi-curseur", "Multi-Cursor"),
    ("Ctrl+clic : ajouter un curseur\nAlt+glisser ou Alt+Maj+flèches : sélection en colonne\nÉchap : revenir à un seul curseur", "Ctrl+click: add a cursor\nAlt+drag or Alt+Shift+arrows: column selection\nEsc: back to a single cursor"),
    ("Casse", "Case"),
    ("Lignes", "Lines"),
    ("Conversion des fins de ligne", "EOL Conversion"),
    ("Recherche", "Search"),
    ("Signets", "Bookmarks"),
    ("Affichage", "View"),
    ("Pliage", "Folding"),
    ("Thème", "Theme"),
    ("Sombres", "Dark"),
    ("Clairs", "Light"),
    ("Paramètres", "Settings"),
    ("Mémoriser les documents non enregistrés", "Remember Unsaved Documents"),
    ("Fermer sans confirmation : les onglets non enregistrés (même « new 1 ») sont restaurés au prochain lancement, et sauvegardés toutes les 5 s en cas de plantage.", "Close without asking: unsaved tabs (even “new 1”) come back at the next launch, and are backed up every 5 s in case of a crash."),
    ("Encodage", "Encoding"),
    ("Convertir en :", "Convert to:"),
    ("Langage", "Language"),
    ("Nouveau (Ctrl+N)", "New (Ctrl+N)"),
    ("Enregistrement de macro : Ctrl+Maj+R pour arrêter", "Recording a macro: Ctrl+Shift+R to stop"),
    ("Coloration syntaxique en arrière-plan", "Syntax highlighting in the background"),
    ("non enregistré", "unsaved"),
    ("Fichier ouvert ou récent…   (:123 pour aller à une ligne)", "Open or recent file…   (:123 to go to a line)"),
    ("Commande, thème ou langage…", "Command, theme or language…"),
    ("Aucun résultat", "No results"),
    ("Rechercher dans les fichiers", "Find in Files"),
    ("Remplacer", "Replace"),
    ("Rechercher", "Find"),
    ("Dans les fichiers", "In Files"),
    ("Rechercher :", "Find:"),
    ("Dossier :", "Folder:"),
    ("Choisir un dossier", "Choose a folder"),
    ("Fichiers :", "Files:"),
    ("tous   (ex. *.rs *.toml)", "all   (e.g. *.rs *.toml)"),
    ("Remplacer par :", "Replace with:"),
    ("Respecter la casse", "Match case"),
    ("Mot entier", "Whole word"),
    ("Expression régulière", "Regular expression"),
    ("Tout rechercher", "Find All"),
    (".git, target, node_modules… sont ignorés", ".git, target, node_modules… are skipped"),
    ("◀ Précédent", "◀ Previous"),
    ("Suivant ▶", "Next ▶"),
    ("Compter", "Count"),
    ("Un curseur par occurrence (multi-curseur)", "One cursor per match (multi-cursor)"),
    ("Tout lister", "List All"),
    ("Lignes trouvées dans un panneau en bas", "Matching lines in a panel below"),
    ("Tout remplacer", "Replace All"),
    ("Tout remplacer (tous les onglets)", "Replace All (All Tabs)"),
    ("Aller à la ligne", "Go to Line"),
    ("Aller", "Go"),
    ("Fermer les résultats", "Close results"),
    ("Arrêter", "Stop"),
    ("Recharger", "Reload"),
    ("Remplacer vos modifications par le contenu du disque ? (Ctrl+Z pour revenir)", "Replace your changes with the file on disk? (Ctrl+Z to undo)"),
    ("Fichier modifié", "File Changed"),
    ("Erreur d'enregistrement", "Save Error"),
    ("Aucune macro : Ctrl+Maj+R pour en enregistrer une", "No macro yet: Ctrl+Shift+R to record one"),
    ("Cet onglet a été fermé", "This tab was closed"),
    ("Enregistrement de la macro… (Ctrl+Maj+R pour arrêter)", "Recording macro… (Ctrl+Shift+R to stop)"),
    ("Aucun signet (Ctrl+F2 pour en poser un)", "No bookmarks (Ctrl+F2 to set one)"),
    ("Vue scindée", "Split View"),
    ("Langue de l'interface", "Interface Language"),
    ("Couper", "Cut"),
    ("Copier", "Copy"),
    ("Coller", "Paste"),
    ("Fermer les autres onglets", "Close Other Tabs"),
    ("Fermer les onglets à droite", "Close Tabs to the Right"),
    ("Copier le chemin complet", "Copy Full Path"),
    ("Copier le nom du fichier", "Copy File Name"),
    ("Afficher dans l'Explorateur", "Show in Explorer"),
    ("Afficher dans l'autre vue", "Show in Other View"),
    ("Liste des fonctions", "Function List"),
    ("Compléter le mot", "Complete Word"),
    ("À propos de Notefast++", "About Notefast++"),
    ("Rechercher une mise à jour", "Check for Updates"),
    ("Licences open source…", "Open Source Licenses…"),
    ("Licences open source", "Open Source Licenses"),
    ("Journal des erreurs", "Error Log"),
    ("Note rapide", "Quick Note"),
    ("Ctrl+Alt+N est déjà pris par un autre programme : la note rapide reste dans le menu Fichier", "Ctrl+Alt+N is already taken by another program: Quick Note stays in the File menu"),
    ("Vue tableau (CSV, TSV)", "Table View (CSV, TSV)"),
    ("virgule", "comma"),
    ("point-virgule", "semicolon"),
    ("tabulation", "tab"),
    ("Historique du fichier…", "File History…"),
    ("L'historique d'un fichier commence à son premier enregistrement", "A file's history starts when it is first saved"),
    ("Aucune version pour l'instant : une copie est gardée à chaque enregistrement.", "No versions yet: a copy is kept each time you save."),
    ("Restaurer", "Restore"),
    ("Remplace le texte de l'onglet par cette version (Ctrl+Z pour revenir)", "Replaces the tab's text with this version (Ctrl+Z to undo)"),
    ("Comparer", "Compare"),
    ("Ouvre cette version à côté du fichier, différences surlignées", "Opens this version next to the file, with differences highlighted"),
    ("Ouvrir", "Open"),
    ("Les 50 dernières versions, gardées dans le dossier des réglages.", "The last 50 versions, kept in the settings folder."),
    ("Version restaurée : Ctrl+S pour la garder, Ctrl+Z pour revenir", "Version restored: Ctrl+S to keep it, Ctrl+Z to undo"),
    ("Suivre Windows (clair / sombre)", "Follow Windows (light / dark)"),
    ("Un thème sombre et un thème clair : cochez-en un de chaque ci-dessous.", "One dark and one light theme: pick one of each below."),
    ("Ouvrir le dossier des réglages", "Open Settings Folder"),
    ("Exporter les réglages…", "Export Settings…"),
    ("Importer des réglages…", "Import Settings…"),
    ("Réglages importés", "Settings imported"),
    ("Journal vide : aucune erreur enregistrée", "Log is empty: no error recorded"),
    ("ce n'est pas un fichier de réglages Notefast++", "not a Notefast++ settings file"),
    ("Notefast++ s'est arrêté sur une erreur la dernière fois : détails dans ? > Journal des erreurs", "Notefast++ stopped on an error last time: details in ? > Error Log"),
    ("Recherche d'une mise à jour…", "Checking for updates…"),
    ("Notes de version", "Release Notes"),
    ("Signaler un problème…", "Report a Problem…"),
    ("Signaler un problème", "Report a problem"),
    ("Site de Notefast++", "Notefast++ Website"),
    ("Site", "Website"),
    ("Un éditeur de texte et de code rapide et natif pour Windows, inspiré de Notepad++, écrit en Rust.", "A fast, native text and code editor for Windows, inspired by Notepad++, written in Rust."),
    ("Copier les informations", "Copy Info"),
    ("Version, Windows, installation : utile pour signaler un problème", "Version, Windows, installation: useful when reporting a problem"),
    ("Licences…", "Licenses…"),
    ("Construit avec Rust, egui, syntect et ropey, et d'autres composants open source.", "Built with Rust, egui, syntect, ropey and other open source components."),
    ("Informations copiées", "Info copied"),
    ("Notefast++ est distribué sous licence MIT. Il contient les composants suivants, avec leurs licences :", "Notefast++ is released under the MIT License. It contains the following components, with their licenses:"),
    ("Commentaires et chaînes du code", "Comments and strings in code"),
    ("Vue hexadécimale", "Hex View"),
    ("fichier sur le disque", "file on disk"),
    ("texte non enregistré, encodé comme à l'enregistrement", "unsaved text, encoded as it would be saved"),
    ("Exporter en PDF…", "Export to PDF…"),
    ("Export PDF en cours…", "Exporting to PDF…"),
    ("Edge ou Chrome introuvable : choisissez « Enregistrer en PDF » dans l'impression", "Edge or Chrome not found: choose \"Save as PDF\" in the print dialog"),
    ("Aperçu Markdown", "Markdown Preview"),
    ("Capture de code…", "Code Screenshot…"),
    ("Capture de code", "Code Screenshot"),
    ("Fond", "Background"),
    ("Aube", "Dawn"),
    ("Océan", "Ocean"),
    ("Violet", "Violet"),
    ("Menthe", "Mint"),
    ("Braise", "Ember"),
    ("Ardoise", "Slate"),
    ("Neige", "Snow"),
    ("Transparent", "Transparent"),
    ("Personnalisé", "Custom"),
    ("début → fin du dégradé", "gradient start → end"),
    ("Marge", "Padding"),
    ("Largeur min.", "Min. width"),
    ("0 : au plus juste autour du code", "0: fit the code"),
    ("Format", "Format"),
    ("Libre", "Free"),
    ("Barre de fenêtre (pastilles)", "Window bar (dots)"),
    ("Ombre", "Shadow"),
    ("Retirer l'indentation commune", "Remove common indentation"),
    ("Numéros de ligne à partir de", "Line numbers from"),
    ("Titre", "Title"),
    ("Note sous le code", "Note below the code"),
    ("Résolution", "Resolution"),
    ("Copier l'image", "Copy Image"),
    ("Enregistrer en PNG…", "Save as PNG…"),
    ("Ouvrir un dossier…", "Open Folder…"),
    ("Panneau dossier", "Folder Panel"),
    ("Minimap", "Minimap"),
    ("Édition en colonne…", "Column Editor…"),
    ("Édition en colonne", "Column Editor"),
    ("À chaque curseur, ou sinon à la colonne du curseur sur chaque ligne jusqu'à la fin.", "At each cursor, or else at the caret's column on every line down to the end."),
    ("Texte", "Text"),
    ("Nombres", "Numbers"),
    ("Premier :", "First:"),
    ("Pas :", "Step:"),
    ("Zéros devant (007, 008…)", "Leading zeros (007, 008…)"),
    ("Insérer", "Insert"),
    ("Nombre invalide", "Invalid number"),
    ("Afficher les espaces et tabulations", "Show Spaces and Tabs"),
    ("Guides d'indentation", "Indent Guides"),
    ("Aller à l'accolade correspondante", "Go to Matching Bracket"),
    ("Insérer la date et l'heure", "Insert Date and Time"),
    ("Plein écran", "Full Screen"),
    ("Toujours au premier plan", "Always on Top"),
    ("Encoder en Base64", "Base64 Encode"),
    ("Décoder le Base64", "Base64 Decode"),
    ("Encoder pour une URL (%XX)", "URL Encode (%XX)"),
    ("Décoder une URL (%XX)", "URL Decode (%XX)"),
    ("Mettre en forme le JSON", "Format JSON"),
    ("Compacter le JSON", "Minify JSON"),
    ("Convertir", "Convert"),
    ("Sur la sélection, ou tout le document s'il n'y en a pas.", "On the selection, or the whole document if there is none."),
    ("Enregistrement", "Saving"),
    ("Enregistrer automatiquement en quittant la fenêtre", "Save automatically when leaving the window"),
    ("Les fichiers déjà enregistrés une fois ; les autres restent gardés par la session.", "Files saved at least once; the others stay kept by the session."),
    ("Supprimer les espaces de fin en enregistrant", "Trim trailing spaces on save"),
    ("Terminer le fichier par un saut de ligne", "End the file with a newline"),
    ("Aller à la ligne (Ctrl+G)", "Go to line (Ctrl+G)"),
    ("Fermer (Échap)", "Close (Esc)"),
    ("Dossier", "Folder"),
    ("Remplacer par", "Replace with"),
    ("Précédent (Maj+Entrée)", "Previous (Shift+Enter)"),
    ("Suivant (Entrée)", "Next (Enter)"),
    ("Dans tous les onglets", "In All Tabs"),
    ("Intégration à Windows", "Windows Integration"),
    ("« Modifier avec Notefast++ » dans le clic droit de l'Explorateur", "\"Edit with Notefast++\" in the Explorer right-click menu"),
    ("Modifier avec Notefast++", "Edit with Notefast++"),
    ("Impossible de modifier le registre", "Could not change the registry"),
    ("Proposer Notefast++ dans « Ouvrir avec » (texte et code)", "Offer Notefast++ in \"Open with\" (text and code)"),
    ("Choisir les applications par défaut…", "Choose Default Apps…"),
    ("Windows demande de choisir soi-même l'application par défaut d'un type de fichier.", "Windows asks you to pick the default app for a file type yourself."),
    ("Télécharger, installer et relancer (les onglets sont conservés)", "Download, install and restart (your tabs are kept)"),
    ("Mise à jour impossible", "Update failed"),
    ("Mise à jour installée : elle prendra effet au prochain lancement", "Update installed: it takes effect next time you start"),
    ("Rechercher les mises à jour au lancement", "Check for updates at startup"),
    ("Imprimer…", "Print…"),
    ("Exporter en HTML…", "Export as HTML…"),
    ("Fichier trop gros pour l'impression (20 Mo au plus)", "File too large to print (20 MB at most)"),
    ("Impression ouverte dans le navigateur", "Print page opened in the browser"),
    ("Aucune suggestion", "No suggestions"),
    ("Orthographe", "Spelling"),
    ("Désactivée", "Off"),
    ("Texte brut, Markdown, LaTeX… : les dictionnaires de Windows.", "Plain text, Markdown, LaTeX…: uses the Windows dictionaries."),
    ("Raccourcis clavier…", "Keyboard Shortcuts…"),
    ("Raccourcis clavier", "Keyboard Shortcuts"),
    ("Tout réinitialiser", "Reset All"),
    ("Cliquez sur un raccourci puis tapez la nouvelle combinaison (Échap : annuler).", "Click a shortcut, then press the new key combination (Esc to cancel)."),
    ("Tapez une combinaison…", "Press a combination…"),
    ("Raccourci par défaut", "Default shortcut"),
    ("Retirer le raccourci", "Remove shortcut"),
    ("Comparer avec l'onglet précédent", "Compare with Previous Tab"),
    ("Différence suivante", "Next Difference"),
    ("Différence précédente", "Previous Difference"),
    ("Comparaison terminée", "Comparison closed"),
    ("Ouvrez un deuxième onglet à comparer", "Open a second tab to compare with"),
    ("Fichiers identiques", "Files are identical"),
    ("Pas d'autre différence", "No more differences"),
    ("Aucun mot à compléter", "No word to complete"),
    ("Filtrer", "Filter"),
    ("Aucune fonction trouvée", "No functions found"),
    ("Langage non pris en charge", "Language not supported"),
    ("Automatique", "Automatic"),
];

#[cfg(test)]
mod tests {
    /// Chaque `t("…")` du code a sa traduction (sinon le texte resterait en français).
    #[test]
    fn every_t_call_is_translated() {
        let src = include_str!("main.rs");
        let re = regex::Regex::new(r#"\bt\("((?:[^"\\]|\\.)*)"\)"#).unwrap();
        let mut n = 0;
        for c in re.captures_iter(src) {
            let key = c[1].replace("\\n", "\n").replace("\\\"", "\"");
            assert!(super::lookup(&key).is_some(), "pas de traduction pour {key:?}");
            n += 1;
        }
        assert!(n > 100, "{n}");
        // Et aucun texte de la table n'apparaît sans t(…) : il resterait en français.
        for (fr, _) in super::PAIRS {
            let lit = format!("{:?}", fr);
            for (i, _) in src.match_indices(&lit) {
                let before = &src[..i];
                let is_t = before.ends_with("t(") && !before[..before.len() - 2].ends_with(|c: char| c.is_alphanumeric() || c == '_');
                assert!(is_t, "{lit} sans t(…) à l'octet {i}");
            }
        }
        for op in crate::ops::LineOp::ALL {
            assert!(super::lookup(op.label()).is_some(), "{}", op.label());
        }
    }
}
