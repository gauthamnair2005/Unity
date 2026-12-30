//! Real Linux PAM authentication & session management via `libpam.so.0` (`libloading`).
//! Zero external PAM crate dependencies — works identically across Ubuntu, Debian, Fedora, Arch.

use libloading::{Library, Symbol};
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::ptr;

const PAM_SUCCESS: c_int = 0;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_ERROR_MSG: c_int = 3;
const PAM_TEXT_INFO: c_int = 4;
const PAM_ESTABLISH_CRED: c_int = 0x0002;
const PAM_DELETE_CRED: c_int = 0x0004;

#[repr(C)]
struct PamMessage {
    msg_style: c_int,
    msg: *const c_char,
}

#[repr(C)]
struct PamResponse {
    resp: *mut c_char,
    resp_retcode: c_int,
}

#[repr(C)]
struct PamConv {
    conv: extern "C" fn(
        num_msg: c_int,
        msg: *mut *const PamMessage,
        resp: *mut *mut PamResponse,
        appdata_ptr: *mut c_void,
    ) -> c_int,
    appdata_ptr: *mut c_void,
}

struct ConvState {
    username: String,
    password: String,
    last_error: String,
}

extern "C" {
    fn calloc(nmemb: usize, size: usize) -> *mut c_void;
    fn strdup(s: *const c_char) -> *mut c_char;
}

extern "C" fn union_pam_conv(
    num_msg: c_int,
    msg: *mut *const PamMessage,
    resp: *mut *mut PamResponse,
    appdata_ptr: *mut c_void,
) -> c_int {
    if num_msg <= 0 || msg.is_null() || resp.is_null() || appdata_ptr.is_null() {
        return 19; // PAM_CONV_ERR
    }
    unsafe {
        let state = &mut *(appdata_ptr as *mut ConvState);
        let responses = calloc(num_msg as usize, std::mem::size_of::<PamResponse>()) as *mut PamResponse;
        if responses.is_null() {
            return 5; // PAM_BUF_ERR
        }
        for i in 0..(num_msg as isize) {
            let m_ptr = *msg.offset(i);
            if m_ptr.is_null() {
                continue;
            }
            let m = &*m_ptr;
            let r = &mut *responses.offset(i);
            r.resp = ptr::null_mut();
            r.resp_retcode = 0;
            match m.msg_style {
                PAM_PROMPT_ECHO_OFF => {
                    if let Ok(cs) = CString::new(state.password.as_str()) {
                        r.resp = strdup(cs.as_ptr());
                    }
                }
                PAM_PROMPT_ECHO_ON => {
                    if let Ok(cs) = CString::new(state.username.as_str()) {
                        r.resp = strdup(cs.as_ptr());
                    }
                }
                PAM_ERROR_MSG | PAM_TEXT_INFO => {
                    if !m.msg.is_null() {
                        state.last_error = CStr::from_ptr(m.msg).to_string_lossy().to_string();
                    }
                }
                _ => {}
            }
        }
        *resp = responses;
    }
    PAM_SUCCESS
}

type PamStartFn = unsafe extern "C" fn(*const c_char, *const c_char, *const PamConv, *mut *mut c_void) -> c_int;
type PamBasicFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type PamPutEnvFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;
type PamStrErrorFn = unsafe extern "C" fn(*mut c_void, c_int) -> *const c_char;
type PamGetEnvListFn = unsafe extern "C" fn(*mut c_void) -> *mut *mut c_char;

pub struct PamSession {
    lib: Library,
    handle: *mut c_void,
    session_opened: bool,
    creds_set: bool,
}

// SAFETY: PamSession owns its libpam handle exclusively and is never accessed concurrently.
unsafe impl Send for PamSession {}

fn load_libpam() -> Result<Library, String> {
    for cand in ["libpam.so.0", "libpam.so", "/lib/x86_64-linux-gnu/libpam.so.0", "/usr/lib/x86_64-linux-gnu/libpam.so.0"] {
        if let Ok(lib) = unsafe { Library::new(cand) } {
            return Ok(lib);
        }
    }
    Err("Unable to load libpam.so.0".to_string())
}

fn pam_err_str(lib: &Library, handle: *mut c_void, code: c_int) -> String {
    unsafe {
        if let Ok(f) = lib.get::<Symbol<PamStrErrorFn>>(b"pam_strerror\0") {
            let p = f(handle, code);
            if !p.is_null() {
                return CStr::from_ptr(p).to_string_lossy().to_string();
            }
        }
    }
    format!("PAM error {code}")
}

