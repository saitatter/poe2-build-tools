// SPDX-License-Identifier: AGPL-3.0-only
//! Path of Building (PoE2)'s calculation engine, headless and reusable, calling PoB's lua51.dll directly via FFI.
use flate2::read::ZlibDecoder;
use libloading::Library;
use regex::Regex;
use sha1::{Digest, Sha1};
use std::{
    collections::BTreeMap,
    ffi::{CString, c_char, c_int, c_void},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::{SystemTime, UNIX_EPOCH},
};

pub const DOWNLOAD: &str = "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/releases/latest";
pub const SCRATCH: &str = "pob_headless_";
pub const KEPT_SECONDS: f64 = 3.0 * 24.0 * 3600.0;

pub const PURE: [&str; 32] = [
    "affinities.lua",
    "augments.lua",
    "bases.lua",
    "campaign.lua",
    "combos.lua",
    "conditions.lua",
    "corruption.lua",
    "craft.lua",
    "craft_measure.lua",
    "gems.lua",
    "instills.lua",
    "item.lua",
    "nodes.lua",
    "notables.lua",
    "pairs.lua",
    "polish.lua",
    "requirements.lua",
    "set.lua",
    "sockets.lua",
    "spirit.lua",
    "skills.lua",
    "stats.lua",
    "supports.lua",
    "meta.lua",
    "weak.lua",
    "numbers.lua",
    "finish.lua",
    "together.lua",
    "triage.lua",
    "uniques.lua",
    "upgrades.lua",
    "worn.lua",
];

pub const BOOTSTRAP: &str = include_str!("pob_bootstrap.lua");

static SHARED_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"shared\("(\w+\.lua)"\)"#).unwrap());

pub fn installed(folder: &Path) -> bool {
    folder.join("lua51.dll").is_file()
}

pub fn need(folder: &Path) -> Result<(), String> {
    if !installed(folder) {
        return Err(format!(
            "this needs Path of Building Community (PoE2), which is not in {}. Install it from {DOWNLOAD}, or name its folder in the Settings of the app (\"pob_dir\" in config.json)",
            folder.display()
        ));
    }
    Ok(())
}

/// Where the answer of a calculation is kept. The name changes with anything that can change the answer.
pub fn answer_file(lua_dir: &Path, script: &str, xml: &[u8], args: &BTreeMap<String, String>, install: &Path, cache_dir: &Path) -> PathBuf {
    let mut digest = Sha1::new();
    let mut add = |bytes: &[u8]| {
        digest.update(format!("{}:", bytes.len()).as_bytes());
        digest.update(bytes);
    };
    let manifest_mtime = fs::metadata(install.join("manifest.xml"))
        .and_then(|m| m.modified())
        .and_then(|t| t.duration_since(UNIX_EPOCH).map_err(std::io::Error::other))
        .map(|d| d.as_nanos().to_string())
        .unwrap_or_else(|_| "0".into());
    add(manifest_mtime.as_bytes());
    add(install.to_string_lossy().as_bytes());
    add(BOOTSTRAP.as_bytes());
    let code = fs::read(lua_dir.join(script)).unwrap_or_default();
    add(&code);
    if let Ok(code_str) = std::str::from_utf8(&code) {
        for cap in SHARED_RE.captures_iter(code_str) {
            if let Ok(shared) = fs::read(lua_dir.join(&cap[1])) {
                add(&shared);
            }
        }
    }
    add(xml);
    for (name, value) in args {
        add(name.as_bytes());
        if value.len() < 260
            && !value.contains('\n')
            && Path::new(value).is_file()
            && let Ok(file_bytes) = fs::read(value)
        {
            add(&file_bytes);
            continue;
        }
        add(value.as_bytes());
    }
    let hex: String = digest.finalize().iter().map(|b| format!("{b:02x}")).collect();
    cache_dir.join(format!("{hex}.txt"))
}

pub fn forget(folder: &Path, age_seconds: f64) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if (name.ends_with(".txt") || name.ends_with(".tmp"))
            && let Ok(meta) = entry.metadata()
            && let Ok(mod_t) = meta.modified()
            && let Ok(dur) = mod_t.duration_since(UNIX_EPOCH)
            && now - dur.as_secs_f64() > age_seconds
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub fn tidy(folder: &Path, age_seconds: f64) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(SCRATCH)
            && let Ok(meta) = entry.metadata()
            && let Ok(mod_t) = meta.modified()
            && let Ok(dur) = mod_t.duration_since(UNIX_EPOCH)
            && now - dur.as_secs_f64() >= age_seconds
        {
            let _ = fs::remove_dir(entry.path()); // only succeeds if empty
        }
    }
}

