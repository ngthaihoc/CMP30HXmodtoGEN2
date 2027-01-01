use crate::error::{CmpError, CmpResult};
use crate::hardware::bus::HardwareBus;
use crate::hardware::profile::GpuProfile;

// Device paths and service names
pub const DEV_BRIDGE: &str = r"\\.\40hxBridge";
pub const DEV_WINRING0: &str = r"\\.\WinRing0_1_2_0";
pub const DEV_THROTTLESTOP: &str = r"\\.\ThrottleStop";

pub const SVC_WINRING0: &str = "WinRing0_1_2_0";
pub const SVC_THROTTLESTOP: &str = "ThrottleStop";
pub const FILE_WINRING0: &str = "WinRing0x64.sys";
pub const FILE_THROTTLESTOP: &str = "ThrottleStop.sys";

// 40hx_bridge IOCTLs
pub const IOCTL_RB: u32 = (40001 << 16) | (0x800 << 2);
pub const IOCTL_WB: u32 = (40001 << 16) | (0x801 << 2);

// WinRing0 IOCTLs: CTL(fn, acc) = (40000 << 16) | (acc << 14) | (fn << 2)
pub const IOCTL_RPCI: u32 = (40000 << 16) | (1 << 14) | (0x851 << 2);
pub const IOCTL_WPCI: u32 = (40000 << 16) | (2 << 14) | (0x852 << 2);
pub const IOCTL_RMEM: u32 = (40000 << 16) | (1 << 14) | (0x841 << 2);
pub const IOCTL_WMEM: u32 = (40000 << 16) | (2 << 14) | (0x842 << 2);

// ThrottleStop BYOVD IOCTLs
pub const IOCTL_TS_R: u32 = 0x8000_6498;
pub const IOCTL_TS_W: u32 = 0x8000_649C;

pub const MMIO_FALLBACK_DETAIL: &str = "; truy cập MMIO dự phòng qua WinRing0 thất bại: ";

pub fn encode_bar0_rd(offset: u64, count: u32) -> [u8; 12] {
    let mut buf = [0u8; 12];
    buf[0..8].copy_from_slice(&offset.to_le_bytes());
    buf[8..12].copy_from_slice(&count.to_le_bytes());
    buf
}

pub fn encode_bar0_wr(offset: u64, value: u32) -> [u8; 12] {
    let mut buf = [0u8; 12];
    buf[0..8].copy_from_slice(&offset.to_le_bytes());
    buf[8..12].copy_from_slice(&value.to_le_bytes());
    buf
}

pub fn decode_bar0_wr_out(buf: &[u8]) -> CmpResult<(u32, u32)> {
    if buf.len() < 8 {
        return Err(CmpError::Driver {
            code: 0,
            message: format!("bar0 write output too short: {} bytes", buf.len()),
        });
    }
    let old = u32::from_le_bytes(buf[0..4].try_into().unwrap());
    let new = u32::from_le_bytes(buf[4..8].try_into().unwrap());
    Ok((old, new))
}

pub fn encode_pci_rd(bdf: u32, reg: u32) -> [u8; 8] {
    let mut buf = [0u8; 8];
    buf[0..4].copy_from_slice(&bdf.to_le_bytes());
    buf[4..8].copy_from_slice(&reg.to_le_bytes());
    buf
}

pub fn encode_pci_wr(bdf: u32, reg: u32, data: &[u8]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(8 + data.len());
    buf.extend_from_slice(&bdf.to_le_bytes());
    buf.extend_from_slice(&reg.to_le_bytes());
    buf.extend_from_slice(data);
    buf
}

pub fn encode_wr_rmem(addr: u64) -> [u8; 16] {
    let mut buf = [0u8; 16];
    buf[0..8].copy_from_slice(&addr.to_le_bytes());
    buf[8..12].copy_from_slice(&4u32.to_le_bytes());
    buf[12..16].copy_from_slice(&1u32.to_le_bytes());
    buf
}

pub fn encode_wr_wmem(addr: u64, val: u32) -> [u8; 20] {
    let mut buf = [0u8; 20];
    buf[0..8].copy_from_slice(&addr.to_le_bytes());
    buf[8..12].copy_from_slice(&4u32.to_le_bytes());
    buf[12..16].copy_from_slice(&1u32.to_le_bytes());
    buf[16..20].copy_from_slice(&val.to_le_bytes());
    buf
}

