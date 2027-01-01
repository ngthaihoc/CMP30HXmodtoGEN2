use serde::{Deserialize, Serialize};

use crate::hardware::pcie::{resolve_bar0, SS0_OFFSET, SS0_UNLOCKED_VALUE, SS1_OFFSET};
use crate::hardware::{GpuProfile, HardwareBus};

const TU106_BOOT0_FAMILY: u32 = 0x16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ComputeStatus {
    Unlocked,
    Locked,
    NotApplicable,
    FamilyMismatch,
    DriverBlocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputeReport {
    pub status: ComputeStatus,
    pub unlocked: bool,
    pub ss0: u32,
    pub ss1: u32,
    pub bar0: u64,
    pub boot0: u32,
    pub verdict: String,
}

pub struct ComputeInspector<'a> {
    bus: &'a dyn HardwareBus,
}

impl<'a> ComputeInspector<'a> {
    pub fn new(bus: &'a dyn HardwareBus) -> Self {
        Self { bus }
    }

    /// Reads BAR0 `BOOT_0` (requiring TU106 family `0x16`) and decodes `SS0`/`SS1`.
    /// Returns `NotApplicable` for CMP 30HX / profiles without firmware unlock.
    pub fn inspect_compute(&self, gpu_bdf: u32, profile: &GpuProfile) -> ComputeReport {
        if !profile.firmware_unlock {
            return ComputeReport {
                status: ComputeStatus::NotApplicable,
                unlocked: false,
                ss0: 0,
                ss1: 0,
                bar0: 0,
                boot0: 0,
                verdict: format!(
                    "{} không có phần cứng Tensor Core / Firmware Unlock (bỏ qua)",
                    profile.name
                ),
            };
        }

        let bar0 = match resolve_bar0(self.bus, gpu_bdf) {
            Ok(addr) => addr,
            Err(err) => {
                return ComputeReport {
                    status: ComputeStatus::DriverBlocked,
                    unlocked: false,
                    ss0: 0,
                    ss1: 0,
                    bar0: 0,
                    boot0: 0,
                    verdict: format!("Không thể đọc địa chỉ vật lý BAR0: {err}"),
                };
            }
        };

        let boot0 = match self.bus.read_mmio(bar0) {
            Ok(v) => v,
            Err(err) => {
                return ComputeReport {
                    status: ComputeStatus::DriverBlocked,
                    unlocked: false,
                    ss0: 0,
                    ss1: 0,
                    bar0,
                    boot0: 0,
                    verdict: format!("Không thể đọc MMIO BOOT_0: {err}"),
                };
            }
        };

        let family = (boot0 >> 24) & 0xFF;
        if family != TU106_BOOT0_FAMILY {
            return ComputeReport {
                status: ComputeStatus::FamilyMismatch,
                unlocked: false,
                ss0: 0,
                ss1: 0,
                bar0,
                boot0,
                verdict: format!(
                    "Họ vi kiến trúc BOOT_0 không khớp (0x{family:02X} != 0x{TU106_BOOT0_FAMILY:02X} TU106)"
                ),
            };
        }

        let ss0 = match self.bus.read_mmio(bar0 + SS0_OFFSET) {
            Ok(v) => v,
            Err(err) => {
                return ComputeReport {
                    status: ComputeStatus::DriverBlocked,
                    unlocked: false,
                    ss0: 0,
                    ss1: 0,
                    bar0,
                    boot0,
                    verdict: format!("Lỗi đọc thanh ghi SS0: {err}"),
                };
            }
        };
        let ss1 = self.bus.read_mmio(bar0 + SS1_OFFSET);
        let ss1_text = match &ss1 {
            Ok(value) => format!("0x{value:08X}"),
            Err(err) => format!("không đọc được ({err})"),
        };
        let unlocked = ss0 == SS0_UNLOCKED_VALUE;
        let (status, verdict) = if unlocked {
            (
                ComputeStatus::Unlocked,
                format!(
                    "Mở khóa Tensor Core thành công (SS0=0x{ss0:08X}, SS1={ss1_text}, ~50 TFLOPS FP16)"
                ),
            )
        } else {
            (
                ComputeStatus::Locked,
                format!(
                    "Bị khóa: SS0=0x{ss0:08X} (kỳ vọng 0x{SS0_UNLOCKED_VALUE:08X}), SS1={ss1_text}"
                ),
            )
        };

        ComputeReport {
            status,
            unlocked,
            ss0,
            ss1: ss1.unwrap_or(0),
            bar0,
            boot0,
            verdict,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::{
        lookup_gpu_profile, MockHardwareBus, PCI_DEV_CMP_30HX, PCI_DEV_CMP_40HX, PCI_VENDOR_NVIDIA,
    };

    fn prof_40hx() -> GpuProfile {
        lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_40HX).unwrap()
    }

    fn prof_30hx() -> GpuProfile {
        lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_30HX).unwrap()
    }

