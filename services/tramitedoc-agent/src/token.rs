//! Token del gRPC local: aleatorio en cada arranque, guardado en un archivo
//! que solo puede leer el usuario actual.

use std::io::Write;
use std::path::Path;

pub fn generate() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("fuente de aleatoriedad del SO");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn write(path: &Path, token: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    // En Windows hereda la ACL de %LOCALAPPDATA%, que ya es privada del usuario.
    let mut f = opts.open(path)?;
    f.write_all(token.as_bytes())
}

#[cfg(test)]
mod tests {
    #[test]
    fn tokens_are_random_hex() {
        let (a, b) = (super::generate(), super::generate());
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }
}
