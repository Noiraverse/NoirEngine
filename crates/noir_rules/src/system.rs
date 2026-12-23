//! Opens libraries, which every system does in its own way, and a page in another.

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::{Call, Handle, Memory, Place, call, close, find, open};
#[cfg(target_arch = "wasm32")]
pub(crate) use web::{Call, Handle, Memory, Place, call, close, find, open};

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::this;
    use crate::library::Table;
    use std::ffi::c_void;
    use std::path::Path;

    pub type Place<'a> = &'a Path;
    pub type Handle = *mut c_void;
    pub type Call = extern "C" fn(*mut Table) -> i64;

    pub fn open(path: Place) -> Result<Handle, String> {
        this::open(path)
    }
    pub fn close(library: &mut Handle) {
        this::close(*library);
    }
    /// The function for `event`, or for opening the rules.
    pub fn find(library: &Handle, event: &str) -> Call {
        let name = format!("rules_{event}");
        let at = this::find(*library, &name);
        assert!(!at.is_null(), "a library from Noira has {name}");
        // SAFETY: Noira makes these functions with this shape.
        unsafe { std::mem::transmute::<*mut c_void, Call>(at) }
    }
    pub fn call(what: &Call, table: &mut Table) -> i64 {
        what(table)
    }

    /// What the rules can use for themselves.
    pub struct Memory(Vec<u64>);
    impl Memory {
        pub fn new() -> Result<Memory, String> {
            // Memory from the system is 0, and only takes room once it is used. Windows promises all of it,
            // so a small computer may not have the most.
            for size in [1 << 30, 512 << 20, 256 << 20_usize] {
                let shape = std::alloc::Layout::array::<u64>(size / 8).expect("it fits");
                // SAFETY: a `Vec` with this capacity has the same shape, and every `u64` may be 0.
                unsafe {
                    let at = std::alloc::alloc_zeroed(shape).cast::<u64>();
                    if !at.is_null() {
                        return Ok(Memory(Vec::from_raw_parts(at, size / 8, size / 8)));
                    }
                }
            }
            Err("this computer doesn't have enough memory for the game's rules.".into())
        }
        /// Where it begins and ends.
        pub fn span(&self) -> (u64, u64) {
            let at = self.0.as_ptr() as usize;
            (at as u64, (at + self.0.len() * 8) as u64)
        }
        /// The rules are gone, and used all of it before `end`.
        pub fn give_back(&mut self, _end: u64) {
            self.0 = vec![];
        }
    }
}

/// In a page, the rules are a WebAssembly module of their own that works in the memory of the engine.
#[cfg(target_arch = "wasm32")]
mod web {
    use crate::library::Table;
    use js_sys::WebAssembly::{Global, Instance, Module};
    use js_sys::{Array, Function, Object, Reflect, Uint8Array};
    use std::cell::RefCell;
    use wasm_bindgen::{JsCast, JsValue};

    pub type Place<'a> = &'a [u8];
    pub type Call = Function;
    pub struct Handle {
        exports: JsValue,
        /// Where the module keeps its own things.
        _room: Vec<u64>,
    }

    fn told(e: JsValue) -> String {
        format!("the browser can't open the game's rules: {e:?}")
    }
    fn object(fields: &[(&str, &JsValue)]) -> Result<Object, JsValue> {
        let out = Object::new();
        for (name, value) in fields {
            Reflect::set(&out, &(*name).into(), value)?;
        }
        Ok(out)
    }

    pub fn open(bytes: Place) -> Result<Handle, String> {
        let open = || {
            let module = Module::new(&Uint8Array::from(bytes))?;
            // It says how many bytes it needs, as digits.
            let size = Module::custom_sections(&module, "noira").get(0);
            let size = String::from_utf8_lossy(&Uint8Array::new(&size).to_vec()).parse::<usize>();
            let size = size.map_err(|_| JsValue::from("it doesn't say how large it is"))?;
            let room = vec![0u64; size.div_ceil(8) + 1];
            let base = (room.as_ptr() as usize).next_multiple_of(16);
            let kind = object(&[("value", &"i32".into()), ("mutable", &false.into())])?;
            let base = Global::new(&kind, &(base as u32).into())?;
            let engine = object(&[("memory", &wasm_bindgen::memory()), ("base", &base)])?;
            let instance = Instance::new(&module, &object(&[("engine", &engine)])?)?;
            Ok(Handle {
                exports: instance.exports().into(),
                _room: room,
            })
        };
        open().map_err(told)
    }
    pub fn close(_library: &mut Handle) {}
    pub fn find(library: &Handle, event: &str) -> Call {
        let name = format!("rules_{event}");
        let found = Reflect::get(&library.exports, &name.as_str().into());
        let found = found.ok().and_then(|f| f.dyn_into().ok());
        found.unwrap_or_else(|| panic!("a library from Noira has {name}"))
    }
    /// A mistake in the rules ends in a trap here, after they wrote down what is wrong.
    pub fn call(what: &Call, table: &mut Table) -> i64 {
        let at = std::ptr::from_mut(table);
        let done = what.apply(&JsValue::NULL, &Array::of1(&(at as u32).into()));
        // SAFETY: the rules have returned. They changed what is in the table without Rust knowing, so it is read again.
        let message = unsafe { std::ptr::read_volatile(&raw const (*at).message) };
        match done {
            Ok(code) => code.as_f64().unwrap_or(0.0) as i64,
            Err(_) if message != 0 => 1,
            Err(e) => panic!("the game's rules stopped: {e:?}"),
        }
    }

    /// What the rules can use for themselves. A page can't give memory back, so the next level's rules get this again.
    pub struct Memory {
        at: usize,
        size: usize,
    }
    thread_local! {
        static UNUSED: RefCell<Vec<Memory>> = const { RefCell::new(vec![]) };
    }
    const PAGE: usize = 65536;
    impl Memory {
        pub fn new() -> Result<Memory, String> {
            if let Some(memory) = UNUSED.with_borrow_mut(Vec::pop) {
                return Ok(memory);
            }
            // New memory is 0 and only takes room once it is used, but a phone may not allow this much.
            for size in [256 << 20, 128 << 20, 64 << 20, 32 << 20] {
                let page = core::arch::wasm32::memory_grow::<0>(size / PAGE);
                if page != usize::MAX {
                    let at = page * PAGE;
                    return Ok(Memory { at, size });
                }
            }
            Err("this browser doesn't have enough memory for the game's rules.".into())
        }
        pub fn span(&self) -> (u64, u64) {
            (self.at as u64, (self.at + self.size) as u64)
        }
        pub fn give_back(&mut self, end: u64) {
            let used = (end as usize).saturating_sub(self.at).min(self.size);
            // SAFETY: this memory is nobody else's, and the rules in it are gone.
            unsafe { std::ptr::write_bytes(self.at as *mut u8, 0, used) };
            let (at, size) = (self.at, std::mem::take(&mut self.size));
            if size > 0 {
                UNUSED.with_borrow_mut(|all| all.push(Memory { at, size }));
            }
        }
    }
}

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
