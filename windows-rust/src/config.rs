use crate::error::CmpResult;
use crate::platform::{RegHive, RegistryStore};

pub const CONFIG_KEY_PATH: &str = r"SOFTWARE\40HXUnlock";

pub const KEY_DRIVER_STRATEGY: &str = "DriverStrategy";
pub const KEY_GEN2_RETRY_COUNT: &str = "Gen2RetryCount";
pub const KEY_GEN2_RETRY_INTERVAL_MIN: &str = "Gen2RetryIntervalMin";

pub const RETRY_COUNT_DEFAULT: u32 = 3;
pub const RETRY_COUNT_MIN: u32 = 0;
pub const RETRY_COUNT_MAX: u32 = 12;

pub const RETRY_INTERVAL_DEFAULT: u32 = 1;
pub const RETRY_INTERVAL_MIN: u32 = 1;
pub const RETRY_INTERVAL_MAX: u32 = 240;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum DriverStrategy {
    /// Unload driver and clean up files right after unlock (default).
    #[default]
    Transient = 0,
    /// Retry on failure according to `Gen2RetryPolicy`, still unloading after success.
    Watchdog = 1,
    /// Keep service loaded and periodically guard Gen2 link status.
    Resident = 2,
}

impl DriverStrategy {
    /// Maps a raw DWORD to `DriverStrategy`. Legacy value `3` and out-of-range values revert to `Transient`.
    pub fn from_raw(raw: u32) -> Self {
        match raw {
            1 => Self::Watchdog,
            2 => Self::Resident,
            _ => Self::Transient,
        }
    }

