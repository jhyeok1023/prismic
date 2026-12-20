//! 스킨 Lua를 실행하는 상태. 파일 접근은 스킨 폴더 안으로 막고, 프로세스·환경·네트워크에 닿는 함수는 없앤다.
//! 열어 두는 라이브러리는 beatoraja `SkinLuaAccessor`의 기본 globals와 같다(debug, luajava, C 모듈 로더 제외).
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lua/SkinLuaAccessor.java

use std::cell::Cell;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use mlua::chunk::ChunkMode;
use mlua::{
    Function, HookTriggers, Lua, LuaOptions, MultiValue, StdLib, Table, UserData, UserDataMethods,
    Value, VmState,
};

use crate::LuaSkinError;

/// 스킨 Lua가 쓸 수 있는 메모리. ModernChic 전체 로드가 수십 MB를 쓴다.
const MEMORY_LIMIT_BYTES: usize = 512 * 1024 * 1024;
/// 무한 루프를 끊는 시간. 큰 스킨도 로드는 1초 안에 끝난다.
const RUN_DEADLINE: Duration = Duration::from_secs(20);
const HOOK_INSTRUCTION_INTERVAL: u32 = 100_000;
/// `io.open`·`dofile`·`require`로 읽는 파일 하나의 크기 상한.
const SCRIPT_MAX_BYTES: u64 = 16 * 1024 * 1024;
/// 한 Lua 상태가 `io`로 읽고 쓰는 바이트의 누적 상한. 이 버퍼는 Rust 힙에 있어 `MEMORY_LIMIT_BYTES`가 세지 않는다.
const IO_BUDGET_BYTES: usize = 256 * 1024 * 1024;

/// 스킨 폴더 하나에 묶인 Lua 상태.
pub(crate) struct Sandbox {
    pub(crate) lua: Lua,
    pub(crate) root: Rc<SkinRoot>,
    deadline: Rc<Cell<Instant>>,
}

/// 스킨 Lua가 닿을 수 있는 폴더. 정규화한 절대 경로다.
#[derive(Debug)]
pub(crate) struct SkinRoot {
    canonical: PathBuf,
    io_used_bytes: Cell<usize>,
}

impl SkinRoot {
    pub(crate) fn path(&self) -> &Path {
        &self.canonical
    }

    /// 스킨이 적은 경로를 폴더 안 실제 경로로 바꾼다. 상대 경로는 스킨 폴더 기준이다.
    /// 폴더 밖(`..`, 심볼릭 링크 포함)이면 `None`. 파일이 없어도 부모 폴더가 안에 있으면 돌려준다(쓰기용).
    pub(crate) fn confine(&self, raw: &str) -> Option<PathBuf> {
        let raw = raw.replace('\\', "/");
        let joined = self.canonical.join(&raw);
        let lexical = lexically_normalized(&joined)?;
        if !lexical.starts_with(&self.canonical) {
            return None;
        }
        let existing = if lexical.exists() {
            lexical.clone()
        } else {
            // 대소문자만 다른 경로(Windows에서 만든 스킨)를 찾는다.
            match prismic_skin::resolve_skin_file(&lexical, None) {
                Some(found) if found.exists() => found,
                _ => {
                    // 끊어진 심볼릭 링크도 `exists()`는 거짓이다. 그대로 두면 쓰기가 링크를 따라 폴더 밖에 파일을 만든다.
                    if lexical.symlink_metadata().is_ok() {
                        return None;
                    }
                    let parent = lexical.parent()?.canonicalize().ok()?;
                    let file_name = lexical.file_name()?;
                    return parent
                        .starts_with(&self.canonical)
                        .then(|| parent.join(file_name));
                }
            }
        };
        let canonical = existing.canonicalize().ok()?;
        canonical.starts_with(&self.canonical).then_some(canonical)
    }

