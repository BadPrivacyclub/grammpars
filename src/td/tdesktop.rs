use crate::api::{read_session, write_session, SessionData, SessionFormat};
use crate::crypto::CryptoUtils;
use crate::error::{OpenteleError, Result};
use crate::qt_compat::{QByteArray, QDataStream, QDataStreamWriter};
use crate::td::auth::{AuthKey, AuthKeyType, AUTH_KEY_LEN};
use crate::td::storage::{FileWriteDescriptor, Storage};
use rand::RngCore;
use std::collections::HashSet;
use std::fmt;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use zeroize::Zeroize;

const DEFAULT_KEY_FILE: &str = "data";
const APP_VERSION: u32 = 5_001_000;
/// Largest number of account slots Telegram Desktop accepts in one `tdata`.
pub const MAX_ACCOUNTS: usize = 6;
const MAX_AUTH_KEYS: usize = 100;
const MTP_AUTHORIZATION_BLOCK_ID: i32 = 75;

/// A Telegram Desktop `tdata` directory.
pub struct TDesktop {
    base_path: PathBuf,
    key_file: String,
    passcode: String,
    local_key: Option<AuthKey>,
    accounts: Vec<Account>,
}

impl fmt::Debug for TDesktop {
    /// Formats desktop metadata while redacting the local passcode and key bytes.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TDesktop")
            .field("base_path", &self.base_path)
            .field("key_file", &self.key_file)
            .field("passcode", &"[REDACTED]")
            .field("local_key", &self.local_key)
            .field("accounts", &self.accounts)
            .finish()
    }
}

impl Drop for TDesktop {
    /// Zeroizes the local passcode before its allocation is released.
    fn drop(&mut self) {
        self.passcode.zeroize();
    }
}

/// Metadata for an account stored in `tdata`.
#[derive(Debug, Clone)]
pub struct Account {
    index: u32,
    active: bool,
    auth_key: Option<AuthKey>,
    user_id: u64,
    main_dc: u32,
}

impl Account {
    /// Account slot index in the `tdata` directory.
    #[must_use]
    pub const fn index(&self) -> u32 {
        self.index
    }

    /// Whether this is the active Telegram Desktop account.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// Telegram user ID, when already resolved from MTP authorization data.
    #[must_use]
    pub const fn user_id(&self) -> u64 {
        self.user_id
    }

    /// Home Telegram data-center ID, when already resolved.
    #[must_use]
    pub const fn main_dc(&self) -> u32 {
        self.main_dc
    }
}

struct LoadedAuthorization {
    auth_key: AuthKey,
    user_id: u64,
    main_dc: u32,
}

impl TDesktop {
    /// Creates a handle for a `tdata` directory without reading it.
    ///
    /// # Errors
    ///
    /// This constructor currently performs no I/O and returns no errors. The
    /// result remains wrapped to preserve a uniform construction API.
    pub fn new<P: AsRef<Path>>(base_path: P) -> Result<Self> {
        Ok(Self {
            base_path: base_path.as_ref().to_path_buf(),
            key_file: DEFAULT_KEY_FILE.to_string(),
            passcode: String::new(),
            local_key: None,
            accounts: Vec::new(),
        })
    }

    /// Sets the Telegram Desktop local passcode used for loading or saving.
    #[must_use]
    pub fn with_passcode(mut self, passcode: impl Into<String>) -> Self {
        self.passcode = passcode.into();
        self
    }

    /// Returns the directory represented by this handle.
    #[must_use]
    pub fn base_path(&self) -> &Path {
        &self.base_path
    }

