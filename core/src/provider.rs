//! The OpenMLS provider: RustCrypto for crypto and randomness, the local
//! database for state.

use openmls_rust_crypto::RustCrypto;
use openmls_traits::OpenMlsProvider;
use rusqlite::Connection;

use crate::store::MlsStorage;

pub struct Provider<'a> {
    crypto: &'a RustCrypto,
    storage: MlsStorage<'a>,
    pub connection: &'a Connection,
}

impl<'a> Provider<'a> {
    pub fn new(crypto: &'a RustCrypto, connection: &'a Connection) -> Self {
        Self { crypto, storage: MlsStorage::new(connection), connection }
    }
}

impl<'a> OpenMlsProvider for Provider<'a> {
    type CryptoProvider = RustCrypto;
    type RandProvider = RustCrypto;
    type StorageProvider = MlsStorage<'a>;

    fn storage(&self) -> &Self::StorageProvider {
        &self.storage
    }

    fn crypto(&self) -> &Self::CryptoProvider {
        self.crypto
    }

    fn rand(&self) -> &Self::RandProvider {
        self.crypto
    }
}
