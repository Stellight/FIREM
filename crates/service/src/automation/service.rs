use super::*;
use std::{
    ffi::OsString,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, OnceLock,
    },
};
use windows_service::{
    define_windows_service,
    service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType,
    },
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
};

static PATHS: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();
const NAME: &str = "FIREM";
define_windows_service!(ffi_main, main);

pub fn start(root: &Path, data: &Path) -> std::result::Result<(), Box<dyn std::error::Error>> {
    PATHS
        .set((root.into(), data.into()))
        .map_err(|_| "服务已启动")?;
    service_dispatcher::start(NAME, ffi_main)?;
    Ok(())
}

#[derive(Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Identity {
    service_logon: bool,
    elevated: bool,
    administrator: bool,
    system: bool,
    network_service: bool,
    local_service: bool,
}

impl Identity {
    fn allowed(&self) -> bool {
        self.service_logon
            && !(self.elevated || self.administrator || self.system || self.network_service)
    }
}

fn identity() -> Option<Identity> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Security::*,
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    fn member(kind: WELL_KNOWN_SID_TYPE) -> Option<bool> {
        let mut sid = [0u32; SECURITY_MAX_SID_SIZE as usize / 4];
        let mut size = SECURITY_MAX_SID_SIZE;
        let mut enabled = 0;
        // A null token checks the effective identity of this service thread.
        unsafe {
            if CreateWellKnownSid(
                kind,
                std::ptr::null_mut(),
                sid.as_mut_ptr().cast(),
                &mut size,
            ) == 0
                || CheckTokenMembership(std::ptr::null_mut(), sid.as_mut_ptr().cast(), &mut enabled)
                    == 0
            {
                return None;
            }
        }
        Some(enabled != 0)
    }
    let mut token = std::ptr::null_mut();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut n = 0;
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            std::mem::size_of_val(&elevation) as u32,
            &mut n,
        );
        CloseHandle(token);
        if ok == 0 {
            return None;
        }
    }
    Some(Identity {
        service_logon: member(WinServiceSid)?,
        elevated: elevation.TokenIsElevated != 0,
        administrator: member(WinBuiltinAdministratorsSid)?,
        system: member(WinLocalSystemSid)?,
        network_service: member(WinNetworkServiceSid)?,
        local_service: member(WinLocalServiceSid)?,
    })
}

pub(crate) fn preflight(root: &Path, data: &Path) -> Value {
    let account = identity();
    let allowed = account.as_ref().is_some_and(Identity::allowed);
    let result = worker::prepare(root, data, "service");
    let issue = match result.err() {
        None => None,
        Some(STALE) => Some("mode"),
        Some(BUSY) => Some("lock"),
        Some(PATH) => Some("workspace"),
        _ => Some("index"),
    };
    json!({"identity":account,"identityAllowed":allowed,"environmentIssue":issue,"ready":allowed&&issue.is_none()})
}

fn main(_: Vec<OsString>) {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let Ok(handle) = service_control_handler::register(NAME, move |event| match event {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            flag.store(true, Ordering::Release);
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    }) else {
        return;
    };
    let status = |state, code| ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted: if state == ServiceState::Running {
            ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN
        } else {
            ServiceControlAccept::empty()
        },
        exit_code: ServiceExitCode::Win32(code),
        checkpoint: 0,
        wait_hint: Duration::ZERO,
        process_id: None,
    };
    let Some((root, data)) = PATHS.get() else {
        return;
    };
    if !identity().is_some_and(|account| account.allowed()) {
        let _ = handle.set_service_status(status(ServiceState::Stopped, 5));
        return;
    }
    let _ = handle.set_service_status(ServiceStatus {
        wait_hint: Duration::from_secs(15),
        checkpoint: 1,
        ..status(ServiceState::StartPending, 0)
    });
    let prepared = match worker::prepare(root, data, "service") {
        Ok(prepared) => prepared,
        Err(error) => {
            let code = match error {
                BUSY => 32,
                STALE => 1058,
                PATH => 5,
                _ => 13,
            };
            let _ = handle.set_service_status(status(ServiceState::Stopped, code));
            return;
        }
    };
    if handle
        .set_service_status(status(ServiceState::Running, 0))
        .is_err()
    {
        return;
    }
    let code = match worker::run(root, prepared, "service", stop) {
        Ok(()) => 0,
        Err(_) => 1066,
    };
    let _ = handle.set_service_status(status(ServiceState::Stopped, code));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_service_logon_and_reject_privileged_identities() {
        let restricted = || Identity {
            service_logon: true,
            ..Identity::default()
        };
        assert!(restricted().allowed());
        assert!(Identity {
            local_service: true,
            ..restricted()
        }
        .allowed());
        for denied in [
            Identity::default(),
            Identity {
                local_service: true,
                ..Identity::default()
            },
            Identity {
                system: true,
                ..restricted()
            },
            Identity {
                administrator: true,
                ..restricted()
            },
            Identity {
                network_service: true,
                ..restricted()
            },
            Identity {
                elevated: true,
                ..restricted()
            },
        ] {
            assert!(!denied.allowed())
        }
    }
}
