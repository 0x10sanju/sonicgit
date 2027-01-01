use std::fmt;
use std::str::FromStr;

use sha1::{Digest, Sha1};

/// A strongly typed 20-byte SHA-1 object identifier.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Oid([u8; 20]);

impl Oid {
    /// The all-zero object identifier.
    pub const ZERO: Self = Self([0u8; 20]);

    /// Creates an object identifier from its raw 20-byte representation.
    pub const fn from_bytes(bytes: [u8; 20]) -> Self {
        Self(bytes)
    }

    /// Creates an object identifier from a byte slice.
    ///
    /// Returns `None` if the slice is not exactly 20 bytes long.
    pub fn from_slice(slice: &[u8]) -> Option<Self> {
        let arr: [u8; 20] = slice.try_into().ok()?;
        Some(Self(arr))
    }

    /// Returns the raw 20-byte representation of the identifier.
    pub const fn as_bytes(&self) -> &[u8; 20] {
        &self.0
    }

    /// Computes the SHA-1 object ID using Git's object header format.
    ///
    /// The hash is calculated over `"<kind> <len>\0<data>"`.
    pub fn hash_object(kind: &str, data: &[u8]) -> Self {
        let mut hasher = Sha1::new();
        hasher.update(kind.as_bytes());
        hasher.update(b" ");
        hasher.update(data.len().to_string().as_bytes());
        hasher.update(b"\0");
        hasher.update(data);

        let digest = hasher.finalize();
        let mut bytes = [0u8; 20];
        bytes.copy_from_slice(&digest);

        Self(bytes)
    }

    /// Computes the SHA-1 hash of raw data without a Git object header.
    ///
    /// Used for checksums such as those stored in the Git index and packfiles.
    pub fn hash_raw(data: &[u8]) -> Self {
        let digest = Sha1::digest(data);
        let mut bytes = [0u8; 20];
        bytes.copy_from_slice(&digest);

        Self(bytes)
    }

    /// Converts the object identifier into its 40-character lowercase hexadecimal form.
    pub fn to_hex(self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";

        let mut out = String::with_capacity(40);

        for &b in &self.0 {
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }

        out
    }

    /// Splits the hexadecimal identifier into its object directory and filename.
    ///
    /// Returns `(first_2_hex_chars, remaining_38_hex_chars)`, matching
    /// Git's loose object storage layout.
    pub fn fanout_parts(&self) -> (String, String) {
        let hex = self.to_hex();
        (hex[..2].to_string(), hex[2..].to_string())
    }
}

impl FromStr for Oid {
    type Err = InvalidOid;

    /// Parses an object identifier from exactly 40 hexadecimal characters.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.len() != 40 {
            return Err(InvalidOid);
        }

        let mut bytes = [0u8; 20];
        let raw = s.as_bytes();

        for i in 0..20 {
            let hi = decode_hex_nibble(raw[i * 2]).ok_or(InvalidOid)?;
            let lo = decode_hex_nibble(raw[i * 2 + 1]).ok_or(InvalidOid)?;

            bytes[i] = (hi << 4) | lo;
        }

        Ok(Self(bytes))
    }
}

impl fmt::Display for Oid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&self.to_hex())
    }
}

impl fmt::Debug for Oid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Oid({})", self.to_hex())
    }
}

/// An error returned when an object identifier has an invalid format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidOid;

impl fmt::Display for InvalidOid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid 40-character SHA-1 object ID")
    }
}

impl std::error::Error for InvalidOid {}

/// Converts a hexadecimal ASCII character into its numeric value.
const fn decode_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
