use std::fs;
use std::io::Read;
use std::path::Path;

use sha2::{Digest, Sha512};

use crate::error::{At, Result};

pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;

    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

pub fn sha256(path: &Path) -> Result<String> {
    use sha2::Sha256;

    let bytes = fs::read(path).at(path)?;

    Ok(hex(&Sha256::digest(bytes)))
}

/// Hash a file in chunks, so a big jar never lands in memory whole.
pub fn sha512(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path).at(path)?;
    let mut hasher = Sha512::new();
    let mut chunk = vec![0; 64 * 1024];

    loop {
        let read = file.read(&mut chunk).at(path)?;

        if read == 0 {
            return Ok(hex(&hasher.finalize()));
        }

        hasher.update(&chunk[..read]);
    }
}

pub fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to).at(to)?;

    for entry in fs::read_dir(from).at(from)? {
        let entry = entry.at(from)?;
        let target = to.join(entry.file_name());

        if entry.file_type().at(&entry.path())?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            copy(&entry.path(), &target)?;
        }
    }

    Ok(())
}

pub fn copy(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).at(parent)?;
    }

    fs::copy(from, to).at(from)?;

    Ok(())
}

/// Write next to the target and rename over it. Modrinth App hard links the
/// files of an instance to its own store, so writing in place would change
/// the store as well.
pub fn write_fresh(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).at(parent)?;
    }

    let part = path.with_extension("smm-part");
    fs::write(&part, bytes).at(&part)?;

    fs::rename(&part, path).at(path).inspect_err(|_| {
        let _ = fs::remove_file(&part);
    })
}
