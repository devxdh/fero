use crate::U256;
use core::fmt;
use serde::{
    Deserialize,
    Serialize,
};
use sha2::{
    Digest,
    Sha256,
};

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq, Hash)]
pub struct Hash(U256);

impl Hash {
    // hash anything that can be serde Serialized via ciborium
    pub fn hash<T: serde::Serialize>(data: &T) -> Self {
        let mut serialized: Vec<u8> = vec![];
        if let Err(e) = ciborium::into_writer(data, &mut serialized) {
            panic!(
                "Failed to serialize data: {:?}. \
                This should not happen",
                e
            );
        }

        let hash_array: [u8; 32] = Sha256::digest(&serialized).into();
        Hash(U256::from_be_bytes(hash_array))
    }

    pub fn matches_target(
        &self,
        target: U256,
    ) -> bool {
        self.0 <= target
    }

    pub fn zero() -> Self {
        Hash(U256::ZERO)
    }

    pub fn as_bytes(&self) -> [u8; 32] {
        self.0.to_be_bytes::<32>()
    }
}

impl fmt::Display for Hash {
    fn fmt(
        &self,
        f: &mut fmt::Formatter,
    ) -> fmt::Result {
        write!(f, "{:064x}", self.0)
    }
}
