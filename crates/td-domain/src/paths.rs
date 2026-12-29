//! Client path validation: 1.x joined paths unchecked (`..` escaped); only plain relative components are accepted.

use std::path::{Component, Path, PathBuf};

use crate::{DomainError, Result};

/// Joins `base` with `relative` only if `relative` cannot escape `base`.
pub fn join_inside(base: &Path, relative: &str) -> Result<PathBuf> {
    if relative.contains('\0') {
        return Err(not_allowed(relative));
    }
    // `\` is a separator everywhere: Windows clients send `2026\\TEMP`, and `..\\x` must not slip through on Unix.
    let normalized = relative.replace('\\', "/");
    let rel = Path::new(&normalized);
    let mut out = base.to_path_buf();
    for component in rel.components() {
        match component {
            Component::Normal(part) => {
                // On Windows `C:foo` is relative to the drive.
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

/// Types the agent writes to disk and opens. Web pages choose the name and the content: anything the
/// system would run (`.exe`, `.bat`, `.hta`, `.lnk`, `.command`…) must never be in this list.
const DOCUMENT_TYPES: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "rtf", "txt", "csv",
    "png", "jpg", "jpeg",
];

/// Refuses a file name that is not a document.
pub fn check_document_type(filename: &str) -> Result<()> {
    let is_document = filename.rsplit_once('.').is_some_and(|(_, extension)| {
        DOCUMENT_TYPES
            .iter()
            .any(|t| extension.eq_ignore_ascii_case(t))
    });
    if is_document {
        Ok(())
    } else {
        Err(DomainError::forbidden(format!(
            "Tipo de archivo no permitido: {filename:?} (solo documentos: {})",
            DOCUMENT_TYPES.join(", ")
        )))
    }
}

/// Whether the absolute `path` is `base` or something under it, without `..`.
pub fn is_inside(base: &Path, path: &str) -> bool {
    Path::new(path)
        .strip_prefix(base)
        .is_ok_and(|rest| rest.components().all(|c| matches!(c, Component::Normal(_))))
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
    fn only_documents_are_opened() {
        for good in [
            "a.pdf",
            "INFORME.DOCX",
            "contrato[F].pdf",
            "v1.2.xlsx",
            "logo.png",
        ] {
            assert!(check_document_type(good).is_ok(), "{good}");
        }
        for bad in [
            "a.exe",
            "a.pdf.exe",
            "a.bat",
            "a.cmd",
            "a.hta",
            "a.lnk",
            "a.url",
            "a.ps1",
            "a.vbs",
            "a.js",
            "a.scr",
            "a.command",
            "a.app",
            "a.desktop",
            "a.docm",
            "a.html",
            "a.svg",
            "a.exe.",
            "a.exe ",
            "a.pdf ",
            "a.pdf.",
            "a.pdf/x",
            "pdf",
            "",
            "a\u{202e}fdp.exe",
        ] {
            assert!(check_document_type(bad).is_err(), "{bad:?} no debe abrirse");
        }
    }

    #[test]
    fn knows_what_is_inside_a_folder() {
        let base = Path::new("/docs/TDOCUMENTOS");
        assert!(is_inside(base, "/docs/TDOCUMENTOS/TEMP/a.pdf"));
        for out in [
            "/etc/passwd",
            "/docs/TDOCUMENTOS-otro/a.pdf",
            "/docs/TDOCUMENTOS/../secreto.pdf",
            "TEMP/a.pdf",
            "\\\\servidor\\compartido\\a.pdf",
            "",
        ] {
            assert!(!is_inside(base, out), "{out:?}");
        }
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