    /// Returns account entries loaded from the key file.
    #[must_use]
    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    /// Loads and authenticates the key file and account list.
    ///
    /// # Errors
    ///
    /// Returns an error when storage files are missing or malformed, the
    /// passcode is incorrect, decryption fails, or account metadata is invalid.
    pub fn load_tdata(&mut self) -> Result<()> {
        let key_file_name = format!("key_{}", self.key_file);
        let (payload, _) = Storage::read_tdf_file(&self.base_path, &key_file_name)?;
        let mut stream = QDataStream::new(Cursor::new(payload));
        let salt = stream.read_qbytearray()?;
        let key_encrypted = stream.read_qbytearray()?;
        let info_encrypted = stream.read_qbytearray()?;
        if salt.is_null || salt.data.len() != 32 {
            return Err(OpenteleError::InvalidTData(format!(
                "local-key salt must contain 32 bytes, got {}",
                salt.data.len()
            )));
        }

        let passcode_key = AuthKey::new(
            CryptoUtils::derive_local_key(self.passcode.as_bytes(), &salt.data)?,
            AuthKeyType::Local,
            0,
        )?;
        let key_inner_data = Storage::decrypt_local(&key_encrypted.data, &passcode_key)?;
        if key_inner_data.len() != AUTH_KEY_LEN {
            return Err(OpenteleError::InvalidTData(format!(
                "local key must contain {AUTH_KEY_LEN} bytes, got {}",
                key_inner_data.len()
            )));
        }
        let local_key = AuthKey::new(key_inner_data, AuthKeyType::Local, 0)?;

        let info_inner_data = Storage::decrypt_local(&info_encrypted.data, &local_key)?;
        let mut info_stream = QDataStream::new(Cursor::new(info_inner_data));
        let count = info_stream.read_i32()?;
        if count <= 0 || count as usize > MAX_ACCOUNTS {
            return Err(OpenteleError::InvalidTData(format!(
                "account count must be between 1 and {MAX_ACCOUNTS}, got {count}"
            )));
        }

        let mut accounts = Vec::with_capacity(count as usize);
        let mut seen = HashSet::with_capacity(count as usize);
        for _ in 0..count {
            let index = info_stream.read_i32()?;
            if index < 0 || index as usize >= MAX_ACCOUNTS || !seen.insert(index) {
                return Err(OpenteleError::InvalidTData(format!(
                    "invalid or duplicate account index: {index} (slots 0 to {} are valid)",
                    MAX_ACCOUNTS - 1
                )));
            }
            accounts.push(Account {
                index: index as u32,
                active: false,
                auth_key: None,
                user_id: 0,
                main_dc: 0,
            });
        }

        let active_index = info_stream.read_i32()?;
        let mut found_active = false;
        for account in &mut accounts {
            if account.index == active_index as u32 && active_index >= 0 {
                account.active = true;
                found_active = true;
            }
        }
        if !found_active {
            return Err(OpenteleError::InvalidTData(format!(
                "active account index {active_index} is not in the account list"
            )));
        }

        self.local_key = Some(local_key);
        self.accounts = accounts;
        Ok(())
    }

    /// Loads the authorization key for an account index.
    ///
    /// # Errors
    ///
    /// Returns an error when the account is unknown, its storage file cannot be
    /// read or decrypted, or its authorization metadata is invalid.
    pub fn load_auth_key(&self, account_index: u32) -> Result<(AuthKey, u32)> {
        let loaded = self.load_authorization(account_index)?;
        Ok((loaded.auth_key, loaded.main_dc))
    }