fn b64_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return Err(format!("invalid base64 byte: {b}")),
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}

/// XML bytes from a PoB.xml file or a text file holding a PoB build code.
pub fn load_build(path: &Path) -> Result<Vec<u8>, String> {
    let raw = fs::read(path).map_err(|e| e.to_string())?;
    let trimmed = std::str::from_utf8(&raw).map_err(|e| e.to_string())?.trim();
    if trimmed.starts_with('<') {
        return Ok(trimmed.as_bytes().to_vec());
    }
    let compressed = b64_decode(trimmed)?;
    let mut decoder = ZlibDecoder::new(compressed.as_slice());
    let mut xml = Vec::new();
    decoder.read_to_end(&mut xml).map_err(|e| e.to_string())?;
    Ok(xml)
}

pub trait Runner {
    fn run(&mut self, script: &str, xml: &[u8], args: &BTreeMap<String, String>) -> Result<String, String>;
}

const LUA_GLOBALSINDEX: c_int = -10002;

type LuaNewState = unsafe extern "C" fn() -> *mut c_void;
type LuaOpenLibs = unsafe extern "C" fn(*mut c_void);
type LuaPushLString = unsafe extern "C" fn(*mut c_void, *const c_char, usize);
type LuaSetField = unsafe extern "C" fn(*mut c_void, c_int, *const c_char);
type LuaCreateTable = unsafe extern "C" fn(*mut c_void, c_int, c_int);
type LuaToLString = unsafe extern "C" fn(*mut c_void, c_int, *mut usize) -> *const c_char;
type LuaClose = unsafe extern "C" fn(*mut c_void);
type LuaSetTop = unsafe extern "C" fn(*mut c_void, c_int);
type LuaLoadBuffer = unsafe extern "C" fn(*mut c_void, *const c_char, usize, *const c_char) -> c_int;
type LuaPCall = unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int) -> c_int;

pub struct Engine {
    _lib: Library,
    state: *mut c_void,
    push_lstring: LuaPushLString,
    set_field: LuaSetField,
    create_table: LuaCreateTable,
    to_lstring: LuaToLString,
    set_top: LuaSetTop,
    load_buffer: LuaLoadBuffer,
    pcall: LuaPCall,
    close: LuaClose,
    install: PathBuf,
    lua_dir: PathBuf,
    cache_dir: PathBuf,
}

unsafe impl Send for Engine {}

impl Drop for Engine {
    /// Gives back what Path of Building holds, more than 300 MB.
    fn drop(&mut self) {
        // SAFETY: the state is this engine's own, is used nowhere after this, and its library is unloaded only afterwards.
        unsafe { (self.close)(self.state) }
    }
}