    /// `io` 버퍼에 `bytes`를 더 쓸 수 있으면 세고, 상한을 넘으면 에러.
    fn charge_io(&self, bytes: usize) -> Result<(), String> {
        let used = self.io_used_bytes.get().saturating_add(bytes);
        if used > IO_BUDGET_BYTES {
            return Err(format!(
                "skin script exceeded the io limit of {IO_BUDGET_BYTES} bytes"
            ));
        }
        self.io_used_bytes.set(used);
        Ok(())
    }

    pub(crate) fn read(&self, raw: &str) -> Option<Vec<u8>> {
        let path = self.confine(raw)?;
        prismic_fs::read_regular_file(&path, SCRIPT_MAX_BYTES).ok()
    }
}

/// `.`과 `..`을 파일 시스템을 보지 않고 푼다. 루트 위로 올라가면 `None`.
fn lexically_normalized(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            other => out.push(other),
        }
    }
    Some(out)
}

impl Sandbox {
    /// `skin_dir` 안에서만 파일을 읽고 쓰는 Lua 상태를 만든다.
    pub(crate) fn new(skin_dir: &Path) -> Result<Self, LuaSkinError> {
        let canonical = skin_dir.canonicalize().map_err(|source| LuaSkinError::Io {
            path: skin_dir.to_path_buf(),
            source,
        })?;
        let root = Rc::new(SkinRoot {
            canonical,
            io_used_bytes: Cell::new(0),
        });
        let libs = StdLib::COROUTINE
            | StdLib::TABLE
            | StdLib::STRING
            | StdLib::BIT
            | StdLib::MATH
            | StdLib::PACKAGE
            | StdLib::OS;
        let lua = Lua::new_with(libs, LuaOptions::default())?;
        lua.set_memory_limit(MEMORY_LIMIT_BYTES)?;
        let deadline = Rc::new(Cell::new(Instant::now() + RUN_DEADLINE));
        let hook_deadline = Rc::clone(&deadline);
        lua.set_hook(
            HookTriggers::new().every_nth_instruction(HOOK_INSTRUCTION_INTERVAL),
            move |_, _| {
                if Instant::now() > hook_deadline.get() {
                    return Err(mlua::Error::runtime("skin script ran too long"));
                }
                Ok(VmState::Continue)
            },
        )?;
        let sandbox = Self {
            lua,
            root,
            deadline,
        };
        sandbox.restrict_globals()?;
        Ok(sandbox)
    }

    /// 실행 시간 한도를 지금부터 다시 잰다. 로드 단계마다 부른다.
    pub(crate) fn reset_deadline(&self) {
        self.deadline.set(Instant::now() + RUN_DEADLINE);
    }

    /// 스킨 폴더 기준 상대 경로의 Lua 파일을 실행하고 첫 반환값을 돌려준다.
    pub(crate) fn run_file(&self, path: &Path) -> Result<Value, LuaSkinError> {
        self.reset_deadline();
        self.run_file_without_reset(path)
    }

    #[cfg(test)]
    pub(crate) fn set_deadline_for_test(&self, after: Duration) {
        self.deadline.set(Instant::now() + after);
    }

    pub(crate) fn run_file_without_reset(&self, path: &Path) -> Result<Value, LuaSkinError> {
        let raw = path.to_string_lossy();
        let function = load_confined(&self.lua, &self.root, &raw)?;
        Ok(function.call::<Value>(())?)
    }

