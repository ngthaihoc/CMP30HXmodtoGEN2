use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::error::{CmpError, CmpResult};

/// Low-level PCI config / MMIO / link bus seam for deterministic mock testing.
pub trait HardwareBus: Send + Sync {
    fn read_pci_config(&self, bdf: u32, reg: u32) -> CmpResult<u32>;
    fn write_pci_config(&self, bdf: u32, reg: u32, data: &[u8]) -> CmpResult<()>;
    fn read_mmio(&self, phys_addr: u64) -> CmpResult<u32>;
    fn write_mmio(&self, phys_addr: u64, val: u32) -> CmpResult<()>;
    fn pnp_reset_device(&self, gpu_bdf: u32) -> bool;
    fn restart_nv_display(&self) -> CmpResult<()>;
    fn link_speed(&self, bdf: u32) -> u32;
    fn link_width(&self, bdf: u32) -> u32;
}

/// Deterministic mock hardware bus backing unit tests for PCIe, MMIO, 30HX, and 40HX.
#[derive(Default)]
pub struct MockHardwareBus {
    inner: Mutex<MockBusInner>,
}

#[derive(Default)]
struct MockBusInner {
    pci: BTreeMap<(u32, u32), u32>,
    mmio: BTreeMap<u64, u32>,
    mmio_writes: Vec<(u64, u32)>,
    pci_writes: Vec<(u32, u32, Vec<u8>)>,
    fail_pci_read: BTreeMap<(u32, u32), String>,
    fail_pci_write: BTreeMap<(u32, u32), String>,
    fail_mmio_read: BTreeMap<u64, String>,
    fail_mmio_write: BTreeMap<u64, String>,
    pnp_reset_calls: usize,
    nv_restart_calls: usize,
    pnp_reset_result: bool,
    speed_override: BTreeMap<u32, u32>,
    width_override: BTreeMap<u32, u32>,
}

impl MockHardwareBus {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_pci(&self, bdf: u32, reg: u32, val: u32) {
        self.inner.lock().unwrap().pci.insert((bdf, reg), val);
    }

    pub fn get_pci(&self, bdf: u32, reg: u32) -> Option<u32> {
        self.inner.lock().unwrap().pci.get(&(bdf, reg)).copied()
    }

    pub fn set_mmio(&self, addr: u64, val: u32) {
        self.inner.lock().unwrap().mmio.insert(addr, val);
    }

    pub fn get_mmio(&self, addr: u64) -> Option<u32> {
        self.inner.lock().unwrap().mmio.get(&addr).copied()
    }

    pub fn set_pci_write_error(&self, bdf: u32, reg: u32, err: &str) {
        self.inner
            .lock()
            .unwrap()
            .fail_pci_write
            .insert((bdf, reg), err.to_string());
    }

    pub fn set_pci_read_error(&self, bdf: u32, reg: u32, err: &str) {
        self.inner
            .lock()
            .unwrap()
            .fail_pci_read
            .insert((bdf, reg), err.to_string());
    }

    pub fn set_mmio_read_error(&self, addr: u64, err: &str) {
        self.inner
            .lock()
            .unwrap()
            .fail_mmio_read
            .insert(addr, err.to_string());
    }

    pub fn set_mmio_write_error(&self, addr: u64, err: &str) {
        self.inner
            .lock()
            .unwrap()
            .fail_mmio_write
            .insert(addr, err.to_string());
    }

    pub fn set_link_speed(&self, bdf: u32, speed: u32) {
        self.inner.lock().unwrap().speed_override.insert(bdf, speed);
    }

    pub fn set_link_width(&self, bdf: u32, width: u32) {
        self.inner.lock().unwrap().width_override.insert(bdf, width);
    }

    pub fn set_pnp_reset_result(&self, ok: bool) {
        self.inner.lock().unwrap().pnp_reset_result = ok;
    }

    pub fn mmio_writes(&self) -> Vec<(u64, u32)> {
        self.inner.lock().unwrap().mmio_writes.clone()
    }

    pub fn pci_writes(&self) -> Vec<(u32, u32, Vec<u8>)> {
        self.inner.lock().unwrap().pci_writes.clone()
    }

    pub fn pnp_reset_calls(&self) -> usize {
        self.inner.lock().unwrap().pnp_reset_calls
    }

