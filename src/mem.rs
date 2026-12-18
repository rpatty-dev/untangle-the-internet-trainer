// External memory access + IL2CPP class lookup by name (no hardcoded addresses).
use std::ffi::c_void;

type H = isize;

#[repr(C)]
#[derive(Default)]
struct Mbi { base: u64, alloc_base: u64, alloc_protect: u32, partition: u16, _p: u16, size: u64, state: u32, protect: u32, typ: u32, _p2: u32 }

#[repr(C)]
struct Pe32 { size: u32, usage: u32, pid: u32, heap: usize, module: u32, threads: u32, parent: u32, pri: i32, flags: u32, exe: [u16; 260] }

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> H;
    fn CloseHandle(h: H) -> i32;
    fn ReadProcessMemory(h: H, addr: *const c_void, buf: *mut c_void, n: usize, read: *mut usize) -> i32;
    fn WriteProcessMemory(h: H, addr: *mut c_void, buf: *const c_void, n: usize, w: *mut usize) -> i32;
    fn VirtualQueryEx(h: H, addr: *const c_void, mbi: *mut Mbi, len: usize) -> usize;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> H;
    fn Process32FirstW(h: H, e: *mut Pe32) -> i32;
    fn Process32NextW(h: H, e: *mut Pe32) -> i32;
    fn GetExitCodeProcess(h: H, code: *mut u32) -> i32;
}

const MEM_COMMIT: u32 = 0x1000;
const MEM_PRIVATE: u32 = 0x20000;

pub struct Proc { h: H, pub pid: u32 }
impl Drop for Proc { fn drop(&mut self) { unsafe { CloseHandle(self.h); } } }

impl Proc {
    pub fn open(exe: &str) -> Option<Proc> {
        unsafe {
            let snap = CreateToolhelp32Snapshot(0x2, 0);
            if snap == -1 { return None; }
            let mut e: Pe32 = std::mem::zeroed();
            e.size = std::mem::size_of::<Pe32>() as u32;
            let mut pid = None;
            let mut ok = Process32FirstW(snap, &mut e);
            while ok != 0 {
                let n = e.exe.iter().position(|&c| c == 0).unwrap_or(260);
                if String::from_utf16_lossy(&e.exe[..n]).eq_ignore_ascii_case(exe) { pid = Some(e.pid); break; }
                ok = Process32NextW(snap, &mut e);
            }
            CloseHandle(snap);
            let pid = pid?;
            let h = OpenProcess(0x438, 0, pid); // VM_READ|VM_WRITE|VM_OPERATION|QUERY_INFORMATION
            (h != 0).then_some(Proc { h, pid })
        }
    }

    pub fn alive(&self) -> bool {
        let mut c = 0u32;
        unsafe { GetExitCodeProcess(self.h, &mut c) != 0 && c == 259 }
    }

    pub fn read_into(&self, addr: u64, buf: &mut [u8]) -> bool {
        let mut n = 0;
        unsafe { ReadProcessMemory(self.h, addr as _, buf.as_mut_ptr() as _, buf.len(), &mut n) != 0 && n == buf.len() }
    }
    pub fn u64(&self, a: u64) -> Option<u64> { let mut b = [0; 8]; self.read_into(a, &mut b).then(|| u64::from_le_bytes(b)) }
    pub fn i64(&self, a: u64) -> Option<i64> { self.u64(a).map(|v| v as i64) }
    pub fn i32(&self, a: u64) -> Option<i32> { let mut b = [0; 4]; self.read_into(a, &mut b).then(|| i32::from_le_bytes(b)) }
    pub fn write_i64(&self, a: u64, v: i64) -> bool {
        let mut n = 0;
        unsafe { WriteProcessMemory(self.h, a as _, v.to_le_bytes().as_ptr() as _, 8, &mut n) != 0 && n == 8 }
    }
    pub fn cstr(&self, a: u64) -> Option<String> {
        let mut b = [0u8; 64];
        if !self.read_into(a, &mut b) { return None; }
        let n = b.iter().position(|&c| c == 0)?;
        Some(String::from_utf8_lossy(&b[..n]).into_owned())
    }

    fn regions(&self) -> Vec<(u64, u64, u32)> {
        let mut out = vec![];
        let mut addr = 0u64;
        let mut m = Mbi::default();
        while addr < 0x7FFF_FFFF_0000 && unsafe { VirtualQueryEx(self.h, addr as _, &mut m, std::mem::size_of::<Mbi>()) } != 0 {
            if m.state == MEM_COMMIT && m.protect & 0x101 == 0 && m.protect != 0 { out.push((m.base, m.size, m.typ)); }
            addr = m.base + m.size;
        }
        out
    }

    /// Calls f(address, bytes) for readable memory in 8 MB chunks; `overlap` bytes repeat across chunk edges.
    fn scan(&self, regs: &[(u64, u64, u32)], overlap: u64, mut f: impl FnMut(u64, &[u8])) {
        const CH: u64 = 8 << 20;
        let mut buf = vec![0u8; (CH + overlap) as usize];
        for &(base, size, _) in regs {
            let mut off = 0;
            while off < size {
                let len = (CH + overlap).min(size - off) as usize;
                if self.read_into(base + off, &mut buf[..len]) { f(base + off, &buf[..len]); }
                off += CH;
            }
        }
    }

