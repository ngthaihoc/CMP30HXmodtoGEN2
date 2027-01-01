use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{CmpError, CmpResult};
use crate::hardware::pcie::{
    encode_lnkctl2_tls, find_pcie_cap, is_turing_boot0, resolve_bar0, MmioRegSnapshot, INVALID_BDF,
    MMIO_CYA_0, MMIO_LINK_CONFIG_0, MMIO_PL_LINK_RATE, MMIO_PRIV_MISC_1, MMIO_XVE_LNKCAP,
    MMIO_XVE_LNKCAP2, MMIO_XVE_LNKCTL2, MMIO_XVE_OVR,
};
use crate::hardware::{GpuProfile, HardwareBus, PCI_DEV_CMP_30HX, PCI_DEV_CMP_40HX};

pub const MMIO_XVE_F0: u64 = 0x0008_80F0;
pub const MMIO_VSEC_HIERARCHY: u64 = 0x0008_8610;
pub const MMIO_XVE_D0_PLM: u64 = 0x0008_8FE8;
pub const MMIO_XP3G_CTL0: u64 = 0x0008_E110;
pub const MMIO_XP3G_CTL3: u64 = 0x0008_E11C;
pub const MMIO_XP3G_VAL0: u64 = 0x0008_E120;
pub const MMIO_XP3G_VAL3: u64 = 0x0008_E12C;
pub const MMIO_XP3G_PLM: u64 = 0x0008_E1B0;

const PCI_CMD_OFFSET: u32 = 0x04;
const PCI_CMD_MSE_BME: u32 = 0x06;
const PCIE_DEVCTL_OFF: u32 = 0x08;
const PCIE_LNKCTL_OFF: u32 = 0x10;
const PCIE_LNKSTA_OFF: u32 = 0x12;
const PCIE_LNKCTL2_OFF: u32 = 0x30;
const LNKSTA_TRAINING_BIT_IN_DWORD: u32 = 0x0800_0000;
const LNKCTL_ASPM_MASK: u16 = 0x0003;
const LNKCTL_LINK_DISABLE: u16 = 0x0010;
const LNKCTL_RETRAIN_LINK: u16 = 0x0020;
const LNKCTL_COMMON_CLK_EXT_SYNC: u16 = 0x0140;

const TU116_EVIDENCE_REGS: [(&str, u64); 10] = [
    ("PRIV_MISC_1", MMIO_PRIV_MISC_1),
    ("XVE_OVR", MMIO_XVE_OVR),
    ("LINK_CONFIG_0", MMIO_LINK_CONFIG_0),
    ("PL_LINK_RATE", MMIO_PL_LINK_RATE),
    ("CYA_0", MMIO_CYA_0),
    ("VSEC_HIERARCHY", MMIO_VSEC_HIERARCHY),
    ("XVE_D0_PLM", MMIO_XVE_D0_PLM),
    ("XP3G_PLM", MMIO_XP3G_PLM),
    ("LNKCAP", MMIO_XVE_LNKCAP),
    ("LNKCAP2", MMIO_XVE_LNKCAP2),
];

/// Standardized MMIO register write descriptor (direct or read-modify-write).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MmioRegWrite {
    pub offset: u64,
    pub value: u32,
    pub name: &'static str,
    pub rmw: bool,
    pub mask: u32,
    pub fallback_value: u32,
}

impl MmioRegWrite {
    pub fn compute_value<F>(&self, read_fn: F) -> u32
    where
        F: FnOnce(u64) -> CmpResult<u32>,
    {
        if !self.rmw {
            return self.value;
        }
        match read_fn(self.offset) {
            Ok(old) => (old & !self.mask) | self.value,
            Err(_) => {
                if self.fallback_value != 0 {
                    self.fallback_value
                } else {
                    self.value
                }
            }
        }
    }
}

/// Single source of truth for the TU116 (CMP 30HX) shadow register unlock sequence.
pub const TU116_SHADOW_SEQUENCE: [MmioRegWrite; 5] = [
    MmioRegWrite {
        offset: MMIO_PRIV_MISC_1,
        value: 0x0000_2800,
        name: "PRIV_MISC_1",
        rmw: true,
        mask: 0x0000_7800,
        fallback_value: 0xE0B4_2D00,
    },
    MmioRegWrite {
        offset: MMIO_CYA_0,
        value: 0,
        name: "CYA_0",
        rmw: true,
        mask: 0x0000_0004,
        fallback_value: 0x0687_31B3,
    },
    MmioRegWrite {
        offset: MMIO_LINK_CONFIG_0,
        value: 0x0008_0000,
        name: "LINK_CONFIG_0",
        rmw: true,
        mask: 0x000C_0000,
        fallback_value: 0x8008_5800,
    },
    MmioRegWrite {
        offset: MMIO_PL_LINK_RATE,
        value: 0x0004_0000,
        name: "PL_LINK_RATE",
        rmw: true,
        mask: 0x0006_0000,
        fallback_value: 0x0024_0036,
    },
    MmioRegWrite {
        offset: MMIO_XVE_OVR,
        value: 6,
        name: "XVE_OVR",
        rmw: false,
        mask: 0,
        fallback_value: 0,
    },
];

/// Single source of truth for the TU106 (CMP 40HX) PL0 shadow sequence.
pub const TU106_PL0_SEQUENCE: [MmioRegWrite; 5] = [
    MmioRegWrite {
        offset: MMIO_XVE_OVR,
        value: 0x6,
        name: "XVE_OVR=6",
        rmw: false,
        mask: 0,
        fallback_value: 0,
    },
    MmioRegWrite {
        offset: MMIO_LINK_CONFIG_0,
        value: 0x0008_0000,
        name: "LINK_CONFIG_0",
        rmw: true,
        mask: 0x000C_0000,
        fallback_value: 0x8008_5800,
    },
    MmioRegWrite {
        offset: MMIO_PRIV_MISC_1,
        value: 0xE0B4_2D00,
        name: "PRIV_MISC_1",
        rmw: false,
        mask: 0,
        fallback_value: 0,
    },
    MmioRegWrite {
        offset: MMIO_PL_LINK_RATE,
        value: 0x0004_0000,
        name: "PL_LINK_RATE",
        rmw: true,
        mask: 0x0006_0000,
        fallback_value: 0x0024_0036,
    },
    MmioRegWrite {
        offset: MMIO_CYA_0,
        value: 0x0687_31B3,
        name: "CYA_0",
        rmw: false,
        mask: 0,
        fallback_value: 0,
    },
];

/// Parameters controlling PCIe link negotiation. Defaults are conservative and 30HX-safe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NegotiationOptions {
    pub target_gen: u32,
    pub allow_stage2: bool,
    pub skip_display_restart: bool,
    pub experimental_xp3g: bool,
}

impl Default for NegotiationOptions {
    fn default() -> Self {
        Self {
            target_gen: 2,
            allow_stage2: false,
            skip_display_restart: false,
            experimental_xp3g: false,
        }
    }
}

/// Outcome of a PCIe link negotiation attempt.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NegotiationResult {
    pub current_speed: u32,
    pub current_width: u32,
    pub target_gen: u32,
    pub target_tls: u32,
    pub root_tls: u32,
    pub success: bool,
    pub stage2_triggered: bool,
    pub verdict: String,
    pub diagnostic_code: String,
    pub diagnostic_report: String,
    pub can_retry_xp3g: bool,
    pub idle_gen1_needs_load_check: bool,
}

/// Formats MMIO snapshots while preserving read errors and `0xBADFxxxx` masked markers.
pub fn format_mmio_snapshots(regs: &[MmioRegSnapshot]) -> String {
    let mut out = String::new();
    for reg in regs {
        if let Some(err) = &reg.error {
            out.push_str(&format!(
                "  MMIO {}(0x{:06X}): lỗi đọc ({err})\n",
                reg.name, reg.offset
            ));
            continue;
        }
        let Some(val) = reg.value else {
            out.push_str(&format!(
                "  MMIO {}(0x{:06X}): không có dữ liệu\n",
                reg.name, reg.offset
            ));
            continue;
        };
        out.push_str(&format!(
            "  MMIO {}(0x{:06X})=0x{val:08X}",
            reg.name, reg.offset
        ));
        if reg.priv_masked {
            out.push_str(" [PLM/PRIV_MASKED: chưa xác minh nguyên nhân]");
        }
        if reg.name == "CYA_0" && !reg.priv_masked {
            out.push_str(&format!(" [DIS_G2={}]", (val >> 2) & 1));
        }
        out.push('\n');
    }
    out
}

fn is_priv_masked(val: u32) -> bool {
    (val & 0xFFFF_0000) == 0xBADF_0000
}

fn is_tu116(prof: &GpuProfile) -> bool {
    prof.device_id == PCI_DEV_CMP_30HX || prof.family == "TU116"
}

fn is_tu106(prof: &GpuProfile) -> bool {
    prof.device_id == PCI_DEV_CMP_40HX || prof.family == "TU106"
}

fn find_snap(after: &[MmioRegSnapshot], offset: u64) -> Option<&MmioRegSnapshot> {
    after.iter().find(|s| s.offset == offset)
}

fn xp3g_plm_snapshot_valid(after: &[MmioRegSnapshot]) -> bool {
    matches!(
        find_snap(after, MMIO_XP3G_PLM),
        Some(snap) if snap.error.is_none() && !snap.priv_masked && snap.value.is_some_and(|v| v != 0xFFFF_FFFF)
    )
}

