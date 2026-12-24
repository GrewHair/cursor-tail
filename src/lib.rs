//! The tail on Linux: a library inside Emacs with GTK ("pgtk"). On Wayland no program can
//! draw over another one's window, so Emacs's window has to do it itself. Elsewhere this
//! library is empty; Windows has a program, main.rs.
#![cfg(target_os = "linux")]

mod gtk;
mod message;
mod motion;

use std::ffi::{c_char, c_int, c_void, CStr};

type Value = *mut c_void;
type Function = unsafe extern "C" fn(*mut Env, isize, *mut Value, *mut c_void) -> Value;
type Unused = *const c_void;

/// The beginning of `struct emacs_env_25`, in emacs-module.h. Emacs promises never to
/// change it, only to add to its end.
#[repr(C)]
struct Env {
    size: isize,
    private: Unused,
    global_refs: [Unused; 2],
    non_local_exits: [Unused; 5],
    make_function: unsafe extern "C" fn(*mut Env, isize, isize, Function, *const c_char, *mut c_void) -> Value,
    funcall: unsafe extern "C" fn(*mut Env, Value, isize, *mut Value) -> Value,
    intern: unsafe extern "C" fn(*mut Env, *const c_char) -> Value,
    types: [Unused; 3],
    integers: [Unused; 2],
    floats: [Unused; 2],
    copy_string_contents: unsafe extern "C" fn(*mut Env, Value, *mut c_char, *mut isize) -> bool,
}

#[repr(C)]
pub struct Runtime {
    size: isize,
    private: Unused,
    get_environment: unsafe extern "C" fn(*mut Runtime) -> *mut Env,
}

/// Emacs refuses modules that don't say this.
#[no_mangle]
pub static plugin_is_GPL_compatible: c_int = 0;

/// `(cursor-tail-gtk-move LINE)`: the cursor is somewhere else now. LINE is as in message.rs.
unsafe extern "C" fn move_to(env: *mut Env, _: isize, args: *mut Value, _: *mut c_void) -> Value {
    let mut text = [0u8; 256];
    let mut size = text.len() as isize;
    let copied = ((*env).copy_string_contents)(env, *args, text.as_mut_ptr().cast(), &mut size);
    let done = copied
        && CStr::from_bytes_until_nul(&text)
            .ok()
            .and_then(|t| message::parse(t.to_str().ok()?))
            .is_some_and(|m| gtk::go(m));
    ((*env).intern)(env, if done { c"t" } else { c"nil" }.as_ptr())
}

/// # Safety
/// Only Emacs calls this, when it loads the module.
#[no_mangle]
pub unsafe extern "C" fn emacs_module_init(runtime: *mut Runtime) -> c_int {
    if (*runtime).size < std::mem::size_of::<Runtime>() as isize {
        return 1;
    }
    let env = ((*runtime).get_environment)(runtime);
    if (*env).size < std::mem::size_of::<Env>() as isize {
        return 2;
    }
    let doc = c"Show a tail from the cursor's last place to the one in LINE.\n\n(fn LINE)";
    let f = ((*env).make_function)(env, 1, 1, move_to, doc.as_ptr(), std::ptr::null_mut());
    let mut both = [((*env).intern)(env, c"cursor-tail-gtk-move".as_ptr()), f];
    ((*env).funcall)(env, ((*env).intern)(env, c"defalias".as_ptr()), 2, both.as_mut_ptr());
    let mut feature = [((*env).intern)(env, c"cursor-tail-gtk".as_ptr())];
    ((*env).funcall)(env, ((*env).intern)(env, c"provide".as_ptr()), 1, feature.as_mut_ptr());
    0
}
