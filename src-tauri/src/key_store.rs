use std::sync::OnceLock;

use keyring_core::{Entry, Error};

const SERVICE: &str = "cheese-diary";
const USER: &str = "default-api-key";

fn entry() -> Result<Entry, String> {
    static STORE_INIT: OnceLock<Result<(), String>> = OnceLock::new();
    STORE_INIT
        .get_or_init(|| keyring::use_native_store(false).map_err(|err| err.to_string()))
        .clone()?;
    Entry::new(SERVICE, USER).map_err(|err| err.to_string())
}

pub fn set_api_key(value: &str) -> Result<(), String> {
    entry()?.set_password(value).map_err(|err| err.to_string())
}

pub fn get_api_key() -> Result<Option<String>, String> {
    let entry = entry()?;
    match entry.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(Error::NoEntry) => Ok(None),
        Err(err) => Err(err.to_string()),
    }
}

pub fn clear_api_key() -> Result<(), String> {
    let entry = entry()?;
    match entry.delete_credential() {
        Ok(()) => Ok(()),
        Err(Error::NoEntry) => Ok(()),
        Err(err) => Err(err.to_string()),
    }
}