    pub fn nv_restart_calls(&self) -> usize {
        self.inner.lock().unwrap().nv_restart_calls
    }

    fn find_cap_inner(inner: &MockBusInner, bdf: u32) -> u32 {
        let Some(&hdr) = inner.pci.get(&(bdf, 0x34)) else {
            return 0;
        };
        let mut cur = hdr & 0xFF;
        for _ in 0..20 {
            if !(0x40..=0xFF).contains(&cur) {
                return 0;
            }
            let Some(&cap) = inner.pci.get(&(bdf, cur)) else {
                return 0;
            };
            if (cap & 0xFF) == 0x10 {
                return cur;
            }
            cur = (cap >> 8) & 0xFF;
        }
        0
    }
}

impl HardwareBus for MockHardwareBus {
    fn read_pci_config(&self, bdf: u32, reg: u32) -> CmpResult<u32> {
        let inner = self.inner.lock().unwrap();
        if let Some(err) = inner.fail_pci_read.get(&(bdf, reg)) {
            return Err(CmpError::Pcie(err.clone()));
        }
        Ok(inner.pci.get(&(bdf, reg)).copied().unwrap_or(0xFFFF_FFFF))
    }

    fn write_pci_config(&self, bdf: u32, reg: u32, data: &[u8]) -> CmpResult<()> {
        let mut inner = self.inner.lock().unwrap();
        if let Some(err) = inner.fail_pci_write.get(&(bdf, reg)) {
            return Err(CmpError::Pcie(err.clone()));
        }
        inner.pci_writes.push((bdf, reg, data.to_vec()));
        let mut cur = inner.pci.get(&(bdf, reg)).copied().unwrap_or(0);
        for (i, b) in data.iter().take(4).enumerate() {
            let shift = (i * 8) as u32;
            cur = (cur & !(0xFF << shift)) | ((*b as u32) << shift);
        }
        inner.pci.insert((bdf, reg), cur);
        Ok(())
    }

    fn read_mmio(&self, phys_addr: u64) -> CmpResult<u32> {
        let inner = self.inner.lock().unwrap();
        if let Some(err) = inner.fail_mmio_read.get(&phys_addr) {
            return Err(CmpError::Pcie(err.clone()));
        }
        inner
            .mmio
            .get(&phys_addr)
            .copied()
            .ok_or_else(|| CmpError::Pcie(format!("unmapped MMIO 0x{phys_addr:x}")))
    }

    fn write_mmio(&self, phys_addr: u64, val: u32) -> CmpResult<()> {
        let mut inner = self.inner.lock().unwrap();
        if let Some(err) = inner.fail_mmio_write.get(&phys_addr) {
            return Err(CmpError::Pcie(err.clone()));
        }
        inner.mmio_writes.push((phys_addr, val));
        inner.mmio.insert(phys_addr, val);
        Ok(())
    }

    fn pnp_reset_device(&self, _gpu_bdf: u32) -> bool {
        let mut inner = self.inner.lock().unwrap();
        inner.pnp_reset_calls += 1;
        inner.pnp_reset_result
    }

    fn restart_nv_display(&self) -> CmpResult<()> {
        self.inner.lock().unwrap().nv_restart_calls += 1;
        Ok(())
    }

    fn link_speed(&self, bdf: u32) -> u32 {
        let inner = self.inner.lock().unwrap();
        if let Some(&s) = inner.speed_override.get(&bdf) {
            return s;
        }
        let cap = Self::find_cap_inner(&inner, bdf);
        if cap == 0 {
            return 0;
        }
        inner
            .pci
            .get(&(bdf, cap + 0x12))
            .map(|v| v & 0xF)
            .unwrap_or(0)
    }

