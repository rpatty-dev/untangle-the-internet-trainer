//! Loaded into the game by a WH_GETMESSAGE hook, so GetMsgProc runs on Unity's main thread,
//! where it is safe to call game code through the exported IL2CPP API.
//! Commands arrive as WM_CMD (wParam = command) from the trainer, or as F6/F7 key presses in-game.
//! Results go to %TEMP%\untangle_hook.txt for the trainer to show.
use std::ffi::{c_char, c_void, CString};
use std::ptr::null_mut;
use std::sync::OnceLock;

type P = *mut c_void;

pub const WM_CMD: u32 = 0x8000 + 0x2A1; // WM_APP + 0x2A1; keep in sync with the trainer
const WM_KEYDOWN: u32 = 0x100;
const PM_REMOVE: usize = 1;
const CMD_PLUG_HELD: usize = 1;
const CMD_ZIP_ALL: usize = 2;

#[repr(C)]
struct Msg { hwnd: P, message: u32, wparam: usize, lparam: isize, time: u32, pt: [i32; 2], private: u32 }

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleA(n: *const c_char) -> P;
    fn GetProcAddress(m: P, n: *const c_char) -> P;
}
#[link(name = "user32")]
extern "system" {
    fn CallNextHookEx(h: P, code: i32, w: usize, l: isize) -> isize;
}

struct Api {
    domain_get: extern "C" fn() -> P,
    domain_get_assemblies: extern "C" fn(P, *mut usize) -> *const P,
    assembly_get_image: extern "C" fn(P) -> P,
    class_from_name: extern "C" fn(P, *const c_char, *const c_char) -> P,
    get_method: extern "C" fn(P, *const c_char, i32) -> P,
    invoke: extern "C" fn(P, P, *mut P, *mut P) -> P,
    get_field: extern "C" fn(P, *const c_char) -> P,
    field_get: extern "C" fn(P, P, *mut c_void),
    object_class: extern "C" fn(P) -> P,
    array_length: extern "C" fn(P) -> u32,
}

fn api() -> Option<&'static Api> {
    static A: OnceLock<Option<Api>> = OnceLock::new();
    A.get_or_init(|| unsafe {
        let m = GetModuleHandleA(c"GameAssembly.dll".as_ptr());
        if m.is_null() { return None; }
        macro_rules! f { ($n:literal) => {{ let p = GetProcAddress(m, $n.as_ptr()); if p.is_null() { return None; } std::mem::transmute(p) }}; }
        Some(Api {
            domain_get: f!(c"il2cpp_domain_get"),
            domain_get_assemblies: f!(c"il2cpp_domain_get_assemblies"),
            assembly_get_image: f!(c"il2cpp_assembly_get_image"),
            class_from_name: f!(c"il2cpp_class_from_name"),
            get_method: f!(c"il2cpp_class_get_method_from_name"),
            invoke: f!(c"il2cpp_runtime_invoke"),
            get_field: f!(c"il2cpp_class_get_field_from_name"),
            field_get: f!(c"il2cpp_field_get_value"),
            object_class: f!(c"il2cpp_object_get_class"),
            array_length: f!(c"il2cpp_array_length"),
        })
    }).as_ref()
}

type R<T> = Result<T, String>;

fn cs(s: &str) -> CString { CString::new(s).unwrap_or_default() }

impl Api {
    fn class(&self, name: &str) -> R<P> {
        let n = cs(name);
        let mut count = 0usize;
        let asms = (self.domain_get_assemblies)((self.domain_get)(), &mut count);
        for i in 0..count {
            let img = (self.assembly_get_image)(unsafe { *asms.add(i) });
            let k = (self.class_from_name)(img, c"UntangleTheInternet".as_ptr(), n.as_ptr());
            if !k.is_null() { return Ok(k); }
        }
        Err(format!("class {name} not found"))
    }

    /// Calls a method by name; obj is null for static methods. Value-type returns come back boxed.
    fn call(&self, k: P, obj: P, name: &str, args: &mut [P]) -> R<P> {
        let m = (self.get_method)(k, cs(name).as_ptr(), args.len() as i32);
        if m.is_null() { return Err(format!("method {name} not found")); }
        let mut exc: P = null_mut();
        let argp = if args.is_empty() { null_mut() } else { args.as_mut_ptr() };
        let r = (self.invoke)(m, obj, argp, &mut exc);
        if exc.is_null() { Ok(r) } else { Err(format!("{name} threw an exception")) }
    }

    fn field_opt<T: Default>(&self, obj: P, name: &str) -> Option<T> {
        if obj.is_null() { return None; }
        let f = (self.get_field)((self.object_class)(obj), cs(name).as_ptr());
        if f.is_null() { return None; }
        let mut v = T::default();
        (self.field_get)(obj, f, &mut v as *mut T as *mut c_void);
        Some(v)
    }

