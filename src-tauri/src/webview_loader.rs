//! So that a single .exe is enough to send: the small WebView2Loader.dll is embedded,
//! and on first use these functions store it with the app data and forward the calls to it.
use std::ffi::c_void;
use std::sync::OnceLock;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{HSTRING, PCSTR};

const DLL: &[u8] = include_bytes!("../vendor/WebView2Loader.dll");
const E_FAIL: i32 = 0x8000_4005_u32 as i32;

fn module() -> Option<isize> {
    static M: OnceLock<Option<isize>> = OnceLock::new();
    *M.get_or_init(|| {
        let dir = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Suplik");
        std::fs::create_dir_all(&dir).ok()?;
        let file = dir.join("WebView2Loader.dll");
        if std::fs::read(&file).ok().as_deref() != Some(DLL) { std::fs::write(&file, DLL).ok()?; }
        unsafe { LoadLibraryW(&HSTRING::from(file.as_os_str())).ok().map(|h| h.0 as isize) }
    })
}
fn find(name: &'static [u8]) -> Option<unsafe extern "system" fn() -> isize> {
    unsafe { GetProcAddress(windows::Win32::Foundation::HMODULE(module()? as *mut c_void), PCSTR(name.as_ptr())) }
}
macro_rules! forward {
    ($($name:ident / $imp:ident ($($a:ident),*);)*) => {$(
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name($($a: *mut c_void),*) -> i32 {
            type F = unsafe extern "system" fn($(forward!(@t $a)),*) -> i32;
            match find(concat!(stringify!($name), "\0").as_bytes()) {
                Some(f) => unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, F>(f)($($a),*) },
                None => E_FAIL,
            }
        }
        #[unsafe(export_name = concat!("__imp_", stringify!($name)))]
        pub static $imp: unsafe extern "system" fn($(forward!(@t $a)),*) -> i32 = $name;
    )*};
    (@t $a:ident) => { *mut c_void };
}
#[allow(non_snake_case)]
mod exports {
    use super::*;
    forward! {
        CompareBrowserVersions / IMP_COMPARE (a, b, c);
        CreateCoreWebView2Environment / IMP_CREATE (a);
        CreateCoreWebView2EnvironmentWithOptions / IMP_CREATE_OPT (a, b, c, d);
        GetAvailableCoreWebView2BrowserVersionString / IMP_VERSION (a, b);
        GetAvailableCoreWebView2BrowserVersionStringWithOptions / IMP_VERSION_OPT (a, b, c);
    }
}
