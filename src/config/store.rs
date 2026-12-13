//! Only the per-user DPAPI ciphertext ever reaches disk, including in staging
//! files. DPAPI protects against other accounts, not programs running as this user.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows_sys::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

use super::Config;

const HEADER: &[u8] = b"switchboard\x01";
const MAX_BYTES: usize = 4 * 1024 * 1024;
const TOO_LARGE: &str = "The settings file exceeds the 4 MiB limit.";

impl Config {
    /// Only a missing file is a first run. Never silently discard a damaged
    /// configuration or open one protected by a different Windows account.
    pub fn load(path: &Path) -> Result<Self, String> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(format!("Cannot open settings. {error}")),
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("Cannot read settings. {error}"))?;
        if bytes.len() > MAX_BYTES {
            return Err(TOO_LARGE.into());
        }
        if !bytes.starts_with(HEADER) || bytes.len() == HEADER.len() {
            return Err("The settings file is damaged or from an unsupported version.".into());
        }
        let data = &mut bytes[HEADER.len()..];
        let mut json = dpapi(data, Operation::Unprotect).map_err(|error| {
            format!("Cannot unlock settings. Use the original Windows profile or restore a backup. {error}")
        })?;
        let result = serde_json::from_slice::<Self>(&json);
        wipe(&mut json);
        // A serde error may include a malformed field's value.
        let config =
            result.map_err(|_| "Invalid settings. Restore a backup or move the file aside.")?;
        config.validate()?;
        Ok(config)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        // A late save (e.g. window placement on exit) must never replace a file
        // which failed to load, even if the caller fell back to defaults.
        Self::load(path).map_err(|error| format!("Existing settings left unchanged. {error}"))?;
        let mut json = serde_json::to_vec(self).map_err(|_| "Cannot encode settings as JSON.")?;
        if json.len() > MAX_BYTES {
            wipe(&mut json);
            return Err(TOO_LARGE.into());
        }
        let encrypted = dpapi(&mut json, Operation::Protect);
        wipe(&mut json);
        let data = encrypted.map_err(|error| format!("Cannot protect settings. {error}"))?;
        if HEADER.len() + data.len() > MAX_BYTES {
            return Err(TOO_LARGE.into());
        }
        write_atomic(path, &data).map_err(|error| format!("Cannot save settings. {error}"))
    }
}

enum Operation {
    Protect,
    Unprotect,
}

fn dpapi(data: &mut [u8], operation: Operation) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32, // Both callers cap input at 4 MiB.
        pbData: data.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: Input is valid for this synchronous call. The output descriptor
    // is writable. All optional pointers are null and UI prompts are forbidden.
    let success = unsafe {
        match operation {
            Operation::Protect => CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            ),
            Operation::Unprotect => CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            ),
        }
    };
    if success == 0 {
        return Err(io::Error::last_os_error());
    }
    if output.pbData.is_null() {
        return Err(io::Error::other("Windows returned an empty data buffer."));
    }
    // SAFETY: On success DPAPI owns a writable LocalAlloc block of cbData
    // bytes. Copy the result before wiping and freeing the block exactly once.
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = bytes.to_vec();
        wipe(bytes);
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}

fn wipe(bytes: &mut [u8]) {
    for byte in bytes {
        // SAFETY: Each byte is exclusively borrowed. Volatile stores prevent
        // the compiler from eliding the clear just before deallocation.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
}

fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // Keep staging on the target volume. A leftover file from an interruption
    // cannot block later saves or be followed as a link by create_new.
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = path.with_file_name(format!(".switchboard-{}-{nonce}.tmp", std::process::id()));
    let mut file = File::create_new(&temp)?;
    let result = (|| {
        file.write_all(HEADER)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        let source = wide(&temp);
        let destination = wide(path);
        // SAFETY: Both NUL-terminated UTF-16 paths live for the duration of the
        // call. Without COPY_ALLOWED a failed rename never falls back to copying.
        let moved = unsafe {
            MoveFileExW(
                source.as_ptr(),
                destination.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if moved == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