impl Engine {
    pub fn open(install: &Path, lua_dir: &Path, cache_dir: &Path) -> Result<Self, String> {
        need(install)?;
        forget(cache_dir, KEPT_SECONDS);
        tidy(&std::env::temp_dir(), 24.0 * 3600.0);
        if let Ok(path) = std::env::var("PATH") {
            let new_path = format!("{};{path}", install.display());
            // SAFETY: setting process PATH before loading PoB's lua51.dll so its sibling DLLs resolve.
            unsafe { std::env::set_var("PATH", new_path) };
        }
        std::env::set_current_dir(install).map_err(|e| e.to_string())?;
        // SAFETY: loading Path of Building's lua51.dll from verified installation path.
        unsafe {
            let lib = Library::new(install.join("lua51.dll")).map_err(|e| e.to_string())?;
            let new_state: LuaNewState = *lib.get(b"luaL_newstate\0").map_err(|e| e.to_string())?;
            let open_libs: LuaOpenLibs = *lib.get(b"luaL_openlibs\0").map_err(|e| e.to_string())?;
            let push_lstring: LuaPushLString = *lib.get(b"lua_pushlstring\0").map_err(|e| e.to_string())?;
            let set_field: LuaSetField = *lib.get(b"lua_setfield\0").map_err(|e| e.to_string())?;
            let create_table: LuaCreateTable = *lib.get(b"lua_createtable\0").map_err(|e| e.to_string())?;
            let to_lstring: LuaToLString = *lib.get(b"lua_tolstring\0").map_err(|e| e.to_string())?;
            let set_top: LuaSetTop = *lib.get(b"lua_settop\0").map_err(|e| e.to_string())?;
            let load_buffer: LuaLoadBuffer = *lib.get(b"luaL_loadbuffer\0").map_err(|e| e.to_string())?;
            let pcall: LuaPCall = *lib.get(b"lua_pcall\0").map_err(|e| e.to_string())?;
            let close: LuaClose = *lib.get(b"lua_close\0").map_err(|e| e.to_string())?;
            let state = new_state();
            if state.is_null() {
                return Err("luaL_newstate returned null".into());
            }
            open_libs(state);
            let mut engine = Engine {
                _lib: lib,
                state,
                push_lstring,
                set_field,
                create_table,
                to_lstring,
                set_top,
                load_buffer,
                pcall,
                close,
                install: install.into(),
                lua_dir: lua_dir.into(),
                cache_dir: cache_dir.into(),
            };
            let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
            let scratch = std::env::temp_dir().join(format!("{SCRATCH}{}-{ns}", std::process::id()));
            let _ = fs::create_dir_all(&scratch);
            engine.set_global("SCRATCH", scratch.to_string_lossy().replace('\\', "/").as_bytes())?;
            engine.exec(BOOTSTRAP)?;
            Ok(engine)
        }
    }

    fn set_global(&mut self, name: &str, value: &[u8]) -> Result<(), String> {
        let cname = CString::new(name).map_err(|e| e.to_string())?;
        unsafe {
            (self.push_lstring)(self.state, value.as_ptr() as *const c_char, value.len());
            (self.set_field)(self.state, LUA_GLOBALSINDEX, cname.as_ptr());
        }
        Ok(())
    }

    fn exec(&mut self, code: &str) -> Result<String, String> {
        let chunk = CString::new("=pob").unwrap();
        unsafe {
            let mut status = (self.load_buffer)(self.state, code.as_ptr() as *const c_char, code.len(), chunk.as_ptr());
            if status == 0 {
                status = (self.pcall)(self.state, 0, 1, 0);
            }
            let mut len = 0usize;
            let ptr = (self.to_lstring)(self.state, -1, &mut len);
            let text = if ptr.is_null() { String::new() } else { String::from_utf8_lossy(std::slice::from_raw_parts(ptr as *const u8, len)).into_owned() };
            (self.set_top)(self.state, 0);
            if status != 0 { Err(text) } else { Ok(text) }
        }
    }
}

impl Runner for Engine {
    fn run(&mut self, script: &str, xml: &[u8], args: &BTreeMap<String, String>) -> Result<String, String> {
        let clean: BTreeMap<String, String> = args.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| (k.clone(), v.clone())).collect();
        let kept = PURE.contains(&script).then(|| answer_file(&self.lua_dir, script, xml, &clean, &self.install, &self.cache_dir));
        if let Some(ref path) = kept
            && path.exists()
            && let Ok(text) = fs::read_to_string(path)
        {
            return Ok(text);
        }
        self.set_global("BUILD_XML", xml)?;
        let script_path = if Path::new(script).is_absolute() { script.replace('\\', "/") } else { self.lua_dir.join(script).to_string_lossy().replace('\\', "/") };
        self.set_global("SCRIPT", script_path.as_bytes())?;
        unsafe {
            (self.create_table)(self.state, 0, clean.len() as c_int);
            for (k, v) in &clean {
                let ck = CString::new(k.as_str()).map_err(|e| e.to_string())?;
                (self.push_lstring)(self.state, v.as_ptr() as *const c_char, v.len());
                (self.set_field)(self.state, -2, ck.as_ptr());
            }
            (self.set_field)(self.state, LUA_GLOBALSINDEX, c"ARGS".as_ptr());
        }
        let text = self.exec("return __run()")?;
        if let Some(path) = kept {
            let _ = fs::create_dir_all(&self.cache_dir);
            let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
            if fs::write(&tmp, &text).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
        Ok(text)
    }
}
