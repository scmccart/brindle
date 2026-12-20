//! A platform with no store Brindle uses: every call says so (OpenSpec
//! change `env-secrets`, task 4.3), and it holds no secret.

use super::{Cancel, StoreError};
use crate::secrets::lock::Unavailable;
use crate::secrets::names::{SecretName, SecretValue};

pub struct OsStore;

impl OsStore {
    pub fn new() -> Self {
        Self
    }

    pub fn available(&self) -> Result<(), Unavailable> {
        Err(Unavailable::Unsupported)
    }

    pub fn unlock(&self, _cancel: Cancel) -> Result<(), StoreError> {
        Err(StoreError::Unavailable(Unavailable::Unsupported))
    }

    pub fn is_open(&self) -> Result<bool, StoreError> {
        Ok(false)
    }

    pub fn has_secrets(&self) -> Result<bool, StoreError> {
        Ok(false)
    }

    pub fn list(&self) -> Result<Vec<SecretName>, StoreError> {
        Err(StoreError::Unavailable(Unavailable::Unsupported))
    }

    pub fn get_quietly(&self, _name: &SecretName) -> Result<Option<SecretValue>, StoreError> {
        Err(StoreError::Unavailable(Unavailable::Unsupported))
    }

    pub fn set(&self, _name: &SecretName, _value: &SecretValue) -> Result<(), StoreError> {
        Err(StoreError::Unavailable(Unavailable::Unsupported))
    }

    pub fn delete(&self, _name: &SecretName) -> Result<(), StoreError> {
        Err(StoreError::Unavailable(Unavailable::Unsupported))
    }

    pub fn forget(&self) {}
}