    /// Loads and validates the serialized authorization record for one account.
    fn load_authorization(&self, account_index: u32) -> Result<LoadedAuthorization> {
        if !self
            .accounts
            .iter()
            .any(|account| account.index == account_index)
        {
            return Err(OpenteleError::InvalidArgument(format!(
                "account index {account_index} is not loaded"
            )));
        }
        let local_key = self
            .local_key
            .as_ref()
            .ok_or_else(|| OpenteleError::InvalidTData("local key is not loaded".into()))?;
        let data_name = compose_data_name(&self.key_file, account_index)?;
        let file_part = Storage::to_file_part(Storage::compute_data_name_key(&data_name));
        let (payload, _) = Storage::read_tdf_file(&self.base_path, &file_part)?;
        let mut stream = QDataStream::new(Cursor::new(payload));
        let encrypted = stream.read_qbytearray()?;
        let decrypted = Storage::decrypt_local(&encrypted.data, local_key)?;
        let mut stream = QDataStream::new(Cursor::new(decrypted));

        let block_id = stream.read_i32()?;
        if block_id != MTP_AUTHORIZATION_BLOCK_ID {
            return Err(OpenteleError::InvalidTData(format!(
                "expected MTP authorization block {MTP_AUTHORIZATION_BLOCK_ID}, got {block_id}"
            )));
        }
        let serialized = stream.read_qbytearray()?;
        let mut authorization = QDataStream::new(Cursor::new(serialized.data));
        let user_low = authorization.read_i32()?;
        let mut main_dc = authorization.read_i32()?;
        let user_id = if user_low == -1 && main_dc == -1 {
            let user_id = authorization.read_u64()?;
            main_dc = authorization.read_i32()?;
            user_id
        } else {
            u64::from(user_low as u32)
        };
        validate_dc(main_dc)?;

        let key_count = authorization.read_i32()?;
        if key_count <= 0 || key_count as usize > MAX_AUTH_KEYS {
            return Err(OpenteleError::InvalidTData(format!(
                "invalid authorization-key count: {key_count}"
            )));
        }
        let mut main_key = None;
        for _ in 0..key_count {
            let dc_id = authorization.read_i32()?;
            let key = authorization.read_raw_data(AUTH_KEY_LEN)?;
            // Telegram Desktop also stores keys under shifted IDs (for example 1004),
            // so only the entry matching the main DC is validated and kept.
            if dc_id == main_dc {
                main_key = Some(AuthKey::new(key, AuthKeyType::ReadFromFile, dc_id as u32)?);
            }
        }
        let auth_key = main_key.ok_or_else(|| {
            OpenteleError::InvalidTData("main DC authorization key was not found".into())
        })?;
        Ok(LoadedAuthorization {
            auth_key,
            user_id,
            main_dc: main_dc as u32,
        })
    }

    /// Exports one account into a Telethon or grammers `SQLite` session.
    ///
    /// # Errors
    ///
    /// Returns an error when the account authorization cannot be loaded, the DC
    /// is unsupported, or the destination session cannot be written safely.
    pub fn export_session<P: AsRef<Path>>(
        &self,
        session_path: P,
        format: SessionFormat,
        account_index: u32,
    ) -> Result<()> {
        let data = self.session_data(account_index)?;
        write_session(session_path.as_ref(), format, &data)
    }

    /// Loads the authorization data of one account in the shared session form.
    ///
    /// # Errors
    ///
    /// Returns an error when the account authorization cannot be loaded.
    pub fn session_data(&self, account_index: u32) -> Result<SessionData> {
        let loaded = self.load_authorization(account_index)?;
        Ok(SessionData {
            auth_key: loaded.auth_key.as_bytes().to_vec(),
            dc_id: loaded.main_dc,
            user_id: Some(loaded.user_id).filter(|id| *id != 0),
            api_id: None,
        })
    }

    /// Imports a `SQLite` session into an in-memory Telegram Desktop account.
    ///
    /// # Errors
    ///
    /// Returns an error for a zero user ID, an unreadable or unsupported session,
    /// an invalid DC, or malformed authorization key material.
    pub fn import_session<P: AsRef<Path>, Q: AsRef<Path>>(
        session_path: P,
        format: SessionFormat,
        user_id: u64,
        base_path: Q,
    ) -> Result<Self> {
        if user_id == 0 {
            return Err(OpenteleError::InvalidArgument(
                "Telegram user ID must be non-zero".into(),
            ));
        }
        let data = read_session(session_path.as_ref(), format)?;
        let (auth_key_bytes, dc_id) = (data.auth_key.clone(), data.dc_id);
        validate_dc(dc_id as i32)?;

        let mut local_key_bytes = vec![0u8; AUTH_KEY_LEN];
        rand::thread_rng().fill_bytes(&mut local_key_bytes);
        let local_key = AuthKey::new(local_key_bytes, AuthKeyType::Local, 0)?;
        let auth_key = AuthKey::new(auth_key_bytes, AuthKeyType::ReadFromFile, dc_id)?;
        let mut tdesktop = Self::new(base_path)?;
        tdesktop.local_key = Some(local_key);
        tdesktop.accounts.push(Account {
            index: 0,
            active: true,
            auth_key: Some(auth_key),
            user_id,
            main_dc: dc_id,
        });
        Ok(tdesktop)
    }

