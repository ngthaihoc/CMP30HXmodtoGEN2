use std::collections::VecDeque;

use serde::Serialize;

use crate::error::{CmpError, CmpResult};
use crate::hardware::bus::HardwareBus;
use crate::hardware::profile::{lookup_gpu_profile, GpuProfile};

pub const INVALID_BDF: u32 = 0xFFFF_FFFF;
pub const PCI_CAP_ID_PCIE: u8 = 0x10;
pub const PCI_CLASS_DISPLAY: u8 = 0x03;
pub const PCI_CLASS_BRIDGE_PCI: u16 = 0x0604;

pub const SS0_OFFSET: u64 = 0x409664;
pub const SS1_OFFSET: u64 = 0x40966C;
pub const SS0_UNLOCKED_VALUE: u32 = 0x8888_8888;

/// Read-only shadow & link capability registers verified against `40hxcore/diagnostics.go`.
pub const MMIO_PRIV_MISC_1: u64 = 0x8841C;
pub const MMIO_XVE_OVR: u64 = 0x8872C;
pub const MMIO_LINK_CONFIG_0: u64 = 0x8C040;
pub const MMIO_PL_LINK_RATE: u64 = 0x8C1C0;
pub const MMIO_CYA_0: u64 = 0x8C2C0;
pub const MMIO_XVE_LNKCAP: u64 = 0x88084;
pub const MMIO_XVE_LNKCAP2: u64 = 0x880A4;
pub const MMIO_XVE_LNKCTL2: u64 = 0x880A8;

