use crate::error::{CmpError, CmpResult};
use crate::hardware::bus::HardwareBus;
#[cfg(windows)]
use crate::hardware::driver::{
    decode_bar0_wr_out, decode_u32_le, encode_bar0_rd, encode_bar0_wr, encode_pci_rd,
    encode_pci_wr, encode_ts_read, encode_ts_write, encode_wr_rmem, encode_wr_wmem,
    format_mmio_fallback_error, DEV_BRIDGE, DEV_THROTTLESTOP, DEV_WINRING0, IOCTL_RB, IOCTL_RMEM,
    IOCTL_RPCI, IOCTL_TS_R, IOCTL_TS_W, IOCTL_WB, IOCTL_WMEM, IOCTL_WPCI,
};
#[cfg(windows)]
use crate::hardware::pcie::{read_link_speed, read_link_width};
#[cfg(windows)]
use crate::hardware::win_platform::WinServiceControl;
#[cfg(windows)]
use crate::platform::{ServiceControl, ServiceState};

#[cfg(windows)]
struct OwnedDeviceHandle(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
unsafe impl Send for OwnedDeviceHandle {}
#[cfg(windows)]
unsafe impl Sync for OwnedDeviceHandle {}

#[cfg(windows)]
impl Drop for OwnedDeviceHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
impl OwnedDeviceHandle {
    fn open(path: &str) -> CmpResult<Self> {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{GetLastError, GENERIC_READ, GENERIC_WRITE};
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        };

        let wide: Vec<u16> = std::ffi::OsStr::new(path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        }
        .map_err(|err| {
            let code = unsafe { GetLastError().0 };
            CmpError::Driver {
                code,
                message: format!("open {path} failed (Win32 {code}): {err}"),
            }
        })?;
        if handle.is_invalid() {
            let code = unsafe { GetLastError().0 };
            return Err(CmpError::Driver {
                code,
                message: format!("open {path} returned INVALID_HANDLE (Win32 {code})"),
            });
        }
        Ok(Self(handle))
    }

    fn ioctl(&self, code: u32, input: &[u8], output: &mut [u8]) -> Result<u32, (u32, String)> {
        use windows::Win32::Foundation::GetLastError;
        use windows::Win32::System::IO::DeviceIoControl;

        let mut returned = 0u32;
        let in_ptr = if input.is_empty() {
            None
        } else {
            Some(input.as_ptr().cast())
        };
        let out_ptr = if output.is_empty() {
            None
        } else {
            Some(output.as_mut_ptr().cast())
        };
        unsafe {
            DeviceIoControl(
                self.0,
                code,
                in_ptr,
                input.len() as u32,
                out_ptr,
                output.len() as u32,
                Some(&mut returned),
                None,
            )
        }
        .map_err(|err| {
            let win32 = unsafe { GetLastError().0 };
            (win32, format!("ioctl 0x{code:x} err=Win32 {win32}: {err}"))
        })?;
        Ok(returned)
    }
}

/// Live Windows `HardwareBus` backed by `WinRing0_1_2_0`, `ThrottleStop`, and optional `40hxBridge`.
pub struct ProductionBus {
    #[cfg(windows)]
    wr: Option<OwnedDeviceHandle>,
    #[cfg(windows)]
    ts: Option<OwnedDeviceHandle>,
    #[cfg(windows)]
    bridge: Option<OwnedDeviceHandle>,
    ts_init_err: Option<String>,
    ts_init_code: Option<u32>,
}

impl ProductionBus {
    /// Opens `\\.\WinRing0_1_2_0` (required), optionally `\\.\ThrottleStop` (preserving init error
    /// for WinRing0 MMIO fallback diagnostics), and optionally `\\.\40hxBridge`.
    #[cfg(windows)]
    pub fn open(include_ts: bool, include_bridge: bool) -> CmpResult<Self> {
        let wr = OwnedDeviceHandle::open(DEV_WINRING0)?;
        let (ts, ts_init_err, ts_init_code) = if include_ts {
            match OwnedDeviceHandle::open(DEV_THROTTLESTOP) {
                Ok(h) => (Some(h), None, None),
                Err(err) => {
                    let code = match &err {
                        CmpError::Driver { code, .. } => Some(*code),
                        _ => None,
                    };
                    (None, Some(err.to_string()), code)
                }
            }
        } else {
            (None, None, None)
        };
        let bridge = if include_bridge {
            OwnedDeviceHandle::open(DEV_BRIDGE).ok()
        } else {
            None
        };
        Ok(Self {
            wr: Some(wr),
            ts,
            bridge,
            ts_init_err,
            ts_init_code,
        })
    }