    /// Adds an account from shared session data and returns its slot index.
    ///
    /// The first account added to an empty handle becomes the active account.
    ///
    /// # Errors
    ///
    /// Returns an error for a zero or duplicate user ID, an invalid DC or key, or
    /// when the limit of [`MAX_ACCOUNTS`] accounts is reached.
    pub fn add_account(&mut self, data: &SessionData, user_id: u64) -> Result<u32> {
        if user_id == 0 {
            return Err(OpenteleError::InvalidArgument(
                "Telegram user ID must be non-zero".into(),
            ));
        }
        validate_dc(data.dc_id as i32)?;
        if self.accounts.len() >= MAX_ACCOUNTS {
            return Err(OpenteleError::InvalidArgument(format!(
                "Telegram Desktop supports at most {MAX_ACCOUNTS} accounts in one tdata"
            )));
        }
        if self
            .accounts
            .iter()
            .any(|account| account.user_id == user_id)
        {
            return Err(OpenteleError::InvalidArgument(format!(
                "user ID {user_id} is already present in this tdata"
            )));
        }
        if self.local_key.is_none() {
            let mut local_key_bytes = vec![0u8; AUTH_KEY_LEN];
            rand::thread_rng().fill_bytes(&mut local_key_bytes);
            self.local_key = Some(AuthKey::new(local_key_bytes, AuthKeyType::Local, 0)?);
        }
        let auth_key = AuthKey::new(data.auth_key.clone(), AuthKeyType::ReadFromFile, data.dc_id)?;
        let index = (0..MAX_ACCOUNTS as u32)
            .find(|slot| self.accounts.iter().all(|account| account.index != *slot))
            .ok_or_else(|| OpenteleError::InvalidArgument("no free account slot".into()))?;
        let active = self.accounts.is_empty();
        self.accounts.push(Account {
            index,
            active,
            auth_key: Some(auth_key),
            user_id,
            main_dc: data.dc_id,
        });
        Ok(index)
    }

    /// Writes a Telegram Desktop-compatible `tdata` directory.
    ///
    /// # Errors
    ///
    /// Returns an error for missing or inconsistent account data, an unsupported
    /// DC, encryption failure, or an I/O failure while replacing storage files.
    pub fn save_tdata(&self) -> Result<()> {
        let local_key = self
            .local_key
            .as_ref()
            .ok_or_else(|| OpenteleError::InvalidTData("local key is missing".into()))?;
        if self.accounts.is_empty() || self.accounts.len() > MAX_ACCOUNTS {
            return Err(OpenteleError::InvalidTData(format!(
                "account count must be between 1 and {MAX_ACCOUNTS}"
            )));
        }

        let mut resolved = Vec::with_capacity(self.accounts.len());
        for account in &self.accounts {
            if let Some(auth_key) = &account.auth_key {
                validate_dc(account.main_dc as i32)?;
                if account.user_id == 0 || auth_key.dc_id() != account.main_dc {
                    return Err(OpenteleError::InvalidTData(
                        "account metadata and authorization key are inconsistent".into(),
                    ));
                }
                resolved.push(LoadedAuthorization {
                    auth_key: auth_key.clone(),
                    user_id: account.user_id,
                    main_dc: account.main_dc,
                });
            } else {
                resolved.push(self.load_authorization(account.index)?);
            }
        }

        for (account, authorization) in self.accounts.iter().zip(&resolved) {
            self.write_account(account.index, authorization, local_key)?;
        }
        self.write_key_file(local_key)?;
        Ok(())
    }

    /// Writes the map and MTP authorization files for one account.
    fn write_account(
        &self,
        account_index: u32,
        authorization: &LoadedAuthorization,
        local_key: &AuthKey,
    ) -> Result<()> {
        let data_name = compose_data_name(&self.key_file, account_index)?;
        let file_part = Storage::to_file_part(Storage::compute_data_name_key(&data_name));

        let account_path = self.base_path.join(&file_part);
        let mut map_file = FileWriteDescriptor::new("maps", &account_path)?;
        map_file.write_data(&[])?;
        map_file.write_data(&[])?;
        map_file.write_encrypted(&[], local_key)?;
        map_file.finish(APP_VERSION)?;

        let mut serialized = Vec::new();
        let mut stream = QDataStreamWriter::new(Cursor::new(&mut serialized));
        stream.write_u64(u64::MAX)?;
        stream.write_u64(authorization.user_id)?;
        stream.write_u32(authorization.main_dc)?;
        stream.write_i32(1)?;
        stream.write_u32(authorization.auth_key.dc_id())?;
        stream.write_raw_data(authorization.auth_key.as_bytes())?;
        stream.write_i32(0)?;

        let mut encrypted_payload = Vec::new();
        let mut payload_stream = QDataStreamWriter::new(Cursor::new(&mut encrypted_payload));
        payload_stream.write_i32(MTP_AUTHORIZATION_BLOCK_ID)?;
        payload_stream.write_qbytearray(&QByteArray::new(serialized))?;
        let mut authorization_file =
            FileWriteDescriptor::new(&format!("{file_part}s"), &self.base_path)?;
        authorization_file.write_encrypted(&encrypted_payload, local_key)?;
        authorization_file.finish(APP_VERSION)?;
        Ok(())
    }

