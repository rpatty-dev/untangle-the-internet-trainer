// Loads untangle_hook.dll into the game with a WH_GETMESSAGE hook on its window thread,
// then sends commands as posted messages so they run on Unity's main thread.
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::time::SystemTime;

type P = *mut c_void;

pub const WM_CMD: u32 = 0x8000 + 0x2A1; // must match hook/src/lib.rs
pub const CMD_PLUG_HELD: usize = 1;
pub const CMD_ZIP_ALL: usize = 2;

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(p: *const u16) -> P;
    fn GetProcAddress(m: P, n: *const u8) -> P;
}
#[link(name = "user32")]
extern "system" {
    fn EnumWindows(cb: extern "system" fn(P, isize) -> i32, l: isize) -> i32;
    fn GetWindowThreadProcessId(h: P, pid: *mut u32) -> u32;
    fn IsWindowVisible(h: P) -> i32;
    fn GetClassNameW(h: P, buf: *mut u16, n: i32) -> i32;
    fn SetWindowsHookExW(id: i32, f: P, m: P, tid: u32) -> P;
    fn UnhookWindowsHookEx(h: P) -> i32;
    fn PostMessageW(h: P, msg: u32, w: usize, l: isize) -> i32;
}

pub struct Hook { hook: P, hwnd: P }

impl Drop for Hook {
    fn drop(&mut self) { unsafe { UnhookWindowsHookEx(self.hook); } }
}

struct Find { pid: u32, hwnd: P }

extern "system" fn each(h: P, l: isize) -> i32 {
    let f = unsafe { &mut *(l as *mut Find) };
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, &mut pid) };
    if pid != f.pid || unsafe { IsWindowVisible(h) } == 0 { return 1; }
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), 64) } as usize;
    if String::from_utf16_lossy(&buf[..n]) == "UnityWndClass" { f.hwnd = h; return 0; }
    1
}

pub fn result_path() -> PathBuf { std::env::temp_dir().join("untangle_hook.txt") }

pub fn result_stamp() -> Option<SystemTime> { std::fs::metadata(result_path()).and_then(|m| m.modified()).ok() }

impl Hook {
    pub fn install(pid: u32) -> Result<Hook, String> {
        let mut f = Find { pid, hwnd: std::ptr::null_mut() };
        unsafe { EnumWindows(each, &mut f as *mut Find as isize) };
        if f.hwnd.is_null() { return Err("Game window not found".into()); }
        let tid = unsafe { GetWindowThreadProcessId(f.hwnd, std::ptr::null_mut()) };
        let dll = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("untangle_hook.dll");
        if !dll.exists() { return Err("untangle_hook.dll missing next to the trainer".into()); }
        let wide: Vec<u16> = dll.as_os_str().encode_wide().chain([0]).collect();
        unsafe {
            let m = LoadLibraryW(wide.as_ptr());
            if m.is_null() { return Err("Could not load untangle_hook.dll".into()); }
            let proc_ = GetProcAddress(m, b"GetMsgProc\0".as_ptr());
            let hook = SetWindowsHookExW(3, proc_, m, tid); // WH_GETMESSAGE
            if hook.is_null() { return Err("SetWindowsHookEx failed".into()); }
            PostMessageW(f.hwnd, 0, 0, 0); // WM_NULL: makes the game load the DLL now
            Ok(Hook { hook, hwnd: f.hwnd })
        }
    }

    pub fn send(&self, cmd: usize) -> bool { unsafe { PostMessageW(self.hwnd, WM_CMD, cmd, 0) != 0 } }
}