    fn restrict_globals(&self) -> mlua::Result<()> {
        let lua = &self.lua;
        let globals = lua.globals();

        let os: Table = globals.get("os")?;
        for name in [
            "execute",
            "exit",
            "getenv",
            "remove",
            "rename",
            "tmpname",
            "setlocale",
        ] {
            os.set(name, Value::Nil)?;
        }

        let package: Table = globals.get("package")?;
        package.set("cpath", "")?;
        package.set("loadlib", Value::Nil)?;
        let root_path = self.root.path().to_string_lossy().into_owned();
        package.set("path", format!("{root_path}/?.lua;{root_path}/?/init.lua"))?;
        let searchers: Table = package.get("searchers")?;
        let preload_searcher: Function = searchers.get(1)?;
        let root = Rc::clone(&self.root);
        let file_searcher = lua.create_function(move |lua, name: String| {
            let relative = name.replace('.', "/");
            for candidate in [format!("{relative}.lua"), format!("{relative}/init.lua")] {
                if root.confine(&candidate).is_some_and(|path| path.is_file()) {
                    let loader = load_confined(lua, &root, &candidate)
                        .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                    return Ok(MultiValue::from_vec(vec![
                        Value::Function(loader),
                        Value::String(lua.create_string(&candidate)?),
                    ]));
                }
            }
            Ok(MultiValue::from_vec(vec![Value::String(
                lua.create_string(format!("\n\tno file '{relative}.lua' in skin folder"))?,
            )]))
        })?;
        let new_searchers = lua.create_table()?;
        new_searchers.raw_push(preload_searcher)?;
        new_searchers.raw_push(file_searcher)?;
        package.set("searchers", new_searchers)?;

        let root = Rc::clone(&self.root);
        globals.set(
            "dofile",
            lua.create_function(move |lua, path: String| {
                let function = load_confined(lua, &root, &path)
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                function.call::<MultiValue>(())
            })?,
        )?;
        let root = Rc::clone(&self.root);
        globals.set(
            "loadfile",
            lua.create_function(
                move |lua, path: String| match load_confined(lua, &root, &path) {
                    Ok(function) => Ok((Value::Function(function), Value::Nil)),
                    Err(error) => Ok((
                        Value::Nil,
                        Value::String(lua.create_string(error.to_string())?),
                    )),
                },
            )?,
        )?;
        // 바이트코드 청크는 VM 검증 없이 실행되므로 텍스트만 받는다.
        globals.set(
            "load",
            lua.create_function(|lua, (chunk, name): (mlua::LuaString, Option<String>)| {
                let name = name.unwrap_or_else(|| "=(load)".to_owned());
                match lua
                    .load(chunk.as_bytes().to_vec())
                    .set_name(name)
                    .set_mode(ChunkMode::Text)
                    .into_function()
                {
                    Ok(function) => Ok((Value::Function(function), Value::Nil)),
                    Err(error) => Ok((
                        Value::Nil,
                        Value::String(lua.create_string(error.to_string())?),
                    )),
                }
            })?,
        )?;
        globals.set("loadstring", globals.get::<Value>("load")?)?;
        globals.set("io", io_table(lua, &self.root)?)?;
        Ok(())
    }
}

fn load_confined(lua: &Lua, root: &SkinRoot, raw: &str) -> Result<Function, LuaSkinError> {
    let bytes = root.read(raw).ok_or_else(|| LuaSkinError::Io {
        path: PathBuf::from(raw),
        source: std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "not found in skin folder or outside it",
        ),
    })?;
    Ok(lua
        .load(bytes)
        .set_name(format!("@{raw}"))
        .set_mode(ChunkMode::Text)
        .into_function()?)
}

/// `io.open`이 돌려주는 파일. 읽기는 연 때 전체를 메모리에 올리고, 쓰기는 `close`할 때 한 번에 쓴다.
struct SkinFile {
    root: Rc<SkinRoot>,
    content: Vec<u8>,
    position: usize,
    write_path: Option<PathBuf>,
    append: bool,
    closed: bool,
}

impl SkinFile {
    fn read_line(&mut self, keep_newline: bool) -> Option<Vec<u8>> {
        if self.position >= self.content.len() {
            return None;
        }
        let rest = &self.content[self.position..];
        let end = rest.iter().position(|&byte| byte == b'\n');
        let (line, consumed) = match end {
            Some(index) => (
                &rest[..if keep_newline { index + 1 } else { index }],
                index + 1,
            ),
            None => (rest, rest.len()),
        };
        let line = line.to_vec();
        self.position += consumed;
        Some(line)
    }