pub fn encode_ts_read(addr: u64) -> [u8; 8] {
    addr.to_le_bytes()
}

pub fn encode_ts_write(addr: u64, val: u32) -> [u8; 12] {
    let mut buf = [0u8; 12];
    buf[0..8].copy_from_slice(&addr.to_le_bytes());
    buf[8..12].copy_from_slice(&val.to_le_bytes());
    buf
}

pub fn decode_u32_le(buf: &[u8]) -> CmpResult<u32> {
    if buf.len() < 4 {
        return Err(CmpError::Driver {
            code: 0,
            message: format!("ioctl output too short: {} bytes", buf.len()),
        });
    }
    Ok(u32::from_le_bytes(buf[0..4].try_into().unwrap()))
}

/// Preserves the original `ThrottleStop` init error whenever the `WinRing0` MMIO fallback fails.
pub fn format_mmio_fallback_error(
    ts_init_err: Option<&str>,
    wr_code: Option<u32>,
    wr_err: &str,
) -> CmpError {
    let code = wr_code.unwrap_or(0);
    let Some(ts_err) = ts_init_err else {
        return CmpError::Driver {
            code,
            message: wr_err.to_string(),
        };
    };
    let hint = if wr_code == Some(87) {
        " (lỗi 87: phiên bản WinRing0 đang dùng có thể không hỗ trợ MMIO vật lý)"
    } else {
        ""
    };
    CmpError::Driver {
        code,
        message: format!(
            "ThrottleStop không khả dụng: {ts_err}{MMIO_FALLBACK_DETAIL}{wr_err}{hint}"
        ),
    }
}

