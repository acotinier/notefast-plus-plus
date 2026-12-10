//! Historique local : une copie de chaque fichier à chaque enregistrement, pour revoir,
//! comparer ou restaurer une version passée, sans Git. Dans `<données>/history/<clé du chemin>/`,
//! sous le nom « notes (2026-12-10 15h30m12s).md » (lisible dans un onglet, extension gardée
//! pour la coloration).

use std::path::{Path, PathBuf};

/// Au-delà, pas de copie : un fichier de 250 Mo ne se recopie pas à chaque Ctrl+S.
const MAX_SIZE: u64 = 10 << 20;
/// Versions gardées par fichier (les plus anciennes partent).
const KEEP: usize = 50;

/// Dossier des versions d'un fichier. FNV-1a : stable d'une version de Notefast++ à l'autre.
pub fn dir(root: &Path, file: &Path) -> PathBuf {
    let key = file.to_string_lossy().to_lowercase();
    let h = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    root.join("history").join(format!("{h:016x}"))
}

/// Les versions, la plus récente d'abord : (fichier, « 2026-12-10 15:30:12 », taille).
pub fn list(root: &Path, file: &Path) -> Vec<(PathBuf, String, u64)> {
    let mut v: Vec<_> = std::fs::read_dir(dir(root, file))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_string_lossy().into_owned();
            let stamp = name.rsplit_once(" (")?.1.split_once(')')?.0.replace('h', ":").replace('m', ":").replace('s', "");
            Some((p, stamp, e.metadata().ok()?.len()))
        })
        .collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v
}

/// Copie `file` tel qu'il est sur le disque (encodage compris), sauf s'il est identique à la
/// dernière version. `stamp` : « 2026-12-10 15h30m12s ».
pub fn snapshot(root: &Path, file: &Path, stamp: &str) -> std::io::Result<()> {
    if std::fs::metadata(file)?.len() > MAX_SIZE {
        return Ok(());
    }
    let bytes = std::fs::read(file)?;
    let old = list(root, file);
    if old.first().is_some_and(|l| std::fs::read(&l.0).is_ok_and(|b| b == bytes)) {
        return Ok(());
    }
    let d = dir(root, file);
    std::fs::create_dir_all(&d)?;
    std::fs::write(d.join("path.txt"), file.to_string_lossy().as_bytes())?;
    let stem = file.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let ext = file.extension().map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
    std::fs::write(d.join(format!("{stem} ({stamp}){ext}")), bytes)?;
    for (p, _, _) in old.iter().skip(KEEP - 1) {
        let _ = std::fs::remove_file(p);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_kept_deduplicated_and_pruned() {
        let root = std::env::temp_dir().join(format!("notefast_hist_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let f = root.join("a b.txt");
        std::fs::write(&f, "un").unwrap();
        snapshot(&root, &f, "2026-12-10 10h00m00s").unwrap();
        snapshot(&root, &f, "2026-12-10 10h00m05s").unwrap(); // identique : rien
        std::fs::write(&f, "deux").unwrap();
        snapshot(&root, &f, "2026-12-10 10h01m00s").unwrap();
        let l = list(&root, &f);
        assert_eq!(l.iter().map(|e| e.1.as_str()).collect::<Vec<_>>(), ["2026-12-10 10:01:00", "2026-12-10 10:00:00"]);
        assert_eq!(std::fs::read_to_string(&l[1].0).unwrap(), "un");
        assert!(l[0].0.file_name().unwrap().to_string_lossy().ends_with(").txt"));
        for i in 0..60 {
            std::fs::write(&f, format!("v{i}")).unwrap();
            snapshot(&root, &f, &format!("2026-12-11 10h{i:02}m00s")).unwrap();
        }
        let l = list(&root, &f);
        assert_eq!((l.len(), l[0].1.as_str()), (KEEP, "2026-12-11 10:59:00"));
        assert_eq!(dir(&root, &f), dir(&root, &PathBuf::from(f.to_string_lossy().to_uppercase())));
        let _ = std::fs::remove_dir_all(&root);
    }
}
