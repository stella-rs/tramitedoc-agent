//! Validación de rutas que llegan de los clientes.
//!
//! El agente Python concatenaba `filename`, `subfolder` y `year` a
//! `documents_path` sin validar, lo que permitía salir de la carpeta con `..`.
//! Aquí solo se aceptan rutas relativas formadas por componentes normales.

use std::path::{Component, Path, PathBuf};

use crate::{DomainError, Result};

/// Une `base` con `relative` si `relative` no puede escapar de `base`.
pub fn join_inside(base: &Path, relative: &str) -> Result<PathBuf> {
    if relative.contains('\0') {
        return Err(not_allowed(relative));
    }
    // En todas las plataformas se trata `\` como separador: un cliente Windows
    // puede enviar `2026\\TEMP`, y en Unix `..\\x` no debe colarse.
    let normalized = relative.replace('\\', "/");
    let rel = Path::new(&normalized);
    let mut out = base.to_path_buf();
    for component in rel.components() {
        match component {
            Component::Normal(part) => {
                // `C:algo` en Windows se interpreta como relativo a la unidad.
                if part.to_string_lossy().contains(':') {
                    return Err(not_allowed(relative));
                }
                out.push(part);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(not_allowed(relative));
            }
        }
    }
    Ok(out)
}

fn not_allowed(path: &str) -> DomainError {
    DomainError::invalid(format!("Ruta no permitida: {path:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_nested_relative_paths() {
        let base = Path::new("/docs");
        assert_eq!(
            join_inside(base, "2026/a.pdf").unwrap(),
            Path::new("/docs/2026/a.pdf")
        );
        assert_eq!(
            join_inside(base, "2026\\b.pdf").unwrap(),
            Path::new("/docs/2026/b.pdf")
        );
        assert_eq!(
            join_inside(base, "./x.pdf").unwrap(),
            Path::new("/docs/x.pdf")
        );
        assert_eq!(join_inside(base, "").unwrap(), Path::new("/docs"));
        assert_eq!(
            join_inside(base, "contrato[F].pdf").unwrap(),
            Path::new("/docs/contrato[F].pdf")
        );
    }

    #[test]
    fn rejects_escapes() {
        let base = Path::new("/docs");
        for bad in [
            "../x",
            "a/../../x",
            "/etc/passwd",
            "..\\x",
            "C:\\Windows",
            "C:x",
            "a\0b",
        ] {
            assert!(
                join_inside(base, bad).is_err(),
                "{bad:?} debería rechazarse"
            );
        }
    }
}
