//! Windows integration (session single instance, console session, shell open, foreground; no-ops elsewhere); sole `unsafe` FFI module.

/// `CREATE_NO_WINDOW`: spawn processes without a visible console.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Named mutex kept open until the process exits (the kernel frees it then); the handle is stored only as a number.
pub struct SingleInstance {
    #[cfg(windows)]
    _handle: usize,
}

/// Prevents two agents in one user session (no `Global\` prefix, so the name is session-scoped); `None` if another instance runs.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn acquire_single_instance(name: &str) -> Option<SingleInstance> {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let wide = to_wide(name);
    // SAFETY: `wide` is NUL-terminated and lives for the whole call.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
    // SAFETY: no preconditions.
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

/// Is this process in the active console session? The TCP port is global, so on user switch the old agent must free it; `true` when unsure.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn is_console_session_active() -> bool {
    use windows_sys::Win32::System::RemoteDesktop::{
        ProcessIdToSessionId, WTSGetActiveConsoleSessionId,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    // SAFETY: no pointers except `session`, which points to a local variable.
    unsafe {
        let active = WTSGetActiveConsoleSessionId();
        if active == u32::MAX {
            return true; // no console session assigned (transient)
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

/// Lets the next window that opens take the focus.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn allow_foreground() {
    // SAFETY: no preconditions; ASFW_ANY = u32::MAX.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX);
    }
}

#[cfg(not(windows))]
pub fn allow_foreground() {}

/// Opens a file with its associated application (equivalent to `os.startfile`).
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn shell_open(path: &std::path::Path) -> td_domain::Result<()> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let verb = to_wide("open");
    let file = to_wide(&path.to_string_lossy());
    // SAFETY: NUL-terminated strings that live for the whole call; the rest are null.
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
