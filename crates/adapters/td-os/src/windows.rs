//! Windows integration (single instance, console session, shell open, focus; no-ops elsewhere); sole FFI module.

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

/// In the active console session? The port is global, so the old agent frees it on user switch; `true` if unsure.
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

/// Publisher (signer certificate's simple name) of a file with a valid Authenticode signature; `None` if unsigned or invalid.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn authenticode_publisher(path: &std::path::Path) -> Option<String> {
    use windows_sys::Win32::Security::Cryptography::{
        CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW,
    };
    use windows_sys::Win32::Security::WinTrust::{
        WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_FILE_INFO, WTD_CHOICE_FILE,
        WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY,
        WTD_UI_NONE, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
    };
    let wide = to_wide(&path.to_string_lossy());
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide.as_ptr(),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        // Offline-safe: the chain must reach a trusted root; revocation is not fetched (the update may run without proxy access to CRLs).
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwProvFlags: WTD_REVOCATION_CHECK_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    data.Anonymous.pFile = &mut file;
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: `data`, `file` and `wide` outlive both calls; the state is closed with WTD_STATEACTION_CLOSE below.
    unsafe {
        let status = WinVerifyTrust(
            std::ptr::null_mut(),
            &mut action,
            (&mut data as *mut WINTRUST_DATA).cast(),
        );
        let mut name = None;
        if status == 0 {
            let prov = WTHelperProvDataFromStateData(data.hWVTStateData);
            let signer = if prov.is_null() {
                std::ptr::null_mut()
            } else {
                WTHelperGetProvSignerFromChain(prov, 0, 0, 0)
            };
            if !signer.is_null() && (*signer).csCertChain > 0 && !(*signer).pasCertChain.is_null() {
                let cert = (*(*signer).pasCertChain).pCert;
                let mut buf = [0u16; 512];
                let len = CertGetNameStringW(
                    cert,
                    CERT_NAME_SIMPLE_DISPLAY_TYPE,
                    0,
                    std::ptr::null(),
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                );
                if len > 1 {
                    name = Some(String::from_utf16_lossy(&buf[..len as usize - 1]));
                }
            }
        }
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(
            std::ptr::null_mut(),
            &mut action,
            (&mut data as *mut WINTRUST_DATA).cast(),
        );
        name
    }
}

#[cfg(not(windows))]
pub fn authenticode_publisher(_path: &std::path::Path) -> Option<String> {
    None
}

/// From a SYSTEM process (the updater), starts `exe` in the active console session as its user, with that user's environment.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn launch_in_console_session(exe: &std::path::Path) -> td_domain::Result<()> {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError};
    use windows_sys::Win32::System::Environment::{
        CreateEnvironmentBlock, DestroyEnvironmentBlock,
    };
    use windows_sys::Win32::System::RemoteDesktop::{
        WTSGetActiveConsoleSessionId, WTSQueryUserToken,
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW, PROCESS_INFORMATION, STARTUPINFOW,
    };
    let fail = |what: &str| {
        // SAFETY: no preconditions.
        let code = unsafe { GetLastError() };
        td_domain::DomainError::internal(format!("{what} falló (error {code})"))
    };
    // SAFETY: every pointer is to a local that outlives the call; handles and the environment block are released below.
    unsafe {
        let session = WTSGetActiveConsoleSessionId();
        if session == u32::MAX {
            return Ok(()); // nobody logged on: the logon task will start it
        }
        let mut token = std::ptr::null_mut();
        if WTSQueryUserToken(session, &mut token) == 0 {
            return Err(fail("WTSQueryUserToken"));
        }
        let mut env = std::ptr::null_mut();
        if CreateEnvironmentBlock(&mut env, token, 0) == 0 {
            CloseHandle(token);
            return Err(fail("CreateEnvironmentBlock"));
        }
        let app = to_wide(&exe.to_string_lossy());
        let mut cmd = to_wide(&format!("\"{}\"", exe.display()));
        let mut desktop = to_wide("winsta0\\default");
        let si = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: desktop.as_mut_ptr(),
            ..Default::default()
        };
        let mut pi = PROCESS_INFORMATION::default();
        let ok = CreateProcessAsUserW(
            token,
            app.as_ptr(),
            cmd.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
            env,
            std::ptr::null(),
            &si,
            &mut pi,
        );
        let result = if ok == 0 {
            Err(fail("CreateProcessAsUserW"))
        } else {
            Ok(())
        };
        if ok != 0 {
            CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
        }
        DestroyEnvironmentBlock(env);
        CloseHandle(token);
        result
    }
}

#[cfg(not(windows))]
pub fn launch_in_console_session(_exe: &std::path::Path) -> td_domain::Result<()> {
    Ok(())
}
