use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::error::{CmpError, CmpResult};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_VERSION_TAG: &str = concat!("v", env!("CARGO_PKG_VERSION"));

pub const WINRING0_BYTES: &[u8] = include_bytes!("../resources/drivers/WinRing0x64.sys");
pub const THROTTLESTOP_BYTES: &[u8] = include_bytes!("../resources/drivers/ThrottleStop.sys");
pub const EFI_40HX_DEFAULT_BYTES: &[u8] = include_bytes!("../resources/efi/40HXUNLK.EFI");
pub const EFI_40HX_GEN3_BYTES: &[u8] = include_bytes!("../resources/efi/40HXUNLK_GEN3.EFI");

pub const SHA256_WINRING0: &str =
    "11bd2c9f9e2397c9a16e0990e4ed2cf0679498fe0fd418a3dfdac60b5c160ee5";
pub const SHA256_THROTTLESTOP: &str =
    "16f83f056177c4ec24c7e99d01ca9d9d6713bd0497eeedb777a3ffefa99c97f0";
pub const SHA256_EFI_40HX_DEFAULT: &str =
    "f0d7ca1eabab01c4410459c078b84cf3b150da5afeccbd73965e03d9c2ae7230";
pub const SHA256_EFI_40HX_GEN3: &str =
    "ae14253106c704a6f467ed147aafd52da20021b42defdab4f10704c90362f055";

pub const GEN3_POLICY_PATH_MARKER: &str = "\\EFI\\40HX\\GEN3.CFG\0";
pub const GEN3_POLICY_BANNER_MARKER: &[u8] = b"CMPUNLOCKER-GEN3: POLICY file=";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddedAsset {
    WinRing0,
    ThrottleStop,
    Efi40hxDefault,
    Efi40hxGen3,
}

impl EmbeddedAsset {
    pub fn file_name(self) -> &'static str {
        match self {
            Self::WinRing0 => "WinRing0x64.sys",
            Self::ThrottleStop => "ThrottleStop.sys",
            Self::Efi40hxDefault => "40HXUNLK.EFI",
            Self::Efi40hxGen3 => "40HXUNLK_GEN3.EFI",
        }
    }

    pub fn bytes(self) -> &'static [u8] {
        match self {
            Self::WinRing0 => WINRING0_BYTES,
            Self::ThrottleStop => THROTTLESTOP_BYTES,
            Self::Efi40hxDefault => EFI_40HX_DEFAULT_BYTES,
            Self::Efi40hxGen3 => EFI_40HX_GEN3_BYTES,
        }
    }

    pub fn expected_sha256(self) -> &'static str {
        match self {
            Self::WinRing0 => SHA256_WINRING0,
            Self::ThrottleStop => SHA256_THROTTLESTOP,
            Self::Efi40hxDefault => SHA256_EFI_40HX_DEFAULT,
            Self::Efi40hxGen3 => SHA256_EFI_40HX_GEN3,
        }
    }

    pub fn is_efi(self) -> bool {
        matches!(self, Self::Efi40hxDefault | Self::Efi40hxGen3)
    }

    /// Validates SHA-256, PE magic (`MZ`), minimum size, and Gen3 policy marker when applicable.
    pub fn verify(self) -> CmpResult<&'static [u8]> {
        let data = self.bytes();
        verify_asset_bytes(self, data)?;
        Ok(data)
    }

    /// Verifies and writes the embedded asset to `dest`, then reads back and re-checks SHA-256.
    pub fn extract_verified(self, dest: &Path) -> CmpResult<String> {
        let data = self.verify()?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(dest, data)?;
        let readback = fs::read(dest)?;
        let got = sha256_hex(&readback);
        if got != self.expected_sha256() {
            return Err(CmpError::AssetInvalid {
                asset: self.file_name().to_string(),
                reason: format!(
                    "readback SHA-256 mismatch: got {got}, expected {}",
                    self.expected_sha256()
                ),
            });
        }
        Ok(got)
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

pub fn verify_sha256(data: &[u8], expected_hex: &str) -> bool {
    sha256_hex(data).eq_ignore_ascii_case(expected_hex.trim())
}

pub fn gen3_policy_supported(image: &[u8]) -> bool {
    let mut path_utf16 = Vec::with_capacity(GEN3_POLICY_PATH_MARKER.len() * 2);
    for ch in GEN3_POLICY_PATH_MARKER.encode_utf16() {
        path_utf16.extend_from_slice(&ch.to_le_bytes());
    }
    contains_bytes(image, &path_utf16) && contains_bytes(image, GEN3_POLICY_BANNER_MARKER)
}

pub fn is_valid_pe_efi(data: &[u8]) -> bool {
    data.len() >= 0x2000 && data.starts_with(b"MZ")
}

pub fn verify_asset_bytes(asset: EmbeddedAsset, data: &[u8]) -> CmpResult<()> {
    let min_len = if asset.is_efi() { 0x2000 } else { 0x400 };
    if data.len() < min_len || !data.starts_with(b"MZ") {
        return Err(CmpError::AssetInvalid {
            asset: asset.file_name().to_string(),
            reason: format!("invalid PE image ({} bytes)", data.len()),
        });
    }
    let got = sha256_hex(data);
    if got != asset.expected_sha256() {
        return Err(CmpError::AssetInvalid {
            asset: asset.file_name().to_string(),
            reason: format!(
                "SHA-256 mismatch: got {got}, expected {}",
                asset.expected_sha256()
            ),
        });
    }
    if asset == EmbeddedAsset::Efi40hxGen3 && !gen3_policy_supported(data) {
        return Err(CmpError::AssetInvalid {
            asset: asset.file_name().to_string(),
            reason: "missing GEN3.CFG policy reader marker".to_string(),
        });
    }
    Ok(())
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_embedded_assets_verify_sha256_and_pe_headers() {
        for asset in [
            EmbeddedAsset::WinRing0,
            EmbeddedAsset::ThrottleStop,
            EmbeddedAsset::Efi40hxDefault,
            EmbeddedAsset::Efi40hxGen3,
        ] {
            let bytes = asset.verify().expect("embedded asset should verify");
            assert!(bytes.starts_with(b"MZ"));
        }
    }

    #[test]
    fn tampered_gen3_bytes_are_rejected() {
        let mut copy = EFI_40HX_GEN3_BYTES.to_vec();
        copy[0x100] ^= 0xFF;
        let err = verify_asset_bytes(EmbeddedAsset::Efi40hxGen3, &copy).unwrap_err();
        assert!(err.to_string().contains("SHA-256 mismatch"));
    }

    #[test]
    fn extract_verified_writes_exact_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("sub").join("WinRing0x64.sys");
        let sum = EmbeddedAsset::WinRing0.extract_verified(&out).unwrap();
        assert_eq!(sum, SHA256_WINRING0);
        assert_eq!(fs::read(&out).unwrap(), WINRING0_BYTES);
    }
}