    #[cfg(not(windows))]
    pub fn open(_include_ts: bool, _include_bridge: bool) -> CmpResult<Self> {
        Err(CmpError::Unavailable(
            "ProductionBus is only available on Windows".into(),
        ))
    }

    pub fn with_ts_init_error(mut self, code: Option<u32>, err: Option<String>) -> Self {
        if err.is_some() {
            self.ts_init_code = code;
            self.ts_init_err = err;
        }
        self
    }

    pub fn ts_init_error(&self) -> Option<&str> {
        self.ts_init_err.as_deref()
    }

    #[cfg(windows)]
    pub fn read_bar0_bridge(&self, offset: u64) -> CmpResult<u32> {
        let bridge = self.bridge.as_ref().ok_or_else(|| CmpError::Driver {
            code: 0,
            message: format!("{DEV_BRIDGE} handle is unavailable"),
        })?;
        let ib = encode_bar0_rd(offset, 1);
        let mut ob = [0u8; 4];
        bridge
            .ioctl(IOCTL_RB, &ib, &mut ob)
            .map_err(|(code, message)| CmpError::Driver { code, message })?;
        decode_u32_le(&ob)
    }

    #[cfg(windows)]
    pub fn write_bar0_bridge(&self, offset: u64, value: u32) -> CmpResult<(u32, u32)> {
        let bridge = self.bridge.as_ref().ok_or_else(|| CmpError::Driver {
            code: 0,
            message: format!("{DEV_BRIDGE} handle is unavailable"),
        })?;
        let ib = encode_bar0_wr(offset, value);
        let mut ob = [0u8; 8];
        bridge
            .ioctl(IOCTL_WB, &ib, &mut ob)
            .map_err(|(code, message)| CmpError::Driver { code, message })?;
        decode_bar0_wr_out(&ob)
    }

    #[cfg(not(windows))]
    pub fn read_bar0_bridge(&self, _offset: u64) -> CmpResult<u32> {
        Err(CmpError::Unavailable(
            "40hxBridge is only available on Windows".into(),
        ))
    }

    #[cfg(not(windows))]
    pub fn write_bar0_bridge(&self, _offset: u64, _value: u32) -> CmpResult<(u32, u32)> {
        Err(CmpError::Unavailable(
            "40hxBridge is only available on Windows".into(),
        ))
    }
}

#[cfg(windows)]
impl HardwareBus for ProductionBus {
    fn read_pci_config(&self, bdf: u32, reg: u32) -> CmpResult<u32> {
        let wr = self.wr.as_ref().ok_or_else(|| CmpError::Driver {
            code: 0,
            message: format!("{DEV_WINRING0} handle is unavailable"),
        })?;
        let ib = encode_pci_rd(bdf, reg);
        let mut ob = [0u8; 4];
        wr.ioctl(IOCTL_RPCI, &ib, &mut ob)
            .map_err(|(code, message)| CmpError::Driver { code, message })?;
        decode_u32_le(&ob)
    }

    fn write_pci_config(&self, bdf: u32, reg: u32, data: &[u8]) -> CmpResult<()> {
        let wr = self.wr.as_ref().ok_or_else(|| CmpError::Driver {
            code: 0,
            message: format!("{DEV_WINRING0} handle is unavailable"),
        })?;
        let ib = encode_pci_wr(bdf, reg, data);
        let mut ob = [];
        wr.ioctl(IOCTL_WPCI, &ib, &mut ob)
            .map_err(|(code, message)| CmpError::Driver { code, message })?;
        Ok(())
    }

    fn read_mmio(&self, phys_addr: u64) -> CmpResult<u32> {
        if let Some(ts) = &self.ts {
            let ib = encode_ts_read(phys_addr);
            let mut ob = [0u8; 4];
            ts.ioctl(IOCTL_TS_R, &ib, &mut ob)
                .map_err(|(code, message)| CmpError::Driver { code, message })?;
            return decode_u32_le(&ob);
        }
        if let Some(wr) = &self.wr {
            let ib = encode_wr_rmem(phys_addr);
            let mut ob = [0u8; 4];
            wr.ioctl(IOCTL_RMEM, &ib, &mut ob)
                .map_err(|(code, message)| {
                    format_mmio_fallback_error(self.ts_init_err.as_deref(), Some(code), &message)
                })?;
            return decode_u32_le(&ob);
        }
        if let Some(err) = &self.ts_init_err {
            return Err(CmpError::Driver {
                code: self.ts_init_code.unwrap_or(0),
                message: format!("ThrottleStop không khả dụng: {err}"),
            });
        }
        Err(CmpError::Driver {
            code: 0,
            message: "ThrottleStop handle is zero".into(),
        })
    }

