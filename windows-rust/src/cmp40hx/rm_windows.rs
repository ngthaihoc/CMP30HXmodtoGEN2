// Adapted from Cyridd/cmpunlocker v3.0.0 (MIT License).
// NVIDIA RM transport seam, mock transport, Gen3 training logic, and Windows client.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::cmp40hx::rm_wire::{
    build_attach_all_ids_params, build_bus_get_info_v2_params, build_bus_get_pci_bar_info_params,
    build_get_id_info_params, build_get_pci_info_params, build_nv0080_alloc_params,
    build_nv2080_alloc_params, build_rm_alloc21_packet, build_rm_alloc_inline_packet,
    build_rm_control54_packet, build_rm_control_inline_packet, build_rm_free_packet,
    build_set_pcie_speed_params, get_u32, is_transient_rm_status, parse_attached_ids_params,
    parse_bus_get_info_v2_params, parse_bus_get_pci_bar_info_bar1_mib, parse_get_id_info_params,
    parse_get_pci_info_params, parse_rm_alloc21_packet, parse_rm_alloc_inline_packet,
    parse_rm_control54_packet, parse_rm_control_inline_packet, RmLinkInfo, CMP40_PCI_DEV_ID,
    GEN3_DEFAULT_RETRIES, GEN3_DEFAULT_RETRY_DELAY_MS, NV0000_CTRL_GPU_ATTACH_IDS,
    NV0000_CTRL_GPU_GET_ATTACHED_IDS, NV0000_CTRL_GPU_GET_ID_INFO, NV0000_CTRL_GPU_GET_PCI_INFO,
    NV01_DEVICE_0, NV01_ROOT_CLIENT, NV2080_CTRL_BUS_GET_INFO_V2, NV2080_CTRL_BUS_GET_PCI_BAR_INFO,
    NV2080_CTRL_BUS_GET_PCI_INFO, NV2080_CTRL_BUS_SET_PCIE_SPEED, NV20_SUBDEVICE_0,
};
use crate::error::{CmpError, CmpResult};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RmGpuInfo {
    pub gpu_id: u32,
    pub domain: u32,
    pub bus: u16,
    pub slot: u16,
    pub bdf: u32,
    pub transport: String,
    pub link: RmLinkInfo,
    pub rebar_ok: bool,
    pub rebar_size_mb: u32,
    pub rebar_on: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RmTarget {
    Cmp40hx,
    Cmp30hx(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RmTrainConfig {
    pub target: RmTarget,
    pub max_retries: usize,
    pub retry_delay: Duration,
    pub step_delay: Duration,
}

impl Default for RmTrainConfig {
    fn default() -> Self {
        Self {
            target: RmTarget::Cmp40hx,
            max_retries: GEN3_DEFAULT_RETRIES,
            retry_delay: Duration::from_millis(GEN3_DEFAULT_RETRY_DELAY_MS),
            step_delay: Duration::from_millis(200),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RmTrainReport {
    pub found: usize,
    pub trained: usize,
    pub gpus: Vec<RmGpuInfo>,
    pub transport_errors: Vec<String>,
}

pub trait RmTransport: Send + Sync {
    fn name(&self) -> String;
    fn escape(&self, buf: &mut [u8]) -> CmpResult<()>;
}

struct RmSession<'a> {
    tr: &'a dyn RmTransport,
    use_ptr_esc: bool,
    h_client: u32,
}

impl<'a> RmSession<'a> {
    fn open(tr: &'a dyn RmTransport, allow_ptr_fallback: bool) -> CmpResult<Self> {
        let mut s = Self {
            tr,
            use_ptr_esc: false,
            h_client: 0,
        };
        let mut root_params = [0u8; 4];
        let mut res = s.alloc(0, 0, 0, NV01_ROOT_CLIENT, &mut root_params);
        if res.is_err() && allow_ptr_fallback {
            s.use_ptr_esc = true;
            root_params.fill(0);
            res = s.alloc(0, 0, 0, NV01_ROOT_CLIENT, &mut root_params);
        }
        let (h_client, st) = res?;
        if st != 0 || h_client == 0 {
            return Err(CmpError::RmEscape(format!(
                "NV01_ROOT_CLIENT alloc failed: status=0x{st:x} hClient=0x{h_client:x}"
            )));
        }
        s.h_client = h_client;
        Ok(s)
    }

    fn alloc(
        &self,
        h_root: u32,
        h_parent: u32,
        h_new: u32,
        class: u32,
        params: &mut [u8],
    ) -> CmpResult<(u32, u32)> {
        if !self.use_ptr_esc {
            let mut pkt = build_rm_alloc_inline_packet(h_root, h_parent, h_new, class, params);
            self.tr.escape(&mut pkt)?;
            let (mut out_handle, st, esc_res) = parse_rm_alloc_inline_packet(&pkt, params)?;
            if esc_res < 1 {
                return Err(CmpError::RmEscape(format!(
                    "RM_ALLOC_INLINE rejected (escResult={esc_res})"
                )));
            }
            if out_handle == 0 && class == NV01_ROOT_CLIENT && params.len() >= 4 {
                out_handle = get_u32(params, 0);
            }
            return Ok((out_handle, st));
        }

        let ptr = if params.is_empty() {
            0
        } else {
            params.as_mut_ptr() as usize as u64
        };
        let mut pkt = build_rm_alloc21_packet(h_root, h_parent, h_new, class, ptr);
        self.tr.escape(&mut pkt)?;
        let (mut out_handle, st, esc_res) = parse_rm_alloc21_packet(&pkt)?;
        if esc_res < 1 {
            return Err(CmpError::RmEscape(format!(
                "RM_ALLOC_NVOS21 rejected (escResult={esc_res})"
            )));
        }
        if out_handle == 0 && class == NV01_ROOT_CLIENT && params.len() >= 4 {
            out_handle = get_u32(params, 0);
        }
        Ok((out_handle, st))
    }

    fn control(&self, h_object: u32, cmd: u32, params: &mut [u8]) -> CmpResult<u32> {
        if !self.use_ptr_esc {
            let mut pkt = build_rm_control_inline_packet(self.h_client, h_object, cmd, params);
            self.tr.escape(&mut pkt)?;
            let (st, esc_res) = parse_rm_control_inline_packet(&pkt, params)?;
            if esc_res < 1 {
                return Err(CmpError::RmEscape(format!(
                    "RM_CONTROL_INLINE(0x{cmd:x}) rejected (escResult={esc_res})"
                )));
            }
            return Ok(st);
        }

        let ptr = if params.is_empty() {
            0
        } else {
            params.as_mut_ptr() as usize as u64
        };
        let mut pkt =
            build_rm_control54_packet(self.h_client, h_object, cmd, ptr, params.len() as u32);
        self.tr.escape(&mut pkt)?;
        let (st, esc_res) = parse_rm_control54_packet(&pkt)?;
        if esc_res < 1 {
            return Err(CmpError::RmEscape(format!(
                "RM_CONTROL(0x{cmd:x}) rejected (escResult={esc_res})"
            )));
        }
        Ok(st)
    }

    fn free(&self, h_parent: u32, h_obj: u32) {
        if self.h_client == 0 || h_obj == 0 {
            return;
        }
        let mut pkt = build_rm_free_packet(self.h_client, h_parent, h_obj);
        let _ = self.tr.escape(&mut pkt);
    }
}

impl Drop for RmSession<'_> {
    fn drop(&mut self) {
        self.free(self.h_client, self.h_client);
    }
}

fn visit_session_cmp_gpus<F>(
    s: &RmSession<'_>,
    target: RmTarget,
    seen: &mut BTreeSet<u32>,
    gpus: &mut Vec<RmGpuInfo>,
    transport_errors: &mut Vec<String>,
    first_err: &mut Option<CmpError>,
    cb: &mut F,
) where
    F: FnMut(&RmSession<'_>, u32, &mut RmGpuInfo) -> CmpResult<()>,
{
    let mut attached_buf = vec![0u8; 128];
    let st = match s.control(
        s.h_client,
        NV0000_CTRL_GPU_GET_ATTACHED_IDS,
        &mut attached_buf,
    ) {
        Ok(st) => st,
        Err(err) => {
            transport_errors.push(format!("{}: {err}", s.tr.name()));
            return;
        }
    };
    let mut ids = parse_attached_ids_params(&attached_buf);
    if st != 0 || ids.is_empty() {
        let mut attach_buf = build_attach_all_ids_params();
        let _ = s.control(s.h_client, NV0000_CTRL_GPU_ATTACH_IDS, &mut attach_buf);
        attached_buf.fill(0);
        match s.control(
            s.h_client,
            NV0000_CTRL_GPU_GET_ATTACHED_IDS,
            &mut attached_buf,
        ) {
            Ok(0) => ids = parse_attached_ids_params(&attached_buf),
            _ => return,
        }
    }

    for (idx, gpu_id) in ids.into_iter().enumerate() {
        if seen.contains(&gpu_id) {
            continue;
        }
        let mut pci_buf = build_get_pci_info_params(gpu_id);
        let (domain, bus, slot) =
            match s.control(s.h_client, NV0000_CTRL_GPU_GET_PCI_INFO, &mut pci_buf) {
                Ok(0) => parse_get_pci_info_params(&pci_buf).unwrap_or((0, 0, 0)),
                _ => (0, 0, 0),
            };
        let mut id_info_buf = build_get_id_info_params(gpu_id);
        let Ok(0) = s.control(s.h_client, NV0000_CTRL_GPU_GET_ID_INFO, &mut id_info_buf) else {
            continue;
        };
        let Ok((dev_inst, sub_inst)) = parse_get_id_info_params(&id_info_buf) else {
            continue;
        };
        let h_dev = 0x1000_0001u32 + idx as u32;
        let h_sub = 0x2000_0001u32 + idx as u32;
        let mut dev_params = build_nv0080_alloc_params(dev_inst, s.h_client);
        if !matches!(
            s.alloc(
                s.h_client,
                s.h_client,
                h_dev,
                NV01_DEVICE_0,
                &mut dev_params
            ),
            Ok((_, 0))
        ) {
            continue;
        }
        let mut sub_params = build_nv2080_alloc_params(sub_inst);
        if !matches!(
            s.alloc(s.h_client, h_dev, h_sub, NV20_SUBDEVICE_0, &mut sub_params),
            Ok((_, 0))
        ) {
            s.free(s.h_client, h_dev);
            continue;
        }

        let mut dev_pci_buf = [0u8; 16];
        let pci_ok = matches!(
            s.control(h_sub, NV2080_CTRL_BUS_GET_PCI_INFO, &mut dev_pci_buf),
            Ok(0)
        );
        let bdf = ((bus as u32) << 8) | ((slot as u32) << 3);
        let device = get_u32(&dev_pci_buf, 0);
        let selected = match target {
            RmTarget::Cmp40hx => device == CMP40_PCI_DEV_ID,
            RmTarget::Cmp30hx(expected) => {
                device == 0x2189_10DE
                    && domain == 0
                    && bus <= 255
                    && slot <= 31
                    && expected != 0
                    && bdf == expected
            }
        };
        if pci_ok && selected {
            seen.insert(gpu_id);
            let mut info = RmGpuInfo {
                gpu_id,
                domain,
                bus,
                slot,
                bdf,
                transport: s.tr.name(),
                ..RmGpuInfo::default()
            };
            let mut info_buf = build_bus_get_info_v2_params();
            if matches!(
                s.control(h_sub, NV2080_CTRL_BUS_GET_INFO_V2, &mut info_buf),
                Ok(0)
            ) {
                if let Ok(parsed) = parse_bus_get_info_v2_params(&info_buf) {
                    info.link = parsed;
                }
            }
            let mut bar_buf = build_bus_get_pci_bar_info_params();
            if matches!(
                s.control(h_sub, NV2080_CTRL_BUS_GET_PCI_BAR_INFO, &mut bar_buf),
                Ok(0)
            ) {
                if let Some(bar1) = parse_bus_get_pci_bar_info_bar1_mib(&bar_buf) {
                    info.rebar_ok = true;
                    info.rebar_size_mb = bar1;
                    info.rebar_on = bar1 >= 8192;
                }
            }
            if let Err(err) = cb(s, h_sub, &mut info) {
                if first_err.is_none() {
                    *first_err = Some(err);
                }
            }
            gpus.push(info);
        }

        s.free(h_dev, h_sub);
        s.free(s.h_client, h_dev);
    }
}

fn train_single_gpu(
    s: &RmSession<'_>,
    h_sub: u32,
    info: &mut RmGpuInfo,
    cfg: &RmTrainConfig,
    log: &mut impl FnMut(&str),
) -> CmpResult<bool> {
    let bdf_str = format!("{:04x}:{:02x}:{:02x}.0", info.domain, info.bus, info.slot);
    log(&format!(
        "[Gen3] {bdf_str} (gpu_id=0x{:x} via {}): before cur=Gen{} x{} max=Gen{} x{} (cap=Gen{} cur=Gen{} gpu=Gen{})",
        info.gpu_id,
        info.transport,
        info.link.cur_speed,
        info.link.cur_width,
        info.link.max_speed,
        info.link.max_width,
        info.link.cap_gen,
        info.link.curr_gen,
        info.link.gpu_gen
    ));

    // A failed PCI read can return all ones, not a high-speed link.
    let valid_link = |link: &RmLinkInfo| {
        matches!(link.cur_speed, 1..=6) && matches!(link.cur_width, 1 | 2 | 4 | 8 | 12 | 16)
    };
    if !valid_link(&info.link) {
        return Err(CmpError::RmEscape(format!(
            "GPU {bdf_str} invalid PCIe link readback"
        )));
    }
    if info.link.cur_speed >= 3 {
        log(&format!(
            "[Gen3] {bdf_str} already running at Gen{} x{}.",
            info.link.cur_speed, info.link.cur_width
        ));
        return Ok(true);
    }
    // TU116 can report a Gen2 ceiling before a request. Let RM decide, then verify the link.
    if cfg.target == RmTarget::Cmp40hx && info.link.max_speed < 3 && info.link.cap_gen < 3 {
        return Err(CmpError::RmEscape(format!(
            "GPU does not advertise Gen3 support (max=Gen{}, cap=Gen{}).",
            info.link.max_speed, info.link.cap_gen
        )));
    }

    for (step_idx, target_speed) in [2u32, 3u32].into_iter().enumerate() {
        let mut set_st = 0u32;
        for attempt in 0.. {
            let mut sp = build_set_pcie_speed_params(target_speed);
            set_st = s.control(h_sub, NV2080_CTRL_BUS_SET_PCIE_SPEED, &mut sp)?;
            if set_st == 0 || attempt >= cfg.max_retries || !is_transient_rm_status(set_st) {
                break;
            }
            log(&format!(
                "[Gen3] {bdf_str} SET_PCIE_SPEED({target_speed}) transient status=0x{set_st:x}; retry {}/{}",
                attempt + 1,
                cfg.max_retries
            ));
            if !cfg.retry_delay.is_zero() {
                thread::sleep(cfg.retry_delay);
            }
        }
        log(&format!(
            "[Gen3] {bdf_str} gpu_id=0x{:x} SET_PCIE_SPEED({target_speed}) -> status=0x{set_st:x}",
            info.gpu_id
        ));
        if set_st != 0 {
            return Err(CmpError::RmEscape(format!(
                "GPU {bdf_str} SET_PCIE_SPEED({target_speed}) failed: status=0x{set_st:x}"
            )));
        }
        if step_idx == 0 && !cfg.step_delay.is_zero() {
            thread::sleep(cfg.step_delay);
        }
    }

    let mut after_buf = build_bus_get_info_v2_params();
    let st = s.control(h_sub, NV2080_CTRL_BUS_GET_INFO_V2, &mut after_buf)?;
    if st != 0 {
        return Err(CmpError::RmEscape(format!(
            "GPU {bdf_str} post-switch BUS_GET_INFO_V2 failed (status=0x{st:x})"
        )));
    }
    let after = parse_bus_get_info_v2_params(&after_buf)?;
    info.link = after;
    log(&format!(
        "[Gen3] {bdf_str} after: cur=Gen{} x{} max=Gen{} x{}",
        after.cur_speed, after.cur_width, after.max_speed, after.max_width
    ));
    if !valid_link(&after) {
        return Err(CmpError::RmEscape(format!(
            "GPU {bdf_str} invalid post-switch PCIe link readback"
        )));
    }
    if after.cur_speed < 3 {
        return Err(CmpError::RmEscape(format!(
            "GPU {bdf_str} link stayed at Gen{} x{} after SET_PCIE_SPEED(3)",
            after.cur_speed, after.cur_width
        )));
    }
    Ok(true)
}

/// Read-only query of CMP 40HX GPUs over one or more `RmTransport` implementations.
pub fn query_rm_gpus_with_transports(
    transports: &[&dyn RmTransport],
    allow_ptr_fallback: bool,
) -> (Vec<RmGpuInfo>, Vec<String>) {
    let mut seen = BTreeSet::new();
    let mut gpus = Vec::new();
    let mut transport_errors = Vec::new();
    let mut first_err = None;
    for tr in transports {
        match RmSession::open(*tr, allow_ptr_fallback) {
            Ok(s) => visit_session_cmp_gpus(
                &s,
                RmTarget::Cmp40hx,
                &mut seen,
                &mut gpus,
                &mut transport_errors,
                &mut first_err,
                &mut |_, _, _| Ok(()),
            ),
            Err(err) => transport_errors.push(format!("{}: {err}", tr.name())),
        }
    }
    gpus.sort_by_key(|g| (g.domain, g.bdf));
    (gpus, transport_errors)
}

/// Request Gen3 for the selected CMP and require live link readback.
pub fn train_pcie_gen3_with_transport(
    transport: &dyn RmTransport,
    cfg: &RmTrainConfig,
    mut log: impl FnMut(&str),
) -> CmpResult<RmTrainReport> {
    let mut seen = BTreeSet::new();
    let mut gpus = Vec::new();
    let mut transport_errors = Vec::new();
    let mut first_err = None;
    let mut trained = 0usize;

    let session = RmSession::open(transport, true)?;
    visit_session_cmp_gpus(
        &session,
        cfg.target,
        &mut seen,
        &mut gpus,
        &mut transport_errors,
        &mut first_err,
        &mut |s, h_sub, info| {
            if train_single_gpu(s, h_sub, info, cfg, &mut log)? {
                trained += 1;
            }
            Ok(())
        },
    );
    drop(session);

    gpus.sort_by_key(|g| (g.domain, g.bdf));
    training_report(cfg.target, trained, gpus, transport_errors, first_err)
}

fn training_report(
    target: RmTarget,
    trained: usize,
    gpus: Vec<RmGpuInfo>,
    transport_errors: Vec<String>,
    first_err: Option<CmpError>,
) -> CmpResult<RmTrainReport> {
    if let Some(err) = first_err {
        return Err(err);
    }
    if trained == 0 || (matches!(target, RmTarget::Cmp30hx(_)) && trained != 1) {
        return Err(CmpError::RmEscape(format!(
            "No unique matching CMP for Gen3: {target:?}; {}",
            transport_errors.join("; ")
        )));
    }
    Ok(RmTrainReport {
        found: gpus.len(),
        trained,
        gpus,
        transport_errors,
    })
}

#[derive(Debug, Clone)]
pub struct MockRmGpu {
    pub gpu_id: u32,
    pub pci_dev_id: u32,
    pub domain: u32,
    pub bus: u16,
    pub slot: u16,
    pub cur_speed: u32,
    pub cur_width: u32,
    pub max_speed: u32,
    pub max_width: u32,
    pub cap_gen: u32,
    pub bar1_mib: u32,
    pub post_speed: Option<u32>,
}

/// Scriptable offline `RmTransport` for testing RM framing, filtering, retries, and readback checks.
pub struct MockRmTransport {
    name: String,
    inner: Mutex<MockRmInner>,
}

struct MockRmInner {
    gpus: Vec<MockRmGpu>,
    set_speed_statuses: VecDeque<u32>,
    speed_calls: Vec<u32>,
    cur_speeds: Vec<u32>,
    handle_to_gpu_idx: Vec<(u32, usize)>,
}

impl MockRmTransport {
    pub fn new(name: &str, gpus: Vec<MockRmGpu>) -> Self {
        let cur_speeds = gpus.iter().map(|g| g.cur_speed).collect();
        Self {
            name: name.to_string(),
            inner: Mutex::new(MockRmInner {
                gpus,
                set_speed_statuses: VecDeque::new(),
                speed_calls: Vec::new(),
                cur_speeds,
                handle_to_gpu_idx: Vec::new(),
            }),
        }
    }

    pub fn push_set_speed_statuses(&self, statuses: impl IntoIterator<Item = u32>) {
        self.inner
            .lock()
            .unwrap()
            .set_speed_statuses
            .extend(statuses);
    }

    pub fn speed_calls(&self) -> Vec<u32> {
        self.inner.lock().unwrap().speed_calls.clone()
    }
}

impl RmTransport for MockRmTransport {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn escape(&self, buf: &mut [u8]) -> CmpResult<()> {
        use crate::cmp40hx::rm_wire::{
            ESC_RM_ALLOC_INLINE, ESC_RM_CONTROL_INLINE, ESC_RM_FREE, NVL_ESC_HEADER_BYTES,
            RM_ALLOC_INLINE_HEADER_BYTES, RM_CONTROL_INLINE_HEADER_BYTES,
        };
        if buf.len() < NVL_ESC_HEADER_BYTES {
            return Err(CmpError::RmEscape("short mock escape buffer".into()));
        }
        let esc_id = get_u32(buf, 0x10);
        // Set escResult = 1 (success)
        buf[0x2C..0x30].copy_from_slice(&1u32.to_le_bytes());

        let mut inner = self.inner.lock().unwrap();
        let p = &mut buf[NVL_ESC_HEADER_BYTES..];

        match esc_id {
            ESC_RM_ALLOC_INLINE => {
                let h_new = get_u32(p, 0x08);
                let class = get_u32(p, 0x0C);
                let params = &mut p[RM_ALLOC_INLINE_HEADER_BYTES..];
                let out_handle = if class == NV01_ROOT_CLIENT {
                    let root = 0xC1D0_0001u32;
                    if params.len() >= 4 {
                        params[..4].copy_from_slice(&root.to_le_bytes());
                    }
                    root
                } else if class == NV20_SUBDEVICE_0 {
                    let idx = get_u32(params, 0) as usize;
                    inner.handle_to_gpu_idx.push((h_new, idx));
                    h_new
                } else {
                    h_new
                };
                p[0x08..0x0C].copy_from_slice(&out_handle.to_le_bytes());
                p[0x14..0x18].copy_from_slice(&0u32.to_le_bytes());
            }
            ESC_RM_CONTROL_INLINE => {
                let h_obj = get_u32(p, 0x04);
                let cmd = get_u32(p, 0x08);
                let params = &mut p[RM_CONTROL_INLINE_HEADER_BYTES..];
                let mut status = 0u32;
                match cmd {
                    NV0000_CTRL_GPU_GET_ATTACHED_IDS => {
                        params.fill(0xFF);
                        for (slot, g) in params.as_chunks_mut::<4>().0.iter_mut().zip(&inner.gpus) {
                            slot.copy_from_slice(&g.gpu_id.to_le_bytes());
                        }
                    }
                    NV0000_CTRL_GPU_ATTACH_IDS => {}
                    NV0000_CTRL_GPU_GET_PCI_INFO => {
                        let gid = get_u32(params, 0);
                        if let Some(g) = inner.gpus.iter().find(|g| g.gpu_id == gid) {
                            params[4..8].copy_from_slice(&g.domain.to_le_bytes());
                            params[8..10].copy_from_slice(&g.bus.to_le_bytes());
                            params[10..12].copy_from_slice(&g.slot.to_le_bytes());
                        } else {
                            status = 0x57;
                        }
                    }
                    NV0000_CTRL_GPU_GET_ID_INFO => {
                        let gid = get_u32(params, 0);
                        if let Some(idx) = inner.gpus.iter().position(|g| g.gpu_id == gid) {
                            let idx_u32 = idx as u32;
                            params[8..12].copy_from_slice(&idx_u32.to_le_bytes());
                            params[12..16].copy_from_slice(&idx_u32.to_le_bytes());
                        } else {
                            status = 0x57;
                        }
                    }
                    NV2080_CTRL_BUS_GET_PCI_INFO => {
                        if let Some((_, idx)) =
                            inner.handle_to_gpu_idx.iter().find(|(h, _)| *h == h_obj)
                        {
                            let dev_id = inner.gpus[*idx].pci_dev_id;
                            params[0..4].copy_from_slice(&dev_id.to_le_bytes());
                        }
                    }
                    NV2080_CTRL_BUS_GET_INFO_V2 => {
                        if let Some((_, idx)) = inner
                            .handle_to_gpu_idx
                            .iter()
                            .find(|(h, _)| *h == h_obj)
                            .copied()
                        {
                            let g = &inner.gpus[idx];
                            let cur_speed = inner.cur_speeds[idx];
                            let caps = ((g.max_width) << 4) | g.max_speed;
                            let sta = ((g.cur_width) << 20) | (cur_speed << 16);
                            let gen = (g.cap_gen.saturating_sub(1)) << 12
                                | (cur_speed.saturating_sub(1)) << 16
                                | (g.cap_gen.saturating_sub(1)) << 20;
                            params[8..12].copy_from_slice(&caps.to_le_bytes());
                            params[16..20].copy_from_slice(&sta.to_le_bytes());
                            params[24..28].copy_from_slice(&gen.to_le_bytes());
                        }
                    }
                    NV2080_CTRL_BUS_GET_PCI_BAR_INFO => {
                        if let Some((_, idx)) = inner
                            .handle_to_gpu_idx
                            .iter()
                            .find(|(h, _)| *h == h_obj)
                            .copied()
                        {
                            let bar1_mib = inner.gpus[idx].bar1_mib;
                            params[0..4].copy_from_slice(&3u32.to_le_bytes());
                            params[36..40].copy_from_slice(&bar1_mib.to_le_bytes());
                            let bytes = (bar1_mib as u64) << 20;
                            params[40..48].copy_from_slice(&bytes.to_le_bytes());
                        }
                    }
                    NV2080_CTRL_BUS_SET_PCIE_SPEED => {
                        let target = get_u32(params, 0);
                        inner.speed_calls.push(target);
                        status = inner.set_speed_statuses.pop_front().unwrap_or(0);
                        if status == 0 {
                            if let Some((_, idx)) = inner
                                .handle_to_gpu_idx
                                .iter()
                                .find(|(h, _)| *h == h_obj)
                                .copied()
                            {
                                let next = inner.gpus[idx].post_speed.unwrap_or(target);
                                inner.cur_speeds[idx] = next;
                            }
                        }
                    }
                    _ => status = 0x56,
                }
                p[0x10..0x14].copy_from_slice(&status.to_le_bytes());
            }
            ESC_RM_FREE => {}
            _ => {
                return Err(CmpError::RmEscape(format!(
                    "unexpected escape id 0x{esc_id:x}"
                )))
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
mod win_impl {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    use crate::cmp40hx::rm_wire::{
        build_nv_admin_enum_adapters, parse_nv_admin_enum_adapters, wrap_nv_admin_escape,
        IOCTL_NV_ADMIN_ENUM_ADAPTERS, IOCTL_NV_ADMIN_ESCAPE, NV_ADMIN_HEADER_BYTES,
        NV_ADMIN_MODE_TCC, NV_ADMIN_MODE_WDDM,
    };
    use windows::core::{w, PCSTR, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::LibraryLoader::{
        GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };
    use windows::Win32::System::IO::DeviceIoControl;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct D3dkmtLuid {
        low_part: u32,
        high_part: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct D3dkmtAdapterInfo {
        h_adapter: u32,
        adapter_luid: D3dkmtLuid,
        num_of_sources: u32,
        present_move_regions_preferred: i32,
    }

    #[repr(C)]
    struct D3dkmtEnumAdapters2 {
        num_adapters: u32,
        _pad: u32,
        p_adapters: *mut D3dkmtAdapterInfo,
    }

    #[repr(C)]
    struct D3dkmtEscape {
        h_adapter: u32,
        h_device: u32,
        escape_type: u32,
        flags: u32,
        p_private_driver_data: *mut c_void,
        private_driver_data_size: u32,
        h_context: u32,
    }

    #[repr(C)]
    struct D3dkmtCloseAdapter {
        h_adapter: u32,
    }

    type FnEnumAdapters2 = unsafe extern "system" fn(*mut D3dkmtEnumAdapters2) -> i32;
    type FnEscape = unsafe extern "system" fn(*mut D3dkmtEscape) -> i32;
    type FnCloseAdapter = unsafe extern "system" fn(*mut D3dkmtCloseAdapter) -> i32;

    struct OwnedHandle(HANDLE);
    unsafe impl Send for OwnedHandle {}
    unsafe impl Sync for OwnedHandle {}

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_invalid() && !self.0 .0.is_null() {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    struct NvAdminTransport<'a> {
        handle: &'a OwnedHandle,
        adapter_id: u32,
    }

    impl RmTransport for NvAdminTransport<'_> {
        fn name(&self) -> String {
            format!("NvAdminDevice(adapter=0x{:x})", self.adapter_id)
        }

        fn escape(&self, buf: &mut [u8]) -> CmpResult<()> {
            let mut wrapped = wrap_nv_admin_escape(self.adapter_id, buf);
            let mut returned = 0u32;
            let len = wrapped.len() as u32;
            unsafe {
                DeviceIoControl(
                    self.handle.0,
                    IOCTL_NV_ADMIN_ESCAPE,
                    Some(wrapped.as_ptr().cast()),
                    len,
                    Some(wrapped.as_mut_ptr().cast()),
                    len,
                    Some(&mut returned),
                    None,
                )
            }
            .map_err(|err| CmpError::RmEscape(format!("DeviceIoControl(NvAdminEscape): {err}")))?;
            buf.copy_from_slice(&wrapped[NV_ADMIN_HEADER_BYTES..]);
            Ok(())
        }
    }

    struct D3dkmtApi {
        enum_adapters2: FnEnumAdapters2,
        escape: FnEscape,
        close_adapter: FnCloseAdapter,
    }

    impl D3dkmtApi {
        fn load() -> CmpResult<Self> {
            let module = unsafe {
                GetModuleHandleW(w!("gdi32.dll")).or_else(|_| {
                    LoadLibraryExW(w!("gdi32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
                })
            }
            .map_err(|err| CmpError::RmEscape(format!("load gdi32.dll: {err}")))?;

            let resolve = |name: PCSTR| -> CmpResult<unsafe extern "system" fn() -> isize> {
                unsafe { GetProcAddress(module, name) }.ok_or_else(|| {
                    CmpError::RmEscape(format!("missing gdi32 export {:?}", unsafe {
                        name.to_string()
                    }))
                })
            };

            let p_enum = resolve(PCSTR(c"D3DKMTEnumAdapters2".as_ptr().cast()))?;
            let p_esc = resolve(PCSTR(c"D3DKMTEscape".as_ptr().cast()))?;
            let p_close = resolve(PCSTR(c"D3DKMTCloseAdapter".as_ptr().cast()))?;
            unsafe {
                Ok(Self {
                    enum_adapters2: std::mem::transmute::<
                        unsafe extern "system" fn() -> isize,
                        FnEnumAdapters2,
                    >(p_enum),
                    escape: std::mem::transmute::<unsafe extern "system" fn() -> isize, FnEscape>(
                        p_esc,
                    ),
                    close_adapter: std::mem::transmute::<
                        unsafe extern "system" fn() -> isize,
                        FnCloseAdapter,
                    >(p_close),
                })
            }
        }
    }

    struct D3dkmtTransport<'a> {
        api: &'a D3dkmtApi,
        h_adapter: u32,
    }

    impl RmTransport for D3dkmtTransport<'_> {
        fn name(&self) -> String {
            format!("D3DKMTEscape(adapter=0x{:x})", self.h_adapter)
        }

        fn escape(&self, buf: &mut [u8]) -> CmpResult<()> {
            if buf.is_empty() {
                return Err(CmpError::RmEscape("empty escape buffer".into()));
            }
            let mut req = D3dkmtEscape {
                h_adapter: self.h_adapter,
                h_device: 0,
                escape_type: 0,
                flags: 0,
                p_private_driver_data: buf.as_mut_ptr().cast(),
                private_driver_data_size: buf.len() as u32,
                h_context: 0,
            };
            let status = unsafe { (self.api.escape)(&mut req) };
            if status < 0 {
                return Err(CmpError::RmEscape(format!(
                    "D3DKMTEscape failed: NTSTATUS=0x{:08x}",
                    status as u32
                )));
            }
            Ok(())
        }
    }

    fn open_nv_admin_device() -> CmpResult<(OwnedHandle, Vec<u32>)> {
        let wide: Vec<u16> = std::ffi::OsStr::new(r"\\.\NvAdminDevice")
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
        .map_err(|err| CmpError::RmEscape(format!("open NvAdminDevice: {err}")))?;
        if handle.is_invalid() {
            return Err(CmpError::RmEscape(
                "NvAdminDevice returned INVALID_HANDLE".into(),
            ));
        }
        let owned = OwnedHandle(handle);
        let mut seen = BTreeSet::new();
        let mut ids = Vec::new();
        for mode in [NV_ADMIN_MODE_WDDM, NV_ADMIN_MODE_TCC] {
            let mut buf = build_nv_admin_enum_adapters(mode);
            let mut returned = 0u32;
            let len = buf.len() as u32;
            let ok = unsafe {
                DeviceIoControl(
                    owned.0,
                    IOCTL_NV_ADMIN_ENUM_ADAPTERS,
                    Some(buf.as_ptr().cast()),
                    len,
                    Some(buf.as_mut_ptr().cast()),
                    len,
                    Some(&mut returned),
                    None,
                )
            };
            if ok.is_ok() {
                if let Ok(parsed) = parse_nv_admin_enum_adapters(&buf) {
                    for id in parsed {
                        if id != 0 && seen.insert(id) {
                            ids.push(id);
                        }
                    }
                }
            }
        }
        if ids.is_empty() {
            return Err(CmpError::RmEscape(
                "NvAdminDevice reported 0 adapters".into(),
            ));
        }
        Ok((owned, ids))
    }

    fn enum_d3dkmt_adapters(api: &D3dkmtApi) -> CmpResult<Vec<u32>> {
        let mut q = D3dkmtEnumAdapters2 {
            num_adapters: 0,
            _pad: 0,
            p_adapters: std::ptr::null_mut(),
        };
        let st = unsafe { (api.enum_adapters2)(&mut q) };
        if st < 0 {
            return Err(CmpError::RmEscape(format!(
                "D3DKMTEnumAdapters2(count) failed: NTSTATUS=0x{:08x}",
                st as u32
            )));
        }
        if q.num_adapters == 0 {
            return Ok(Vec::new());
        }
        let mut infos = vec![D3dkmtAdapterInfo::default(); q.num_adapters as usize];
        q.p_adapters = infos.as_mut_ptr();
        let st = unsafe { (api.enum_adapters2)(&mut q) };
        if st < 0 {
            return Err(CmpError::RmEscape(format!(
                "D3DKMTEnumAdapters2(list) failed: NTSTATUS=0x{:08x}",
                st as u32
            )));
        }
        Ok(infos
            .into_iter()
            .take(q.num_adapters as usize)
            .filter_map(|i| (i.h_adapter != 0).then_some(i.h_adapter))
            .collect())
    }

    fn visit_live<F>(target: RmTarget, mut f: F) -> (Vec<RmGpuInfo>, Vec<String>, Option<CmpError>)
    where
        F: FnMut(&RmSession<'_>, u32, &mut RmGpuInfo) -> CmpResult<()>,
    {
        let mut seen = BTreeSet::new();
        let mut gpus = Vec::new();
        let mut transport_errors = Vec::new();
        let mut first_err = None;

        match open_nv_admin_device() {
            Ok((handle, ids)) => {
                for id in ids {
                    let tr = NvAdminTransport {
                        handle: &handle,
                        adapter_id: id,
                    };
                    match RmSession::open(&tr, true) {
                        Ok(s) => visit_session_cmp_gpus(
                            &s,
                            target,
                            &mut seen,
                            &mut gpus,
                            &mut transport_errors,
                            &mut first_err,
                            &mut f,
                        ),
                        Err(err) => transport_errors.push(format!("{}: {err}", tr.name())),
                    };
                }
            }
            Err(err) => transport_errors.push(format!("NvAdminDevice: {err}")),
        }

        if gpus.is_empty() {
            match D3dkmtApi::load().and_then(|api| {
                let handles = enum_d3dkmt_adapters(&api)?;
                Ok((api, handles))
            }) {
                Ok((api, handles)) => {
                    for h_adapter in &handles {
                        let tr = D3dkmtTransport {
                            api: &api,
                            h_adapter: *h_adapter,
                        };
                        if let Ok(s) = RmSession::open(&tr, false) {
                            visit_session_cmp_gpus(
                                &s,
                                target,
                                &mut seen,
                                &mut gpus,
                                &mut transport_errors,
                                &mut first_err,
                                &mut f,
                            );
                        };
                    }
                    for h_adapter in handles {
                        let mut close_req = D3dkmtCloseAdapter { h_adapter };
                        unsafe {
                            let _ = (api.close_adapter)(&mut close_req);
                        }
                    }
                }
                Err(err) => transport_errors.push(format!("D3DKMTEnumAdapters2: {err}")),
            }
        }

        gpus.sort_by_key(|g| (g.domain, g.bdf));
        (gpus, transport_errors, first_err)
    }

    pub fn query_rm_gpus() -> (Vec<RmGpuInfo>, Vec<String>) {
        let (gpus, errs, _) = visit_live(RmTarget::Cmp40hx, |_, _, _| Ok(()));
        (gpus, errs)
    }

    pub fn train_pcie_gen3(log: impl FnMut(&str)) -> CmpResult<RmTrainReport> {
        train_target(RmTarget::Cmp40hx, log)
    }

    pub(crate) fn train_target(
        target: RmTarget,
        mut log: impl FnMut(&str),
    ) -> CmpResult<RmTrainReport> {
        let cfg = RmTrainConfig {
            target,
            ..Default::default()
        };
        let mut trained = 0usize;
        let (gpus, transport_errors, first_err) = visit_live(target, |s, h_sub, info| {
            if train_single_gpu(s, h_sub, info, &cfg, &mut log)? {
                trained += 1;
            }
            Ok(())
        });
        training_report(target, trained, gpus, transport_errors, first_err)
    }
}

#[cfg(windows)]
pub(crate) use win_impl::train_target;
#[cfg(windows)]
pub use win_impl::{query_rm_gpus, train_pcie_gen3};

#[cfg(not(windows))]
pub(crate) fn train_target(_target: RmTarget, log: impl FnMut(&str)) -> CmpResult<RmTrainReport> {
    train_pcie_gen3(log)
}

#[cfg(not(windows))]
pub fn query_rm_gpus() -> (Vec<RmGpuInfo>, Vec<String>) {
    (
        Vec::new(),
        vec!["NVIDIA RM escape chỉ hỗ trợ trên Windows".to_string()],
    )
}

#[cfg(not(windows))]
pub fn train_pcie_gen3(_log: impl FnMut(&str)) -> CmpResult<RmTrainReport> {
    Err(CmpError::Unavailable(
        "NVIDIA RM escape chỉ hỗ trợ trên Windows".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmp40hx::rm_wire::{NV_ERR_BUSY_RETRY, NV_ERR_NOT_READY};

    fn fast_cfg() -> RmTrainConfig {
        RmTrainConfig {
            target: RmTarget::Cmp40hx,
            max_retries: 3,
            retry_delay: Duration::ZERO,
            step_delay: Duration::ZERO,
        }
    }

    fn cmp40_gpu(cur_speed: u32, max_speed: u32, post_speed: Option<u32>) -> MockRmGpu {
        MockRmGpu {
            gpu_id: 0x100,
            pci_dev_id: CMP40_PCI_DEV_ID,
            domain: 0,
            bus: 1,
            slot: 0,
            cur_speed,
            cur_width: 16,
            max_speed,
            max_width: 16,
            cap_gen: max_speed,
            bar1_mib: 8192,
            post_speed,
        }
    }

    #[test]
    fn mock_attached_ids_respects_reply_capacity() {
        use crate::cmp40hx::rm_wire::RM_MAX_GPU_IDS;
        let gpus = (1..=33)
            .map(|gpu_id| MockRmGpu {
                gpu_id,
                ..cmp40_gpu(3, 3, None)
            })
            .collect();
        let tr = MockRmTransport::new("mock", gpus);
        let mut ids = [0; RM_MAX_GPU_IDS * 4];
        let mut packet =
            build_rm_control_inline_packet(1, 1, NV0000_CTRL_GPU_GET_ATTACHED_IDS, &ids);
        tr.escape(&mut packet).unwrap();
        parse_rm_control_inline_packet(&packet, &mut ids).unwrap();
        assert_eq!(
            parse_attached_ids_params(&ids),
            (1..=32).collect::<Vec<_>>()
        );
    }

    #[test]
    fn filters_strictly_40hx_and_skips_30hx() {
        let tr = MockRmTransport::new(
            "mock",
            vec![
                MockRmGpu {
                    gpu_id: 0x200,
                    pci_dev_id: 0x2189_10DE, // CMP 30HX MUST be skipped
                    ..cmp40_gpu(1, 3, None)
                },
                cmp40_gpu(2, 3, None),
            ],
        );
        let mut logs = Vec::new();
        let report =
            train_pcie_gen3_with_transport(&tr, &fast_cfg(), |m| logs.push(m.to_string())).unwrap();
        assert_eq!(report.found, 1);
        assert_eq!(report.trained, 1);
        assert_eq!(report.gpus[0].gpu_id, 0x100);
        assert_eq!(report.gpus[0].link.cur_speed, 3);
        assert!(report.gpus[0].rebar_on);
        assert_eq!(tr.speed_calls(), vec![2, 3]);
    }

    #[test]
    fn retries_transient_statuses_and_requires_gen3_readback() {
        let tr = MockRmTransport::new("mock", vec![cmp40_gpu(2, 3, None)]);
        tr.push_set_speed_statuses([NV_ERR_NOT_READY, 0, NV_ERR_BUSY_RETRY, 0]);
        let report = train_pcie_gen3_with_transport(&tr, &fast_cfg(), |_| {}).unwrap();
        assert_eq!(report.trained, 1);
        assert_eq!(tr.speed_calls(), vec![2, 2, 3, 3]);

        // If readback stays at Gen2 even though SET_PCIE_SPEED returned 0 -> MUST fail.
        let stuck = MockRmTransport::new("mock-stuck", vec![cmp40_gpu(2, 3, Some(2))]);
        let err = train_pcie_gen3_with_transport(&stuck, &fast_cfg(), |_| {}).unwrap_err();
        assert!(err.to_string().contains("stayed at Gen2"));
    }

    #[test]
    fn already_gen3_succeeds_without_set_calls() {
        let tr = MockRmTransport::new("mock", vec![cmp40_gpu(3, 3, None)]);
        let report = train_pcie_gen3_with_transport(&tr, &fast_cfg(), |_| {}).unwrap();
        assert_eq!(report.found, 1);
        assert_eq!(report.trained, 1);
        assert!(tr.speed_calls().is_empty());
    }

    #[test]
    fn non_gen3_capable_gpu_returns_error() {
        let tr = MockRmTransport::new("mock", vec![cmp40_gpu(2, 2, None)]);
        let err = train_pcie_gen3_with_transport(&tr, &fast_cfg(), |_| {}).unwrap_err();
        assert!(err.to_string().contains("does not advertise Gen3"));
        assert!(tr.speed_calls().is_empty());
    }
    #[test]
    fn tu116_gen3_targets_exact_bdf_and_requires_live_readback() {
        let card = MockRmGpu {
            gpu_id: 0x200,
            pci_dev_id: 0x2189_10DE,
            bus: 2,
            ..cmp40_gpu(2, 3, None)
        };
        let tr = MockRmTransport::new("mixed", vec![cmp40_gpu(2, 3, None), card.clone()]);
        let cfg = RmTrainConfig {
            target: RmTarget::Cmp30hx(0x200),
            ..fast_cfg()
        };
        let result = train_pcie_gen3_with_transport(&tr, &cfg, |_| {}).unwrap();
        assert_eq!((result.found, result.trained), (1, 1));
        assert_eq!(result.gpus[0].gpu_id, 0x200);
        assert_eq!(result.gpus[0].link.cur_speed, 3);
        assert_eq!(tr.speed_calls(), [2, 3]);
        for other in [
            MockRmGpu {
                bus: 1,
                ..card.clone()
            },
            MockRmGpu {
                domain: 1,
                ..card.clone()
            },
            MockRmGpu {
                pci_dev_id: CMP40_PCI_DEV_ID,
                ..card.clone()
            },
        ] {
            let wrong = MockRmTransport::new("wrong", vec![other]);
            assert!(train_pcie_gen3_with_transport(&wrong, &cfg, |_| {}).is_err());
            assert!(wrong.speed_calls().is_empty());
        }
        let advertised_gen2 = MockRmTransport::new(
            "gen2",
            vec![MockRmGpu {
                max_speed: 2,
                cap_gen: 2,
                post_speed: Some(2),
                ..card.clone()
            }],
        );
        assert!(train_pcie_gen3_with_transport(&advertised_gen2, &cfg, |_| {}).is_err());
        assert_eq!(advertised_gen2.speed_calls(), [2, 3]);
        for invalid in [
            MockRmGpu {
                cur_speed: 15,
                ..card.clone()
            },
            MockRmGpu {
                cur_width: 0,
                ..card.clone()
            },
            MockRmGpu {
                post_speed: Some(15),
                ..card.clone()
            },
        ] {
            let tr = MockRmTransport::new("invalid", vec![invalid]);
            assert!(train_pcie_gen3_with_transport(&tr, &cfg, |_| {}).is_err());
        }
        let stuck = MockRmTransport::new(
            "stuck",
            vec![MockRmGpu {
                post_speed: Some(2),
                ..card
            }],
        );
        assert!(train_pcie_gen3_with_transport(&stuck, &cfg, |_| {}).is_err());
    }
}