    fn field<T: Default>(&self, obj: P, name: &str) -> R<T> { self.field_opt(obj, name).ok_or(format!("field {name} not found")) }
}

fn unbox<T: Copy>(o: P) -> R<T> {
    if o.is_null() { return Err("null result".into()); }
    Ok(unsafe { *(o as *const u8).add(0x10).cast::<T>() }) // boxed value sits after the 16-byte object header
}

fn ptr_arg<T>(v: &mut T) -> P { v as *mut T as P }

/// Elements of a managed array or List<T> of objects.
fn items(a: &Api, coll: P) -> R<Vec<P>> {
    if coll.is_null() { return Err("null collection".into()); }
    let (arr, len) = match (a.field_opt::<P>(coll, "_items"), a.field_opt::<i32>(coll, "_size")) {
        (Some(arr), Some(n)) => (arr, n.max(0) as usize),
        _ => (coll, (a.array_length)(coll) as usize),
    };
    if arr.is_null() { return Ok(vec![]); }
    let cap = (a.array_length)(arr) as usize;
    Ok((0..len.min(cap)).map(|i| unsafe { *(arr as *const u8).add(0x20).cast::<P>().add(i) }).collect()) // array data starts at +0x20
}

fn plug_held(a: &Api) -> R<String> {
    let hk = a.class("CableHands")?;
    let hands = a.call(hk, null_mut(), "get_Local", &mut [])?;
    if hands.is_null() { return Err("No player yet: load a save".into()); }
    let end = a.call(hk, hands, "get_Held", &mut [])?;
    if end.is_null() { return Err("You're not holding a cable".into()); }
    let cable: P = a.field(end, "Cable")?;
    let mut id: i32 = a.field(cable, "Id")?;
    a.call(hk, hands, "DropForTest", &mut [])?;
    let ck = a.class("CableSystem")?;
    let sys = a.call(ck, null_mut(), "get_Instance", &mut [])?;
    a.call(ck, sys, "ConnectForTest", &mut [ptr_arg(&mut id)])?;
    Ok(format!("Plugged in cable {id}"))
}

fn zip_all(a: &Api) -> R<String> {
    let zk = a.class("ZipTies")?;
    let zt = a.call(zk, null_mut(), "get_Instance", &mut [])?;
    if zt.is_null() { return Err("Zip ties not ready: load a save".into()); }
    let ck = a.class("CableSystem")?;
    let sys = a.call(ck, null_mut(), "get_Instance", &mut [])?;
    let cables = items(a, a.field(sys, "Cables")?)?;

    let mut stock: i32 = unbox(a.call(zk, zt, "get_Stock", &mut [])?)?;
    let mut plenty = stock.saturating_add(1_000_000); // free ties: raise stock, restore after
    a.call(zk, zt, "set_Stock", &mut [ptr_arg(&mut plenty)])?;
    let mut tied = 0;
    for c in cables {
        let Some(mut id) = a.field_opt::<i32>(c, "Id") else { continue };
        if let Ok(r) = a.call(zk, zt, "HostDressThrough", &mut [ptr_arg(&mut id)]) {
            if unbox::<u8>(r).unwrap_or(0) != 0 { tied += 1; }
        }
    }
    a.call(zk, zt, "set_Stock", &mut [ptr_arg(&mut stock)])?;
    Ok(if tied == 0 { "Nothing to tie: connected cables are already tied".into() } else { format!("Zip-tied {tied} cables") })
}

fn run(cmd: usize) {
    let r = match api() {
        None => Err("IL2CPP API not found".into()),
        Some(a) => match cmd {
            CMD_PLUG_HELD => plug_held(a),
            CMD_ZIP_ALL => zip_all(a),
            _ => Err(format!("unknown command {cmd}")),
        },
    };
    let line = match r { Ok(s) => format!("ok\n{s}"), Err(e) => format!("err\n{e}") };
    let _ = std::fs::write(std::env::temp_dir().join("untangle_hook.txt"), line);
}

/// WH_GETMESSAGE hook procedure (runs on the game's main thread).
#[no_mangle]
pub unsafe extern "system" fn GetMsgProc(code: i32, w: usize, l: isize) -> isize {
    if code >= 0 && w == PM_REMOVE && l != 0 {
        let m = &mut *(l as *mut Msg);
        let first_press = (m.lparam >> 30) & 1 == 0;
        let cmd = match m.message {
            WM_CMD => { let c = m.wparam; m.message = 0; Some(c) } // swallow our own message
            WM_KEYDOWN if first_press && m.wparam == 0x75 => Some(CMD_PLUG_HELD), // F6
            WM_KEYDOWN if first_press && m.wparam == 0x76 => Some(CMD_ZIP_ALL),   // F7
            _ => None,
        };
        if let Some(c) = cmd { run(c); }
    }
    CallNextHookEx(null_mut(), code, w, l)
}
