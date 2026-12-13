//! Resolve an explicitly approved recipe, without implicit shell expansion or
//! trusting an executable in the project just because it has a familiar name.

use super::LaunchSpec;
use crate::config::format_args;
use std::collections::{BTreeMap, HashSet};
use std::env;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

pub(super) struct CommandLine {
    pub image: Vec<u16>,
    pub command: Vec<u16>,
    pub cwd: Vec<u16>,
    pub environment: Vec<u16>,
    pub batch: bool,
}

impl CommandLine {
    pub fn helper(image: &Path, mode: &str) -> std::io::Result<Self> {
        let directory = image
            .parent()
            .filter(|dir| dir.is_absolute())
            .ok_or_else(|| std::io::Error::other("The helper executable needs a full path"))?;
        let cwd = wide(directory).map_err(std::io::Error::other)?;
        let image = wide(image).map_err(std::io::Error::other)?;
        let mut command = vec![b'"' as u16];
        command.extend_from_slice(&image[..image.len() - 1]);
        command.extend("\" ".encode_utf16());
        command.extend(mode.encode_utf16());
        command.push(0);
        Ok(Self {
            image,
            command,
            cwd,
            environment: Vec::new(),
            batch: false,
        })
    }

    pub fn new(spec: &LaunchSpec) -> Result<Self, String> {
        if !spec.cwd.is_absolute() || !spec.cwd.is_dir() {
            return Err(
                "The working folder is missing or inaccessible. Edit the project path.".into(),
            );
        }
        if spec.program.trim().is_empty() || spec.program.contains(['"', '\r', '\n', '\0']) {
            return Err(
                "Specify an executable without quotes. Put arguments in their own field.".into(),
            );
        }
        if spec.args.iter().any(|arg| arg.contains(['\r', '\n', '\0'])) {
            return Err("Arguments must be a single line without null characters.".into());
        }

        let environment = environment(&spec.env)?;
        let search = spec
            .env
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("PATH"))
            .map(|(_, value)| OsString::from(value))
            .or_else(|| env::var_os("PATH"))
            .unwrap_or_default();
        let program = resolve(&spec.program, &spec.cwd, &search)?;
        let (image, command) = command_for(&program, &spec.args)?;
        let command = wide(&command)?;
        if command.len() > 32767 {
            return Err("The Windows command line exceeds 32,767 UTF-16 units.".into());
        }
        Ok(Self {
            image: wide(&image)?,
            command,
            cwd: wide(&spec.cwd)?,
            environment,
            batch: image != program,
        })
    }
}

fn wide(text: impl AsRef<OsStr>) -> Result<Vec<u16>, String> {
    let mut buffer: Vec<_> = text.as_ref().encode_wide().collect();
    if buffer.contains(&0) {
        return Err("Paths and command lines cannot contain null characters.".into());
    }
    buffer.push(0);
    Ok(buffer)
}

fn resolve(name: &str, cwd: &Path, search: &OsStr) -> Result<PathBuf, String> {
    let extension = Path::new(name).extension().unwrap_or_default();
    let explicit = ["exe", "com", "bat", "cmd"]
        .iter()
        .any(|ext| extension.eq_ignore_ascii_case(ext));
    let find = |dir: &Path| {
        if explicit {
            let path = dir.join(name);
            return path.is_file().then_some(path);
        }
        ["exe", "com", "cmd", "bat"]
            .iter()
            .map(|ext| dir.join(format!("{name}.{ext}")))
            .find(|path| path.is_file())
    };

    let path = Path::new(name);
    if !path.is_absolute()
        && (path.has_root() || matches!(path.components().next(), Some(Component::Prefix(_))))
    {
        return Err(
            "Use a full executable path or an explicit relative path such as .\\bin\\server.exe."
                .into(),
        );
    }
    if path.is_absolute() || name.contains(['\\', '/']) {
        find(cwd)
            .ok_or_else(|| "The launch command was not found. Check the executable path.".into())
    } else {
        env::split_paths(search)
            .filter(|dir| dir.is_absolute())
            .find_map(|dir| find(&dir))
            .ok_or_else(|| "The launch command was not found on PATH. Use a full path or put arguments in their own field.".into())
    }
}

