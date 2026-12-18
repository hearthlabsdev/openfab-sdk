use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;
use serde::{Serialize, Deserialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, Copy)]
#[serde(try_from = "String")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum HashAlgorithm {
    Sha256,
    Sha512,
    Blake3,
}

impl FromStr for HashAlgorithm {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "sha256" => Ok(HashAlgorithm::Sha256),
            "sha512" => Ok(HashAlgorithm::Sha512),
            "blake3" => Ok(HashAlgorithm::Blake3),
            _ => Err(()),
        }
    }
}

impl From<String> for HashAlgorithm {
    fn from(s: String) -> Self {
        HashAlgorithm::from_str(&s).unwrap()
    }
}

impl From<String> for Encoding {
    fn from(s: String) -> Self {
        Encoding::from_str(&s).unwrap()
    }
}

impl FromStr for Encoding {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "hex" => Ok(Encoding::Hex),
            "base64" => Ok(Encoding::Base64),
            _ => Err(()),
        }
    }
}

impl fmt::Display for HashAlgorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HashAlgorithm::Sha256 => f.write_str("sha256"),
            HashAlgorithm::Sha512 => f.write_str("sha512"),
            HashAlgorithm::Blake3 => f.write_str("blake3"),
        }
    }
}

impl fmt::Display for Encoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Encoding::Hex => f.write_str("hex"),
            Encoding::Base64 => f.write_str("base64"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, Copy)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(try_from = "String")]
pub enum Encoding {
    Hex,
    Base64,
}

pub struct HashBuilder {
    hash_alg: HashAlgorithm,
    encoding: Encoding,
}

impl HashBuilder {
    pub fn new(hash_alg: HashAlgorithm, encoding: Encoding) -> Self {
        Self { hash_alg, encoding }
    }
    pub fn hash_alg(&self) -> &HashAlgorithm {
        &self.hash_alg
    }

    pub fn encoding(&self) -> &Encoding {
        &self.encoding
    }

    pub fn compute_hash(&self, data: &[u8]) -> Vec<u8> {
        match self.hash_alg {
            HashAlgorithm::Sha256 => {
                use sha2::{Digest, Sha256};
                let mut hasher = Sha256::new();
                hasher.update(data);
                hasher.finalize().to_vec()
            }
            HashAlgorithm::Sha512 => {
                use sha2::{Digest, Sha512};
                let mut hasher = Sha512::new();
                hasher.update(data);
                hasher.finalize().to_vec()
            }
            HashAlgorithm::Blake3 => {
                use blake3::Hasher;
                let mut hasher = Hasher::new();
                hasher.update(data);
                hasher.finalize().as_bytes().to_vec()
            }
        }
    }

    pub fn encode_hash(&self, hash: &[u8]) -> String {
        match self.encoding {
            Encoding::Hex => hex::encode(hash),
            Encoding::Base64 => base64::encode(hash),
        }
    }

    pub fn hash_and_encode(&self, data: &[u8]) -> String {
        let hash = self.compute_hash(data);
        self.encode_hash(&hash)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum PrereleaseTag {
    Alpha,
    Beta,
    Rc,
    Custom(String),
}

impl PrereleaseTag {
    fn rank(&self) -> u8 {
        match self {
            Self::Alpha => 0,
            Self::Beta => 1,
            Self::Rc => 2,
            Self::Custom(_) => 3,
        }
    }
}

impl Ord for PrereleaseTag {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Custom(a), Self::Custom(b)) => a.cmp(b),
            _ => self.rank().cmp(&other.rank()),
        }
    }
}

impl PartialOrd for PrereleaseTag {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for PrereleaseTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Alpha => f.write_str("alpha"),
            Self::Beta => f.write_str("beta"),
            Self::Rc => f.write_str("rc"),
            Self::Custom(s) => f.write_str(s),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Ord, PartialOrd)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Prerelease {
    pub tag: PrereleaseTag,
    pub iteration: Option<u32>,
}

impl Prerelease {
    pub fn new(tag: PrereleaseTag, iteration: Option<u32>) -> Self {
        Self { tag, iteration }
    }

    pub fn alpha(iteration: u32) -> Self {
        Self::new(PrereleaseTag::Alpha, Some(iteration))
    }

    pub fn beta(iteration: u32) -> Self {
        Self::new(PrereleaseTag::Beta, Some(iteration))
    }

    pub fn rc(iteration: u32) -> Self {
        Self::new(PrereleaseTag::Rc, Some(iteration))
    }
}

impl fmt::Display for Prerelease {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.iteration {
            Some(n) => write!(f, "{}.{}", self.tag, n),
            None => write!(f, "{}", self.tag),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    pub prerelease: Option<Prerelease>,
    pub build: Option<String>,
}

impl Version {
    pub fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
            prerelease: None,
            build: None,
        }
    }

    pub fn with_prerelease(mut self, prerelease: Prerelease) -> Self {
        self.prerelease = Some(prerelease);
        self
    }

    pub fn with_build(mut self, build: impl Into<String>) -> Self {
        self.build = Some(build.into());
        self
    }

    /// Kept for API compatibility; prefer `Display` / `.to_string()` where possible.
    pub fn as_str(&self) -> String {
        self.to_string()
    }

    pub fn is_prerelease(&self) -> bool {
        self.prerelease.is_some()
    }
}

impl Default for Version {
    fn default() -> Self {
        Self::new(0, 1, 0)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(pre) = &self.prerelease {
            write!(f, "-{pre}")?;
        }
        if let Some(build) = &self.build {
            write!(f, "+{build}")?;
        }
        Ok(())
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        // SemVer 2.0.0: build metadata does not affect version equality.
        (self.major, self.minor, self.patch, &self.prerelease)
            == (other.major, other.minor, other.patch, &other.prerelease)
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let core = (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch));
        if core != Ordering::Equal {
            return core;
        }

        // SemVer 2.0.0: a normal version has HIGHER precedence than a pre-release.
        match (&self.prerelease, &other.prerelease) {
            (None, None) => Ordering::Equal,
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (Some(a), Some(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}