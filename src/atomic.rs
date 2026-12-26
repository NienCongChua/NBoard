//! Shared by the installer and user preferences.
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::{fs, io};

// Write atomically so that a running process can keep the old mapping.
pub fn write_atomic(path: &Path, bytes: &[u8], mode: u32, preserve_mode: bool) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Invalid destination"))?;
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(".nboard-{}.tmp", std::process::id()));
    let mut out = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(if preserve_mode { 0o600 } else { mode })
        .open(&tmp)?;
    let result = out
        .write_all(bytes)
        .and_then(|_| {
            // umask applies to new files. Restore the original permissions
            // of an existing config only after its contents are complete.
            if preserve_mode {
                out.set_permissions(fs::Permissions::from_mode(mode))?;
            }
            out.sync_all()
        })
        .and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
