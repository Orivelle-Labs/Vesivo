//! Shared Windows CurrentUser DPAPI binding. Each caller supplies a distinct
//! record purpose and its own size limit. This layer never selects a user,
//! a path, an account, or an interactive prompt.
use std::{
    io,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use zeroize::{Zeroize, Zeroizing};

pub fn seal(scope: &[u8], bytes: &[u8], limit: usize) -> io::Result<Zeroizing<Vec<u8>>> {
    transform(true, scope, bytes, limit)
}
pub fn open(scope: &[u8], bytes: &[u8], limit: usize) -> io::Result<Zeroizing<Vec<u8>>> {
    transform(false, scope, bytes, limit)
}

struct Output(CRYPT_INTEGER_BLOB);
impl Drop for Output {
    fn drop(&mut self) {
        if !self.0.pbData.is_null() {
            // DPAPI allocates both types of result with LocalAlloc.
            unsafe {
                std::slice::from_raw_parts_mut(self.0.pbData, self.0.cbData as usize).zeroize();
                LocalFree(self.0.pbData.cast());
            }
        }
    }
}

fn transform(
    seal: bool,
    scope: &[u8],
    input: &[u8],
    limit: usize,
) -> io::Result<Zeroizing<Vec<u8>>> {
    if !(1..=4096).contains(&scope.len())
        || input.is_empty()
        || input.len() > limit
        || limit > 1024 * 1024
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let blob = |data: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut out = Output(CRYPT_INTEGER_BLOB::default());
    // Both operations are synchronous. The API borrows the two input
    // buffers and returns a fresh output allocation. No prompt is allowed.
    let ok = unsafe {
        if seal {
            CryptProtectData(
                &blob(input),
                null(),
                &blob(scope),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out.0,
            )
        } else {
            CryptUnprotectData(
                &blob(input),
                null_mut(),
                &blob(scope),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out.0,
            )
        }
    };
    let len = out.0.cbData as usize;
    if ok == 0 || out.0.pbData.is_null() || !(1..=limit).contains(&len) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let bytes = unsafe { std::slice::from_raw_parts(out.0.pbData, len) };
    Ok(Zeroizing::new(bytes.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purpose_ceiling_and_corrupt_inputs_are_enforced() {
        let bytes = b"disposable synthetic value";
        let mut sealed = seal(b"test/one", bytes, 4096).unwrap();
        assert_eq!(open(b"test/one", &sealed, 4096).unwrap().as_slice(), bytes);
        assert!(open(b"test/two", &sealed, 4096).is_err());
        assert!(open(b"test/one", &sealed, sealed.len() - 1).is_err());
        assert!(seal(b"", bytes, 4096).is_err());
        assert!(seal(b"test/one", bytes, bytes.len()).is_err());
        sealed.clear();
        assert!(open(b"test/one", &sealed, 4096).is_err());
    }
}
