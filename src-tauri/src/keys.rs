//! Keeps the keys for price sources in the system's password store, never in a file of our own.

use keyring::{Entry, Error};
use stock_view_engine::Credentials;

fn entry(name: &str) -> Result<Entry, String> {
    Entry::new("Stock View", name).map_err(|e| e.to_string())
}

pub fn load() -> Result<Option<Credentials>, String> {
    let read = |name| match entry(name)?.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(Error::NoEntry) => Ok(None),
        Err(e) => Err(e.to_string()),
    };
    Ok(read("alpaca-key-id")?
        .zip(read("alpaca-secret")?)
        .map(|(key_id, secret)| Credentials { key_id, secret }))
}

pub fn save(credentials: &Credentials) -> Result<(), String> {
    for (name, value) in [("alpaca-key-id", &credentials.key_id), ("alpaca-secret", &credentials.secret)] {
        entry(name)?.set_password(value).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn delete() -> Result<(), String> {
    for name in ["alpaca-key-id", "alpaca-secret"] {
        match entry(name)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

const EUROPE: &str = "sparcero-key";

pub fn load_europe() -> Result<Option<String>, String> {
    match entry(EUROPE)?.get_password() {
        Ok(key) => Ok(Some(key)),
        Err(Error::NoEntry) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

pub fn save_europe(key: &str) -> Result<(), String> {
    entry(EUROPE)?.set_password(key).map_err(|e| e.to_string())
}

pub fn delete_europe() -> Result<(), String> {
    match entry(EUROPE)?.delete_credential() {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}
