//! Integración con Windows: instancia única por sesión, sesión de consola
//! activa, abrir archivos con el shell y permitir que la app abierta pase al
//! frente. En otras plataformas son no-ops.
//!
//! Único módulo del workspace con `unsafe`: llamadas FFI a la API de Windows.

/// `CREATE_NO_WINDOW`: lanzar procesos sin consola visible.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Mutex con nombre. Se mantiene abierto hasta que el proceso termina (el
/// kernel lo libera entonces); el handle se guarda solo como número.
pub struct SingleInstance {
    #[cfg(windows)]
    _handle: usize,
}

/// Evita dos agentes en la misma sesión de usuario. El nombre sin prefijo
/// `Global\` vive en el espacio de la sesión: dos usuarios no compiten.
/// Devuelve `None` si ya hay otra instancia.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn acquire_single_instance(name: &str) -> Option<SingleInstance> {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let wide = to_wide(name);
    // SAFETY: `wide` termina en NUL y vive durante la llamada.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
    // SAFETY: sin precondiciones.
    let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if handle.is_null() || already {
        None
    } else {
        Some(SingleInstance {
            _handle: handle as usize,
        })
    }
}

#[cfg(not(windows))]
pub fn acquire_single_instance(_name: &str) -> Option<SingleInstance> {
    Some(SingleInstance {})
}

/// ¿Este proceso pertenece a la sesión de consola activa? En Windows el puerto
/// TCP es global: cuando el usuario cambia de cuenta, el agente de la sesión
/// anterior debe liberar el puerto. Ante cualquier duda devuelve `true`.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn is_console_session_active() -> bool {
    use windows_sys::Win32::System::RemoteDesktop::{
        ProcessIdToSessionId, WTSGetActiveConsoleSessionId,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    // SAFETY: llamadas sin punteros salvo `session`, que apunta a una variable local.
    unsafe {
        let active = WTSGetActiveConsoleSessionId();
        if active == u32::MAX {
            return true; // sin sesión de consola asignada (transitorio)
        }
        let mut session = 0u32;
        if ProcessIdToSessionId(GetCurrentProcessId(), &mut session) == 0 {
            return true;
        }
        session == active
    }
}

#[cfg(not(windows))]
pub fn is_console_session_active() -> bool {
    true
}

/// Permite que la próxima ventana que se abra robe el foco.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn allow_foreground() {
    // SAFETY: sin precondiciones; ASFW_ANY = u32::MAX.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX);
    }
}

#[cfg(not(windows))]
pub fn allow_foreground() {}

/// Abre un archivo con la aplicación asociada (equivalente a `os.startfile`).
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn shell_open(path: &std::path::Path) -> td_domain::Result<()> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let verb = to_wide("open");
    let file = to_wide(&path.to_string_lossy());
    // SAFETY: cadenas terminadas en NUL que viven durante la llamada; el resto, nulos.
    let code = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(td_domain::DomainError::internal(format!(
            "No se pudo abrir {} (ShellExecute {code})",
            path.display()
        )))
    }
}

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
