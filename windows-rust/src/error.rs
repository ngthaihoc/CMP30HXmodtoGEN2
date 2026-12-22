use thiserror::Error;

/// Unified error type for CMP Unlock 4.0 core operations.
#[derive(Debug, Error)]
pub enum CmpError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Access denied or administrator privileges required: {0}")]
    AccessDenied(String),

    #[error("Hardware safety policy rejected operation: {0}")]
    SafetyRejected(String),

    #[error("Confirmation required: {0}")]
    ConfirmationRequired(String),

    #[error("Unsupported or missing GPU: {0}")]
    UnsupportedGpu(String),

    #[error("Driver error ({code}): {message}")]
    Driver { code: u32, message: String },

    #[error("PCIe/BAR0 error: {0}")]
    Pcie(String),

    #[error("BAR0 BOOT_0 family mismatch: {0}")]
    FamilyMismatch(String),

    #[error("Asset verification failed for {asset}: {reason}")]
    AssetInvalid { asset: String, reason: String },

    #[error("Registry error: {0}")]
    Registry(String),

    #[error("Command '{program}' failed: {message}")]
    Command { program: String, message: String },

    #[error("HTTP error: {0}")]
    Http(String),

    #[error("EFI/ESP error: {0}")]
    Efi(String),

    #[error("RM escape error: {0}")]
    RmEscape(String),

    #[error("Not available: {0}")]
    Unavailable(String),

    #[error("{0}")]
    Other(String),
}

pub type CmpResult<T> = Result<T, CmpError>;
