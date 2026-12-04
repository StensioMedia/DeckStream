use super::wide;
use std::{io, ptr, slice};
use windows_sys::Win32::{Foundation::ERROR_NOT_FOUND, Security::Credentials::*};

fn target(name: &str) -> io::Result<Vec<u16>> {
    if name.is_empty()
        || name.len() > 128
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err(io::Error::other("Ogiltigt hemlighetsnamn"));
    }
    Ok(wide(&format!("DeckStream/{name}")))
}
pub struct Credentials;

impl deckstream_core::ports::SecretStore for Credentials {
    fn set(&self, name: &str, value: &str) -> io::Result<()> {
        let mut name = target(name)?;
        if value.is_empty() || value.len() > 2560 {
            return Err(io::Error::other("Hemligheten måste rymmas i 2560 byte"));
        }
        let entry = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            CredentialBlobSize: value.len() as u32,
            CredentialBlob: value.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // SAFETY: Windows kopierar den giltiga strukturen och dess buffertar under anropet.
        if unsafe { CredWriteW(&entry, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    fn get(&self, name: &str) -> io::Result<Option<String>> {
        let name = target(name)?;
        let mut raw = ptr::null_mut();
        // SAFETY: API:t initierar raw vid framgång. Bufferten kopieras före CredFree.
        unsafe {
            if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) == 0 {
                let e = io::Error::last_os_error();
                return if e.raw_os_error() == Some(ERROR_NOT_FOUND as i32) {
                    Ok(None)
                } else {
                    Err(e)
                };
            }
            let entry = &*raw;
            let result = if entry.CredentialBlobSize == 0 {
                Ok(String::new())
            } else {
                String::from_utf8(
                    slice::from_raw_parts(entry.CredentialBlob, entry.CredentialBlobSize as usize)
                        .to_vec(),
                )
                .map_err(io::Error::other)
            };
            CredFree(raw.cast());
            result.map(Some)
        }
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        let name = target(name)?;
        // SAFETY: name är nollterminerad och lever tills anropet återkommer.
        if unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_NOT_FOUND as i32) {
                return Err(error);
            }
        }
        Ok(())
    }
    fn names(&self) -> io::Result<Vec<String>> {
        let mut count = 0;
        let mut raw = ptr::null_mut();
        // SAFETY: Windows returnerar count giltiga poster och nollterminerade målnamn i en gemensam allokering.
        unsafe {
            if CredEnumerateW(wide("DeckStream/*").as_ptr(), 0, &mut count, &mut raw) == 0 {
                let e = io::Error::last_os_error();
                return if e.raw_os_error() == Some(ERROR_NOT_FOUND as i32) {
                    Ok(Vec::new())
                } else {
                    Err(e)
                };
            }
            let mut names = Vec::new();
            for &entry in slice::from_raw_parts(raw, count as usize) {
                let start = (*entry).TargetName;
                let mut len = 0;
                while *start.add(len) != 0 {
                    len += 1;
                }
                if let Some(s) = String::from_utf16_lossy(slice::from_raw_parts(start, len))
                    .strip_prefix("DeckStream/")
                {
                    names.push(s.to_owned());
                }
            }
            CredFree(raw.cast());
            names.sort();
            Ok(names)
        }
    }
}