    /// Writes the passcode protected local key and account index file.
    fn write_key_file(&self, local_key: &AuthKey) -> Result<()> {
        let mut salt = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut salt);
        let passcode_key = Storage::create_local_key(&salt, self.passcode.as_bytes())?;
        let encrypted_local_key = Storage::prepare_encrypted(local_key.as_bytes(), &passcode_key)?;

        let mut info = Vec::new();
        let mut stream = QDataStreamWriter::new(Cursor::new(&mut info));
        stream.write_i32(self.accounts.len() as i32)?;
        for account in &self.accounts {
            stream.write_i32(account.index as i32)?;
        }
        let active = self
            .accounts
            .iter()
            .find(|account| account.active)
            .ok_or_else(|| OpenteleError::InvalidTData("no active account is set".into()))?;
        stream.write_i32(active.index as i32)?;

        let mut key_file =
            FileWriteDescriptor::new(&format!("key_{}s", self.key_file), &self.base_path)?;
        key_file.write_data(&salt)?;
        key_file.write_data(&encrypted_local_key)?;
        key_file.write_encrypted(&info, local_key)?;
        key_file.finish(APP_VERSION)?;
        Ok(())
    }
}

/// Produces Telegram Desktop's logical data name for an account slot.
fn compose_data_name(key_file: &str, account_index: u32) -> Result<String> {
    if account_index == 0 {
        Ok(key_file.to_string())
    } else {
        let number = account_index
            .checked_add(1)
            .ok_or_else(|| OpenteleError::InvalidArgument("account index is too large".into()))?;
        Ok(format!("{key_file}#{number}"))
    }
}

/// Validates that a data center identifier belongs to a production Telegram DC.
fn validate_dc(dc_id: i32) -> Result<()> {
    if !(1..=5).contains(&dc_id) {
        return Err(OpenteleError::InvalidTData(format!(
            "Telegram data-center ID must be between 1 and 5, got {dc_id}"
        )));
    }
    Ok(())
}

/// Returns the production IPv4 address for a Telegram data center.
pub(crate) fn dc_ipv4(dc_id: u32) -> Result<&'static str> {
    match dc_id {
        1 => Ok("149.154.175.50"),
        2 => Ok("149.154.167.51"),
        3 => Ok("149.154.175.100"),
        4 => Ok("149.154.167.91"),
        5 => Ok("149.154.171.5"),
        _ => Err(OpenteleError::InvalidArgument(format!(
            "unsupported Telegram data-center ID: {dc_id}"
        ))),
    }
}