fn command_for(program: &Path, args: &[String]) -> Result<(PathBuf, String), String> {
    let path = program
        .to_str()
        .ok_or("The executable path contains invalid Unicode.")?;
    let ext = program.extension().unwrap_or_default();
    if !ext.eq_ignore_ascii_case("cmd") && !ext.eq_ignore_ascii_case("bat") {
        return Ok((
            program.to_owned(),
            format!("\"{path}\" {}", format_args(args)),
        ));
    }

    // Package-manager shims are batch files. CRT argument quoting alone cannot
    // prevent cmd.exe expansion. Reject rather than approximate shell escaping.
    if path.contains(['"', '%', '!', '^', '&', '|', '<', '>', '\r', '\n'])
        || args
            .iter()
            .any(|arg| arg.contains(['"', '%', '!', '^', '&', '|', '<', '>', '(', ')', '\r', '\n']))
    {
        return Err("This batch command uses shell metacharacters. Select the underlying executable or simplify the arguments.".into());
    }
    let interpreter = system_cmd()?;
    let line = format!(
        "\"{}\" /d /s /v:off /c \"\"{path}\" {}\"",
        interpreter.display(),
        format_args(args)
    );
    if line.encode_utf16().count() > 8191 {
        return Err(
            "This batch command exceeds the Windows command processor's length limit.".into(),
        );
    }
    Ok((interpreter, line))
}

fn system_cmd() -> Result<PathBuf, String> {
    let mut buffer = [0; 32768];
    // SAFETY: the count is the actual writable UTF-16 buffer length.
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err("Windows could not locate its command processor.".into());
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..length])).join("cmd.exe"))
}

fn environment(overrides: &BTreeMap<String, String>) -> Result<Vec<u16>, String> {
    if overrides.is_empty() {
        return Ok(Vec::new()); // NULL means inherit the parent's environment.
    }
    // Windows keys are case insensitive. Keep the original name and value,
    // replacing inherited Path when the project defines PATH, for example.
    let mut variables: BTreeMap<_, _> = env::vars_os()
        .map(|(key, value)| (key.to_string_lossy().to_uppercase(), (key, value)))
        .collect();
    let mut seen = HashSet::new();
    for (key, value) in overrides {
        if key.is_empty() || key.contains(['=', '\0']) || value.contains('\0') {
            return Err("An environment variable has an invalid name or a null character.".into());
        }
        let normalized = key.to_uppercase();
        if !seen.insert(normalized.clone()) {
            return Err("An environment variable was set twice with different casing.".into());
        }
        variables.insert(normalized, (OsString::from(key), OsString::from(value)));
    }
    let mut block = Vec::new();
    for (name, value) in variables.values() {
        block.extend(name.encode_wide());
        block.push(b'=' as u16);
        block.extend(value.encode_wide());
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shims_reject_expansion_and_chaining() {
        let shim = Path::new(r"C:\Program Files\nodejs\npm.cmd");
        for bad in [
            "x&other", "%VAR%", "x|other", "x>file", "\"", "x^y", "!VAR!", "x\n",
        ] {
            assert!(command_for(shim, &[bad.into()]).is_err());
        }
        let (exe, line) = command_for(shim, &["run".into(), "dev:local".into()]).unwrap();
        assert!(exe.ends_with("cmd.exe"));
        assert!(line.ends_with(r#"/c ""C:\Program Files\nodejs\npm.cmd" run dev:local""#));
    }

    #[test]
    fn unqualified_executable_does_not_search_current_directory() {
        let current = env::current_exe().unwrap();
        let name = current.file_name().unwrap().to_str().unwrap();
        let dir = current.parent().unwrap();
        assert!(resolve(name, dir, OsStr::new(".;;relative")).is_err());
        assert_eq!(resolve(name, dir, dir.as_os_str()).unwrap(), current);
        assert!(resolve(r"C:program.exe", dir, OsStr::new("")).is_err());
    }
}