impl PamSession {
    /// Authenticates `username` + `password` against PAM service `"union"` (falling back to `"login"`).
    pub fn authenticate(username: &str, password: &str, skip_password_check: bool) -> Result<Self, String> {
        let lib = load_libpam()?;
        let service = if std::path::Path::new("/etc/pam.d/union").exists() {
            "union"
        } else if std::path::Path::new("/etc/pam.d/unity-dm").exists() {
            "unity-dm"
        } else {
            "login"
        };

        let c_service = CString::new(service).map_err(|_| "Invalid service name")?;
        let c_user = CString::new(username).map_err(|_| "Invalid username")?;

        let mut conv_state = Box::new(ConvState {
            username: username.to_string(),
            password: password.to_string(),
            last_error: String::new(),
        });
        let conv = PamConv {
            conv: union_pam_conv,
            appdata_ptr: (&mut *conv_state as *mut ConvState) as *mut c_void,
        };

        let mut handle: *mut c_void = ptr::null_mut();
        unsafe {
            let pam_start: Symbol<PamStartFn> = lib
                .get(b"pam_start\0")
                .map_err(|e| format!("pam_start missing: {e}"))?;
            let rc = pam_start(c_service.as_ptr(), c_user.as_ptr(), &conv, &mut handle);
            if rc != PAM_SUCCESS || handle.is_null() {
                return Err(format!("pam_start failed: {}", pam_err_str(&lib, handle, rc)));
            }

            if !skip_password_check {
                let pam_auth: Symbol<PamBasicFn> = lib
                    .get(b"pam_authenticate\0")
                    .map_err(|e| format!("pam_authenticate missing: {e}"))?;
                let rc = pam_auth(handle, 0);
                if rc != PAM_SUCCESS {
                    let msg = if !conv_state.last_error.is_empty() {
                        conv_state.last_error.clone()
                    } else {
                        pam_err_str(&lib, handle, rc)
                    };
                    if let Ok(pam_end) = lib.get::<Symbol<PamBasicFn>>(b"pam_end\0") {
                        pam_end(handle, rc);
                    }
                    return Err(msg);
                }
            }

            let pam_acct: Symbol<PamBasicFn> = lib
                .get(b"pam_acct_mgmt\0")
                .map_err(|e| format!("pam_acct_mgmt missing: {e}"))?;
            let rc = pam_acct(handle, 0);
            if rc != PAM_SUCCESS {
                let msg = pam_err_str(&lib, handle, rc);
                if let Ok(pam_end) = lib.get::<Symbol<PamBasicFn>>(b"pam_end\0") {
                    pam_end(handle, rc);
                }
                return Err(msg);
            }
        }

        // Wipe plaintext password from memory
        conv_state.password.clear();

        Ok(Self {
            lib,
            handle,
            session_opened: false,
            creds_set: false,
        })
    }

    pub fn put_env(&mut self, key: &str, val: &str) {
        if self.handle.is_null() {
            return;
        }
        if let Ok(entry) = CString::new(format!("{key}={val}")) {
            unsafe {
                if let Ok(f) = self.lib.get::<Symbol<PamPutEnvFn>>(b"pam_putenv\0") {
                    let _ = f(self.handle, entry.as_ptr());
                }
            }
        }
    }

    pub fn open_session(&mut self) -> Result<(), String> {
        unsafe {
            let pam_setcred: Symbol<PamBasicFn> = self
                .lib
                .get(b"pam_setcred\0")
                .map_err(|e| format!("pam_setcred missing: {e}"))?;
            let rc = pam_setcred(self.handle, PAM_ESTABLISH_CRED);
            if rc != PAM_SUCCESS {
                return Err(format!("pam_setcred failed: {}", pam_err_str(&self.lib, self.handle, rc)));
            }
            self.creds_set = true;

            let pam_open: Symbol<PamBasicFn> = self
                .lib
                .get(b"pam_open_session\0")
                .map_err(|e| format!("pam_open_session missing: {e}"))?;
            let rc = pam_open(self.handle, 0);
            if rc != PAM_SUCCESS {
                return Err(format!("pam_open_session failed: {}", pam_err_str(&self.lib, self.handle, rc)));
            }
            self.session_opened = true;
        }
        Ok(())
    }

    pub fn env_vars(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        unsafe {
            if let Ok(f) = self.lib.get::<Symbol<PamGetEnvListFn>>(b"pam_getenvlist\0") {
                let list = f(self.handle);
                if !list.is_null() {
                    let mut idx = 0isize;
                    loop {
                        let p = *list.offset(idx);
                        if p.is_null() {
                            break;
                        }
                        let s = CStr::from_ptr(p).to_string_lossy();
                        if let Some((k, v)) = s.split_once('=') {
                            out.push((k.to_string(), v.to_string()));
                        }
                        idx += 1;
                    }
                }
            }
        }
        out
    }

    pub fn close(&mut self) {
        if self.handle.is_null() {
            return;
        }
        unsafe {
            if self.session_opened {
                if let Ok(f) = self.lib.get::<Symbol<PamBasicFn>>(b"pam_close_session\0") {
                    let _ = f(self.handle, 0);
                }
                self.session_opened = false;
            }
            if self.creds_set {
                if let Ok(f) = self.lib.get::<Symbol<PamBasicFn>>(b"pam_setcred\0") {
                    let _ = f(self.handle, PAM_DELETE_CRED);
                }
                self.creds_set = false;
            }
            if let Ok(f) = self.lib.get::<Symbol<PamBasicFn>>(b"pam_end\0") {
                let _ = f(self.handle, PAM_SUCCESS);
            }
        }
        self.handle = ptr::null_mut();
    }
}

impl Drop for PamSession {
    fn drop(&mut self) {
        self.close();
    }
}