pub const MMIO_SHADOW_REGS: [(&str, u64); 8] = [
    ("PRIV_MISC_1", MMIO_PRIV_MISC_1),
    ("XVE_OVR", MMIO_XVE_OVR),
    ("LINK_CONFIG_0", MMIO_LINK_CONFIG_0),
    ("PL_LINK_RATE", MMIO_PL_LINK_RATE),
    ("CYA_0", MMIO_CYA_0),
    ("XVE_LNKCAP", MMIO_XVE_LNKCAP),
    ("XVE_LNKCAP2", MMIO_XVE_LNKCAP2),
    ("XVE_LNKCTL2", MMIO_XVE_LNKCTL2),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DetectedGpu {
    pub bdf: u32,
    pub vendor_id: u16,
    pub device_id: u16,
    pub class_code: u32,
    pub profile: Option<GpuProfile>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LnkCap {
    pub raw: u32,
    pub max_speed: u32,
    pub max_width: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LnkCap2 {
    pub raw: u32,
    pub supported_speeds_vec: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LnkSta {
    pub raw: u16,
    pub current_speed: u32,
    pub current_width: u32,
    pub link_training: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LnkCtl {
    pub raw: u16,
    pub aspm: u8,
    pub link_disable: bool,
    pub retrain_link: bool,
    pub common_clock: bool,
    pub extended_synch: bool,
    pub clock_pm: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LnkCtl2 {
    pub raw: u16,
    pub target_link_speed: u32,
    pub hasd: bool,
}

impl LnkCtl2 {
    /// Updates TLS bits `[3:0]` while preserving HASD (bit 5, `0x20`) and all upper bits.
    pub fn with_target_speed(&self, tls: u16) -> u16 {
        (self.raw & 0xFFF0) | (tls & 0x000F)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DevCtl {
    pub raw: u16,
    pub mrrs_code: u8,
    pub mrrs_bytes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MmioRegSnapshot {
    pub name: &'static str,
    pub offset: u64,
    pub value: Option<u32>,
    pub priv_masked: bool,
    pub error: Option<String>,
}

pub fn bdf_make(bus: u32, dev: u32, func: u32) -> u32 {
    ((bus & 0xFF) << 8) | ((dev & 0x1F) << 3) | (func & 0x07)
}

pub fn bdf_parts(bdf: u32) -> (u8, u8, u8) {
    (
        ((bdf >> 8) & 0xFF) as u8,
        ((bdf >> 3) & 0x1F) as u8,
        (bdf & 0x07) as u8,
    )
}

pub fn format_bdf(bdf: u32) -> String {
    let (bus, dev, func) = bdf_parts(bdf);
    format!("0000:{bus:02x}:{dev:02x}.{func}")
}

pub fn is_valid_vendor_dword(id: u32) -> bool {
    let ven = id & 0xFFFF;
    id != 0xFFFF_FFFF && ven != 0 && ven != 0xFFFF
}

pub fn is_turing_boot0(boot0: u32) -> bool {
    matches!((boot0 >> 24) & 0xFF, 0x16 | 0x17 | 0x21)
}

pub fn decode_boot0_chip_tag(boot0: u32) -> &'static str {
    match (boot0 >> 20) & 0xFFF {
        0x166 => "TU106",
        0x168 => "TU116",
        _ => "Unknown",
    }
}

pub fn speed_name(speed: u32) -> &'static str {
    match speed {
        1 => "Gen1 (2.5 GT/s)",
        2 => "Gen2 (5.0 GT/s)",
        3 => "Gen3 (8.0 GT/s)",
        4 => "Gen4 (16.0 GT/s)",
        5 => "Gen5 (32.0 GT/s)",
        _ => "?",
    }
}

pub fn decode_lnkcap(raw: u32) -> LnkCap {
    LnkCap {
        raw,
        max_speed: raw & 0xF,
        max_width: (raw >> 4) & 0x3F,
    }
}

pub fn decode_lnkcap2(raw: u32) -> LnkCap2 {
    LnkCap2 {
        raw,
        supported_speeds_vec: (raw >> 1) & 0x7F,
    }
}

pub fn decode_lnksta(raw: u16) -> LnkSta {
    LnkSta {
        raw,
        current_speed: (raw & 0xF) as u32,
        current_width: ((raw >> 4) & 0x3F) as u32,
        link_training: (raw & (1 << 11)) != 0,
    }
}

pub fn decode_lnkctl(raw: u16) -> LnkCtl {
    LnkCtl {
        raw,
        aspm: (raw & 0x3) as u8,
        link_disable: (raw & 0x0010) != 0,
        retrain_link: (raw & 0x0020) != 0,
        common_clock: (raw & 0x0040) != 0,
        extended_synch: (raw & 0x0080) != 0,
        clock_pm: (raw & 0x0100) != 0,
    }
}

pub fn decode_lnkctl_sta(dword: u32) -> (LnkCtl, LnkSta) {
    (
        decode_lnkctl((dword & 0xFFFF) as u16),
        decode_lnksta((dword >> 16) as u16),
    )
}

pub fn decode_lnkctl2(raw: u16) -> LnkCtl2 {
    LnkCtl2 {
        raw,
        target_link_speed: (raw & 0xF) as u32,
        hasd: (raw & 0x0020) != 0,
    }
}

pub fn encode_lnkctl2_tls(cur_dword: u32, tls: u16) -> u16 {
    decode_lnkctl2((cur_dword & 0xFFFF) as u16).with_target_speed(tls)
}

pub fn decode_devctl(raw: u16) -> DevCtl {
    let mrrs_code = ((raw >> 12) & 0x7) as u8;
    DevCtl {
        raw,
        mrrs_code,
        mrrs_bytes: 128u32 << mrrs_code,
    }
}

fn match_supported_gpu(bus: &dyn HardwareBus, bdf: u32) -> Option<GpuProfile> {
    let id = bus.read_pci_config(bdf, 0x00).ok()?;
    if !is_valid_vendor_dword(id) {
        return None;
    }
    let ven = (id & 0xFFFF) as u16;
    let dev = ((id >> 16) & 0xFFFF) as u16;
    lookup_gpu_profile(ven, dev)
}

/// Scans PCI config space: fast path bus 0..=7, then optional registry BDF fallback, then bus 8..=255.
pub fn find_gpu_pci_with_bus(
    bus: &dyn HardwareBus,
    reg_fallback: Option<u32>,
) -> Option<(u32, GpuProfile)> {
    for b in 0..8u32 {
        for dev in 0..32u32 {
            for func in 0..8u32 {
                let bdf = bdf_make(b, dev, func);
                if let Some(prof) = match_supported_gpu(bus, bdf) {
                    return Some((bdf, prof));
                }
            }
        }
    }

    if let Some(bdf) = reg_fallback {
        if bdf <= 0xFFFF {
            if let Some(prof) = match_supported_gpu(bus, bdf) {
                return Some((bdf, prof));
            }
        }
    }

    for b in 8..=255u32 {
        for dev in 0..32u32 {
            let bdf0 = bdf_make(b, dev, 0);
            let Ok(id0) = bus.read_pci_config(bdf0, 0x00) else {
                continue;
            };
            if !is_valid_vendor_dword(id0) {
                continue;
            }
            let ven0 = (id0 & 0xFFFF) as u16;
            let dev0 = ((id0 >> 16) & 0xFFFF) as u16;
            if let Some(prof) = lookup_gpu_profile(ven0, dev0) {
                return Some((bdf0, prof));
            }
            for func in 1..8u32 {
                let bdf = bdf_make(b, dev, func);
                if let Some(prof) = match_supported_gpu(bus, bdf) {
                    return Some((bdf, prof));
                }
            }
        }
    }

    None
}

/// Enumerates all supported CMP GPUs and any other PCI display controllers (class 0x03).
pub fn find_all_gpus_pci(bus: &dyn HardwareBus) -> Vec<DetectedGpu> {
    let mut found = Vec::new();
    for b in 0..=255u32 {
        for dev in 0..32u32 {
            let f_start = if b < 8 {
                0
            } else {
                let bdf0 = bdf_make(b, dev, 0);
                let Ok(id0) = bus.read_pci_config(bdf0, 0x00) else {
                    continue;
                };
                if !is_valid_vendor_dword(id0) {
                    continue;
                }
                if let Some(gpu) = inspect_gpu_candidate(bus, bdf0, id0) {
                    found.push(gpu);
                }
                1
            };

            for func in f_start..8u32 {
                let bdf = bdf_make(b, dev, func);
                let Ok(id) = bus.read_pci_config(bdf, 0x00) else {
                    continue;
                };
                if !is_valid_vendor_dword(id) {
                    continue;
                }
                if let Some(gpu) = inspect_gpu_candidate(bus, bdf, id) {
                    found.push(gpu);
                }
            }
        }
    }
    found
}

fn inspect_gpu_candidate(bus: &dyn HardwareBus, bdf: u32, id: u32) -> Option<DetectedGpu> {
    let vendor_id = (id & 0xFFFF) as u16;
    let device_id = ((id >> 16) & 0xFFFF) as u16;
    let profile = lookup_gpu_profile(vendor_id, device_id);
    let cls_raw = bus.read_pci_config(bdf, 0x08).unwrap_or(0);
    let is_display = cls_raw != 0xFFFF_FFFF && ((cls_raw >> 24) & 0xFF) as u8 == PCI_CLASS_DISPLAY;
    if profile.is_some() || is_display {
        Some(DetectedGpu {
            bdf,
            vendor_id,
            device_id,
            class_code: (cls_raw >> 8) & 0x00FF_FFFF,
            profile,
        })
    } else {
        None
    }
}

/// Locates the PCIe Express Capability (`0x10`), walking at most 20 hops.
pub fn find_pcie_cap(bus: &dyn HardwareBus, bdf: u32) -> u32 {
    let Ok(hdr) = bus.read_pci_config(bdf, 0x34) else {
        return 0;
    };
    let mut cur = hdr & 0xFF;
    for _ in 0..20 {
        if !(0x40..=0xFF).contains(&cur) {
            return 0;
        }
        let Ok(cap) = bus.read_pci_config(bdf, cur) else {
            return 0;
        };
        if (cap & 0xFF) as u8 == PCI_CAP_ID_PCIE {
            return cur;
        }
        cur = (cap >> 8) & 0xFF;
    }
    0
}

pub fn read_link_speed(bus: &dyn HardwareBus, bdf: u32) -> u32 {
    let cap = find_pcie_cap(bus, bdf);
    if cap == 0 {
        return 0;
    }
    bus.read_pci_config(bdf, cap + 0x12)
        .map(|v| v & 0xF)
        .unwrap_or(0)
}

pub fn read_link_width(bus: &dyn HardwareBus, bdf: u32) -> u32 {
    let cap = find_pcie_cap(bus, bdf);
    if cap == 0 {
        return 0;
    }
    bus.read_pci_config(bdf, cap + 0x12)
        .map(|v| (v >> 4) & 0x3F)
        .unwrap_or(0)
}

/// Finds the upstream PCIe bridge/Root Port whose secondary bus matches `gpu_bdf`'s bus.
/// Supports nested switches via BFS with `visited[256]` and multi-root-bus fallback (e.g. `0x80`).
pub fn find_root_port_with_bus(bus: &dyn HardwareBus, gpu_bdf: u32) -> Option<u32> {
    let gpu_bus = (gpu_bdf >> 8) & 0xFF;
    if gpu_bus == 0 {
        return None;
    }

    let mut visited = [false; 256];
    visited[0] = true;
    let mut queue = VecDeque::from([0u32]);

    while let Some(b) = queue.pop_front() {
        if let Some(found) = scan_bus_for_bridge(bus, b, gpu_bus, &mut visited, &mut queue) {
            return Some(found);
        }
    }

    for b in 1..256u32 {
        if visited[b as usize] || b == gpu_bus {
            continue;
        }
        visited[b as usize] = true;
        if let Some(found) = scan_bus_for_bridge(bus, b, gpu_bus, &mut visited, &mut queue) {
            return Some(found);
        }
        while let Some(nested) = queue.pop_front() {
            if let Some(found) = scan_bus_for_bridge(bus, nested, gpu_bus, &mut visited, &mut queue)
            {
                return Some(found);
            }
        }
    }

    None
}

fn scan_bus_for_bridge(
    bus: &dyn HardwareBus,
    b: u32,
    gpu_bus: u32,
    visited: &mut [bool; 256],
    queue: &mut VecDeque<u32>,
) -> Option<u32> {
    for dev in 0..32u32 {
        let id0 = bus.read_pci_config(bdf_make(b, dev, 0), 0x00).ok();
        let f_start = match id0 {
            Some(id) if is_valid_vendor_dword(id) => 0,
            _ if b != 0 => continue,
            _ => 1,
        };
        for func in f_start..8u32 {
            let bdf = bdf_make(b, dev, func);
            if func > 0 {
                let Ok(id) = bus.read_pci_config(bdf, 0x00) else {
                    continue;
                };
                if !is_valid_vendor_dword(id) {
                    continue;
                }
            }
            let Ok(cls) = bus.read_pci_config(bdf, 0x08) else {
                continue;
            };
            if ((cls >> 16) & 0xFFFF) as u16 != PCI_CLASS_BRIDGE_PCI {
                continue;
            }
            let Ok(bus_regs) = bus.read_pci_config(bdf, 0x18) else {
                continue;
            };
            let sec = (bus_regs >> 8) & 0xFF;
            let sub = (bus_regs >> 16) & 0xFF;
            if sec == gpu_bus {
                return Some(bdf);
            }
            if sec != 0 && sec <= gpu_bus && gpu_bus <= sub && !visited[sec as usize] {
                visited[sec as usize] = true;
                queue.push_back(sec);
            }
        }
    }
    None
}

/// Resolves 32-bit or 64-bit memory-mapped BAR0 physical address.
pub fn resolve_bar0(bus: &dyn HardwareBus, bdf: u32) -> CmpResult<u64> {
    let bar0_raw = bus.read_pci_config(bdf, 0x10)?;
    let bar_type = bar0_raw & 0x6;
    if bar0_raw == 0xFFFF_FFFF || (bar0_raw & 1) != 0 || (bar_type != 0 && bar_type != 0x4) {
        return Err(CmpError::Pcie(format!("invalid BAR0 0x{bar0_raw:08X}")));
    }
    let mut bar0 = (bar0_raw & 0xFFFF_FFF0) as u64;
    if bar_type == 0x4 {
        let bar0_hi = bus.read_pci_config(bdf, 0x14)?;
        if bar0_hi == 0xFFFF_FFFF {
            return Err(CmpError::Pcie(
                "invalid upper 32 bits of 64-bit BAR0".into(),
            ));
        }
        bar0 |= (bar0_hi as u64) << 32;
    }
    if bar0 == 0 {
        return Err(CmpError::Pcie("BAR0 physical address is zero".into()));
    }
    Ok(bar0)
}

/// Read-only dump of the 8 Turing shadow/link MMIO registers.
/// Refuses to touch any shadow offset unless `BOOT_0 >> 24` is Turing (`0x16 | 0x17 | 0x21`).
pub fn read_mmio_shadow_dump(bus: &dyn HardwareBus, bar0: u64) -> CmpResult<Vec<MmioRegSnapshot>> {
    if bar0 == 0 {
        return Err(CmpError::Pcie("BAR0 is zero".into()));
    }
    for (name, offset) in MMIO_SHADOW_REGS {
        if bar0.checked_add(offset).is_none() {
            return Err(CmpError::Pcie(format!(
                "BAR0 + {name} (0x{offset:X}) overflows u64"
            )));
        }
    }

    let boot0 = bus.read_mmio(bar0)?;
    if !is_turing_boot0(boot0) {
        return Err(CmpError::FamilyMismatch(format!(
            "BOOT_0=0x{boot0:08X} (family=0x{:02X}) is not Turing",
            (boot0 >> 24) & 0xFF
        )));
    }

    let mut out = Vec::with_capacity(MMIO_SHADOW_REGS.len());
    for (name, offset) in MMIO_SHADOW_REGS {
        match bus.read_mmio(bar0 + offset) {
            Ok(val) => out.push(MmioRegSnapshot {
                name,
                offset,
                value: Some(val),
                priv_masked: (val & 0xFFFF_0000) == 0xBADF_0000,
                error: None,
            }),
            Err(err) => out.push(MmioRegSnapshot {
                name,
                offset,
                value: None,
                priv_masked: false,
                error: Some(err.to_string()),
            }),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::bus::MockHardwareBus;

    fn set_pcie_cap(bus: &MockHardwareBus, bdf: u32, cap_off: u32) {
        bus.set_pci(bdf, 0x34, cap_off);
        bus.set_pci(bdf, cap_off, 0x0000_0010);
    }

    fn set_bridge(bus: &MockHardwareBus, bdf: u32, pri: u32, sec: u32, sub: u32) {
        bus.set_pci(bdf, 0x00, 0x1901_8086);
        bus.set_pci(bdf, 0x08, (PCI_CLASS_BRIDGE_PCI as u32) << 16);
        bus.set_pci(bdf, 0x18, pri | (sec << 8) | (sub << 16));
    }

    #[test]
    fn bdf_roundtrip_and_format() {
        let bdf = bdf_make(0x81, 0x0A, 0x03);
        assert_eq!(bdf_parts(bdf), (0x81, 0x0A, 0x03));
        assert_eq!(format_bdf(bdf), "0000:81:0a.3");
        assert_eq!(format_bdf(bdf_make(1, 0, 0)), "0000:01:00.0");
    }

    #[test]
    fn find_root_port_nested_switch() {
        let bus = MockHardwareBus::new();
        // Root port 00:01.0 -> upstream bus 1..3
        let root = bdf_make(0, 1, 0);
        set_bridge(&bus, root, 0, 1, 3);
        // Switch upstream 01:00.0 -> bus 2..3
        let sw_up = bdf_make(1, 0, 0);
        set_bridge(&bus, sw_up, 1, 2, 3);
        // Switch downstream 02:04.0 -> bus 3..3
        let sw_down = bdf_make(2, 4, 0);
        set_bridge(&bus, sw_down, 2, 3, 3);

        let gpu = bdf_make(3, 0, 0);
        assert_eq!(find_root_port_with_bus(&bus, gpu), Some(sw_down));
        assert_eq!(find_root_port_with_bus(&bus, bdf_make(0, 2, 0)), None);
    }

    #[test]
    fn find_root_port_nonzero_root_bus_0x80() {
        let bus = MockHardwareBus::new();
        let root80 = bdf_make(0x80, 2, 0);
        set_bridge(&bus, root80, 0x80, 0x81, 0x82);
        let sw = bdf_make(0x81, 0, 0);
        set_bridge(&bus, sw, 0x81, 0x82, 0x82);

        assert_eq!(
            find_root_port_with_bus(&bus, bdf_make(0x81, 0, 0)),
            Some(root80)
        );
        assert_eq!(
            find_root_port_with_bus(&bus, bdf_make(0x82, 0, 0)),
            Some(sw)
        );
    }

    #[test]
    fn find_pcie_cap_walks_chain_and_stops_at_20() {
        let bus = MockHardwareBus::new();
        let bdf = bdf_make(1, 0, 0);
        bus.set_pci(bdf, 0x34, 0x40);
        bus.set_pci(bdf, 0x40, 0x6001); // cap 0x01 -> next 0x60
        bus.set_pci(bdf, 0x60, 0x7805); // cap 0x05 -> next 0x78
        bus.set_pci(bdf, 0x78, 0x0010); // PCIe cap 0x10
        assert_eq!(find_pcie_cap(&bus, bdf), 0x78);

        // Self-loop should terminate cleanly at 20 hops returning 0.
        let loop_bdf = bdf_make(2, 0, 0);
        bus.set_pci(loop_bdf, 0x34, 0x40);
        bus.set_pci(loop_bdf, 0x40, 0x4001);
        assert_eq!(find_pcie_cap(&bus, loop_bdf), 0);
    }

    #[test]
    fn resolve_bar0_32bit_64bit_and_invalid() {
        let bus = MockHardwareBus::new();
        let b32 = bdf_make(1, 0, 0);
        bus.set_pci(b32, 0x10, 0xFB00_0000);
        assert_eq!(resolve_bar0(&bus, b32).unwrap(), 0xFB00_0000);

        let b64 = bdf_make(2, 0, 0);
        bus.set_pci(b64, 0x10, 0xD000_0004);
        bus.set_pci(b64, 0x14, 0x0000_0002);
        assert_eq!(resolve_bar0(&bus, b64).unwrap(), 0x0000_0002_D000_0000);

        let bio = bdf_make(3, 0, 0);
        bus.set_pci(bio, 0x10, 0x0000_E001); // I/O BAR
        assert!(resolve_bar0(&bus, bio).is_err());

        let bzero = bdf_make(4, 0, 0);
        bus.set_pci(bzero, 0x10, 0x0000_0000);
        assert!(resolve_bar0(&bus, bzero).is_err());
    }

    #[test]
    fn find_all_and_fallback_multi_gpu_and_unsupported() {
        let bus = MockHardwareBus::new();
        // Unsupported NVIDIA RTX display GPU on bus 1
        let rtx = bdf_make(1, 0, 0);
        bus.set_pci(rtx, 0x00, 0x2206_10DE);
        bus.set_pci(rtx, 0x08, 0x0300_0000);
        // NVIDIA HD Audio must be excluded
        let audio = bdf_make(1, 0, 1);
        bus.set_pci(audio, 0x00, 0x1AEF_10DE);
        bus.set_pci(audio, 0x08, 0x0403_0000);
        // CMP 30HX on bus 5
        let c30 = bdf_make(5, 0, 0);
        bus.set_pci(c30, 0x00, 0x2189_10DE);
        bus.set_pci(c30, 0x08, 0x0302_0000);
        // CMP 40HX on bus 0x82
        let c40 = bdf_make(0x82, 0, 0);
        bus.set_pci(c40, 0x00, 0x1F0B_10DE);
        bus.set_pci(c40, 0x08, 0x0302_0000);

        let all = find_all_gpus_pci(&bus);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].bdf, rtx);
        assert!(all[0].profile.is_none());
        assert_eq!(all[1].bdf, c30);
        assert!(all[1].profile.as_ref().unwrap().is_30hx());
        assert_eq!(all[2].bdf, c40);
        assert!(all[2].profile.as_ref().unwrap().is_40hx());

        // Fast path picks bus 5 30HX
        let (picked, prof) = find_gpu_pci_with_bus(&bus, Some(c40)).unwrap();
        assert_eq!(picked, c30);
        assert!(prof.is_30hx());

        // Only bus 0x82 present -> fallback BDF hits directly
        let bus_hi = MockHardwareBus::new();
        bus_hi.set_pci(c40, 0x00, 0x1F0B_10DE);
        let (picked_fb, prof_fb) = find_gpu_pci_with_bus(&bus_hi, Some(c40)).unwrap();
        assert_eq!(picked_fb, c40);
        assert!(prof_fb.is_40hx());
        let (picked_scan, _) = find_gpu_pci_with_bus(&bus_hi, None).unwrap();
        assert_eq!(picked_scan, c40);
    }

    #[test]
    fn decode_link_regs_mrrs_and_preserve_hasd() {
        let cap = decode_lnkcap(0x0003_D103); // width=16 (0x10), speed=3
        assert_eq!(cap.max_speed, 3);
        assert_eq!(cap.max_width, 16);

        let cap2 = decode_lnkcap2(0x0000_000E); // Gen1/2/3 bits [3:1]
        assert_eq!(cap2.supported_speeds_vec, 0x07);

        let (ctl, sta) = decode_lnkctl_sta((0x0902u32 << 16) | 0x01C2);
        assert_eq!(ctl.aspm, 2);
        assert!(ctl.common_clock);
        assert!(ctl.extended_synch);
        assert!(ctl.clock_pm);
        assert_eq!(sta.current_speed, 2);
        assert_eq!(sta.current_width, 16);
        assert!(sta.link_training);

        let ctl2 = decode_lnkctl2(0x0021); // HASD=1, TLS=Gen1
        assert!(ctl2.hasd);
        assert_eq!(ctl2.target_link_speed, 1);
        let next = encode_lnkctl2_tls(0x0021, 2);
        assert_eq!(next, 0x0022);
        assert!(decode_lnkctl2(next).hasd);

        assert_eq!(decode_devctl(0x0000).mrrs_bytes, 128);
        assert_eq!(decode_devctl(0x1000).mrrs_bytes, 256);
        assert_eq!(decode_devctl(0x2000).mrrs_bytes, 512);
        assert_eq!(decode_devctl(0x5000).mrrs_bytes, 4096);

        let bus = MockHardwareBus::new();
        let bdf = bdf_make(1, 0, 0);
        set_pcie_cap(&bus, bdf, 0x78);
        bus.set_pci(bdf, 0x78 + 0x12, 0x0082); // x8 Gen2
        assert_eq!(read_link_speed(&bus, bdf), 2);
        assert_eq!(read_link_width(&bus, bdf), 8);
    }

    #[test]
    fn mmio_shadow_dump_checks_turing_boot0_and_reads_8_regs() {
        let bus = MockHardwareBus::new();
        let bar0 = 0xFB00_0000u64;
        // Non-Turing (Pascal 0x13) must reject without reading shadow regs.
        bus.set_mmio(bar0, 0x1340_00A1);
        let err = read_mmio_shadow_dump(&bus, bar0).unwrap_err();
        assert!(matches!(err, CmpError::FamilyMismatch(_)));

        // Turing TU116 (0x168000A1) reads all 8 regs, marking 0xBADFxxxx as priv_masked.
        bus.set_mmio(bar0, 0x1680_00A1);
        for (idx, &(_, off)) in MMIO_SHADOW_REGS.iter().enumerate() {
            if idx == 1 {
                bus.set_mmio(bar0 + off, 0xBADF_5040);
            } else if idx != 7 {
                bus.set_mmio(bar0 + off, 0x1000 + idx as u32);
            }
        }
        let dump = read_mmio_shadow_dump(&bus, bar0).unwrap();
        assert_eq!(dump.len(), 8);
        assert_eq!(dump[0].offset, 0x8841C);
        assert_eq!(dump[0].value, Some(0x1000));
        assert!(!dump[0].priv_masked);
        assert_eq!(dump[1].offset, 0x8872C);
        assert!(dump[1].priv_masked);
        assert_eq!(dump[7].offset, 0x880A8);
        assert!(dump[7].error.is_some());
    }
}