    fn write_mmio(&self, phys_addr: u64, val: u32) -> CmpResult<()> {
        if let Some(ts) = &self.ts {
            let ib = encode_ts_write(phys_addr, val);
            let mut ob = [];
            ts.ioctl(IOCTL_TS_W, &ib, &mut ob)
                .map_err(|(code, message)| CmpError::Driver { code, message })?;
            return Ok(());
        }
        if let Some(wr) = &self.wr {
            let ib = encode_wr_wmem(phys_addr, val);
            let mut ob = [];
            wr.ioctl(IOCTL_WMEM, &ib, &mut ob)
                .map_err(|(code, message)| {
                    format_mmio_fallback_error(self.ts_init_err.as_deref(), Some(code), &message)
                })?;
            return Ok(());
        }
        if let Some(err) = &self.ts_init_err {
            return Err(CmpError::Driver {
                code: self.ts_init_code.unwrap_or(0),
                message: format!("ThrottleStop không khả dụng: {err}"),
            });
        }
        Err(CmpError::Driver {
            code: 0,
            message: "ThrottleStop handle is zero".into(),
        })
    }

    fn pnp_reset_device(&self, gpu_bdf: u32) -> bool {
        // Hard safety gate: PnP reset is never permitted on CMP 30HX and stays opt-in only.
        if gpu_bdf > 0xFFFF {
            return false;
        }
        let Ok(pci_id) = self.read_pci_config(gpu_bdf, 0x00) else {
            return false;
        };
        if pci_id != 0x1F0B_10DE {
            return false;
        }
        // SetupAPI is intentionally not linked in Cargo.toml; fail closed until explicitly opted in.
        false
    }

    fn restart_nv_display(&self) -> CmpResult<()> {
        let scm = WinServiceControl;
        let Ok(Some(state)) = scm.query_state("NVDisplay.ContainerLocalSystem") else {
            return Ok(());
        };
        if state != ServiceState::Stopped {
            let _ = scm.stop("NVDisplay.ContainerLocalSystem");
        }
        let _ = scm.start("NVDisplay.ContainerLocalSystem");
        Ok(())
    }

    fn link_speed(&self, bdf: u32) -> u32 {
        read_link_speed(self, bdf)
    }

    fn link_width(&self, bdf: u32) -> u32 {
        read_link_width(self, bdf)
    }
}

#[cfg(not(windows))]
impl HardwareBus for ProductionBus {
    fn read_pci_config(&self, _bdf: u32, _reg: u32) -> CmpResult<u32> {
        Err(CmpError::Unavailable("Windows only".into()))
    }
    fn write_pci_config(&self, _bdf: u32, _reg: u32, _data: &[u8]) -> CmpResult<()> {
        Err(CmpError::Unavailable("Windows only".into()))
    }
    fn read_mmio(&self, _phys_addr: u64) -> CmpResult<u32> {
        Err(CmpError::Unavailable("Windows only".into()))
    }
    fn write_mmio(&self, _phys_addr: u64, _val: u32) -> CmpResult<()> {
        Err(CmpError::Unavailable("Windows only".into()))
    }
    fn pnp_reset_device(&self, _gpu_bdf: u32) -> bool {
        false
    }
    fn restart_nv_display(&self) -> CmpResult<()> {
        Ok(())
    }
    fn link_speed(&self, _bdf: u32) -> u32 {
        0
    }
    fn link_width(&self, _bdf: u32) -> u32 {
        0
    }
}

#[test]
fn missing_service_error_preserves_device_open_error() {
    let bus = ProductionBus {
        #[cfg(windows)]
        wr: None,
        #[cfg(windows)]
        ts: None,
        #[cfg(windows)]
        bridge: None,
        ts_init_code: Some(5),
        ts_init_err: Some("device open denied".into()),
    }
    .with_ts_init_error(None, None);
    assert_eq!(bus.ts_init_error(), Some("device open denied"));
    assert_eq!(bus.ts_init_code, Some(5));
}