    fn link_width(&self, bdf: u32) -> u32 {
        let inner = self.inner.lock().unwrap();
        if let Some(&w) = inner.width_override.get(&bdf) {
            return w;
        }
        let cap = Self::find_cap_inner(&inner, bdf);
        if cap == 0 {
            return 0;
        }
        inner
            .pci
            .get(&(bdf, cap + 0x12))
            .map(|v| (v >> 4) & 0x3F)
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_bus_pci_read_write_and_errors() {
        let bus = MockHardwareBus::new();
        let bdf = 0x0100;
        assert_eq!(bus.read_pci_config(bdf, 0x00).unwrap(), 0xFFFF_FFFF);

        bus.set_pci(bdf, 0x10, 0x1122_3344);
        assert_eq!(bus.get_pci(bdf, 0x10), Some(0x1122_3344));
        bus.write_pci_config(bdf, 0x10, &[0xAA, 0xBB, 0xCC, 0xDD, 0xEE])
            .unwrap();
        assert_eq!(bus.read_pci_config(bdf, 0x10).unwrap(), 0xDDCC_BBAA);
        assert_eq!(bus.pci_writes().len(), 1);
        assert_eq!(bus.pci_writes()[0].0, bdf);

        // Partial byte update preserves upper bytes.
        bus.write_pci_config(bdf, 0x10, &[0x55]).unwrap();
        assert_eq!(bus.get_pci(bdf, 0x10), Some(0xDDCC_BB55));

        bus.set_pci_read_error(bdf, 0x20, "read blocked");
        assert!(matches!(
            bus.read_pci_config(bdf, 0x20),
            Err(CmpError::Pcie(msg)) if msg == "read blocked"
        ));
        bus.set_pci_write_error(bdf, 0x20, "write blocked");
        assert!(matches!(
            bus.write_pci_config(bdf, 0x20, &[1, 2]),
            Err(CmpError::Pcie(msg)) if msg == "write blocked"
        ));
    }

    #[test]
    fn mock_bus_mmio_pnp_and_restart() {
        let bus = MockHardwareBus::new();
        assert!(matches!(bus.read_mmio(0x1000), Err(CmpError::Pcie(_))));
        assert_eq!(bus.get_mmio(0x1000), None);

        bus.set_mmio(0x1000, 0xDEAD_BEEF);
        assert_eq!(bus.read_mmio(0x1000).unwrap(), 0xDEAD_BEEF);
        bus.write_mmio(0x1004, 0xCAFE_BABE).unwrap();
        assert_eq!(bus.get_mmio(0x1004), Some(0xCAFE_BABE));
        assert_eq!(bus.mmio_writes(), vec![(0x1004, 0xCAFE_BABE)]);

        bus.set_mmio_read_error(0x2000, "mmio read err");
        assert!(bus.read_mmio(0x2000).is_err());
        bus.set_mmio_write_error(0x2000, "mmio write err");
        assert!(bus.write_mmio(0x2000, 1).is_err());

        assert!(!bus.pnp_reset_device(0x0100));
        bus.set_pnp_reset_result(true);
        assert!(bus.pnp_reset_device(0x0100));
        assert_eq!(bus.pnp_reset_calls(), 2);

        bus.restart_nv_display().unwrap();
        assert_eq!(bus.nv_restart_calls(), 1);
    }

    #[test]
    fn mock_bus_link_speed_width_cap_walk_and_overrides() {
        let bus = MockHardwareBus::new();
        let bdf = 0x0200;

        // No cap pointer.
        assert_eq!(bus.link_speed(bdf), 0);
        assert_eq!(bus.link_width(bdf), 0);

        // Invalid cap pointer (< 0x40).
        bus.set_pci(bdf, 0x34, 0x10);
        assert_eq!(bus.link_speed(bdf), 0);

        // Missing cap register.
        bus.set_pci(bdf, 0x34, 0x40);
        assert_eq!(bus.link_speed(bdf), 0);

        // Valid chain: 0x40 (PM cap 0x01) -> 0x60 (PCIe cap 0x10), Gen2 x16.
        bus.set_pci(bdf, 0x40, (0x60 << 8) | 0x01);
        bus.set_pci(bdf, 0x60, 0x0010);
        bus.set_pci(bdf, 0x60 + 0x12, (16 << 4) | 2);
        assert_eq!(bus.link_speed(bdf), 2);
        assert_eq!(bus.link_width(bdf), 16);

        // Explicit overrides take precedence.
        bus.set_link_speed(bdf, 3);
        bus.set_link_width(bdf, 8);
        assert_eq!(bus.link_speed(bdf), 3);
        assert_eq!(bus.link_width(bdf), 8);

        // Self-looping cap chain stops after 20 hops.
        let loop_bdf = 0x0300;
        bus.set_pci(loop_bdf, 0x34, 0x40);
        bus.set_pci(loop_bdf, 0x40, (0x40 << 8) | 0x01);
        assert_eq!(bus.link_speed(loop_bdf), 0);
        assert_eq!(bus.link_width(loop_bdf), 0);
    }
}