    /// Finds a live Il2CppClass by namespace + name: locate the name string, then the class whose name pointer targets it.
    pub fn find_class(&self, ns: &str, name: &str) -> Option<u64> {
        let regs = self.regions();
        let needle = [name.as_bytes(), b"\0"].concat();
        let mut strs = vec![];
        self.scan(&regs, needle.len() as u64, |base, buf| {
            let mut i = 0;
            while let Some(p) = buf[i..].iter().position(|&c| c == needle[0]) {
                let j = i + p;
                if j > 0 && buf[j - 1] == 0 && buf[j..].starts_with(&needle) { strs.push(base + j as u64); }
                i = j + 1;
            }
        });
        strs.sort_unstable();
        strs.dedup();
        if strs.is_empty() { return None; }
        let private: Vec<_> = regs.into_iter().filter(|r| r.2 == MEM_PRIVATE).collect();
        let mut found = None;
        self.scan(&private, 0, |base, buf| {
            if found.is_some() { return; }
            for (i, c) in buf.chunks_exact(8).enumerate() {
                let v = u64::from_le_bytes(c.try_into().unwrap());
                if strs.binary_search(&v).is_ok() {
                    let k = (base + i as u64 * 8).wrapping_sub(0x10); // Il2CppClass.name is at +0x10, namespace at +0x18
                    if self.u64(k + 0x18).and_then(|a| self.cstr(a)).as_deref() == Some(ns) && !self.fields(k).is_empty() {
                        found = Some(k);
                        return;
                    }
                }
            }
        });
        found
    }

    /// (name, offset) of a class's own fields. FieldInfo = {name*, type*, parent*, i32 offset, u32 token}.
    pub fn fields(&self, k: u64) -> Vec<(String, i32)> {
        for off in std::iter::once(0x80).chain((0x60..0x120).step_by(8)) {
            let Some(f) = self.u64(k + off).filter(|&f| f != 0) else { continue };
            if self.u64(f + 0x10) != Some(k) { continue; }
            let mut v = vec![];
            for i in 0..1024 {
                let fi = f + i * 0x20;
                if self.u64(fi + 0x10) != Some(k) { break; }
                v.push((self.u64(fi).and_then(|a| self.cstr(a)).unwrap_or_default(), self.i32(fi + 0x18).unwrap_or(-1)));
            }
            return v;
        }
        vec![]
    }

    pub fn field(&self, k: u64, name: &str) -> Option<i32> {
        let mut k = k;
        for _ in 0..5 { // walk up parents (Il2CppClass.parent at +0x58)
            if let Some(o) = self.fields(k).into_iter().find(|f| f.0 == name) { return Some(o.1); }
            k = self.u64(k + 0x58).filter(|&p| p != 0)?;
        }
        None
    }
}

/// HallState.Instance.Bytes (NetworkVariable<long>).m_InternalValue
pub struct Hall { pub p: Proc, k: u64, inst_off: u64, bytes_off: u64, statics: Option<u64>, nv: Option<(u64, u64)> }

impl Hall {
    pub fn find(p: Proc) -> Result<Hall, String> {
        let k = p.find_class("UntangleTheInternet", "HallState").ok_or("HallState class not found (wait for the menu to load)")?;
        let inst_off = p.field(k, "<Instance>k__BackingField").ok_or("Instance field missing")? as u64;
        let bytes_off = p.field(k, "Bytes").ok_or("Bytes field missing")? as u64;
        Ok(Hall { p, k, inst_off, bytes_off, statics: None, nv: None })
    }

    fn addr(&mut self) -> Result<u64, &'static str> {
        const NO_SAVE: &str = "Load a save in the game";
        let p = &self.p;
        if self.statics.is_none() { // Il2CppClass.static_fields, normally +0xB8; verified by the instance's class pointer
            self.statics = std::iter::once(0xB8).chain((0x80..0x140).step_by(8))
                .filter_map(|o| p.u64(self.k + o))
                .find(|&s| p.u64(s + self.inst_off).filter(|&o| o != 0).and_then(|o| p.u64(o)) == Some(self.k));
        }
        let s = self.statics.ok_or(NO_SAVE)?;
        let obj = p.u64(s + self.inst_off).filter(|&o| o != 0).ok_or(NO_SAVE)?;
        let nv = p.u64(obj + self.bytes_off).filter(|&o| o != 0).ok_or(NO_SAVE)?;
        let nvk = p.u64(nv).ok_or(NO_SAVE)?;
        let off = match self.nv {
            Some((c, o)) if c == nvk => o,
            _ => { let o = p.field(nvk, "m_InternalValue").ok_or("m_InternalValue not found")? as u64; self.nv = Some((nvk, o)); o }
        };
        Ok(nv + off)
    }

    pub fn get(&mut self) -> Result<i64, &'static str> {
        let a = self.addr()?;
        self.p.i64(a).ok_or("read failed")
    }

    pub fn add(&mut self, d: i64) -> Result<i64, &'static str> {
        let a = self.addr()?;
        let v = self.p.i64(a).ok_or("read failed")?.saturating_add(d).max(0);
        if self.p.write_i64(a, v) { Ok(v) } else { Err("write failed") }
    }
}