/// Evaluates post-write TU116 shadow/cap snapshots without claiming permanent fuse locks.
pub fn tu116_evidence_code(
    after: &[MmioRegSnapshot],
    target_gen: u32,
    exp_xp3g: bool,
) -> &'static str {
    if target_gen != 2 {
        return "";
    }
    for reg in TU116_SHADOW_SEQUENCE {
        let Some(snap) = find_snap(after, reg.offset) else {
            return "MMIO_UNAVAILABLE";
        };
        if snap.error.is_some() || snap.priv_masked {
            return "MMIO_UNAVAILABLE";
        }
        let Some(val) = snap.value else {
            return "MMIO_UNAVAILABLE";
        };
        if reg.rmw {
            if (val & reg.mask) != (reg.value & reg.mask) {
                return "MMIO_SHADOW_MISMATCH";
            }
        } else if val != reg.value {
            return "MMIO_SHADOW_MISMATCH";
        }
    }
    let (Some(cap_snap), Some(cap2_snap)) = (
        find_snap(after, MMIO_XVE_LNKCAP),
        find_snap(after, MMIO_XVE_LNKCAP2),
    ) else {
        return "MMIO_UNAVAILABLE";
    };
    if cap_snap.error.is_some()
        || cap_snap.priv_masked
        || cap2_snap.error.is_some()
        || cap2_snap.priv_masked
    {
        return "MMIO_UNAVAILABLE";
    }
    let (Some(cap), Some(cap2)) = (cap_snap.value, cap2_snap.value) else {
        return "MMIO_UNAVAILABLE";
    };
    let max_speed = cap & 0xF;
    if cap == 0
        || cap == 0xFFFF_FFFF
        || max_speed == 0
        || max_speed > 6
        || cap2 == 0
        || cap2 == 0xFFFF_FFFF
    {
        return "MMIO_UNAVAILABLE";
    }
    if max_speed < target_gen || (cap2 & (1 << target_gen)) == 0 {
        let vsec_masked = find_snap(after, MMIO_VSEC_HIERARCHY).is_some_and(|s| s.priv_masked);
        let d0_masked = find_snap(after, MMIO_XVE_D0_PLM).is_some_and(|s| s.priv_masked);
        let xp3g_masked =
            exp_xp3g && find_snap(after, MMIO_XP3G_PLM).is_some_and(|s| s.priv_masked);
        if vsec_masked || d0_masked || xp3g_masked {
            return "XVE_PLM_LOCKED";
        }
        return "XVE_CAP_LOCKED_GEN1";
    }
    ""
}

enum InjectError {
    FamilyMismatch(String),
    Xp3gGate(String),
    Mmio(String),
}

pub(crate) fn validate_link(speed: u32, width: u32) -> CmpResult<()> {
    if !(1..=6).contains(&speed) || !matches!(width, 1 | 2 | 4 | 8 | 12 | 16 | 32) {
        return Err(CmpError::SafetyRejected("Invalid PCIe link status".into()));
    }
    Ok(())
}

/// Deep module orchestrating PCIe Gen2 retraining and MRRS 512B tuning.
pub struct LinkNegotiator<B: HardwareBus> {
    bus: B,
    sleep_fn: Box<dyn Fn(Duration) + Send + Sync>,
}

impl<B: HardwareBus> LinkNegotiator<B> {
    pub fn new(bus: B) -> Self {
        Self::with_sleep(bus, std::thread::sleep)
    }

    pub fn with_sleep(bus: B, sleep_fn: impl Fn(Duration) + Send + Sync + 'static) -> Self {
        Self {
            bus,
            sleep_fn: Box::new(sleep_fn),
        }
    }

    pub fn bus(&self) -> &B {
        &self.bus
    }

    fn sleep(&self, d: Duration) {
        (self.sleep_fn)(d);
    }

    /// Negotiates PCIe link speed and sets MRRS=512B.
    ///
    /// Gen3 requests must not run Gen2 shadow programming or force a device reset.
    pub fn negotiate(
        &self,
        gpu_bdf: u32,
        prof: &GpuProfile,
        root_bdf: Option<u32>,
        opts: &NegotiationOptions,
    ) -> CmpResult<NegotiationResult> {
        let root_bdf = root_bdf.filter(|&b| b != INVALID_BDF);
        let is_30hx = is_tu116(prof);

        let mut target_gen = if opts.target_gen == 0 {
            2
        } else {
            opts.target_gen
        };
        if prof.max_supported_gen > 0 && target_gen > prof.max_supported_gen {
            target_gen = prof.max_supported_gen;
        }
        let allow_stage2 = !is_30hx && target_gen == 2 && opts.allow_stage2;

        let mut res = NegotiationResult {
            target_gen,
            ..Default::default()
        };
        let mut diag_notes = Vec::new();
        fn record_diag(res_code: &mut String, notes: &mut Vec<String>, code: &str, note: String) {
            if !note.is_empty() {
                notes.push(note);
            }
            if res_code.is_empty() && !code.is_empty() {
                *res_code = code.to_string();
            }
        }

        let cap = find_pcie_cap(&self.bus, gpu_bdf);
        if cap == 0 {
            return Err(CmpError::Pcie("PCIe capability missing".into()));
        }

        let mrrs_changed = self.ensure_mrrs_512(gpu_bdf, cap)?;

        // Ensure Memory Space Enable (bit 1) and Bus Master Enable (bit 2) are set.
        if let Ok(cmd) = self.bus.read_pci_config(gpu_bdf, PCI_CMD_OFFSET) {
            if (cmd & PCI_CMD_MSE_BME) != PCI_CMD_MSE_BME {
                let new_cmd = (cmd | PCI_CMD_MSE_BME) as u16;
                let _ = self
                    .bus
                    .write_pci_config(gpu_bdf, PCI_CMD_OFFSET, &new_cmd.to_le_bytes());
            }
        }

        let mut eligible_xp3g = false;
        let mut try_xp3g = false;
        let bar0 = if target_gen > 2 {
            None
        } else {
            match resolve_bar0(&self.bus, gpu_bdf) {
                Ok(addr) => {
                    let before = if is_30hx {
                        self.bus
                            .read_mmio(addr)
                            .ok()
                            .filter(|&boot| is_turing_boot0(boot))
                            .map(|_| self.read_mmio_snapshot(addr, &TU116_EVIDENCE_REGS))
                    } else {
                        None
                    };

                    if let Err(err) = self.inject_mmio_shadow(addr, prof, target_gen, false) {
                        match err {
                            InjectError::FamilyMismatch(msg) => {
                                return Err(CmpError::FamilyMismatch(msg));
                            }
                            InjectError::Mmio(msg) | InjectError::Xp3gGate(msg) => {
                                record_diag(
                                    &mut res.diagnostic_code,
                                    &mut diag_notes,
                                    "MMIO_UNAVAILABLE",
                                    format!("Không thể truy cập MMIO: {msg}"),
                                );
                            }
                        }
                    }

                    if let Some(before_snap) = before {
                        let after_snap = self.read_mmio_snapshot(addr, &TU116_EVIDENCE_REGS);
                        let code =
                            tu116_evidence_code(&after_snap, target_gen, opts.experimental_xp3g);
                        eligible_xp3g = target_gen == 2
                            && is_30hx
                            && res.diagnostic_code.is_empty()
                            && matches!(code, "XVE_PLM_LOCKED" | "XVE_CAP_LOCKED_GEN1")
                            && xp3g_plm_snapshot_valid(&after_snap);
                        try_xp3g = opts.experimental_xp3g && eligible_xp3g;
                        record_diag(
                            &mut res.diagnostic_code,
                            &mut diag_notes,
                            code,
                            format!(
                                "pre-write:\n{}post-write:\n{}",
                                format_mmio_snapshots(&before_snap),
                                format_mmio_snapshots(&after_snap)
                            ),
                        );
                    }
                    Some(addr)
                }
                Err(err) => {
                    record_diag(
                        &mut res.diagnostic_code,
                        &mut diag_notes,
                        "MMIO_UNAVAILABLE",
                        format!("Không thể xác định BAR0 cho MMIO: {err}"),
                    );
                    None
                }
            }
        };

        let run_retrain = |eligible: &mut bool,
                           try_pass2: &mut bool,
                           res_code: &mut String,
                           notes: &mut Vec<String>| {
            if let Err(err) = self.set_tls(gpu_bdf, cap, target_gen as u16) {
                *eligible = false;
                *try_pass2 = false;
                record_diag(
                    res_code,
                    notes,
                    "LNKCTL2_WRITE_FAILED",
                    format!("Không thể đặt LNKCTL2 GPU: {err}"),
                );
            }
            if let Some(rbdf) = root_bdf {
                let rcap = find_pcie_cap(&self.bus, rbdf);
                if rcap != 0 {
                    if let Err(err) = self.set_tls(rbdf, rcap, target_gen as u16) {
                        *eligible = false;
                        *try_pass2 = false;
                        record_diag(
                            res_code,
                            notes,
                            "LNKCTL2_WRITE_FAILED",
                            format!("Không thể đặt LNKCTL2 Root Port: {err}"),
                        );
                    }
                }
            }
            self.restore_lnkctl(gpu_bdf, cap);
            if let Some(rbdf) = root_bdf {
                let rcap = find_pcie_cap(&self.bus, rbdf);
                if rcap != 0 {
                    self.disable_root_aspm(rbdf, rcap);
                }
            }
            let (speed, code, note) =
                self.poll_retrain_detailed(gpu_bdf, root_bdf, cap, target_gen);
            if !note.is_empty() {
                record_diag(res_code, notes, code, note);
            }
            (speed, code)
        };

        let (mut cur, mut retrain_code) = run_retrain(
            &mut eligible_xp3g,
            &mut try_xp3g,
            &mut res.diagnostic_code,
            &mut diag_notes,
        );

        // Pass 2 XP3G: strictly opt-in, Gen2-capped, max 1 attempt when XP3G_PLM is valid.
        if try_xp3g && cur == 1 && retrain_code.is_empty() {
            if let Some(addr) = bar0 {
                match self.read_open_xp3g_plm(addr) {
                    Err(msg) => diag_notes.push(msg),
                    Ok(_) => match self.inject_mmio_shadow(addr, prof, target_gen, true) {
                        Err(InjectError::FamilyMismatch(msg)) => {
                            return Err(CmpError::FamilyMismatch(msg));
                        }
                        Err(InjectError::Xp3gGate(msg)) => {
                            diag_notes.push(format!("Dừng Pass 2 XP3G: {msg}"));
                        }
                        Err(InjectError::Mmio(msg)) => {
                            res.diagnostic_code = "MMIO_UNAVAILABLE".to_string();
                            diag_notes.push(format!("Dừng Pass 2 XP3G: {msg}"));
                        }
                        Ok(()) => {
                            let after_snap = self.read_mmio_snapshot(addr, &TU116_EVIDENCE_REGS);
                            res.diagnostic_code =
                                tu116_evidence_code(&after_snap, target_gen, true).to_string();
                            diag_notes.push(format!(
                                "post-write-xp3g:\n{}",
                                format_mmio_snapshots(&after_snap)
                            ));
                            let (speed2, code2) = run_retrain(
                                &mut eligible_xp3g,
                                &mut try_xp3g,
                                &mut res.diagnostic_code,
                                &mut diag_notes,
                            );
                            cur = speed2;
                            retrain_code = code2;
                            if cur >= target_gen {
                                res.diagnostic_code.clear();
                            }
                        }
                    },
                }
            }
        }

        // Stage 2: Root Link Disable + PnP reset (never reachable on CMP 30HX / TU116).
        if cur < target_gen && allow_stage2 && !is_30hx {
            res.stage2_triggered = true;
            if let Some(rbdf) = root_bdf {
                self.root_link_disable(rbdf, gpu_bdf, bar0, prof, target_gen);
                let (speed, code, note) =
                    self.poll_retrain_detailed(gpu_bdf, root_bdf, cap, target_gen);
                cur = speed;
                retrain_code = code;
                if !note.is_empty() {
                    if res.diagnostic_code.is_empty() && !code.is_empty() {
                        res.diagnostic_code = code.to_string();
                    }
                    diag_notes.push(note);
                }
            }
            if cur < target_gen && self.bus.pnp_reset_device(gpu_bdf) {
                self.sleep(Duration::from_secs(2));
                if let Some(addr) = bar0 {
                    let _ = self.inject_mmio_shadow(addr, prof, target_gen, false);
                }
                if let Err(err) = self.set_tls(gpu_bdf, cap, target_gen as u16) {
                    if res.diagnostic_code.is_empty() {
                        res.diagnostic_code = "LNKCTL2_WRITE_FAILED".to_string();
                    }
                    diag_notes.push(format!("Không thể đặt lại LNKCTL2 GPU: {err}"));
                }
                if let Some(rbdf) = root_bdf {
                    let rcap = find_pcie_cap(&self.bus, rbdf);
                    if rcap != 0 {
                        if let Err(err) = self.set_tls(rbdf, rcap, target_gen as u16) {
                            if res.diagnostic_code.is_empty() {
                                res.diagnostic_code = "LNKCTL2_WRITE_FAILED".to_string();
                            }
                            diag_notes.push(format!("Không thể đặt lại LNKCTL2 Root Port: {err}"));
                        }
                    }
                }
                self.restore_lnkctl(gpu_bdf, cap);
                let (speed, code, note) =
                    self.poll_retrain_detailed(gpu_bdf, root_bdf, cap, target_gen);
                cur = speed;
                retrain_code = code;
                if !note.is_empty() {
                    if res.diagnostic_code.is_empty() && !code.is_empty() {
                        res.diagnostic_code = code.to_string();
                    }
                    diag_notes.push(note);
                }
            }
        }

        res.diagnostic_report = diag_notes.join("; ");
        res.current_speed = cur;
        res.current_width = self.read_link_width_at_cap(gpu_bdf, cap);
        validate_link(res.current_speed, res.current_width)?;
        if let Ok(v) = self.bus.read_pci_config(gpu_bdf, cap + PCIE_LNKCTL2_OFF) {
            res.target_tls = v & 0xF;
        }
        if let Some(rbdf) = root_bdf {
            let rcap = find_pcie_cap(&self.bus, rbdf);
            if rcap != 0 {
                if let Ok(v) = self.bus.read_pci_config(rbdf, rcap + PCIE_LNKCTL2_OFF) {
                    res.root_tls = v & 0xF;
                }
            }
        }

        if res.current_speed >= target_gen {
            res.success = true;
            res.verdict = format!(
                "✅ Mở khóa Gen{target_gen} thành công: Băng thông hiện tại Gen{} x{}",
                res.current_speed, res.current_width
            );
            if !opts.skip_display_restart {
                let _ = self.bus.restart_nv_display();
            }
        } else if res.target_tls >= target_gen && !is_30hx && target_gen == 2 {
            res.success = true;
            res.verdict = format!(
                "🟢 Gen{target_gen} đã cấu hình (TLS=Gen{}): Hiện đang Gen{} x{} do trạng thái tiết kiệm điện PCIe rảnh",
                res.target_tls, res.current_speed, res.current_width
            );
            if mrrs_changed && !opts.skip_display_restart {
                let _ = self.bus.restart_nv_display();
            }
        } else if res.target_tls >= target_gen {
            res.success = false;
            res.idle_gen1_needs_load_check =
                is_30hx && res.current_speed == 1 && res.target_tls == 2;
            res.verdict = format!(
                "⚠️ Đã đặt TLS Gen{} nhưng tốc độ đo được là Gen{} x{}; cần kiểm tra lại dưới tải trước khi kết luận thành công",
                res.target_tls, res.current_speed, res.current_width
            );
            if mrrs_changed && !opts.skip_display_restart {
                let _ = self.bus.restart_nv_display();
            }
        } else {
            res.success = false;
            res.verdict = format!(
                "❌ Gen{target_gen} chưa đạt: Vẫn đang ở Gen{} x{} (GPU TLS=Gen{}, Root TLS=Gen{})",
                res.current_speed, res.current_width, res.target_tls, res.root_tls
            );
        }

        if !res.success {
            res.can_retry_xp3g = !opts.experimental_xp3g
                && eligible_xp3g
                && res.current_speed == 1
                && retrain_code.is_empty();
        }

        Ok(res)
    }

