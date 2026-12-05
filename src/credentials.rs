//! One non-roaming, per-user Windows credential. Never serialize the key in settings.
use std::{ptr, slice, str};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_NOT_FOUND},
    Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_MAX_CREDENTIAL_BLOB_SIZE,
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    },
};

const TARGET: &str = "Gloside/MicrosoftTranslator";
const INVALID: &str = "Invalid saved Microsoft Translator credentials. Please enter them again.";
type Entry = (String, String);

// Both values will be used as HTTP header values. Check even a credential
// loaded from Windows, since it can also be edited outside the application.
pub fn validate(key: &str, region: &str) -> Result<(), String> {
    if key.is_empty() || key.len() > 512 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("Enter a valid Microsoft Translator key without spaces.".into());
    }
    if region.len() > 64
        || region.starts_with('-')
        || region.ends_with('-')
        || !region
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err("Enter the Azure region code or leave it blank for a global resource.".into());
    }
    Ok(())
}

pub fn load() -> Result<Option<Entry>, String> {
    read_entry(TARGET)
}

pub fn save(key: &str, region: &str) -> Result<(), String> {
    write_entry(TARGET, key, region)
}

pub fn delete() -> Result<(), String> {
    delete_entry(TARGET)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn wipe(bytes: &mut [u8]) {
    for byte in bytes {
        // Keep these stores even when the buffer is immediately released.
        unsafe { ptr::write_volatile(byte, 0) };
    }
}

fn write_entry(target: &str, key: &str, region: &str) -> Result<(), String> {
    validate(key, region)?;
    let mut target = wide(target);
    let mut user = wide("Microsoft Translator");
    // One atomic update prevents a new key being paired with an old region.
    // NUL cannot occur in either validated value. No JSON or logging copies.
    let mut blob = Vec::with_capacity(key.len() + 1 + region.len());
    blob.extend_from_slice(key.as_bytes());
    blob.push(0);
    blob.extend_from_slice(region.as_bytes());
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        UserName: user.as_mut_ptr(),
        CredentialBlob: blob.as_mut_ptr(),
        CredentialBlobSize: blob.len() as u32,
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..unsafe { std::mem::zeroed() }
    };
    let ok = unsafe { CredWriteW(&credential, 0) };
    wipe(&mut blob);
    if ok == 0 {
        return Err(
            "Could not save Microsoft Translator settings in Windows Credential Manager.".into(),
        );
    }
    Ok(())
}

fn decode(bytes: &[u8]) -> Result<Entry, String> {
    let (key, region) = str::from_utf8(bytes)
        .ok()
        .and_then(|s| s.split_once('\0'))
        .ok_or(INVALID)?;
    validate(key, region).map_err(|_| INVALID)?;
    Ok((key.to_owned(), region.to_owned()))
}

fn read_entry(target: &str) -> Result<Option<Entry>, String> {
    let target = wide(target);
    let mut raw = ptr::null_mut();
    unsafe {
        if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) == 0 {
            return if GetLastError() == ERROR_NOT_FOUND {
                Ok(None)
            } else {
                Err(
                    "Could not read Microsoft Translator settings from Windows Credential Manager."
                        .into(),
                )
            };
        }
        // CredReadW owns one allocation containing the credential and its blob.
        // Decode into owned strings before clearing and freeing that allocation.
        let cred = raw.as_ref().ok_or(INVALID)?;
        let result = if cred.CredentialBlob.is_null()
            || cred.CredentialBlobSize > CRED_MAX_CREDENTIAL_BLOB_SIZE
        {
            Err(INVALID.into())
        } else {
            let bytes =
                slice::from_raw_parts_mut(cred.CredentialBlob, cred.CredentialBlobSize as usize);
            let parsed = decode(bytes);
            wipe(bytes);
            parsed.map(Some)
        };
        CredFree(raw.cast());
        result
    }
}

fn delete_entry(target: &str) -> Result<(), String> {
    let target = wide(target);
    unsafe {
        if CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) == 0
            && GetLastError() != ERROR_NOT_FOUND
        {
            return Err(
                "Could not remove the Microsoft Translator key from Windows Credential Manager."
                    .into(),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::hash_map::RandomState, hash::BuildHasher};

    #[test]
    fn validate_headers_and_reject_malformed_blobs() {
        for key in ["", " ", " test", "key\r\nX: a", "key\0", "abc\t", "字"] {
            assert!(validate(key, "").is_err());
        }
        for region in ["-west", "east-", "east us", "abc\n", "a:b", "a\0b"] {
            assert!(validate("example", region).is_err());
        }
        assert!(validate("example", "eastus2").is_ok());
        assert!(validate("example", "").is_ok());
        assert!(validate(&"k".repeat(513), "").is_err());
        assert!(validate("example", &"r".repeat(65)).is_err());
        for bad in [
            b"fake".as_slice(),
            b"fake\0a\0b",
            b"fake\0\xff",
            b"fake\0a\r\n",
        ] {
            assert_eq!(decode(bad).unwrap_err(), INVALID);
        }
    }

    #[test]
    fn isolated_windows_credential_round_trip() {
        struct Cleanup(String);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = delete_entry(&self.0);
            }
        }
        let id = RandomState::new().hash_one(std::process::id());
        let name = format!("Gloside.Test/MicrosoftTranslator/{id:016x}");
        assert!(read_entry(&name).unwrap().is_none());
        let guard = Cleanup(name);
        let target = &guard.0;
        write_entry(target, "dummy-first", "eastus2").unwrap();
        assert_eq!(
            read_entry(target).unwrap(),
            Some(("dummy-first".into(), "eastus2".into()))
        );
        assert!(write_entry(target, "dummy-invalid", "a\nb").is_err());
        assert_eq!(read_entry(target).unwrap().unwrap().0, "dummy-first");
        write_entry(target, "dummy-second", "").unwrap();
        assert_eq!(
            read_entry(target).unwrap(),
            Some(("dummy-second".into(), String::new()))
        );
        delete_entry(target).unwrap();
        delete_entry(target).unwrap();
        assert!(read_entry(target).unwrap().is_none());
    }
}
