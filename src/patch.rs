// Unlocks the game's built-in developer admin panel (F10) by making AdminPanel.get_Allowed return true.
// Byte-exact for demo build 0.1.4111: any other build is left untouched.
use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

const GAME_DIR: &str = r"steamapps\common\Untangle The Internet Demo";
const OFFSET: u64 = 0x2923640; // file offset of AdminPanel.get_Allowed
const ORIGINAL: [u8; 16] = [0x48, 0x83, 0xec, 0x28, 0x80, 0x3d, 0x81, 0xa5, 0x26, 0x01, 0x00, 0x75, 0x2b, 0x48, 0x8d, 0x0d];
const PATCH: [u8; 4] = [0xb0, 0x01, 0xc3, 0x28]; // mov al,1; ret (4th byte unchanged)

#[derive(Clone, Copy, PartialEq)]
pub enum State { Off, On, OtherVersion, NotFound }

/// GameAssembly.dll: next to the trainer, or in any Steam library listed in libraryfolders.vdf.
pub fn find_dll() -> Option<PathBuf> {
    let mut dirs = vec![];
    if let Ok(exe) = std::env::current_exe() { dirs.extend(exe.parent().map(|p| p.to_path_buf())); }
    // shortcut: only the default Steam install path is read; add a folder picker if users report "not found"
    for steam in [r"C:\Program Files (x86)\Steam", r"C:\Program Files\Steam"] {
        let vdf = std::fs::read_to_string(format!(r"{steam}\steamapps\libraryfolders.vdf")).unwrap_or_default();
        for line in vdf.lines() {
            let parts: Vec<&str> = line.split('"').collect();
            if parts.len() >= 4 && parts[1] == "path" { dirs.push(PathBuf::from(parts[3].replace(r"\\", r"\")).join(GAME_DIR)); }
        }
        dirs.push(PathBuf::from(steam).join(GAME_DIR));
    }
    dirs.into_iter().map(|d| d.join("GameAssembly.dll")).find(|p| p.exists())
}

fn head(path: &PathBuf) -> Option<[u8; 16]> {
    let mut f = std::fs::File::open(path).ok()?;
    f.seek(SeekFrom::Start(OFFSET)).ok()?;
    let mut b = [0u8; 16];
    f.read_exact(&mut b).ok()?;
    Some(b)
}

pub fn state() -> State {
    let Some(p) = find_dll() else { return State::NotFound };
    match head(&p) {
        Some(b) if b == ORIGINAL => State::Off,
        Some(b) if b[..4] == PATCH && b[4..] == ORIGINAL[4..] => State::On,
        _ => State::OtherVersion,
    }
}

/// Turns the unlock on or off. The game must be closed (Windows locks the DLL while it runs).
pub fn set(on: bool) -> Result<(), String> {
    let p = find_dll().ok_or("Game folder not found")?;
    let want = if on { State::On } else { State::Off };
    match state() {
        s if s == want => return Ok(()),
        State::OtherVersion => return Err("Different game version: not patched".into()),
        _ => {}
    }
    let backup = p.with_extension("dll.orig");
    if on && !backup.exists() { std::fs::copy(&p, &backup).map_err(|e| format!("Backup failed: {e}"))?; }
    let mut f = OpenOptions::new().write(true).open(&p).map_err(|_| "Close the game first")?;
    f.seek(SeekFrom::Start(OFFSET)).map_err(|e| e.to_string())?;
    f.write_all(if on { &PATCH[..3] } else { &ORIGINAL[..3] }).map_err(|e| e.to_string())?;
    Ok(())
}