    fn read_format(&mut self, lua: &Lua, format: &Value) -> mlua::Result<Value> {
        if let Value::Integer(count) = format {
            let count = usize::try_from(*count).unwrap_or(0);
            if self.position >= self.content.len() {
                return Ok(Value::Nil);
            }
            let end = (self.position + count).min(self.content.len());
            let bytes = self.content[self.position..end].to_vec();
            self.position = end;
            return Ok(Value::String(lua.create_string(bytes)?));
        }
        let format = match format {
            Value::String(text) => text.to_string_lossy(),
            _ => "l".to_owned(),
        };
        match format.trim_start_matches('*').chars().next() {
            Some('a') => {
                let bytes = self.content[self.position.min(self.content.len())..].to_vec();
                self.position = self.content.len();
                Ok(Value::String(lua.create_string(bytes)?))
            }
            Some('L') => match self.read_line(true) {
                Some(line) => Ok(Value::String(lua.create_string(line)?)),
                None => Ok(Value::Nil),
            },
            Some('n') => {
                let rest = String::from_utf8_lossy(&self.content[self.position..]).into_owned();
                let trimmed = rest.trim_start();
                let skipped = rest.len() - trimmed.len();
                let length = trimmed
                    .find(|ch: char| !(ch.is_ascii_digit() || "+-.eExX".contains(ch)))
                    .unwrap_or(trimmed.len());
                match trimmed[..length].parse::<f64>() {
                    Ok(number) => {
                        self.position += skipped + length;
                        Ok(Value::Number(number))
                    }
                    Err(_) => Ok(Value::Nil),
                }
            }
            _ => match self.read_line(false) {
                Some(line) => Ok(Value::String(lua.create_string(line)?)),
                None => Ok(Value::Nil),
            },
        }
    }

    fn flush(&mut self) {
        let Some(path) = &self.write_path else {
            return;
        };
        // 연 뒤에 링크로 바뀐 경로를 따라가지 않는다.
        if path
            .symlink_metadata()
            .is_ok_and(|meta| meta.file_type().is_symlink())
        {
            log::warn!(
                "skin script tried to write through a symlink: {}",
                path.display()
            );
            self.content.clear();
            return;
        }
        let result = if self.append {
            use std::io::Write;
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .and_then(|mut file| file.write_all(&self.content))
        } else {
            std::fs::write(path, &self.content)
        };
        if let Err(error) = result {
            log::warn!("skin script failed to write {}: {error}", path.display());
        }
        self.content.clear();
    }
}

impl UserData for SkinFile {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("read", |lua, file, formats: MultiValue| {
            if formats.is_empty() {
                return Ok(MultiValue::from_vec(vec![
                    file.read_format(lua, &Value::Nil)?,
                ]));
            }
            let mut values = Vec::with_capacity(formats.len());
            for format in formats.iter() {
                values.push(file.read_format(lua, format)?);
            }
            Ok(MultiValue::from_vec(values))
        });
        methods.add_function("lines", |lua, this: mlua::AnyUserData| {
            lua.create_function(move |lua, ()| {
                let mut file = this.borrow_mut::<SkinFile>()?;
                match file.read_line(false) {
                    Some(line) => Ok(Value::String(lua.create_string(line)?)),
                    None => Ok(Value::Nil),
                }
            })
        });
        methods.add_function(
            "write",
            |_, (this, parts): (mlua::AnyUserData, MultiValue)| {
                {
                    let mut file = this.borrow_mut::<SkinFile>()?;
                    if file.write_path.is_none() {
                        return Err(mlua::Error::runtime("file is not open for writing"));
                    }
                    let start_len = file.content.len();
                    for part in parts.iter() {
                        match part {
                            Value::String(text) => file.content.extend_from_slice(&text.as_bytes()),
                            Value::Integer(number) => {
                                file.content
                                    .extend_from_slice(number.to_string().as_bytes());
                            }
                            Value::Number(number) => {
                                file.content
                                    .extend_from_slice(number.to_string().as_bytes());
                            }
                            _ => return Err(mlua::Error::runtime("bad argument to write")),
                        }
                    }
                    let written = file.content.len() - start_len;
                    if let Err(error) = file.root.charge_io(written) {
                        file.content.truncate(start_len);
                        return Err(mlua::Error::runtime(error));
                    }
                }
                Ok(this)
            },
        );
        methods.add_method_mut("close", |_, file, ()| {
            if !file.closed {
                file.flush();
                file.closed = true;
            }
            Ok(true)
        });
        methods.add_method_mut("flush", |_, file, ()| {
            file.flush();
            file.append = true;
            Ok(true)
        });
        methods.add_method_mut(
            "seek",
            |_, file, (whence, offset): (Option<String>, Option<i64>)| {
                let offset = offset.unwrap_or(0);
                let base = match whence.as_deref().unwrap_or("cur") {
                    "set" => 0,
                    "end" => file.content.len() as i64,
                    _ => file.position as i64,
                };
                let position = (base + offset).clamp(0, file.content.len() as i64);
                file.position = usize::try_from(position).unwrap_or(0);
                Ok(position)
            },
        );
    }
}

