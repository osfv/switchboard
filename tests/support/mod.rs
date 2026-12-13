use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Only a freshly created directory can reach Drop. The name deliberately
/// exercises both Unicode and spaces throughout every fixture's lifetime.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "switchboard test árvíz 日本語 {} {}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn write(&self, file: &str, data: impl AsRef<[u8]>) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // A killed job may still be releasing directory handles after the
        // manager has returned, particularly on an assertion failure.
        let deadline = Instant::now() + Duration::from_secs(2);
        while let Err(error) = fs::remove_dir_all(&self.0) {
            if Instant::now() >= deadline {
                if std::thread::panicking() {
                    eprintln!("Could not clean up {:?}: {error}", self.0);
                    return;
                }
                panic!("Could not clean up {:?}: {error}", self.0);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