    fn read_mmio_snapshot(&self, bar0: u64, regs: &[(&'static str, u64)]) -> Vec<MmioRegSnapshot> {
        regs.iter()
            .map(|&(name, offset)| match bar0.checked_add(offset) {
                None => MmioRegSnapshot {
                    name,
                    offset,
                    value: None,
                    priv_masked: false,
                    error: Some("địa chỉ MMIO vượt miền".to_string()),
                },
                Some(addr) => match self.bus.read_mmio(addr) {
                    Ok(value) => MmioRegSnapshot {
                        name,
                        offset,
                        value: Some(value),
                        priv_masked: is_priv_masked(value),
                        error: None,
                    },
                    Err(err) => MmioRegSnapshot {
                        name,
                        offset,
                        value: None,
                        priv_masked: false,
                        error: Some(err.to_string()),
                    },
                },
            })
            .collect()
    }

    fn read_open_xp3g_plm(&self, bar0: u64) -> Result<u32, String> {
        let plm = self
            .bus
            .read_mmio(bar0 + MMIO_XP3G_PLM)
            .map_err(|e| format!("đọc XP3G_PLM (0x{MMIO_XP3G_PLM:08X}) thất bại: {e}"))?;
        if is_priv_masked(plm) || plm == 0xFFFF_FFFF {
            return Err(format!(
                "XP3G_PLM=0x{plm:08X} không hợp lệ hoặc bị khóa (PrivMasked/0xFFFFFFFF)"
            ));
        }
        Ok(plm)
    }

    fn inject_mmio_shadow(
        &self,
        bar0: u64,
        prof: &GpuProfile,
        target_gen: u32,
        exp_xp3g: bool,
    ) -> Result<(), InjectError> {
        let boot0 = self
            .bus
            .read_mmio(bar0)
            .map_err(|e| InjectError::Mmio(e.to_string()))?;
        let fam = (boot0 >> 24) & 0xFF;
        if prof.family == "TU106" && fam != 0x16 {
            return Err(InjectError::FamilyMismatch(format!(
                "TU106 mong đợi BOOT_0 family 0x16, nhận 0x{fam:02X}"
            )));
        }
        if !is_turing_boot0(boot0) {
            return Err(InjectError::FamilyMismatch(format!(
                "BOOT_0=0x{boot0:08X} (family=0x{fam:02X}) không thuộc Turing"
            )));
        }

        let tu106 = is_tu106(prof);
        let seq = if tu106 {
            &TU106_PL0_SEQUENCE
        } else {
            // Open VSEC_HIERARCHY gate prior to PRIV_MISC_1 when readable and unmasked.
            if let Ok(vsec) = self.bus.read_mmio(bar0 + MMIO_VSEC_HIERARCHY) {
                if !is_priv_masked(vsec)
                    && vsec != 0xFFFF_FFFF
                    && ((vsec & (1 << 12)) != 0 || (vsec & 1) == 0)
                {
                    let _ = self
                        .bus
                        .write_mmio(bar0 + MMIO_VSEC_HIERARCHY, (vsec & !(1 << 12)) | 1);
                }
            }
            &TU116_SHADOW_SEQUENCE
        };

        for reg in seq {
            if !tu106 && reg.offset == MMIO_XVE_OVR && exp_xp3g {
                self.read_open_xp3g_plm(bar0)
                    .map_err(InjectError::Xp3gGate)?;
                for (off, val, name) in [
                    (MMIO_XP3G_VAL0, 0u32, "XP3G_VAL0"),
                    (MMIO_XP3G_CTL0, 1u32, "XP3G_CTL0"),
                    (MMIO_XP3G_VAL3, 0x0020_0000u32, "XP3G_VAL3"),
                    (MMIO_XP3G_CTL3, 4u32, "XP3G_CTL3"),
                ] {
                    self.bus.write_mmio(bar0 + off, val).map_err(|e| {
                        InjectError::Mmio(format!("ghi MMIO {name} (0x{off:X}): {e}"))
                    })?;
                }
            }
            let val = reg.compute_value(|off| self.bus.read_mmio(bar0 + off));
            self.bus.write_mmio(bar0 + reg.offset, val).map_err(|e| {
                InjectError::Mmio(format!("ghi MMIO {} (0x{:X}): {e}", reg.name, reg.offset))
            })?;
            if !tu106 && reg.offset == MMIO_XVE_OVR {
                self.sleep(Duration::from_millis(50));
            }
        }

        if prof.device_id == PCI_DEV_CMP_30HX {
            for (off, name, base_val, preserve) in [
                (MMIO_XVE_LNKCAP, "LNKCAP", target_gen, true),
                (MMIO_XVE_LNKCAP2, "LNKCAP2", 0x6u32, false),
                (MMIO_XVE_F0, "XVE_F0", 0x6u32, false),
                (MMIO_XVE_LNKCTL2, "LNKCTL2", target_gen, true),
            ] {
                let mut val = base_val;
                if preserve {
                    let old = self.bus.read_mmio(bar0 + off).map_err(|e| {
                        InjectError::Mmio(format!("đọc MMIO {name} (0x{off:X}): {e}"))
                    })?;
                    val |= old & !0xF;
                }
                self.bus
                    .write_mmio(bar0 + off, val)
                    .map_err(|e| InjectError::Mmio(format!("ghi MMIO {name} (0x{off:X}): {e}")))?;
            }
        }

        Ok(())
    }

    fn ensure_mrrs_512(&self, bdf: u32, cap: u32) -> CmpResult<bool> {
        let dctl = self
            .bus
            .read_pci_config(bdf, cap + PCIE_DEVCTL_OFF)
            .map_err(|e| CmpError::Pcie(format!("đọc DEVCTL MRRS: {e}")))?;
        if ((dctl >> 12) & 0x7) == 2 {
            return Ok(false);
        }
        let val = ((dctl & !0x7000) | 0x2000) as u16;
        self.bus
            .write_pci_config(bdf, cap + PCIE_DEVCTL_OFF, &val.to_le_bytes())
            .map_err(|e| CmpError::Pcie(format!("ghi DEVCTL MRRS 512B: {e}")))?;
        let readback = self
            .bus
            .read_pci_config(bdf, cap + PCIE_DEVCTL_OFF)
            .map_err(|e| CmpError::Pcie(format!("đọc lại DEVCTL MRRS: {e}")))?;
        if ((readback >> 12) & 0x7) != 2 {
            return Err(CmpError::Pcie(format!(
                "DEVCTL MRRS không đạt 512B (readback=0x{:04X})",
                readback & 0xFFFF
            )));
        }
        Ok(true)
    }

    fn set_tls(&self, bdf: u32, cap: u32, tls: u16) -> CmpResult<()> {
        let cur_raw = self
            .bus
            .read_pci_config(bdf, cap + PCIE_LNKCTL2_OFF)
            .map_err(|e| CmpError::Pcie(format!("đọc LNKCTL2 tại 0x{bdf:05X}: {e}")))?;
        let next = encode_lnkctl2_tls(cur_raw, tls);
        self.bus
            .write_pci_config(bdf, cap + PCIE_LNKCTL2_OFF, &next.to_le_bytes())
            .map_err(|e| CmpError::Pcie(format!("ghi LNKCTL2=0x{next:04X} tại 0x{bdf:05X}: {e}")))
    }

    fn restore_lnkctl(&self, gpu_bdf: u32, cap: u32) {
        if let Ok(cur) = self.bus.read_pci_config(gpu_bdf, cap + PCIE_LNKCTL_OFF) {
            let w = ((cur & 0xFFFF) as u16 & !LNKCTL_ASPM_MASK) | LNKCTL_COMMON_CLK_EXT_SYNC;
            let _ = self
                .bus
                .write_pci_config(gpu_bdf, cap + PCIE_LNKCTL_OFF, &w.to_le_bytes());
        }
    }

    fn disable_root_aspm(&self, root_bdf: u32, rcap: u32) {
        if let Ok(rctl) = self.bus.read_pci_config(root_bdf, rcap + PCIE_LNKCTL_OFF) {
            let cur = (rctl & 0xFFFF) as u16;
            if (cur & LNKCTL_COMMON_CLK_EXT_SYNC) != LNKCTL_COMMON_CLK_EXT_SYNC
                || (cur & LNKCTL_ASPM_MASK) != 0
            {
                let want = (cur & !LNKCTL_ASPM_MASK) | LNKCTL_COMMON_CLK_EXT_SYNC;
                let _ = self.bus.write_pci_config(
                    root_bdf,
                    rcap + PCIE_LNKCTL_OFF,
                    &want.to_le_bytes(),
                );
            }
        }
    }

    fn root_link_disable(
        &self,
        root_bdf: u32,
        gpu_bdf: u32,
        bar0: Option<u64>,
        prof: &GpuProfile,
        target_gen: u32,
    ) {
        let rcap = find_pcie_cap(&self.bus, root_bdf);
        if rcap == 0 {
            return;
        }
        let Ok(ctl) = self.bus.read_pci_config(root_bdf, rcap + PCIE_LNKCTL_OFF) else {
            return;
        };
        let set = ((ctl & 0xFFFF) as u16) | LNKCTL_LINK_DISABLE;
        let _ = self
            .bus
            .write_pci_config(root_bdf, rcap + PCIE_LNKCTL_OFF, &set.to_le_bytes());
        self.sleep(Duration::from_millis(500));

        let _ = self.set_tls(root_bdf, rcap, target_gen as u16);

        if let Ok(ctl2) = self.bus.read_pci_config(root_bdf, rcap + PCIE_LNKCTL_OFF) {
            let clr = ((ctl2 & 0xFFFF) as u16) & !LNKCTL_LINK_DISABLE;
            let _ = self
                .bus
                .write_pci_config(root_bdf, rcap + PCIE_LNKCTL_OFF, &clr.to_le_bytes());
        }
        self.sleep(Duration::from_secs(2));

        if let Some(addr) = bar0 {
            let _ = self.inject_mmio_shadow(addr, prof, target_gen, false);
        }
        let gcap = find_pcie_cap(&self.bus, gpu_bdf);
        if gcap != 0 {
            let _ = self.set_tls(gpu_bdf, gcap, target_gen as u16);
            self.restore_lnkctl(gpu_bdf, gcap);
        }
        self.disable_root_aspm(root_bdf, rcap);
    }

    fn poll_retrain_detailed(
        &self,
        gpu_bdf: u32,
        root_bdf: Option<u32>,
        cap: u32,
        target_gen: u32,
    ) -> (u32, &'static str, String) {
        let mut cur = self.read_link_speed_at_cap(gpu_bdf, cap);
        let Some(rbdf) = root_bdf else {
            return (
                cur,
                "ROOT_PORT_NOT_FOUND",
                format!(
                    "Không tìm thấy cầu PCIe / Root Port cho bus {:02x}; bỏ qua xung retrain",
                    (gpu_bdf >> 8) & 0xFF
                ),
            );
        };
        let rcap = find_pcie_cap(&self.bus, rbdf);
        if rcap == 0 {
            return (
                cur,
                "ROOT_PORT_CAP_MISSING",
                format!("Root Port 0x{rbdf:05X} không có PCIe Capability; không thể retrain"),
            );
        }
        for _attempt in 0..6 {
            if let Err(err) = self.wait_link_training_clear(rbdf, rcap) {
                return (cur, "RETRAIN_FAILED", format!("Không thể retrain: {err}"));
            }
            if let Err(err) = self.retrain_pulse(rbdf, rcap) {
                return (
                    cur,
                    "RETRAIN_FAILED",
                    format!("Phát xung retrain tại Root Port 0x{rbdf:05X} thất bại: {err}"),
                );
            }
            for _poll in 0..25 {
                self.sleep(Duration::from_millis(75));
                cur = self.read_link_speed_at_cap(gpu_bdf, cap);
                if cur >= target_gen {
                    return (cur, "", String::new());
                }
            }
        }
        (cur, "", String::new())
    }

    fn wait_link_training_clear(&self, bdf: u32, cap: u32) -> CmpResult<()> {
        for _ in 0..25 {
            let status = self
                .bus
                .read_pci_config(bdf, cap + PCIE_LNKCTL_OFF)
                .map_err(|e| {
                    CmpError::Pcie(format!("đọc trạng thái Link Training tại 0x{bdf:05X}: {e}"))
                })?;
            if (status & LNKSTA_TRAINING_BIT_IN_DWORD) == 0 {
                return Ok(());
            }
            self.sleep(Duration::from_millis(75));
        }
        Err(CmpError::Pcie(format!(
            "bit Link Training của Root Port 0x{bdf:05X} không tự xóa sau 25 lần chờ"
        )))
    }

    fn retrain_pulse(&self, bdf: u32, cap: u32) -> CmpResult<()> {
        let ctl = self.bus.read_pci_config(bdf, cap + PCIE_LNKCTL_OFF)?;
        let clear = ((ctl & 0xFFFF) as u16) & !LNKCTL_RETRAIN_LINK;
        self.bus
            .write_pci_config(bdf, cap + PCIE_LNKCTL_OFF, &clear.to_le_bytes())?;
        self.sleep(Duration::from_millis(50));
        let ctl2 = self.bus.read_pci_config(bdf, cap + PCIE_LNKCTL_OFF)?;
        let set = ((ctl2 & 0xFFFF) as u16) | LNKCTL_RETRAIN_LINK;
        self.bus
            .write_pci_config(bdf, cap + PCIE_LNKCTL_OFF, &set.to_le_bytes())
    }

    fn read_link_speed_at_cap(&self, bdf: u32, cap: u32) -> u32 {
        self.bus
            .read_pci_config(bdf, cap + PCIE_LNKSTA_OFF)
            .map(|v| v & 0xF)
            .unwrap_or(0)
    }

    fn read_link_width_at_cap(&self, bdf: u32, cap: u32) -> u32 {
        self.bus
            .read_pci_config(bdf, cap + PCIE_LNKSTA_OFF)
            .map(|v| (v >> 4) & 0x3F)
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::{lookup_gpu_profile, MockHardwareBus, PCI_VENDOR_NVIDIA};

    const BAR0_32: u64 = 0xF600_0000;
    const GPU_BDF: u32 = 0x0100;
    const ROOT_BDF: u32 = 0x0008;

    fn prof_30hx() -> GpuProfile {
        lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_30HX).unwrap()
    }

    fn prof_40hx() -> GpuProfile {
        lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_40HX).unwrap()
    }

    fn set_pcie_cap(bus: &MockHardwareBus, bdf: u32, cap_off: u32) {
        bus.set_pci(bdf, 0x34, cap_off);
        bus.set_pci(bdf, cap_off, 0x0000_0010);
    }

    fn setup_gpu(bus: &MockHardwareBus, prof: &GpuProfile, boot0: u32, speed_width: u32) {
        let id = (prof.vendor_id as u32) | ((prof.device_id as u32) << 16);
        bus.set_pci(GPU_BDF, 0x00, id);
        bus.set_pci(GPU_BDF, PCI_CMD_OFFSET, 0x0000);
        set_pcie_cap(bus, GPU_BDF, 0x40);
        bus.set_pci(GPU_BDF, 0x40 + PCIE_DEVCTL_OFF, 0x0000);
        bus.set_pci(GPU_BDF, 0x40 + PCIE_LNKCTL_OFF, 0x0003); // ASPM enabled
        bus.set_pci(GPU_BDF, 0x40 + PCIE_LNKSTA_OFF, speed_width);
        bus.set_pci(GPU_BDF, 0x40 + PCIE_LNKCTL2_OFF, 0x0021); // HASD=1, TLS=Gen1
        bus.set_pci(GPU_BDF, 0x10, BAR0_32 as u32);
        bus.set_mmio(BAR0_32, boot0);
        bus.set_mmio(BAR0_32 + MMIO_XVE_LNKCAP, 0x0003_D101);
        bus.set_mmio(BAR0_32 + MMIO_XVE_LNKCAP2, 0x0000_0002);
        bus.set_mmio(BAR0_32 + MMIO_XVE_LNKCTL2, 0x0000_0021);
    }

    fn setup_root(bus: &MockHardwareBus, cap_off: u32) {
        set_pcie_cap(bus, ROOT_BDF, cap_off);
        bus.set_pci(ROOT_BDF, cap_off + PCIE_LNKCTL_OFF, 0x0003);
        bus.set_pci(ROOT_BDF, cap_off + PCIE_LNKCTL2_OFF, 0x0021); // HASD=1, TLS=Gen1
    }

    fn make_negotiator(bus: MockHardwareBus) -> LinkNegotiator<MockHardwareBus> {
        LinkNegotiator::with_sleep(bus, |_| {})
    }

    #[test]
    fn options_default_are_safe() {
        let opts = NegotiationOptions::default();
        assert_eq!(opts.target_gen, 2);
        assert!(!opts.allow_stage2);
        assert!(!opts.experimental_xp3g);
    }

    #[test]
    fn mmio_reg_write_compute_value_rmw_and_fallback() {
        let direct = TU116_SHADOW_SEQUENCE[4];
        assert!(!direct.rmw);
        assert_eq!(
            direct.compute_value(|_| Err(CmpError::Pcie("fail".into()))),
            6
        );

        let rmw = TU116_SHADOW_SEQUENCE[0];
        assert_eq!(rmw.compute_value(|_| Ok(0xE0B4_7FFF)), 0xE0B4_2FFF);
        assert_eq!(
            rmw.compute_value(|_| Err(CmpError::Pcie("unmapped".into()))),
            rmw.fallback_value
        );

        let no_fb = MmioRegWrite {
            offset: 0x100,
            value: 0x42,
            name: "TEST",
            rmw: true,
            mask: 0xFF,
            fallback_value: 0,
        };
        assert_eq!(
            no_fb.compute_value(|_| Err(CmpError::Pcie("fail".into()))),
            0x42
        );
    }

    #[test]
    fn tu116_accepts_gen3_and_forces_stage2_off() {
        let bus = MockHardwareBus::new();
        setup_gpu(&bus, &prof_30hx(), 0x1700_00A1, 0x0081); // Gen1 x8
        let neg = make_negotiator(bus);
        let opts = NegotiationOptions {
            target_gen: 3,
            allow_stage2: true,
            skip_display_restart: true,
            experimental_xp3g: false,
        };
        let res = neg.negotiate(GPU_BDF, &prof_30hx(), None, &opts).unwrap();
        assert_eq!(res.target_gen, 3);
        assert!(!res.success);
        assert!(neg.bus().mmio_writes().is_empty());
        assert!(!res.stage2_triggered);
        assert_eq!(neg.bus().pnp_reset_calls(), 0);
        assert_eq!(res.diagnostic_code, "ROOT_PORT_NOT_FOUND");
        // MRRS 512B and MSE|BME enabled.
        let devctl = neg.bus().get_pci(GPU_BDF, 0x40 + PCIE_DEVCTL_OFF).unwrap();
        assert_eq!((devctl >> 12) & 0x7, 2);
        let cmd = neg.bus().get_pci(GPU_BDF, PCI_CMD_OFFSET).unwrap();
        assert_eq!(cmd & PCI_CMD_MSE_BME, PCI_CMD_MSE_BME);
    }

    #[test]
    fn boot0_family_mismatch_returns_typed_error() {
        let bus = MockHardwareBus::new();
        setup_gpu(&bus, &prof_30hx(), 0x9900_0000, 0x0081);
        let err = make_negotiator(bus)
            .negotiate(GPU_BDF, &prof_30hx(), None, &NegotiationOptions::default())
            .unwrap_err();
        assert!(matches!(err, CmpError::FamilyMismatch(_)));

        let bus40 = MockHardwareBus::new();
        setup_gpu(&bus40, &prof_40hx(), 0x2100_0000, 0x0081);
        let err40 = make_negotiator(bus40)
            .negotiate(GPU_BDF, &prof_40hx(), None, &NegotiationOptions::default())
            .unwrap_err();
        assert!(matches!(err40, CmpError::FamilyMismatch(_)));
    }

    #[test]
    fn tu116_idle_gen1_with_tls2_is_not_success() {
        let bus = MockHardwareBus::new();
        setup_gpu(&bus, &prof_30hx(), 0x1680_00A1, 0x0081); // Gen1 x8
        setup_root(&bus, 0x50);
        let neg = make_negotiator(bus);
        let res = neg
            .negotiate(
                GPU_BDF,
                &prof_30hx(),
                Some(ROOT_BDF),
                &NegotiationOptions::default(),
            )
            .unwrap();
        assert!(!res.success);
        assert!(res.idle_gen1_needs_load_check);
        assert_eq!(res.target_tls, 2);
        assert_eq!(res.root_tls, 2);
        assert_eq!(res.current_speed, 1);
        assert!(res.verdict.contains("dưới tải"));
        // HASD bit 0x20 preserved on both GPU and Root Port.
        assert_eq!(
            neg.bus().get_pci(GPU_BDF, 0x40 + PCIE_LNKCTL2_OFF).unwrap() & 0x2F,
            0x22
        );
        assert_eq!(
            neg.bus()
                .get_pci(ROOT_BDF, 0x50 + PCIE_LNKCTL2_OFF)
                .unwrap()
                & 0x2F,
            0x22
        );
        // ASPM cleared and Common Clock + Extended Synch set.
        assert_eq!(
            neg.bus().get_pci(GPU_BDF, 0x40 + PCIE_LNKCTL_OFF).unwrap() & 0x0143,
            0x0140
        );
        assert_eq!(
            neg.bus().get_pci(ROOT_BDF, 0x50 + PCIE_LNKCTL_OFF).unwrap() & 0x0143,
            0x0140
        );
    }

    #[test]
    fn lnkctl2_write_failure_is_recorded_and_blocks_xp3g() {
        let bus = MockHardwareBus::new();
        setup_gpu(&bus, &prof_30hx(), 0x2100_00A1, 0x0081);
        setup_root(&bus, 0x50);
        bus.set_mmio(BAR0_32 + MMIO_XP3G_PLM, 0x0000_000F);
        bus.set_pci_write_error(ROOT_BDF, 0x50 + PCIE_LNKCTL2_OFF, "denied");
        let opts = NegotiationOptions {
            experimental_xp3g: true,
            ..Default::default()
        };
        let neg = make_negotiator(bus);
        let res = neg
            .negotiate(GPU_BDF, &prof_30hx(), Some(ROOT_BDF), &opts)
            .unwrap();
        assert_eq!(res.diagnostic_code, "LNKCTL2_WRITE_FAILED");
        assert!(!res.can_retry_xp3g);
        assert!(neg
            .bus()
            .mmio_writes()
            .iter()
            .all(|&(addr, _)| addr != BAR0_32 + MMIO_XP3G_CTL0));
    }

    #[test]
    fn root_port_cap_missing_and_retrain_timeout_codes() {
        let bus = MockHardwareBus::new();
        setup_gpu(&bus, &prof_30hx(), 0x1680_00A1, 0x0081);
        bus.set_pci(ROOT_BDF, 0x34, 0x00); // No PCIe cap on Root Port.
        let res = make_negotiator(bus)
            .negotiate(
                GPU_BDF,
                &prof_30hx(),
                Some(ROOT_BDF),
                &NegotiationOptions::default(),
            )
            .unwrap();
        assert_eq!(res.diagnostic_code, "ROOT_PORT_CAP_MISSING");

        let bus2 = MockHardwareBus::new();
        setup_gpu(&bus2, &prof_30hx(), 0x1680_00A1, 0x0081);
        setup_root(&bus2, 0x50);
        bus2.set_pci(
            ROOT_BDF,
            0x50 + PCIE_LNKCTL_OFF,
            LNKSTA_TRAINING_BIT_IN_DWORD,
        );
        let res2 = make_negotiator(bus2)
            .negotiate(
                GPU_BDF,
                &prof_30hx(),
                Some(ROOT_BDF),
                &NegotiationOptions::default(),
            )
            .unwrap();
        assert_eq!(res2.diagnostic_code, "RETRAIN_FAILED");
    }

    #[test]
    fn xp3g_pass2_runs_at_most_once_only_when_opted_in_and_plm_open() {
        // Use a custom bus that keeps LNKCAP locked at Gen1 after shadow writes to simulate eligibility.
        struct LockedCapBus(MockHardwareBus);
        impl HardwareBus for LockedCapBus {
            fn read_pci_config(&self, bdf: u32, reg: u32) -> CmpResult<u32> {
                self.0.read_pci_config(bdf, reg)
            }
            fn write_pci_config(&self, bdf: u32, reg: u32, data: &[u8]) -> CmpResult<()> {
                self.0.write_pci_config(bdf, reg, data)
            }
            fn read_mmio(&self, phys_addr: u64) -> CmpResult<u32> {
                self.0.read_mmio(phys_addr)
            }
            fn write_mmio(&self, phys_addr: u64, val: u32) -> CmpResult<()> {
                // Record the write, but keep XVE_LNKCAP/LNKCAP2 locked at Gen1.
                if phys_addr == BAR0_32 + MMIO_XVE_LNKCAP || phys_addr == BAR0_32 + MMIO_XVE_LNKCAP2
                {
                    return Ok(());
                }
                self.0.write_mmio(phys_addr, val)
            }
            fn pnp_reset_device(&self, gpu_bdf: u32) -> bool {
                self.0.pnp_reset_device(gpu_bdf)
            }
            fn restart_nv_display(&self) -> CmpResult<()> {
                self.0.restart_nv_display()
            }
            fn link_speed(&self, bdf: u32) -> u32 {
                self.0.link_speed(bdf)
            }
            fn link_width(&self, bdf: u32) -> u32 {
                self.0.link_width(bdf)
            }
        }

        let seed_bus = |plm: u32| {
            let m = MockHardwareBus::new();
            setup_gpu(&m, &prof_30hx(), 0x1680_00A1, 0x0081);
            setup_root(&m, 0x50);
            m.set_mmio(BAR0_32 + MMIO_PRIV_MISC_1, 0xE0B4_2D00);
            m.set_mmio(BAR0_32 + MMIO_CYA_0, 0x0687_31B7);
            m.set_mmio(BAR0_32 + MMIO_LINK_CONFIG_0, 0x8008_5800);
            m.set_mmio(BAR0_32 + MMIO_PL_LINK_RATE, 0x0024_0036);
            m.set_mmio(BAR0_32 + MMIO_XVE_OVR, 0);
            m.set_mmio(BAR0_32 + MMIO_VSEC_HIERARCHY, 0x0000_0001);
            m.set_mmio(BAR0_32 + MMIO_XVE_D0_PLM, 0x0000_00FF);
            m.set_mmio(BAR0_32 + MMIO_XP3G_PLM, plm);
            LockedCapBus(m)
        };

        // Opt-in disabled -> reports can_retry_xp3g=true and does NOT write XP3G regs.
        let neg_off = LinkNegotiator::with_sleep(seed_bus(0x0000_00FF), |_| {});
        let res_off = neg_off
            .negotiate(
                GPU_BDF,
                &prof_30hx(),
                Some(ROOT_BDF),
                &NegotiationOptions::default(),
            )
            .unwrap();
        assert_eq!(res_off.diagnostic_code, "XVE_CAP_LOCKED_GEN1");
        assert!(res_off.can_retry_xp3g);
        assert_eq!(
            neg_off
                .bus()
                .0
                .mmio_writes()
                .iter()
                .filter(|&&(a, _)| a == BAR0_32 + MMIO_XP3G_CTL0)
                .count(),
            0
        );

        // Opt-in enabled with open PLM -> writes XP3G sequence exactly once.
        let neg_on = LinkNegotiator::with_sleep(seed_bus(0x0000_00FF), |_| {});
        let opts_on = NegotiationOptions {
            target_gen: 2, // XP3G regression fixture exercises the original Gen2 path.
            experimental_xp3g: true,
            ..Default::default()
        };
        let res_on = neg_on
            .negotiate(GPU_BDF, &prof_30hx(), Some(ROOT_BDF), &opts_on)
            .unwrap();
        assert_eq!(res_on.target_gen, 2);
        assert!(!res_on.can_retry_xp3g);
        assert!(res_on.diagnostic_report.contains("post-write-xp3g:"));
        assert_eq!(
            neg_on
                .bus()
                .0
                .mmio_writes()
                .iter()
                .filter(|&&(a, _)| a == BAR0_32 + MMIO_XP3G_CTL0)
                .count(),
            1
        );

        // Opt-in enabled with PrivMasked PLM -> blocked.
        let neg_locked = LinkNegotiator::with_sleep(seed_bus(0xBADF_5040), |_| {});
        let res_locked = neg_locked
            .negotiate(GPU_BDF, &prof_30hx(), Some(ROOT_BDF), &opts_on)
            .unwrap();
        assert_eq!(
            neg_locked
                .bus()
                .0
                .mmio_writes()
                .iter()
                .filter(|&&(a, _)| a == BAR0_32 + MMIO_XP3G_CTL0)
                .count(),
            0
        );
        assert!(!res_locked.can_retry_xp3g);
    }

    #[test]
    fn invalid_link_readback_never_reports_success_or_restarts_display() {
        for value in [0xffff, 0x008f, 0x0002, 0x0032] {
            let bus = MockHardwareBus::new();
            setup_gpu(&bus, &prof_30hx(), 0x1680_00A1, value);
            setup_root(&bus, 0x50);
            let neg = make_negotiator(bus);
            let result = neg.negotiate(
                GPU_BDF,
                &prof_30hx(),
                Some(ROOT_BDF),
                &NegotiationOptions::default(),
            );
            assert!(
                matches!(result, Err(CmpError::SafetyRejected(_))),
                "{value:#x}: {result:?}"
            );
            assert_eq!(neg.bus().nv_restart_calls(), 0);
        }
    }

    #[test]
    fn gen2_success_and_64bit_bar0_restarts_display() {
        let bus = MockHardwareBus::new();
        setup_gpu(&bus, &prof_30hx(), 0x1680_00A1, 0x0082); // Gen2 x8
                                                            // Configure 64-bit BAR0.
        bus.set_pci(GPU_BDF, 0x10, (BAR0_32 as u32) | 0x4);
        bus.set_pci(GPU_BDF, 0x14, 0x0000_0001);
        let bar64 = 0x0000_0001_0000_0000u64 | BAR0_32;
        bus.set_mmio(bar64, 0x1680_00A1);
        bus.set_mmio(bar64 + MMIO_XVE_LNKCAP, 0x0003_D102);
        bus.set_mmio(bar64 + MMIO_XVE_LNKCAP2, 0x0000_0006);
        bus.set_mmio(bar64 + MMIO_XVE_LNKCTL2, 0x0000_0022);
        setup_root(&bus, 0x50);

        let neg = make_negotiator(bus);
        let res = neg
            .negotiate(
                GPU_BDF,
                &prof_30hx(),
                Some(ROOT_BDF),
                &NegotiationOptions::default(),
            )
            .unwrap();
        assert!(res.success);
        assert_eq!(res.current_speed, 2);
        assert_eq!(res.current_width, 8);
        assert!(!res.idle_gen1_needs_load_check);
        assert_eq!(neg.bus().nv_restart_calls(), 1);
        assert_eq!(neg.bus().get_mmio(bar64 + MMIO_XVE_OVR), Some(6));
    }

    #[test]
    fn stage2_allowed_only_for_40hx_not_30hx() {
        let bus = MockHardwareBus::new();
        setup_gpu(&bus, &prof_40hx(), 0x1600_00A1, 0x0101); // Gen1 x16
        setup_root(&bus, 0x50);
        bus.set_pnp_reset_result(true);
        let opts = NegotiationOptions {
            allow_stage2: true,
            ..Default::default()
        };
        let neg = make_negotiator(bus);
        let res = neg
            .negotiate(GPU_BDF, &prof_40hx(), Some(ROOT_BDF), &opts)
            .unwrap();
        assert!(res.stage2_triggered);
        assert_eq!(neg.bus().pnp_reset_calls(), 1);
        // On 40HX with TLS=Gen2 configured, idle Gen1 is accepted as configured.
        assert!(res.success);
        assert!(!res.idle_gen1_needs_load_check);
    }

    #[test]
    fn format_mmio_snapshots_and_evidence_code_branches() {
        let snaps = vec![
            MmioRegSnapshot {
                name: "PRIV_MISC_1",
                offset: MMIO_PRIV_MISC_1,
                value: None,
                priv_masked: false,
                error: Some("read err".to_string()),
            },
            MmioRegSnapshot {
                name: "CYA_0",
                offset: MMIO_CYA_0,
                value: Some(0x0687_31B7),
                priv_masked: false,
                error: None,
            },
            MmioRegSnapshot {
                name: "XP3G_PLM",
                offset: MMIO_XP3G_PLM,
                value: Some(0xBADF_5040),
                priv_masked: true,
                error: None,
            },
        ];
        let text = format_mmio_snapshots(&snaps);
        assert!(text.contains("lỗi đọc (read err)"));
        assert!(text.contains("[DIS_G2=1]"));
        assert!(text.contains("[PLM/PRIV_MASKED"));

        // Non-Gen2 skips TU116 evidence classification.
        assert_eq!(tu116_evidence_code(&[], 3, false), "");
        // Missing shadow register.
        assert_eq!(tu116_evidence_code(&[], 2, false), "MMIO_UNAVAILABLE");

        let mk_ok_shadows = || {
            vec![
                MmioRegSnapshot {
                    name: "PRIV_MISC_1",
                    offset: MMIO_PRIV_MISC_1,
                    value: Some(0xE0B4_2D00),
                    priv_masked: false,
                    error: None,
                },
                MmioRegSnapshot {
                    name: "CYA_0",
                    offset: MMIO_CYA_0,
                    value: Some(0x0687_31B3),
                    priv_masked: false,
                    error: None,
                },
                MmioRegSnapshot {
                    name: "LINK_CONFIG_0",
                    offset: MMIO_LINK_CONFIG_0,
                    value: Some(0x8008_5800),
                    priv_masked: false,
                    error: None,
                },
                MmioRegSnapshot {
                    name: "PL_LINK_RATE",
                    offset: MMIO_PL_LINK_RATE,
                    value: Some(0x0024_0036),
                    priv_masked: false,
                    error: None,
                },
                MmioRegSnapshot {
                    name: "XVE_OVR",
                    offset: MMIO_XVE_OVR,
                    value: Some(6),
                    priv_masked: false,
                    error: None,
                },
            ]
        };

        // Priv-masked shadow register -> MMIO_UNAVAILABLE.
        let mut masked_s = mk_ok_shadows();
        masked_s[0].priv_masked = true;
        assert_eq!(tu116_evidence_code(&masked_s, 2, false), "MMIO_UNAVAILABLE");
        // None value shadow register -> MMIO_UNAVAILABLE.
        let mut none_s = mk_ok_shadows();
        none_s[0].value = None;
        assert_eq!(tu116_evidence_code(&none_s, 2, false), "MMIO_UNAVAILABLE");
        assert!(format_mmio_snapshots(&none_s[..1]).contains("không có dữ liệu"));
        // RMW mismatch -> MMIO_SHADOW_MISMATCH.
        let mut rmw_bad = mk_ok_shadows();
        rmw_bad[0].value = Some(0xE0B4_0000);
        assert_eq!(
            tu116_evidence_code(&rmw_bad, 2, false),
            "MMIO_SHADOW_MISMATCH"
        );
        // Direct write mismatch (XVE_OVR != 6) -> MMIO_SHADOW_MISMATCH.
        let mut direct_bad = mk_ok_shadows();
        direct_bad[4].value = Some(0);
        assert_eq!(
            tu116_evidence_code(&direct_bad, 2, false),
            "MMIO_SHADOW_MISMATCH"
        );

        // Missing LNKCAP/LNKCAP2 -> MMIO_UNAVAILABLE.
        assert_eq!(
            tu116_evidence_code(&mk_ok_shadows(), 2, false),
            "MMIO_UNAVAILABLE"
        );

        // Locked cap with masked XP3G_PLM: only XVE_PLM_LOCKED when exp_xp3g=true.
        let mut locked = mk_ok_shadows();
        locked.push(MmioRegSnapshot {
            name: "LNKCAP",
            offset: MMIO_XVE_LNKCAP,
            value: Some(0x0003_D101),
            priv_masked: false,
            error: None,
        });
        locked.push(MmioRegSnapshot {
            name: "LNKCAP2",
            offset: MMIO_XVE_LNKCAP2,
            value: Some(0x0000_0002),
            priv_masked: false,
            error: None,
        });
        locked.push(MmioRegSnapshot {
            name: "XP3G_PLM",
            offset: MMIO_XP3G_PLM,
            value: Some(0xBADF_5040),
            priv_masked: true,
            error: None,
        });
        assert_eq!(
            tu116_evidence_code(&locked, 2, false),
            "XVE_CAP_LOCKED_GEN1"
        );
        assert_eq!(tu116_evidence_code(&locked, 2, true), "XVE_PLM_LOCKED");

        // Invalid cap value (max_speed > 6) -> MMIO_UNAVAILABLE.
        locked[5].value = Some(0x0000_000F);
        assert_eq!(tu116_evidence_code(&locked, 2, false), "MMIO_UNAVAILABLE");
        // Masked cap -> MMIO_UNAVAILABLE.
        locked[5].priv_masked = true;
        assert_eq!(tu116_evidence_code(&locked, 2, false), "MMIO_UNAVAILABLE");
        // None cap -> MMIO_UNAVAILABLE.
        locked[5].priv_masked = false;
        locked[5].value = None;
        assert_eq!(tu116_evidence_code(&locked, 2, false), "MMIO_UNAVAILABLE");

        // Valid unlocked Gen2 snapshot -> "".
        let mut unlocked = mk_ok_shadows();
        unlocked.push(MmioRegSnapshot {
            name: "LNKCAP",
            offset: MMIO_XVE_LNKCAP,
            value: Some(0x0003_D102),
            priv_masked: false,
            error: None,
        });
        unlocked.push(MmioRegSnapshot {
            name: "LNKCAP2",
            offset: MMIO_XVE_LNKCAP2,
            value: Some(0x0000_0006),
            priv_masked: false,
            error: None,
        });
        assert_eq!(tu116_evidence_code(&unlocked, 2, false), "");
    }

    #[test]
    fn negotiate_error_paths_bar0_mmio_mrrs_and_vsec() {
        let _default_neg = LinkNegotiator::new(MockHardwareBus::new());

        // Missing PCIe capability returns Err(CmpError::Pcie).
        let bus_nocap = MockHardwareBus::new();
        assert!(matches!(
            make_negotiator(bus_nocap).negotiate(
                GPU_BDF,
                &prof_30hx(),
                None,
                &NegotiationOptions::default()
            ),
            Err(CmpError::Pcie(_))
        ));

        // Unmapped/zero BAR0 records MMIO_UNAVAILABLE cleanly.
        let bus_nobar = MockHardwareBus::new();
        setup_gpu(&bus_nobar, &prof_30hx(), 0x1680_00A1, 0x0081);
        bus_nobar.set_pci(GPU_BDF, 0x10, 0);
        let res_nobar = make_negotiator(bus_nobar)
            .negotiate(
                GPU_BDF,
                &prof_30hx(),
                None,
                &NegotiationOptions {
                    target_gen: 0, // defaults to 2
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(res_nobar.target_gen, 2);
        assert_eq!(res_nobar.diagnostic_code, "MMIO_UNAVAILABLE");

        // DEVCTL read error -> Err(CmpError::Pcie).
        let bus_dctl = MockHardwareBus::new();
        setup_gpu(&bus_dctl, &prof_30hx(), 0x1680_00A1, 0x0081);
        bus_dctl.set_pci_read_error(GPU_BDF, 0x40 + PCIE_DEVCTL_OFF, "dctl denied");
        assert!(matches!(
            make_negotiator(bus_dctl).negotiate(
                GPU_BDF,
                &prof_30hx(),
                None,
                &NegotiationOptions::default()
            ),
            Err(CmpError::Pcie(_))
        ));

        // VSEC_HIERARCHY gate opened + MMIO read error on BOOT_0 + TU116 write error.
        let bus_vsec = MockHardwareBus::new();
        setup_gpu(&bus_vsec, &prof_30hx(), 0x1680_00A1, 0x0081);
        setup_root(&bus_vsec, 0x50);
        bus_vsec.set_mmio(BAR0_32 + MMIO_VSEC_HIERARCHY, 1 << 12);
        bus_vsec.set_mmio_write_error(BAR0_32 + MMIO_XVE_OVR, "ovr denied");
        let neg_vsec = make_negotiator(bus_vsec);
        let res_vsec = neg_vsec
            .negotiate(
                GPU_BDF,
                &prof_30hx(),
                Some(ROOT_BDF),
                &NegotiationOptions::default(),
            )
            .unwrap();
        assert_eq!(res_vsec.diagnostic_code, "MMIO_UNAVAILABLE");
        assert_eq!(
            neg_vsec.bus().get_mmio(BAR0_32 + MMIO_VSEC_HIERARCHY),
            Some(1)
        );

        // GPU LNKCTL2 write error recorded + retrain_pulse write error recorded.
        let bus_tls = MockHardwareBus::new();
        setup_gpu(&bus_tls, &prof_30hx(), 0x1680_00A1, 0x0081);
        setup_root(&bus_tls, 0x50);
        bus_tls.set_pci_write_error(GPU_BDF, 0x40 + PCIE_LNKCTL2_OFF, "gpu tls denied");
        bus_tls.set_pci_write_error(ROOT_BDF, 0x50 + PCIE_LNKCTL_OFF, "pulse denied");
        let res_tls = make_negotiator(bus_tls)
            .negotiate(
                GPU_BDF,
                &prof_30hx(),
                Some(ROOT_BDF),
                &NegotiationOptions::default(),
            )
            .unwrap();
        assert_eq!(res_tls.diagnostic_code, "LNKCTL2_WRITE_FAILED");
        assert!(res_tls.diagnostic_report.contains("pulse denied"));

        // 40HX with failing GPU LNKCTL2 write reaches target_tls < target_gen verdict branch,
        // and stage2 handles root_bdf with no PCIe cap + pnp_reset=false + max_supported_gen clamp.
        let bus_fail = MockHardwareBus::new();
        setup_gpu(&bus_fail, &prof_40hx(), 0x1600_00A1, 0x0101);
        bus_fail.set_pci(ROOT_BDF, 0x34, 0);
        bus_fail.set_pci_write_error(GPU_BDF, 0x40 + PCIE_LNKCTL2_OFF, "locked");
        bus_fail.set_pnp_reset_result(false);
        let mut prof_clamped = prof_40hx();
        prof_clamped.max_supported_gen = 2;
        let res_fail = make_negotiator(bus_fail)
            .negotiate(
                GPU_BDF,
                &prof_clamped,
                Some(ROOT_BDF),
                &NegotiationOptions {
                    target_gen: 3,
                    allow_stage2: true,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(res_fail.target_gen, 2);
        assert!(res_fail.stage2_triggered);
        assert!(!res_fail.success);
        assert!(res_fail.verdict.contains("chưa đạt"));

        // 40HX idle Gen1 with MRRS already 512B vs changed triggers display restart only when changed.
        let bus_idle = MockHardwareBus::new();
        setup_gpu(&bus_idle, &prof_40hx(), 0x1600_00A1, 0x0101);
        setup_root(&bus_idle, 0x50);
        let neg_idle = make_negotiator(bus_idle);
        let res_idle = neg_idle
            .negotiate(
                GPU_BDF,
                &prof_40hx(),
                Some(ROOT_BDF),
                &NegotiationOptions::default(),
            )
            .unwrap();
        assert!(res_idle.success);
        assert_eq!(neg_idle.bus().nv_restart_calls(), 1);

        // read_mmio_snapshot overflow and read_mmio error.
        let snap_ovf = neg_idle.read_mmio_snapshot(u64::MAX, &[("X", 8)]);
        assert!(snap_ovf[0].error.is_some());

        // DEVCTL readback mismatch returns Err(CmpError::Pcie).
        struct ReadOnlyDevctl(MockHardwareBus);
        impl HardwareBus for ReadOnlyDevctl {
            fn read_pci_config(&self, bdf: u32, reg: u32) -> CmpResult<u32> {
                self.0.read_pci_config(bdf, reg)
            }
            fn write_pci_config(&self, bdf: u32, reg: u32, data: &[u8]) -> CmpResult<()> {
                if reg == 0x40 + PCIE_DEVCTL_OFF {
                    return Ok(());
                }
                self.0.write_pci_config(bdf, reg, data)
            }
            fn read_mmio(&self, phys_addr: u64) -> CmpResult<u32> {
                self.0.read_mmio(phys_addr)
            }
            fn write_mmio(&self, phys_addr: u64, val: u32) -> CmpResult<()> {
                self.0.write_mmio(phys_addr, val)
            }
            fn pnp_reset_device(&self, gpu_bdf: u32) -> bool {
                self.0.pnp_reset_device(gpu_bdf)
            }
            fn restart_nv_display(&self) -> CmpResult<()> {
                self.0.restart_nv_display()
            }
            fn link_speed(&self, bdf: u32) -> u32 {
                self.0.link_speed(bdf)
            }
            fn link_width(&self, bdf: u32) -> u32 {
                self.0.link_width(bdf)
            }
        }
        let m_ro = MockHardwareBus::new();
        setup_gpu(&m_ro, &prof_30hx(), 0x1680_00A1, 0x0081);
        assert!(matches!(
            LinkNegotiator::with_sleep(ReadOnlyDevctl(m_ro), |_| {}).negotiate(
                GPU_BDF,
                &prof_30hx(),
                None,
                &NegotiationOptions::default()
            ),
            Err(CmpError::Pcie(_))
        ));

        // 40HX stage2 with pnp_reset=true and LNKCTL2 write errors during post-reset re-init.
        let bus_s2_err = MockHardwareBus::new();
        setup_gpu(&bus_s2_err, &prof_40hx(), 0x1600_00A1, 0x0101);
        setup_root(&bus_s2_err, 0x50);
        bus_s2_err.set_pnp_reset_result(true);
        bus_s2_err.set_pci_write_error(GPU_BDF, 0x40 + PCIE_LNKCTL2_OFF, "post-reset gpu");
        bus_s2_err.set_pci_write_error(ROOT_BDF, 0x50 + PCIE_LNKCTL2_OFF, "post-reset root");
        let res_s2 = make_negotiator(bus_s2_err)
            .negotiate(
                GPU_BDF,
                &prof_40hx(),
                Some(ROOT_BDF),
                &NegotiationOptions {
                    allow_stage2: true,
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(res_s2.diagnostic_report.contains("post-reset gpu"));
        assert!(res_s2.diagnostic_report.contains("post-reset root"));
    }

    #[test]
    fn tu116_mmio_boot0_and_lnkcap_errors_and_xp3g_pass2_error_branch() {
        // BOOT_0 MMIO read error -> MMIO_UNAVAILABLE.
        let bus_no_boot0 = MockHardwareBus::new();
        setup_gpu(&bus_no_boot0, &prof_30hx(), 0x1680_00A1, 0x0081);
        bus_no_boot0.set_mmio_read_error(BAR0_32, "boot0 err");
        let res_b0 = make_negotiator(bus_no_boot0)
            .negotiate(GPU_BDF, &prof_30hx(), None, &NegotiationOptions::default())
            .unwrap();
        assert_eq!(res_b0.diagnostic_code, "MMIO_UNAVAILABLE");

        // Missing LNKCAP MMIO register on 30HX -> MMIO_UNAVAILABLE.
        let bus_cap_err = MockHardwareBus::new();
        setup_gpu(&bus_cap_err, &prof_30hx(), 0x1680_00A1, 0x0081);
        bus_cap_err.set_mmio_read_error(BAR0_32 + MMIO_XVE_LNKCAP, "cap read err");
        let res_ce = make_negotiator(bus_cap_err)
            .negotiate(GPU_BDF, &prof_30hx(), None, &NegotiationOptions::default())
            .unwrap();
        assert_eq!(res_ce.diagnostic_code, "MMIO_UNAVAILABLE");

        // Pass 2 XP3G when XP3G_CTL0 write fails -> records MMIO_UNAVAILABLE note.
        struct Xp3gWriteFailBus(MockHardwareBus);
        impl HardwareBus for Xp3gWriteFailBus {
            fn read_pci_config(&self, bdf: u32, reg: u32) -> CmpResult<u32> {
                self.0.read_pci_config(bdf, reg)
            }
            fn write_pci_config(&self, bdf: u32, reg: u32, data: &[u8]) -> CmpResult<()> {
                self.0.write_pci_config(bdf, reg, data)
            }
            fn read_mmio(&self, phys_addr: u64) -> CmpResult<u32> {
                self.0.read_mmio(phys_addr)
            }
            fn write_mmio(&self, phys_addr: u64, val: u32) -> CmpResult<()> {
                if phys_addr == BAR0_32 + MMIO_XVE_LNKCAP || phys_addr == BAR0_32 + MMIO_XVE_LNKCAP2
                {
                    return Ok(());
                }
                self.0.write_mmio(phys_addr, val)
            }
            fn pnp_reset_device(&self, gpu_bdf: u32) -> bool {
                self.0.pnp_reset_device(gpu_bdf)
            }
            fn restart_nv_display(&self) -> CmpResult<()> {
                self.0.restart_nv_display()
            }
            fn link_speed(&self, bdf: u32) -> u32 {
                self.0.link_speed(bdf)
            }
            fn link_width(&self, bdf: u32) -> u32 {
                self.0.link_width(bdf)
            }
        }
        let m = MockHardwareBus::new();
        setup_gpu(&m, &prof_30hx(), 0x1680_00A1, 0x0081);
        setup_root(&m, 0x50);
        m.set_mmio(BAR0_32 + MMIO_PRIV_MISC_1, 0xE0B4_2D00);
        m.set_mmio(BAR0_32 + MMIO_CYA_0, 0x0687_31B7);
        m.set_mmio(BAR0_32 + MMIO_LINK_CONFIG_0, 0x8008_5800);
        m.set_mmio(BAR0_32 + MMIO_PL_LINK_RATE, 0x0024_0036);
        m.set_mmio(BAR0_32 + MMIO_XVE_OVR, 0);
        m.set_mmio(BAR0_32 + MMIO_VSEC_HIERARCHY, 0x0000_0001);
        m.set_mmio(BAR0_32 + MMIO_XVE_D0_PLM, 0x0000_00FF);
        m.set_mmio(BAR0_32 + MMIO_XP3G_PLM, 0x0000_00FF);
        m.set_mmio_write_error(BAR0_32 + MMIO_XP3G_CTL0, "xp3g write denied");
        let res_xf = LinkNegotiator::with_sleep(Xp3gWriteFailBus(m), |_| {})
            .negotiate(
                GPU_BDF,
                &prof_30hx(),
                Some(ROOT_BDF),
                &NegotiationOptions {
                    experimental_xp3g: true,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(res_xf.diagnostic_code, "MMIO_UNAVAILABLE");
        assert!(res_xf.diagnostic_report.contains("Dừng Pass 2 XP3G"));

        // Pass 2 XP3G succeeds when link upgrades to Gen2 after XP3G writes (clears diagnostic_code).
        struct Pass2SuccessBus {
            inner: MockHardwareBus,
            xp3g_written: std::sync::atomic::AtomicBool,
        }
        impl HardwareBus for Pass2SuccessBus {
            fn read_pci_config(&self, bdf: u32, reg: u32) -> CmpResult<u32> {
                if bdf == GPU_BDF
                    && reg == 0x40 + PCIE_LNKSTA_OFF
                    && self.xp3g_written.load(std::sync::atomic::Ordering::SeqCst)
                {
                    return Ok(0x0082); // Gen2 x8 after Pass 2
                }
                self.inner.read_pci_config(bdf, reg)
            }
            fn write_pci_config(&self, bdf: u32, reg: u32, data: &[u8]) -> CmpResult<()> {
                self.inner.write_pci_config(bdf, reg, data)
            }
            fn read_mmio(&self, phys_addr: u64) -> CmpResult<u32> {
                self.inner.read_mmio(phys_addr)
            }
            fn write_mmio(&self, phys_addr: u64, val: u32) -> CmpResult<()> {
                if phys_addr == BAR0_32 + MMIO_XP3G_CTL3 {
                    self.xp3g_written
                        .store(true, std::sync::atomic::Ordering::SeqCst);
                }
                if phys_addr == BAR0_32 + MMIO_XVE_LNKCAP || phys_addr == BAR0_32 + MMIO_XVE_LNKCAP2
                {
                    return Ok(());
                }
                self.inner.write_mmio(phys_addr, val)
            }
            fn pnp_reset_device(&self, gpu_bdf: u32) -> bool {
                self.inner.pnp_reset_device(gpu_bdf)
            }
            fn restart_nv_display(&self) -> CmpResult<()> {
                self.inner.restart_nv_display()
            }
            fn link_speed(&self, bdf: u32) -> u32 {
                self.inner.link_speed(bdf)
            }
            fn link_width(&self, bdf: u32) -> u32 {
                self.inner.link_width(bdf)
            }
        }
        let m2 = MockHardwareBus::new();
        setup_gpu(&m2, &prof_30hx(), 0x1680_00A1, 0x0081);
        m2.set_pci(GPU_BDF, 0x40 + PCIE_DEVCTL_OFF, 0x2000); // MRRS already 512B
        setup_root(&m2, 0x50);
        m2.set_mmio(BAR0_32 + MMIO_PRIV_MISC_1, 0xE0B4_2D00);
        m2.set_mmio(BAR0_32 + MMIO_CYA_0, 0x0687_31B7);
        m2.set_mmio(BAR0_32 + MMIO_LINK_CONFIG_0, 0x8008_5800);
        m2.set_mmio(BAR0_32 + MMIO_PL_LINK_RATE, 0x0024_0036);
        m2.set_mmio(BAR0_32 + MMIO_XVE_OVR, 0);
        m2.set_mmio(BAR0_32 + MMIO_VSEC_HIERARCHY, 0x0000_0001);
        m2.set_mmio(BAR0_32 + MMIO_XVE_D0_PLM, 0x0000_00FF);
        m2.set_mmio(BAR0_32 + MMIO_XP3G_PLM, 0x0000_00FF);
        let res_p2 = LinkNegotiator::with_sleep(
            Pass2SuccessBus {
                inner: m2,
                xp3g_written: std::sync::atomic::AtomicBool::new(false),
            },
            |_| {},
        )
        .negotiate(
            GPU_BDF,
            &prof_30hx(),
            Some(ROOT_BDF),
            &NegotiationOptions {
                experimental_xp3g: true,
                skip_display_restart: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(res_p2.success);
        assert!(res_p2.diagnostic_code.is_empty());

        // wait_link_training_clear read error, root_link_disable read error, and DEVCTL write error.
        let bus_wt = MockHardwareBus::new();
        setup_gpu(&bus_wt, &prof_30hx(), 0x1680_00A1, 0x0081);
        setup_root(&bus_wt, 0x50);
        bus_wt.set_pci_read_error(ROOT_BDF, 0x50 + PCIE_LNKCTL_OFF, "lnkctl read fail");
        let res_wt = make_negotiator(bus_wt)
            .negotiate(
                GPU_BDF,
                &prof_30hx(),
                Some(ROOT_BDF),
                &NegotiationOptions::default(),
            )
            .unwrap();
        assert_eq!(res_wt.diagnostic_code, "RETRAIN_FAILED");

        let bus_dw = MockHardwareBus::new();
        setup_gpu(&bus_dw, &prof_30hx(), 0x1680_00A1, 0x0081);
        bus_dw.set_pci_write_error(GPU_BDF, 0x40 + PCIE_DEVCTL_OFF, "devctl write fail");
        assert!(matches!(
            make_negotiator(bus_dw).negotiate(
                GPU_BDF,
                &prof_30hx(),
                None,
                &NegotiationOptions::default()
            ),
            Err(CmpError::Pcie(_))
        ));

        // read_open_xp3g_plm error and masked cases directly.
        let bus_plm = MockHardwareBus::new();
        let neg_plm = make_negotiator(bus_plm);
        assert!(neg_plm.read_open_xp3g_plm(BAR0_32).is_err());
        neg_plm.bus().set_mmio(BAR0_32 + MMIO_XP3G_PLM, 0xBADF_0001);
        assert!(neg_plm.read_open_xp3g_plm(BAR0_32).is_err());
        neg_plm.bus().set_mmio(BAR0_32 + MMIO_XP3G_PLM, 0xFFFF_FFFF);
        assert!(neg_plm.read_open_xp3g_plm(BAR0_32).is_err());

        // root_link_disable returns cleanly on LNKCTL read error.
        let bus_rld = MockHardwareBus::new();
        setup_root(&bus_rld, 0x50);
        bus_rld.set_pci_read_error(ROOT_BDF, 0x50 + PCIE_LNKCTL_OFF, "denied");
        make_negotiator(bus_rld).root_link_disable(ROOT_BDF, GPU_BDF, None, &prof_40hx(), 2);
    }
}