    #[test]
    fn unlocked_40hx_reports_success() {
        let bus = MockHardwareBus::new();
        let bdf = 0x0100;
        let bar0 = 0xF600_0000u64;
        bus.set_pci(bdf, 0x10, bar0 as u32);
        bus.set_mmio(bar0, 0x1660_00A1);
        bus.set_mmio(bar0 + SS0_OFFSET, 0x8888_8888);
        bus.set_mmio(bar0 + SS1_OFFSET, 0x1234_5678);

        let report = ComputeInspector::new(&bus).inspect_compute(bdf, &prof_40hx());
        assert_eq!(report.status, ComputeStatus::Unlocked);
        assert!(report.unlocked);
        assert_eq!(report.ss0, 0x8888_8888);
        assert_eq!(report.ss1, 0x1234_5678);
        assert_eq!(report.bar0, bar0);
        assert_eq!(report.boot0, 0x1660_00A1);
    }

    #[test]
    fn locked_40hx_reports_locked_even_when_ss1_unreadable() {
        let bus = MockHardwareBus::new();
        let bdf = 0x0100;
        let bar0 = 0xF600_0000u64;
        bus.set_pci(bdf, 0x10, bar0 as u32);
        bus.set_mmio(bar0, 0x1660_00A1);
        bus.set_mmio(bar0 + SS0_OFFSET, 0x0000_0000);

        let report = ComputeInspector::new(&bus).inspect_compute(bdf, &prof_40hx());
        assert_eq!(report.status, ComputeStatus::Locked);
        assert!(!report.unlocked);
        assert_eq!(report.ss0, 0);
        assert_eq!(report.ss1, 0);
        assert!(report.verdict.contains("SS1=không đọc được"));

        bus.set_mmio(bar0 + SS1_OFFSET, 0);
        let zero = ComputeInspector::new(&bus).inspect_compute(bdf, &prof_40hx());
        assert!(zero.verdict.contains("SS1=0x00000000"));
    }

    #[test]
    fn boot0_family_mismatch_stops_before_ss0_read() {
        let bus = MockHardwareBus::new();
        let bdf = 0x0100;
        let bar0 = 0xF600_0000u64;
        bus.set_pci(bdf, 0x10, bar0 as u32);
        bus.set_mmio(bar0, 0x9900_0000);
        bus.set_mmio(bar0 + SS0_OFFSET, 0x8888_8888);

        let report = ComputeInspector::new(&bus).inspect_compute(bdf, &prof_40hx());
        assert_eq!(report.status, ComputeStatus::FamilyMismatch);
        assert!(!report.unlocked);
        assert_eq!(report.ss0, 0);
    }

    #[test]
    fn tu116_30hx_returns_not_applicable_without_bus_access() {
        let bus = MockHardwareBus::new();
        let report = ComputeInspector::new(&bus).inspect_compute(0x0100, &prof_30hx());
        assert_eq!(report.status, ComputeStatus::NotApplicable);
        assert!(!report.unlocked);
    }

    #[test]
    fn invalid_bar0_or_mmio_error_reports_driver_blocked() {
        let bus = MockHardwareBus::new();
        let report = ComputeInspector::new(&bus).inspect_compute(0x0100, &prof_40hx());
        assert_eq!(report.status, ComputeStatus::DriverBlocked);

        let bar0 = 0xD000_0000u64;
        bus.set_pci(0x0200, 0x10, bar0 as u32 | 0x4);
        bus.set_pci(0x0200, 0x14, 0x0000_0001);
        let full_bar0 = 0x0000_0001_D000_0000u64;
        bus.set_mmio_read_error(full_bar0, "access denied");
        let report64 = ComputeInspector::new(&bus).inspect_compute(0x0200, &prof_40hx());
        assert_eq!(report64.status, ComputeStatus::DriverBlocked);
        assert_eq!(report64.bar0, full_bar0);
    }
}