fn open_file(root: &Rc<SkinRoot>, raw: &str, mode: &str) -> Result<SkinFile, String> {
    let path = root
        .confine(raw)
        .ok_or_else(|| format!("{raw}: outside skin folder"))?;
    let mode = mode.trim_end_matches('b');
    match mode {
        "r" | "" => {
            let content = prismic_fs::read_regular_file(&path, SCRIPT_MAX_BYTES)
                .map_err(|error| format!("{raw}: {error}"))?;
            root.charge_io(content.len())?;
            Ok(SkinFile {
                root: Rc::clone(root),
                content,
                position: 0,
                write_path: None,
                append: false,
                closed: false,
            })
        }
        "w" | "a" | "w+" | "a+" | "r+" => Ok(SkinFile {
            root: Rc::clone(root),
            content: Vec::new(),
            position: 0,
            write_path: Some(path),
            append: mode.starts_with('a') || mode == "r+",
            closed: false,
        }),
        _ => Err(format!("{raw}: unsupported mode {mode}")),
    }
}

fn io_table(lua: &Lua, root: &Rc<SkinRoot>) -> mlua::Result<Table> {
    let io = lua.create_table()?;
    let open_root = Rc::clone(root);
    io.set(
        "open",
        lua.create_function(move |lua, (path, mode): (String, Option<String>)| {
            match open_file(&open_root, &path, mode.as_deref().unwrap_or("r")) {
                Ok(file) => Ok((Value::UserData(lua.create_userdata(file)?), Value::Nil)),
                Err(message) => Ok((Value::Nil, Value::String(lua.create_string(message)?))),
            }
        })?,
    )?;
    let lines_root = Rc::clone(root);
    io.set(
        "lines",
        lua.create_function(move |lua, path: String| {
            let file = open_file(&lines_root, &path, "r").map_err(mlua::Error::runtime)?;
            let file = Rc::new(std::cell::RefCell::new(file));
            lua.create_function(move |lua, ()| match file.borrow_mut().read_line(false) {
                Some(line) => Ok(Value::String(lua.create_string(line)?)),
                None => Ok(Value::Nil),
            })
        })?,
    )?;
    io.set(
        "close",
        lua.create_function(|_, file: mlua::AnyUserData| {
            let mut file = file.borrow_mut::<SkinFile>()?;
            if !file.closed {
                file.flush();
                file.closed = true;
            }
            Ok(true)
        })?,
    )?;
    // 표준 출력에 쓰는 디버그 출력은 버린다.
    io.set("write", lua.create_function(|_, _: MultiValue| Ok(true))?)?;
    lua.globals().set(
        "print",
        lua.create_function(|_, values: MultiValue| {
            let text: Vec<String> = values
                .iter()
                .map(|value| value.to_string().unwrap_or_default())
                .collect();
            log::debug!("skin lua: {}", text.join("\t"));
            Ok(())
        })?,
    )?;
    Ok(io)
}
