//! Small service-owned records. DPAPI CurrentUser and purpose-bound entropy
//! prevent a completed registration from being accepted for another attempt.
use super::*;
use serde::{Serialize, de::DeserializeOwned};
use vesivo_core::platform::dpapi;

const LIMIT: usize = 1024 * 1024;

fn protect(path: &Path, input: &[u8], seal: bool) -> Result<Zeroizing<Vec<u8>>> {
    let purpose = path
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or_else(storage)?;
    let entropy = format!("Vesivo.Feishu.v1/{purpose}");
    if seal {
        dpapi::seal(entropy.as_bytes(), input, LIMIT)
    } else {
        dpapi::open(entropy.as_bytes(), input, LIMIT)
    }
    .map_err(|_| storage())
}

fn stage(path: &Path) -> PathBuf {
    path.with_extension("next")
}

fn read<T: DeserializeOwned>(path: &Path, source: &Path) -> Result<Option<T>> {
    let file = match platform::open_private_file(source) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut encoded = Zeroizing::new(Vec::new());
    file.take(LIMIT as u64 + 1).read_to_end(&mut encoded)?;
    let clear = protect(path, &encoded, false)?;
    Ok(Some(serde_json::from_slice(&clear)?))
}

pub(super) fn load<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    // A crash after flushing but before renaming must not replay an older
    // credential or turn a completed registration back into a pending one.
    let temp = stage(path);
    if let Some(next) = read(path, &temp)? {
        platform::replace(&temp, path)?;
        return Ok(Some(next));
    }
    read(path, path)
}

pub(super) fn save(path: &Path, value: &impl Serialize) -> Result<()> {
    let data = Zeroizing::new(serde_json::to_vec(value)?);
    let sealed = protect(path, &data, true)?;
    let temp = stage(path);
    let mut f = platform::create_private_file(&temp)?;
    if let Err(e) = f.write_all(&sealed).and_then(|()| f.sync_all()) {
        drop(f);
        let _ = fs::remove_file(&temp);
        return Err(e.into());
    }
    drop(f);
    platform::replace(&temp, path)?;
    Ok(())
}

pub(super) fn delete(path: &Path) -> Result<()> {
    for file in [stage(path), path.to_owned()] {
        match platform::check_private_file(&file) {
            Ok(()) => fs::remove_file(file)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
