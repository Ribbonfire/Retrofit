//! Checks whether a file carries a valid Authenticode signature, and whose. This is Windows' own `WinVerifyTrust`, the
//! check Explorer and SmartScreen run, done offline (no revocation check, no download of a missing certificate). It
//! reads signatures embedded in the file, as Valve signs its DLLs, and Windows' own catalogs. A timestamped signature
//! stays valid after its certificate expires: Valve's certificate on the game's steam_api64.dll expired in 2024.
//!
//! The game loads neither wintrust.dll nor crypt32.dll at start, so the first check loads them from System32, the same
//! way WinHTTP is loaded (`crate::http`), and the core gains no static imports.

use std::ffi::{CStr, c_void};
use std::path::Path;
use std::ptr;

use retrofit_update::disk;
use windows_sys::Win32::Foundation::{HANDLE, HWND, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::Cryptography::{CERT_CONTEXT, CERT_NAME_SIMPLE_DISPLAY_TYPE};
use windows_sys::Win32::Security::WinTrust::{
    CRYPT_PROVIDER_SGNR, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0,
    WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_NONE,
    WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows_sys::core::{BOOL, GUID, PWSTR};

use crate::module;

type VerifyFn = unsafe extern "system" fn(HWND, *mut GUID, *mut c_void) -> i32;
type ProviderFn = unsafe extern "system" fn(HANDLE) -> *mut c_void;
type SignerFn = unsafe extern "system" fn(*mut c_void, u32, BOOL, u32) -> *mut CRYPT_PROVIDER_SGNR;
type NameFn =
    unsafe extern "system" fn(*const CERT_CONTEXT, u32, u32, *const c_void, PWSTR, u32) -> u32;

// The wintrust.dll and crypt32.dll functions the check calls. Both DLLs stay loaded for the life of the process.
struct Api {
    verify: VerifyFn,
    provider: ProviderFn,
    signer: SignerFn,
    name: NameFn,
}

impl Api {
    fn load() -> Result<Self, String> {
        let wintrust = module::system_dll("wintrust.dll")?;
        let crypt32 = module::system_dll("crypt32.dll")?;
        let missing = |name: &CStr| format!("Windows has no {}", name.to_string_lossy());
        // SAFETY: each type is that export's signature in wintrust.h and wincrypt.h.
        unsafe {
            Ok(Self {
                verify: module::export(wintrust, c"WinVerifyTrust").map_err(missing)?,
                provider: module::export(wintrust, c"WTHelperProvDataFromStateData")
                    .map_err(missing)?,
                signer: module::export(wintrust, c"WTHelperGetProvSignerFromChain")
                    .map_err(missing)?,
                name: module::export(crypt32, c"CertGetNameStringW").map_err(missing)?,
            })
        }
    }

    fn trust(&self, data: &mut WINTRUST_DATA) -> i32 {
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        // SAFETY: `data` and the file info and path it points to live through the call; INVALID_HANDLE_VALUE means no
        // window, so nothing is ever shown.
        unsafe {
            (self.verify)(
                INVALID_HANDLE_VALUE as HWND,
                &mut action,
                ptr::from_mut(data).cast(),
            )
        }
    }

    // The signer's name from the state a successful verify left in `data`.
    fn signer_name(&self, data: &WINTRUST_DATA) -> Result<String, String> {
        let no_signer = || "the signature names no signer".to_owned();
        // SAFETY: the state is the verify's own and stays alive until the close; each pointer is checked before use.
        let certificate = unsafe {
            let provider = (self.provider)(data.hWVTStateData);
            if provider.is_null() {
                return Err("the signature check kept no state".to_owned());
            }
            let signer = (self.signer)(provider, 0, 0, 0);
            if signer.is_null() || (*signer).csCertChain == 0 || (*signer).pasCertChain.is_null() {
                return Err(no_signer());
            }
            (*(*signer).pasCertChain).pCert
        };
        if certificate.is_null() {
            return Err(no_signer());
        }
        let mut name = [0_u16; 256];
        // SAFETY: `certificate` belongs to the verify's live state, and `name` is as long as the length passed.
        let written = unsafe {
            (self.name)(
                certificate,
                CERT_NAME_SIMPLE_DISPLAY_TYPE,
                0,
                ptr::null(),
                name.as_mut_ptr(),
                name.len() as u32,
            )
        } as usize;
        // The count includes the NUL; 1 is an empty name.
        Ok(String::from_utf16_lossy(
            &name[..written.saturating_sub(1).min(name.len())],
        ))
    }
}

/// The simple display name (the CN) of whoever signed `file`, if its signature, embedded or in a Windows catalog, is
/// valid and chains to a root this PC trusts.
pub fn signer(file: &Path) -> Result<String, String> {
    let api = Api::load()?;
    let path = disk::wide(file);
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: path.as_ptr(),
        hFile: ptr::null_mut(),
        pgKnownSubject: ptr::null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        pPolicyCallbackData: ptr::null_mut(),
        pSIPClientData: ptr::null_mut(),
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        hWVTStateData: ptr::null_mut(),
        pwszURLReference: ptr::null_mut(),
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE,
        dwUIContext: 0,
        pSignatureSettings: ptr::null_mut(),
    };
    let status = api.trust(&mut data);
    let name = if status == 0 {
        api.signer_name(&data)
    } else {
        Err(format!(
            "{} has no valid signature (WinVerifyTrust {:#010x})",
            file.display(),
            status as u32
        ))
    };
    // The verify keeps its state, even when it fails, until this call frees it.
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    api.trust(&mut data);
    name
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use retrofit_testfolder::TestFolder;

    use super::*;

    fn system_file(name: &str) -> PathBuf {
        PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot is set")).join(name)
    }

    #[test]
    fn a_file_windows_signed_names_its_signer() {
        // explorer.exe is signed through a Windows catalog, which the check reads as well.
        assert_eq!(
            signer(&system_file("explorer.exe")),
            Ok("Microsoft Windows".to_owned())
        );
    }

    #[test]
    fn an_unsigned_or_missing_file_is_refused() {
        let folder = TestFolder::new("unsigned");
        let file = folder.join("unsigned.dll");
        std::fs::write(&file, b"MZ not a signed module").expect("a temp file");
        let unsigned = signer(&file);
        let why = unsigned.expect_err("an unsigned file is refused");
        assert!(why.contains("has no valid signature"), "{why}");

        let why = signer(Path::new(r"Z:\no\such\file.dll")).expect_err("refused");
        assert!(why.contains("has no valid signature"), "{why}");
    }
}
