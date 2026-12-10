//! Fichiers chiffrés par mot de passe : AES-256-GCM, clé tirée du mot de passe par
//! PBKDF2-HMAC-SHA256 (600 000 tours, sel aléatoire). Format :
//! `NFENC1` + sel (16 octets) + nonce (12) + texte chiffré avec son étiquette (16).
//! Un mauvais mot de passe ou un fichier altéré échoue au déchiffrement (étiquette GCM).

use aes_gcm::aead::Aead;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};

const MAGIC: &[u8] = b"NFENC1";
const ROUNDS: u32 = 600_000;

pub fn is_encrypted(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

/// Les premiers octets du fichier seulement : ouvrir un gros fichier ne le lit pas deux fois.
pub fn is_encrypted_file(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 6];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && is_encrypted(&head)
}

fn key(password: &str, salt: &[u8]) -> Aes256Gcm {
    let mut k = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password.as_bytes(), salt, ROUNDS, &mut k);
    Aes256Gcm::new_from_slice(&k).expect("clé de 32 octets")
}

/// Octets aléatoires du générateur de Windows.
fn random<const N: usize>() -> [u8; N] {
    use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    let mut b = [0u8; N];
    unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().expect("BCryptGenRandom");
    b
}

pub fn encrypt(plain: &[u8], password: &str) -> Vec<u8> {
    let (salt, nonce) = (random::<16>(), random::<12>());
    let body = key(password, &salt).encrypt(Nonce::from_slice(&nonce), plain).expect("chiffrement AES-GCM");
    [MAGIC, &salt, &nonce, &body].concat()
}

/// None : mauvais mot de passe, ou fichier abîmé.
pub fn decrypt(data: &[u8], password: &str) -> Option<Vec<u8>> {
    let rest = data.strip_prefix(MAGIC)?;
    if rest.len() < 16 + 12 + 16 {
        return None;
    }
    let (salt, rest) = rest.split_at(16);
    let (nonce, body) = rest.split_at(12);
    key(password, salt).decrypt(Nonce::from_slice(nonce), body).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_wrong_password_and_tampering() {
        let c = encrypt("secret é\r\n".as_bytes(), "mot de passe");
        assert!(is_encrypted(&c) && !c.windows(6).any(|w| w == b"secret"));
        assert_eq!(decrypt(&c, "mot de passe").unwrap(), "secret é\r\n".as_bytes());
        assert!(decrypt(&c, "Mot de passe").is_none());
        let mut bad = c.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(decrypt(&bad, "mot de passe").is_none());
        assert!(decrypt(b"NFENC1court", "x").is_none());
        // Sel et nonce neufs à chaque fois : deux chiffrements du même texte diffèrent.
        assert_ne!(encrypt(b"a", "p"), encrypt(b"a", "p"));
    }
}
