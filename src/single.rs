//! Instance unique, comme Notepad++ : une deuxième copie (double-clic sur un fichier) transmet
//! ses fichiers à la fenêtre déjà ouverte puis quitte. Sans ça, deux copies restaureraient la
//! même session et effaceraient mutuellement leurs sauvegardes de secours.
//!
//! Verrou : fichier ouvert en exclusif. Transmission : port TCP local + jeton aléatoire (écrits
//! dans le dossier de données de l'utilisateur), pour qu'un autre programme ne puisse rien injecter.

use std::fs::{File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub enum Start {
    /// Première copie : garde le verrou, reçoit les fichiers des suivantes.
    Primary { _lock: File, rx: Receiver<Vec<PathBuf>>, wake: Arc<Mutex<Option<eframe::egui::Context>>> },
    /// Les fichiers ont été confiés à la copie déjà ouverte : quitter.
    Forwarded,
    /// Une autre copie tourne mais ne répond pas : fonctionner sans session (pas de risque de perte).
    Standalone,
}

fn lock(dir: &Path) -> std::io::Result<File> {
    let mut o = OpenOptions::new();
    o.write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(0); // aucun partage : un second open échoue tant que la 1re copie vit
    }
    o.open(dir.join("instance.lock"))
}

pub fn start(dir: &Path, paths: &[PathBuf]) -> Start {
    let _ = std::fs::create_dir_all(dir);
    let info = dir.join("instance.port");
    let Ok(lock) = lock(dir) else {
        return match forward(&info, paths) {
            Ok(()) => Start::Forwarded,
            Err(_) => Start::Standalone,
        };
    };
    let (tx, rx) = channel();
    let wake: Arc<Mutex<Option<eframe::egui::Context>>> = Arc::default();
    if let Ok(listener) = TcpListener::bind("127.0.0.1:0") {
        let token = format!("{:016x}", std::collections::hash_map::RandomState::new().build_hasher().finish() ^ std::process::id() as u64);
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let _ = std::fs::write(&info, format!("{port} {token}"));
        let w = wake.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if let Some(paths) = receive(stream, &token) {
                    let _ = tx.send(paths);
                    if let Some(ctx) = w.lock().unwrap().as_ref() {
                        ctx.request_repaint();
                    }
                }
            }
        });
    }
    Start::Primary { _lock: lock, rx, wake }
}

fn receive(s: TcpStream, token: &str) -> Option<Vec<PathBuf>> {
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut msg = String::new();
    s.take(1 << 20).read_to_string(&mut msg).ok()?;
    let mut lines = msg.lines();
    (lines.next()? == token).then(|| lines.filter(|l| !l.is_empty()).map(PathBuf::from).collect())
}

fn forward(info: &Path, paths: &[PathBuf]) -> std::io::Result<()> {
    let s = std::fs::read_to_string(info)?;
    let (port, token) = s.split_once(' ').ok_or_else(|| std::io::Error::other("instance.port invalide"))?;
    let addr = format!("127.0.0.1:{port}").parse().map_err(std::io::Error::other)?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(1))?;
    let mut msg = format!("{token}\n");
    for p in paths {
        msg += &std::path::absolute(p).unwrap_or_else(|_| p.clone()).to_string_lossy();
        msg.push('\n');
    }
    stream.write_all(msg.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_instance_forwards_paths() {
        let dir = std::env::temp_dir().join(format!("notefast_single_{}", std::process::id()));
        let Start::Primary { rx, _lock: _keep, .. } = start(&dir, &[]) else { panic!("1re copie") };
        assert!(matches!(start(&dir, &[PathBuf::from("C:\\a b.txt")]), Start::Forwarded));
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), vec![PathBuf::from("C:\\a b.txt")]);
        // Un intrus sans le bon jeton est ignoré.
        let info = std::fs::read_to_string(dir.join("instance.port")).unwrap();
        let port = info.split(' ').next().unwrap();
        let mut s = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        s.write_all(b"mauvais\nC:\\evil.txt\n").unwrap();
        drop(s);
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    }
}