    pub fn as_u32(self) -> u32 {
        self as u32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gen2RetryPolicy {
    pub count: u32,
    pub interval_min: u32,
}

impl Default for Gen2RetryPolicy {
    fn default() -> Self {
        Self {
            count: RETRY_COUNT_DEFAULT,
            interval_min: RETRY_INTERVAL_DEFAULT,
        }
    }
}

/// Reads a DWORD under `HKLM\SOFTWARE\40HXUnlock`, returning `default` if absent or unreadable.
pub fn get_config_int(reg: &dyn RegistryStore, name: &str, default: u32) -> u32 {
    reg.get_dword(RegHive::LocalMachine, CONFIG_KEY_PATH, name)
        .ok()
        .flatten()
        .unwrap_or(default)
}

/// Writes a DWORD under `HKLM\SOFTWARE\40HXUnlock`, creating the key if needed.
pub fn set_config_int(reg: &dyn RegistryStore, name: &str, val: u32) -> CmpResult<()> {
    reg.set_dword(RegHive::LocalMachine, CONFIG_KEY_PATH, name, val)
}

/// Returns the active driver strategy, falling back to `DriverStrategy::Transient` for legacy `3` or invalid values.
pub fn driver_strategy(reg: &dyn RegistryStore) -> DriverStrategy {
    let raw = get_config_int(reg, KEY_DRIVER_STRATEGY, DriverStrategy::Transient.as_u32());
    DriverStrategy::from_raw(raw)
}

/// Returns the Gen2 retry policy clamped to `count: 0..=12` (default 3) and `interval_min: 1..=240` (default 1).
pub fn gen2_retry_policy(reg: &dyn RegistryStore) -> Gen2RetryPolicy {
    let count = get_config_int(reg, KEY_GEN2_RETRY_COUNT, RETRY_COUNT_DEFAULT)
        .clamp(RETRY_COUNT_MIN, RETRY_COUNT_MAX);
    let interval_min = get_config_int(reg, KEY_GEN2_RETRY_INTERVAL_MIN, RETRY_INTERVAL_DEFAULT)
        .clamp(RETRY_INTERVAL_MIN, RETRY_INTERVAL_MAX);
    Gen2RetryPolicy {
        count,
        interval_min,
    }
}

/// Deletes `HKLM\SOFTWARE\40HXUnlock` idempotently (missing key is treated as success).
pub fn delete_config(reg: &dyn RegistryStore) -> CmpResult<()> {
    let _ = reg.delete_key(RegHive::LocalMachine, CONFIG_KEY_PATH)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::CmpError;
    use crate::platform::MemoryRegistryStore;

    struct FailingRegistry;

    impl RegistryStore for FailingRegistry {
        fn get_dword(&self, _: RegHive, _: &str, _: &str) -> CmpResult<Option<u32>> {
            Err(CmpError::Registry("mock read failure".into()))
        }
        fn set_dword(&self, _: RegHive, _: &str, _: &str, _: u32) -> CmpResult<()> {
            Err(CmpError::Registry("mock write failure".into()))
        }
        fn get_string(&self, _: RegHive, _: &str, _: &str) -> CmpResult<Option<String>> {
            Err(CmpError::Registry("mock read failure".into()))
        }
        fn set_string(&self, _: RegHive, _: &str, _: &str, _: &str) -> CmpResult<()> {
            Err(CmpError::Registry("mock write failure".into()))
        }
        fn delete_value(&self, _: RegHive, _: &str, _: &str) -> CmpResult<bool> {
            Err(CmpError::Registry("mock delete failure".into()))
        }
        fn delete_key(&self, _: RegHive, _: &str) -> CmpResult<bool> {
            Err(CmpError::Registry("mock delete failure".into()))
        }
        fn key_exists(&self, _: RegHive, _: &str) -> CmpResult<bool> {
            Err(CmpError::Registry("mock exists failure".into()))
        }
        fn enum_subkeys(&self, _: RegHive, _: &str) -> CmpResult<Vec<String>> {
            Err(CmpError::Registry("mock enum failure".into()))
        }
    }

    #[test]
    fn defaults_returned_when_key_missing_or_unreadable() {
        let reg = MemoryRegistryStore::new();
        assert_eq!(get_config_int(&reg, "Missing", 42), 42);
        assert_eq!(driver_strategy(&reg), DriverStrategy::Transient);
        assert_eq!(gen2_retry_policy(&reg), Gen2RetryPolicy::default());

        let bad = FailingRegistry;
        assert_eq!(get_config_int(&bad, KEY_DRIVER_STRATEGY, 2), 2);
        assert_eq!(driver_strategy(&bad), DriverStrategy::Transient);
        assert!(set_config_int(&bad, KEY_DRIVER_STRATEGY, 1).is_err());
    }

    #[test]
    fn driver_strategy_handles_valid_legacy_and_oob_values() {
        let reg = MemoryRegistryStore::new();
        for (raw, expected) in [
            (0, DriverStrategy::Transient),
            (1, DriverStrategy::Watchdog),
            (2, DriverStrategy::Resident),
            (3, DriverStrategy::Transient), // legacy removed value
            (99, DriverStrategy::Transient),
            (u32::MAX, DriverStrategy::Transient),
        ] {
            set_config_int(&reg, KEY_DRIVER_STRATEGY, raw).unwrap();
            assert_eq!(driver_strategy(&reg), expected, "raw={raw}");
        }
    }

    #[test]
    fn retry_policy_clamps_bounds() {
        let reg = MemoryRegistryStore::new();
        set_config_int(&reg, KEY_GEN2_RETRY_COUNT, 0).unwrap();
        set_config_int(&reg, KEY_GEN2_RETRY_INTERVAL_MIN, 0).unwrap();
        assert_eq!(
            gen2_retry_policy(&reg),
            Gen2RetryPolicy {
                count: 0,
                interval_min: 1,
            }
        );

        set_config_int(&reg, KEY_GEN2_RETRY_COUNT, 99).unwrap();
        set_config_int(&reg, KEY_GEN2_RETRY_INTERVAL_MIN, 999).unwrap();
        assert_eq!(
            gen2_retry_policy(&reg),
            Gen2RetryPolicy {
                count: 12,
                interval_min: 240,
            }
        );

        set_config_int(&reg, KEY_GEN2_RETRY_COUNT, 5).unwrap();
        set_config_int(&reg, KEY_GEN2_RETRY_INTERVAL_MIN, 15).unwrap();
        assert_eq!(
            gen2_retry_policy(&reg),
            Gen2RetryPolicy {
                count: 5,
                interval_min: 15,
            }
        );
    }

    #[test]
    fn delete_config_is_idempotent_and_resets_defaults() {
        let reg = MemoryRegistryStore::new();
        delete_config(&reg).unwrap();

        set_config_int(&reg, KEY_DRIVER_STRATEGY, DriverStrategy::Resident.as_u32()).unwrap();
        set_config_int(&reg, KEY_GEN2_RETRY_COUNT, 8).unwrap();
        assert_eq!(driver_strategy(&reg), DriverStrategy::Resident);

        delete_config(&reg).unwrap();
        assert_eq!(driver_strategy(&reg), DriverStrategy::Transient);
        assert_eq!(gen2_retry_policy(&reg), Gen2RetryPolicy::default());

        delete_config(&reg).unwrap();
    }
}