pub fn classify_driver_load_error(code: u32, raw: &str) -> String {
    match code {
        2 => format!("Không tìm thấy tệp (Lỗi 2). Tệp .sys có thể bị thiếu hoặc đường dẫn dịch vụ không đúng. {raw}"),
        5 => format!("Windows từ chối truy cập (Lỗi 5 / Access Denied). Kiểm tra quyền dịch vụ và nhật ký Code Integrity; chưa đủ dữ liệu để kết luận HVCI chặn driver. {raw}"),
        31 => format!("Windows báo thiết bị không hoạt động (Lỗi 31). Kiểm tra nhật ký System và Code Integrity để xác định nguyên nhân. {raw}"),
        225 | 226 => format!("Windows phát hiện phần mềm có hại hoặc không mong muốn (Lỗi {code}). Dừng nạp driver và kiểm tra Protection History. {raw}"),
        577 => format!("Windows từ chối chữ ký driver (Lỗi 577). Kiểm tra tính toàn vẹn của gói phát hành và nhật ký Code Integrity. {raw}"),
        1058 => format!("Dịch vụ có sẵn bị vô hiệu hóa (Lỗi 1058). Công cụ giữ nguyên cấu hình dịch vụ. {raw}"),
        1060 => format!("Không tìm thấy dịch vụ (Lỗi 1060) — Tệp driver chưa được triển khai thành công, hãy chạy lại trình cài đặt rồi thử lại. {raw}"),
        1072 => format!("Dịch vụ đang được đánh dấu để xóa (Lỗi 1072). Đợi Windows hoàn thành hoặc khởi động lại rồi thử lại. {raw}"),
        1275 => format!("Chính sách bảo mật Windows chặn tải driver (Lỗi 1275). Xem nhật ký Code Integrity để xác định chính sách đang áp dụng. {raw}"),
        _ => format!("Khởi động driver thất bại: {raw}. Chưa xác định nguyên nhân; hãy gửi nhật ký để kiểm tra."),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedDriver {
    pub service_name: String,
    pub file_name: String,
    pub owned_service: bool,
    pub owned_file: bool,
}

/// Host seam used by `DriverSession` so RAII lifecycle and fallback propagation are mock-testable.
pub trait SessionDriverOps {
    fn load_driver(&self, service: &str, file: &str, bundled_only: bool)
        -> CmpResult<LoadedDriver>;
    fn open_bus(
        &self,
        wr_loaded: bool,
        ts_loaded: bool,
        ts_init_err: Option<String>,
    ) -> CmpResult<Box<dyn HardwareBus>>;
    fn cleanup_driver(&self, driver: LoadedDriver, keep: bool) -> CmpResult<()>;
}

struct SessionCleanupGuard<'a> {
    ops: &'a dyn SessionDriverOps,
    loaded: Vec<LoadedDriver>,
    keep: bool,
    cleanup_err: Option<CmpError>,
}

impl<'a> SessionCleanupGuard<'a> {
    fn push(&mut self, drv: LoadedDriver) {
        self.loaded.push(drv);
    }

    fn finish(mut self) -> CmpResult<()> {
        self.run_cleanup();
        match self.cleanup_err.take() {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    fn run_cleanup(&mut self) {
        while let Some(drv) = self.loaded.pop() {
            if let Err(err) = self.ops.cleanup_driver(drv, self.keep) {
                if self.cleanup_err.is_none() {
                    self.cleanup_err = Some(err);
                }
            }
        }
    }
}

impl Drop for SessionCleanupGuard<'_> {
    fn drop(&mut self) {
        self.run_cleanup();
    }
}

/// RAII driver session ported from `40hxcore/drvsession.go`.
#[derive(Debug, Default)]
pub struct DriverSession {
    pub last_ts_init_err: Option<String>,
}

impl DriverSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn needs_mmio(prof: &GpuProfile) -> bool {
        prof.requires_mmio
            || prof.has_safe_pl0
            || prof.device_id == 0x2189
            || prof.family == "TU116"
            || prof.family == "TU106"
    }

    pub fn run_scoped<R>(
        &mut self,
        prof: &GpuProfile,
        keep: bool,
        bundled_only: bool,
        ops: &dyn SessionDriverOps,
        f: impl FnOnce(&dyn HardwareBus) -> CmpResult<R>,
    ) -> CmpResult<R> {
        self.run_scoped_bus(Self::needs_mmio(prof), keep, bundled_only, ops, f)
    }

    pub fn run_scoped_bus<R>(
        &mut self,
        needs_pl0: bool,
        keep: bool,
        bundled_only: bool,
        ops: &dyn SessionDriverOps,
        f: impl FnOnce(&dyn HardwareBus) -> CmpResult<R>,
    ) -> CmpResult<R> {
        self.last_ts_init_err = None;
        let mut guard = SessionCleanupGuard {
            ops,
            loaded: Vec::new(),
            keep,
            cleanup_err: None,
        };

        let wr = match ops.load_driver(SVC_WINRING0, FILE_WINRING0, bundled_only) {
            Ok(d) => d,
            Err(err @ CmpError::SafetyRejected(_)) => return Err(err),
            Err(err) => {
                let _ = guard.finish();
                return Err(CmpError::Driver {
                    code: error_code(&err),
                    message: format!("WinRing0 error: {err}"),
                });
            }
        };
        guard.push(wr);

        let mut ts_loaded = false;
        let mut ts_init_err: Option<String> = None;
        if needs_pl0 {
            match ops.load_driver(SVC_THROTTLESTOP, FILE_THROTTLESTOP, bundled_only) {
                Ok(d) => {
                    guard.push(d);
                    ts_loaded = true;
                }
                Err(err @ (CmpError::SafetyRejected(_) | CmpError::AssetInvalid { .. })) => {
                    guard.keep = false;
                    return Err(err);
                }
                Err(err) if matches!(error_code(&err), 225 | 226 | 577 | 1275) => {
                    guard.keep = false;
                    return Err(CmpError::Driver {
                        code: error_code(&err),
                        message: format!("ThrottleStop error: {err}"),
                    });
                }
                Err(err) => {
                    ts_init_err = Some(err.to_string());
                }
            }
        }
        self.last_ts_init_err = ts_init_err.clone();

        let bus_res = ops.open_bus(true, ts_loaded, ts_init_err);
        let bus = match bus_res {
            Ok(b) => b,
            Err(err) => {
                let _ = guard.finish();
                return Err(err);
            }
        };

        let op_res = f(bus.as_ref());
        drop(bus);
        let cleanup_res = guard.finish();
        match (op_res, cleanup_res) {
            (Ok(val), Ok(())) => Ok(val),
            (Err(err), _) => Err(err),
            (Ok(_), Err(err)) => Err(err),
        }
    }
}

fn error_code(err: &CmpError) -> u32 {
    match err {
        CmpError::Io(err) => err.raw_os_error().unwrap_or_default() as u32,
        CmpError::Driver { code, .. } => *code,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::hardware::profile::lookup_gpu_profile;

    #[test]
    fn exact_ioctl_constants() {
        assert_eq!(IOCTL_RB, (40001 << 16) | (0x800 << 2));
        assert_eq!(IOCTL_WB, (40001 << 16) | (0x801 << 2));
        assert_eq!(IOCTL_RPCI, (40000 << 16) | (1 << 14) | (0x851 << 2));
        assert_eq!(IOCTL_WPCI, (40000 << 16) | (2 << 14) | (0x852 << 2));
        assert_eq!(IOCTL_RMEM, 0x9C40_6104);
        assert_eq!(IOCTL_WMEM, 0x9C40_A108);
        assert_eq!(IOCTL_TS_R, 0x8000_6498);
        assert_eq!(IOCTL_TS_W, 0x8000_649C);
    }

    #[test]
    fn packet_encode_decode_exact_bytes() {
        assert_eq!(
            encode_bar0_rd(0x409664, 1),
            [0x64, 0x96, 0x40, 0x00, 0, 0, 0, 0, 1, 0, 0, 0]
        );
        assert_eq!(
            encode_bar0_wr(0x409664, 0x8888_8888),
            [0x64, 0x96, 0x40, 0x00, 0, 0, 0, 0, 0x88, 0x88, 0x88, 0x88]
        );
        assert_eq!(
            decode_bar0_wr_out(&[1, 0, 0, 0, 2, 0, 0, 0]).unwrap(),
            (1, 2)
        );
        assert!(decode_bar0_wr_out(&[1, 2, 3]).is_err());

        assert_eq!(
            encode_pci_rd(0x0100, 0x34),
            [0x00, 0x01, 0x00, 0x00, 0x34, 0x00, 0x00, 0x00]
        );
        assert_eq!(
            encode_pci_wr(0x0100, 0xA8, &[0x22, 0x00]),
            vec![0x00, 0x01, 0x00, 0x00, 0xA8, 0x00, 0x00, 0x00, 0x22, 0x00]
        );

        assert_eq!(
            encode_wr_rmem(0xFB00_0000),
            [0x00, 0x00, 0x00, 0xFB, 0, 0, 0, 0, 4, 0, 0, 0, 1, 0, 0, 0]
        );
        assert_eq!(
            encode_wr_wmem(0xFB00_0000, 0xDEAD_BEEF),
            [0x00, 0x00, 0x00, 0xFB, 0, 0, 0, 0, 4, 0, 0, 0, 1, 0, 0, 0, 0xEF, 0xBE, 0xAD, 0xDE]
        );

        assert_eq!(
            encode_ts_read(0xFB40_9664),
            [0x64, 0x96, 0x40, 0xFB, 0, 0, 0, 0]
        );
        assert_eq!(
            encode_ts_write(0xFB40_9664, 0x1234_5678),
            [0x64, 0x96, 0x40, 0xFB, 0, 0, 0, 0, 0x78, 0x56, 0x34, 0x12]
        );
        assert_eq!(
            decode_u32_le(&[0x78, 0x56, 0x34, 0x12]).unwrap(),
            0x1234_5678
        );
        assert!(decode_u32_le(&[0x01, 0x02]).is_err());
    }

    struct FallbackBus {
        ts_init_err: Option<String>,
        wr_code: u32,
    }

    impl HardwareBus for FallbackBus {
        fn read_pci_config(&self, _bdf: u32, _reg: u32) -> CmpResult<u32> {
            Ok(0)
        }
        fn write_pci_config(&self, _bdf: u32, _reg: u32, _data: &[u8]) -> CmpResult<()> {
            Ok(())
        }
        fn read_mmio(&self, _phys_addr: u64) -> CmpResult<u32> {
            Err(format_mmio_fallback_error(
                self.ts_init_err.as_deref(),
                Some(self.wr_code),
                &format!("ioctl 0x{IOCTL_RMEM:x} err=Win32 {}", self.wr_code),
            ))
        }
        fn write_mmio(&self, _phys_addr: u64, _val: u32) -> CmpResult<()> {
            Err(format_mmio_fallback_error(
                self.ts_init_err.as_deref(),
                Some(self.wr_code),
                &format!("ioctl 0x{IOCTL_WMEM:x} err=Win32 {}", self.wr_code),
            ))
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

    struct MockSessionOps {
        ts_err: Option<CmpError>,
        wr_code: u32,
        events: Mutex<Vec<String>>,
    }

    impl SessionDriverOps for MockSessionOps {
        fn load_driver(
            &self,
            service: &str,
            file: &str,
            _bundled_only: bool,
        ) -> CmpResult<LoadedDriver> {
            self.events.lock().unwrap().push(format!("load:{service}"));
            if service == SVC_THROTTLESTOP {
                if let Some(err) = &self.ts_err {
                    return Err(CmpError::Driver {
                        code: error_code(err),
                        message: err.to_string(),
                    });
                }
            }
            Ok(LoadedDriver {
                service_name: service.to_string(),
                file_name: file.to_string(),
                owned_service: true,
                owned_file: true,
            })
        }

        fn open_bus(
            &self,
            _wr_loaded: bool,
            _ts_loaded: bool,
            ts_init_err: Option<String>,
        ) -> CmpResult<Box<dyn HardwareBus>> {
            Ok(Box::new(FallbackBus {
                ts_init_err,
                wr_code: self.wr_code,
            }))
        }

        fn cleanup_driver(&self, driver: LoadedDriver, keep: bool) -> CmpResult<()> {
            self.events
                .lock()
                .unwrap()
                .push(format!("cleanup:{}:keep={keep}", driver.service_name));
            Ok(())
        }
    }

    #[test]
    fn driver_session_preserves_ts_init_err_and_cleans_up_on_error() {
        let ops = MockSessionOps {
            ts_err: Some(CmpError::Driver {
                code: 5,
                message: "Access denied starting ThrottleStop".into(),
            }),
            wr_code: 87,
            events: Mutex::new(Vec::new()),
        };
        let prof30 = lookup_gpu_profile(0x10DE, 0x2189).unwrap();
        assert!(DriverSession::needs_mmio(&prof30));

        let mut session = DriverSession::new();
        let res: CmpResult<()> = session.run_scoped(&prof30, false, false, &ops, |bus| {
            let err = bus.read_mmio(0xFB00_0000).unwrap_err();
            let msg = err.to_string();
            assert!(msg.contains("ThrottleStop không khả dụng"));
            assert!(msg.contains("Access denied starting ThrottleStop"));
            assert!(msg.contains("0x9c406104"));
            assert!(msg.contains("lỗi 87"));
            Err(err)
        });
        assert!(res.is_err());
        assert!(session
            .last_ts_init_err
            .as_deref()
            .unwrap()
            .contains("Access denied starting ThrottleStop"));
        assert_eq!(
            *ops.events.lock().unwrap(),
            vec![
                "load:WinRing0_1_2_0",
                "load:ThrottleStop",
                "cleanup:WinRing0_1_2_0:keep=false"
            ]
        );
    }

    #[test]
    fn blocked_throttlestop_never_opens_fallback_bus() {
        for code in [225, 226, 577, 1275] {
            let ops = MockSessionOps {
                ts_err: Some(CmpError::Driver {
                    code,
                    message: "blocked".into(),
                }),
                wr_code: 0,
                events: Mutex::new(Vec::new()),
            };
            let res = DriverSession::new().run_scoped_bus(true, false, true, &ops, |_| Ok(()));
            assert!(
                matches!(res, Err(CmpError::Driver { code: c, ref message }) if c == code && message.contains("ThrottleStop")),
                "{res:?}"
            );
            assert_eq!(
                ops.events.lock().unwrap().last().unwrap(),
                "cleanup:WinRing0_1_2_0:keep=false"
            );
        }
    }

    #[test]
    fn classify_driver_load_errors_preserve_raw_context() {
        for (code, needle) in [
            (2, "Lỗi 2"),
            (5, "Lỗi 5"),
            (31, "Lỗi 31"),
            (225, "225"),
            (226, "226"),
            (577, "577"),
            (1058, "Lỗi 1058"),
            (1060, "Lỗi 1060"),
            (1072, "Lỗi 1072"),
            (1275, "Lỗi 1275"),
        ] {
            let raw = "driver ctx";
            let out = classify_driver_load_error(code, raw);
            assert!(out.contains(needle) && out.contains(raw));
        }
    }
}
