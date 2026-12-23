//! Opens libraries, which every system does in its own way.

pub(crate) use this::{close, find, open};

#[cfg(unix)]
mod this {
    use std::ffi::{CString, c_char, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    #[cfg_attr(target_os = "linux", link(name = "dl"))]
    unsafe extern "C" {
        fn dlopen(file: *const c_char, how: i32) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlclose(library: *mut c_void) -> i32;
        fn dlerror() -> *const c_char;
    }
    pub fn open(file: &Path) -> Result<*mut c_void, String> {
        let name = CString::new(file.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        // SAFETY: the name ends with a 0, and `dlerror` gives a text after a failure.
        unsafe {
            let library = dlopen(name.as_ptr(), 2);
            if library.is_null() {
                return Err(std::ffi::CStr::from_ptr(dlerror()).to_string_lossy().into());
            }
            Ok(library)
        }
    }
    pub fn find(library: *mut c_void, name: &str) -> *mut c_void {
        let name = CString::new(name).expect("no 0 in it");
        // SAFETY: `open` gave this library.
        unsafe { dlsym(library, name.as_ptr()) }
    }
    pub fn close(library: *mut c_void) {
        // SAFETY: `open` gave this library, and nothing of it is used after this.
        unsafe { dlclose(library) };
    }
}

#[cfg(windows)]
mod this {
    use std::ffi::{CString, c_char, c_void};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(file: *const u16) -> *mut c_void;
        fn FreeLibrary(library: *mut c_void) -> i32;
        fn GetProcAddress(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    pub fn open(file: &Path) -> Result<*mut c_void, String> {
        let full = std::path::absolute(file).map_err(|e| e.to_string())?;
        let name: Vec<u16> = full.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the name ends with a 0.
        let library = unsafe { LoadLibraryW(name.as_ptr()) };
        if library.is_null() {
            Err(format!(
                "{}: {}",
                file.display(),
                std::io::Error::last_os_error()
            ))
        } else {
            Ok(library)
        }
    }
    pub fn find(library: *mut c_void, name: &str) -> *mut c_void {
        let name = CString::new(name).expect("no 0 in it");
        // SAFETY: `open` gave this library.
        unsafe { GetProcAddress(library, name.as_ptr()) }
    }
    pub fn close(library: *mut c_void) {
        // SAFETY: as in the other one.
        unsafe { FreeLibrary(library) };
    }
}