/// Returns the production IPv6 address for a Telegram data center.
pub(crate) fn dc_ipv6(dc_id: u32) -> Result<&'static str> {
    match dc_id {
        1 => Ok("2001:0b28:f23d:f001:0000:0000:0000:000a"),
        2 => Ok("2001:067c:04e8:f002:0000:0000:0000:000a"),
        3 => Ok("2001:0b28:f23d:f003:0000:0000:0000:000a"),
        4 => Ok("2001:067c:04e8:f004:0000:0000:0000:000a"),
        5 => Ok("2001:0b28:f23f:f005:0000:0000:0000:000a"),
        _ => Err(OpenteleError::InvalidArgument(format!(
            "unsupported Telegram data-center ID: {dc_id}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(seed: u8, dc_id: u32) -> SessionData {
        SessionData {
            auth_key: vec![seed; AUTH_KEY_LEN],
            dc_id,
            user_id: None,
            api_id: None,
        }
    }

    /// Verifies that several accounts are written, listed, and exported by slot.
    #[test]
    fn multiple_accounts_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut desktop = TDesktop::new(dir.path()).unwrap().with_passcode("pass");
        assert_eq!(desktop.add_account(&sample(1, 1), 111).unwrap(), 0);
        assert_eq!(desktop.add_account(&sample(2, 4), 222).unwrap(), 1);
        assert_eq!(desktop.add_account(&sample(3, 5), 333).unwrap(), 2);
        desktop.save_tdata().unwrap();

        let mut loaded = TDesktop::new(dir.path()).unwrap().with_passcode("pass");
        loaded.load_tdata().unwrap();
        assert_eq!(loaded.accounts().len(), 3);
        assert!(loaded.accounts()[0].is_active());
        for (index, seed, dc, user) in [(0, 1u8, 1u32, 111u64), (1, 2, 4, 222), (2, 3, 5, 333)] {
            let data = loaded.session_data(index).unwrap();
            assert_eq!(data.auth_key, vec![seed; AUTH_KEY_LEN]);
            assert_eq!(data.dc_id, dc);
            assert_eq!(data.user_id, Some(user));
        }
        assert!(loaded.session_data(3).is_err());
    }

    /// Verifies that keys stored under shifted DC IDs do not break loading.
    #[test]
    fn shifted_dc_keys_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let mut desktop = TDesktop::new(dir.path()).unwrap();
        desktop.add_account(&sample(9, 4), 555).unwrap();
        desktop.save_tdata().unwrap();
        let local_key = desktop.local_key.clone().unwrap();

        let data_name = compose_data_name(&desktop.key_file, 0).unwrap();
        let file_part = Storage::to_file_part(Storage::compute_data_name_key(&data_name));
        let mut serialized = Vec::new();
        let mut stream = QDataStreamWriter::new(Cursor::new(&mut serialized));
        stream.write_u64(u64::MAX).unwrap();
        stream.write_u64(555).unwrap();
        stream.write_u32(4).unwrap();
        stream.write_i32(3).unwrap();
        for (dc, seed) in [(2u32, 7u8), (4, 9), (1004, 8)] {
            stream.write_u32(dc).unwrap();
            stream.write_raw_data(&[seed; AUTH_KEY_LEN]).unwrap();
        }
        stream.write_i32(0).unwrap();
        let mut payload = Vec::new();
        let mut payload_stream = QDataStreamWriter::new(Cursor::new(&mut payload));
        payload_stream
            .write_i32(MTP_AUTHORIZATION_BLOCK_ID)
            .unwrap();
        payload_stream
            .write_qbytearray(&QByteArray::new(serialized))
            .unwrap();
        let mut file = FileWriteDescriptor::new(&format!("{file_part}s"), dir.path()).unwrap();
        file.write_encrypted(&payload, &local_key).unwrap();
        file.finish(APP_VERSION).unwrap();

        let mut loaded = TDesktop::new(dir.path()).unwrap();
        loaded.load_tdata().unwrap();
        let data = loaded.session_data(0).unwrap();
        assert_eq!(data.dc_id, 4);
        assert_eq!(data.auth_key, vec![9u8; AUTH_KEY_LEN]);
    }

    /// Verifies the account limit, duplicate users, and slot reuse.
    #[test]
    fn account_limit_and_duplicates_are_rejected() {
        let mut desktop = TDesktop::new("unused").unwrap();
        for n in 0..MAX_ACCOUNTS {
            desktop
                .add_account(&sample(n as u8, 2), 1000 + n as u64)
                .unwrap();
        }
        let overflow = desktop.add_account(&sample(99, 2), 5000);
        assert!(overflow.is_err());
        assert_eq!(desktop.accounts().len(), MAX_ACCOUNTS);

        let mut desktop = TDesktop::new("unused").unwrap();
        desktop.add_account(&sample(1, 2), 10).unwrap();
        assert!(desktop.add_account(&sample(2, 2), 10).is_err());
        desktop.add_account(&sample(3, 2), 11).unwrap();
        desktop.accounts.remove(0);
        assert_eq!(desktop.add_account(&sample(4, 2), 12).unwrap(), 0);
    }
}
