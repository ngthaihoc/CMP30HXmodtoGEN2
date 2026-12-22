// Adapted from Cyridd/cmpunlocker v3.0.0 (MIT License).
// Exact wire-protocol framing for Windows NVIDIA RM escapes (nvlddmkm.sys / nvos.h).

use serde::{Deserialize, Serialize};

use crate::error::{CmpError, CmpResult};

pub const NVL_ESC_SIGNATURE: u32 = 0x4E56_4441; // "NVDA"
pub const NVL_ESC_VERSION_12: u32 = 0x0001_0002; // v1.2
pub const NVL_ESC_CLIENT_SIGNATURE: u32 = 0x4E56_2A2A; // "NV**"
pub const NVL_ESC_HEADER_BYTES: usize = 0x30;
pub const NV_ADMIN_HEADER_BYTES: usize = 0x0C;

pub const IOCTL_NV_ADMIN_ENUM_ADAPTERS: u32 = 0x08DE_0004;
pub const IOCTL_NV_ADMIN_ESCAPE: u32 = 0x08DE_0008;

pub const NV_ADMIN_MODE_WDDM: u32 = 1;
pub const NV_ADMIN_MODE_TCC: u32 = 2;

pub const ESC_RM_ALLOC_NVOS21: u32 = 0x0500_0003;
pub const ESC_RM_FREE: u32 = 0x0500_000C;
pub const ESC_RM_CONTROL: u32 = 0x0500_0024;
pub const ESC_RM_ALLOC_INLINE: u32 = 0x0500_002A; // NVOS62_PARAMETERS + inline params
pub const ESC_RM_CONTROL_INLINE: u32 = 0x0500_002B; // NVOS63_PARAMETERS + inline params

pub const RM_ALLOC_INLINE_HEADER_BYTES: usize = 24;
pub const RM_CONTROL_INLINE_HEADER_BYTES: usize = 20;
pub const RM_ALLOC21_BYTES: usize = 32;
pub const RM_CONTROL54_BYTES: usize = 32;
pub const RM_FREE_BYTES: usize = 16;

pub const NV01_ROOT_CLIENT: u32 = 0x0000_0041;
pub const NV01_DEVICE_0: u32 = 0x0000_0080;
pub const NV20_SUBDEVICE_0: u32 = 0x0000_2080;
pub const CMP40_PCI_DEV_ID: u32 = 0x1F0B_10DE;
pub const RM_INVALID_GPU_ID: u32 = 0xFFFF_FFFF;
pub const RM_ATTACH_ALL_IDS: u32 = 0x0000_FFFF;
pub const RM_MAX_GPU_IDS: usize = 32;
pub const RM_BUS_INFO_MAX_LEN: usize = 0x34;
pub const RM_MAX_PCI_BARS: usize = 8;
pub const RM_PCI_BAR_INFO_SIZE: usize = 24;

pub const NV0000_CTRL_GPU_GET_ATTACHED_IDS: u32 = 0x0000_0201;
pub const NV0000_CTRL_GPU_GET_ID_INFO: u32 = 0x0000_0202;
pub const NV0000_CTRL_GPU_ATTACH_IDS: u32 = 0x0000_0215;
pub const NV0000_CTRL_GPU_GET_PCI_INFO: u32 = 0x0000_021B;
pub const NV2080_CTRL_BUS_GET_PCI_INFO: u32 = 0x2080_1801;
pub const NV2080_CTRL_BUS_GET_PCI_BAR_INFO: u32 = 0x2080_1803;
pub const NV2080_CTRL_BUS_SET_PCIE_SPEED: u32 = 0x2080_1805;
pub const NV2080_CTRL_BUS_GET_INFO_V2: u32 = 0x2080_1823;

pub const BUS_INFO_IDX_PCIE_GPU_LINK_CAPS: u32 = 0x0000_0003;
pub const BUS_INFO_IDX_PCIE_GPU_LINK_CTRL_STATUS: u32 = 0x0000_0007;
pub const BUS_INFO_IDX_PCIE_GEN_INFO: u32 = 0x0000_002D;

pub const NV_ERR_BUSY_RETRY: u32 = 0x0000_000C;
pub const NV_ERR_NOT_READY: u32 = 0x0000_0053;
pub const NV_ERR_NOT_SUPPORTED: u32 = 0x0000_0056;
pub const NV_ERR_STATE_IN_USE: u32 = 0x0000_005E;

pub const GEN3_DEFAULT_RETRIES: usize = 15;
pub const GEN3_DEFAULT_RETRY_DELAY_MS: u64 = 1000;

#[inline]
pub fn is_transient_rm_status(st: u32) -> bool {
    matches!(
        st,
        NV_ERR_NOT_SUPPORTED | NV_ERR_NOT_READY | NV_ERR_BUSY_RETRY | NV_ERR_STATE_IN_USE
    )
}

#[inline]
fn put_u32(buf: &mut [u8], off: usize, val: u32) {
    buf[off..off + 4].copy_from_slice(&val.to_le_bytes());
}

#[inline]
fn put_u64(buf: &mut [u8], off: usize, val: u64) {
    buf[off..off + 8].copy_from_slice(&val.to_le_bytes());
}

#[inline]
pub(crate) fn get_u16(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

#[inline]
pub(crate) fn get_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn get_u64(buf: &[u8], off: usize) -> u64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&buf[off..off + 8]);
    u64::from_le_bytes(b)
}

pub fn write_nvl_escape_header(buf: &mut [u8], escape_id: u32) {
    buf[..NVL_ESC_HEADER_BYTES].fill(0);
    let total = buf.len() as u32;
    put_u32(buf, 0x00, NVL_ESC_SIGNATURE);
    put_u32(buf, 0x04, NVL_ESC_VERSION_12);
    put_u32(buf, 0x08, total);
    put_u32(buf, 0x0C, NVL_ESC_CLIENT_SIGNATURE);
    put_u32(buf, 0x10, escape_id);
}

pub fn read_nvl_escape_result(buf: &[u8]) -> i32 {
    if buf.len() < NVL_ESC_HEADER_BYTES {
        return -1;
    }
    get_u32(buf, 0x2C) as i32
}

pub fn build_nv_admin_enum_adapters(mode: u32) -> Vec<u8> {
    let mut buf = vec![0u8; 0x88];
    put_u32(&mut buf, 0x00, mode);
    buf
}

pub fn parse_nv_admin_enum_adapters(buf: &[u8]) -> CmpResult<Vec<u32>> {
    if buf.len() < 0x88 {
        return Err(CmpError::RmEscape(
            "short NvAdminEnumAdapters buffer".into(),
        ));
    }
    let count = get_u32(buf, 0x04).min(32) as usize;
    let (slots, _) = buf[0x08..0x88].as_chunks::<4>();
    Ok(slots
        .iter()
        .take(count)
        .map(|s| u32::from_le_bytes(*s))
        .collect())
}

pub fn wrap_nv_admin_escape(adapter_id: u32, escape: &[u8]) -> Vec<u8> {
    let mut buf = vec![0u8; NV_ADMIN_HEADER_BYTES + escape.len()];
    put_u32(&mut buf, 0x00, adapter_id);
    put_u32(&mut buf, 0x04, 0);
    put_u32(&mut buf, 0x08, escape.len() as u32);
    buf[NV_ADMIN_HEADER_BYTES..].copy_from_slice(escape);
    buf
}

pub fn build_rm_alloc_inline_packet(
    h_root: u32,
    h_parent: u32,
    h_new: u32,
    class: u32,
    params: &[u8],
) -> Vec<u8> {
    let mut buf = vec![0u8; NVL_ESC_HEADER_BYTES + RM_ALLOC_INLINE_HEADER_BYTES + params.len()];
    write_nvl_escape_header(&mut buf, ESC_RM_ALLOC_INLINE);
    let p = &mut buf[NVL_ESC_HEADER_BYTES..];
    put_u32(p, 0x00, h_root);
    put_u32(p, 0x04, h_parent);
    put_u32(p, 0x08, h_new);
    put_u32(p, 0x0C, class);
    put_u32(p, 0x10, params.len() as u32);
    put_u32(p, 0x14, 0);
    p[RM_ALLOC_INLINE_HEADER_BYTES..].copy_from_slice(params);
    buf
}

pub fn parse_rm_alloc_inline_packet(
    buf: &[u8],
    params_out: &mut [u8],
) -> CmpResult<(u32, u32, i32)> {
    let need = NVL_ESC_HEADER_BYTES + RM_ALLOC_INLINE_HEADER_BYTES + params_out.len();
    if buf.len() < need {
        return Err(CmpError::RmEscape(format!(
            "short RM_ALLOC_INLINE reply: {} < {need}",
            buf.len()
        )));
    }
    let esc_result = read_nvl_escape_result(buf);
    let p = &buf[NVL_ESC_HEADER_BYTES..];
    let h_new = get_u32(p, 0x08);
    let status = get_u32(p, 0x14);
    params_out.copy_from_slice(
        &p[RM_ALLOC_INLINE_HEADER_BYTES..RM_ALLOC_INLINE_HEADER_BYTES + params_out.len()],
    );
    Ok((h_new, status, esc_result))
}

pub fn build_rm_control_inline_packet(
    h_client: u32,
    h_object: u32,
    cmd: u32,
    params: &[u8],
) -> Vec<u8> {
    let mut buf = vec![0u8; NVL_ESC_HEADER_BYTES + RM_CONTROL_INLINE_HEADER_BYTES + params.len()];
    write_nvl_escape_header(&mut buf, ESC_RM_CONTROL_INLINE);
    let p = &mut buf[NVL_ESC_HEADER_BYTES..];
    put_u32(p, 0x00, h_client);
    put_u32(p, 0x04, h_object);
    put_u32(p, 0x08, cmd);
    put_u32(p, 0x0C, params.len() as u32);
    put_u32(p, 0x10, 0);
    p[RM_CONTROL_INLINE_HEADER_BYTES..].copy_from_slice(params);
    buf
}

pub fn parse_rm_control_inline_packet(buf: &[u8], params_out: &mut [u8]) -> CmpResult<(u32, i32)> {
    let need = NVL_ESC_HEADER_BYTES + RM_CONTROL_INLINE_HEADER_BYTES + params_out.len();
    if buf.len() < need {
        return Err(CmpError::RmEscape(format!(
            "short RM_CONTROL_INLINE reply: {} < {need}",
            buf.len()
        )));
    }
    let esc_result = read_nvl_escape_result(buf);
    let p = &buf[NVL_ESC_HEADER_BYTES..];
    let status = get_u32(p, 0x10);
    params_out.copy_from_slice(
        &p[RM_CONTROL_INLINE_HEADER_BYTES..RM_CONTROL_INLINE_HEADER_BYTES + params_out.len()],
    );
    Ok((status, esc_result))
}

pub fn build_rm_alloc21_packet(
    h_root: u32,
    h_parent: u32,
    h_new: u32,
    class: u32,
    params_ptr: u64,
) -> Vec<u8> {
    let mut buf = vec![0u8; NVL_ESC_HEADER_BYTES + RM_ALLOC21_BYTES];
    write_nvl_escape_header(&mut buf, ESC_RM_ALLOC_NVOS21);
    let p = &mut buf[NVL_ESC_HEADER_BYTES..];
    put_u32(p, 0x00, h_root);
    put_u32(p, 0x04, h_parent);
    put_u32(p, 0x08, h_new);
    put_u32(p, 0x0C, class);
    put_u64(p, 0x10, params_ptr);
    put_u32(p, 0x18, 0);
    put_u32(p, 0x1C, 0);
    buf
}

pub fn parse_rm_alloc21_packet(buf: &[u8]) -> CmpResult<(u32, u32, i32)> {
    let need = NVL_ESC_HEADER_BYTES + RM_ALLOC21_BYTES;
    if buf.len() < need {
        return Err(CmpError::RmEscape(format!(
            "short RM_ALLOC_NVOS21 reply: {} < {need}",
            buf.len()
        )));
    }
    let esc_result = read_nvl_escape_result(buf);
    let p = &buf[NVL_ESC_HEADER_BYTES..];
    Ok((get_u32(p, 0x08), get_u32(p, 0x18), esc_result))
}

pub fn build_rm_control54_packet(
    h_client: u32,
    h_object: u32,
    cmd: u32,
    params_ptr: u64,
    params_size: u32,
) -> Vec<u8> {
    let mut buf = vec![0u8; NVL_ESC_HEADER_BYTES + RM_CONTROL54_BYTES];
    write_nvl_escape_header(&mut buf, ESC_RM_CONTROL);
    let p = &mut buf[NVL_ESC_HEADER_BYTES..];
    put_u32(p, 0x00, h_client);
    put_u32(p, 0x04, h_object);
    put_u32(p, 0x08, cmd);
    put_u32(p, 0x0C, 0);
    put_u64(p, 0x10, params_ptr);
    put_u32(p, 0x18, params_size);
    put_u32(p, 0x1C, 0);
    buf
}

pub fn parse_rm_control54_packet(buf: &[u8]) -> CmpResult<(u32, i32)> {
    let need = NVL_ESC_HEADER_BYTES + RM_CONTROL54_BYTES;
    if buf.len() < need {
        return Err(CmpError::RmEscape(format!(
            "short RM_CONTROL reply: {} < {need}",
            buf.len()
        )));
    }
    let esc_result = read_nvl_escape_result(buf);
    let p = &buf[NVL_ESC_HEADER_BYTES..];
    Ok((get_u32(p, 0x1C), esc_result))
}

pub fn build_rm_free_packet(h_root: u32, h_parent: u32, h_object_old: u32) -> Vec<u8> {
    let mut buf = vec![0u8; NVL_ESC_HEADER_BYTES + RM_FREE_BYTES];
    write_nvl_escape_header(&mut buf, ESC_RM_FREE);
    let p = &mut buf[NVL_ESC_HEADER_BYTES..];
    put_u32(p, 0x00, h_root);
    put_u32(p, 0x04, h_parent);
    put_u32(p, 0x08, h_object_old);
    put_u32(p, 0x0C, 0);
    buf
}

pub fn build_attach_all_ids_params() -> Vec<u8> {
    let mut buf = vec![0u8; 132];
    put_u32(&mut buf, 0, RM_ATTACH_ALL_IDS);
    put_u32(&mut buf, 4, RM_INVALID_GPU_ID);
    buf
}

pub fn parse_attached_ids_params(buf: &[u8]) -> Vec<u32> {
    let (slots, _) = buf.as_chunks::<4>();
    let mut ids = Vec::new();
    for slot in slots.iter().take(RM_MAX_GPU_IDS) {
        let id = u32::from_le_bytes(*slot);
        if id == RM_INVALID_GPU_ID || id == 0 {
            break;
        }
        ids.push(id);
    }
    ids
}

pub fn build_get_id_info_params(gpu_id: u32) -> Vec<u8> {
    let mut buf = vec![0u8; 40];
    put_u32(&mut buf, 0, gpu_id);
    buf
}

pub fn parse_get_id_info_params(buf: &[u8]) -> CmpResult<(u32, u32)> {
    if buf.len() < 40 {
        return Err(CmpError::RmEscape("short GET_ID_INFO buffer".into()));
    }
    Ok((get_u32(buf, 8), get_u32(buf, 12)))
}

pub fn build_get_pci_info_params(gpu_id: u32) -> Vec<u8> {
    let mut buf = vec![0u8; 12];
    put_u32(&mut buf, 0, gpu_id);
    buf
}

pub fn parse_get_pci_info_params(buf: &[u8]) -> CmpResult<(u32, u16, u16)> {
    if buf.len() < 12 {
        return Err(CmpError::RmEscape("short GET_PCI_INFO buffer".into()));
    }
    Ok((get_u32(buf, 4), get_u16(buf, 8), get_u16(buf, 10)))
}

pub fn build_nv0080_alloc_params(device_id: u32, h_client_share: u32) -> Vec<u8> {
    let mut buf = vec![0u8; 56];
    put_u32(&mut buf, 0, device_id);
    put_u32(&mut buf, 4, h_client_share);
    buf
}

pub fn build_nv2080_alloc_params(subdevice_id: u32) -> Vec<u8> {
    let mut buf = vec![0u8; 4];
    put_u32(&mut buf, 0, subdevice_id);
    buf
}

pub fn build_set_pcie_speed_params(speed: u32) -> Vec<u8> {
    let mut buf = vec![0u8; 4];
    put_u32(&mut buf, 0, speed);
    buf
}

/// PCIe capabilities and live negotiated link speed/width reported by NVIDIA RM.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RmLinkInfo {
    pub max_speed: u32,
    pub max_width: u32,
    pub cur_speed: u32,
    pub cur_width: u32,
    pub cap_gen: u32,
    pub curr_gen: u32,
    pub gpu_gen: u32,
}

pub fn build_bus_get_info_v2_params() -> Vec<u8> {
    let mut buf = vec![0u8; 4 + RM_BUS_INFO_MAX_LEN * 8];
    put_u32(&mut buf, 0, 3);
    put_u32(&mut buf, 4, BUS_INFO_IDX_PCIE_GPU_LINK_CAPS);
    put_u32(&mut buf, 12, BUS_INFO_IDX_PCIE_GPU_LINK_CTRL_STATUS);
    put_u32(&mut buf, 20, BUS_INFO_IDX_PCIE_GEN_INFO);
    buf
}

pub fn parse_bus_get_info_v2_params(buf: &[u8]) -> CmpResult<RmLinkInfo> {
    if buf.len() < 4 + 3 * 8 {
        return Err(CmpError::RmEscape("short BUS_GET_INFO_V2 buffer".into()));
    }
    let caps = get_u32(buf, 8);
    let sta = get_u32(buf, 16);
    let gen = get_u32(buf, 24);
    Ok(RmLinkInfo {
        max_speed: caps & 0xF,
        max_width: (caps >> 4) & 0x3F,
        cur_speed: (sta >> 16) & 0xF,
        cur_width: (sta >> 20) & 0x3F,
        cap_gen: ((gen >> 12) & 0xF) + 1,
        curr_gen: ((gen >> 16) & 0xF) + 1,
        gpu_gen: ((gen >> 20) & 0xF) + 1,
    })
}

/// `NV2080_CTRL_BUS_GET_PCI_BAR_INFO_PARAMS`:
/// `+0x00 pciBarCount (u32), +0x04 pad (u32), +0x08 pciBarInfo[8] (24 bytes each)`.
pub fn build_bus_get_pci_bar_info_params() -> Vec<u8> {
    vec![0u8; 8 + RM_MAX_PCI_BARS * RM_PCI_BAR_INFO_SIZE]
}

/// Extracts BAR1 size in MiB from `BUS_GET_PCI_BAR_INFO`.
pub fn parse_bus_get_pci_bar_info_bar1_mib(buf: &[u8]) -> Option<u32> {
    if buf.len() < 8 + 2 * RM_PCI_BAR_INFO_SIZE {
        return None;
    }
    if get_u32(buf, 0) < 2 {
        return None;
    }
    let off = 8 + RM_PCI_BAR_INFO_SIZE;
    let bar_size_mib = get_u32(buf, off + 4);
    let bar_size_bytes = get_u64(buf, off + 8);
    if bar_size_bytes >= (1 << 20) {
        return Some((bar_size_bytes >> 20) as u32);
    }
    (bar_size_mib > 0).then_some(bar_size_mib)
}

#[inline]
pub fn gen3_reached(speed: u32) -> bool {
    (3..=6).contains(&speed)
}

#[inline]
pub fn gen2_reached(speed: u32) -> bool {
    (2..=6).contains(&speed)
}

pub fn pcie_link_status_string(speed: u32, max_speed: u32) -> &'static str {
    if gen3_reached(speed) {
        "gen3_reached"
    } else if gen2_reached(speed) {
        "gen2_reached"
    } else if speed == 1 && gen3_reached(max_speed) {
        "gen1_gen3_capable"
    } else if speed == 1 {
        "gen1"
    } else {
        "unknown"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rm_escape_packet_layouts_match_wire_spec() {
        let mut alloc_pkt = build_rm_alloc_inline_packet(0, 0, 0, NV01_ROOT_CLIENT, &[0; 4]);
        assert_eq!(alloc_pkt.len(), 0x4C);
        assert_eq!(get_u32(&alloc_pkt, 0x00), NVL_ESC_SIGNATURE);
        assert_eq!(get_u32(&alloc_pkt, 0x04), NVL_ESC_VERSION_12);
        assert_eq!(get_u32(&alloc_pkt, 0x0C), NVL_ESC_CLIENT_SIGNATURE);
        put_u32(&mut alloc_pkt, 0x2C, 1);
        put_u32(&mut alloc_pkt, 0x38, 0xC1D0_0001);
        put_u32(&mut alloc_pkt, 0x48, 0xC1D0_0001);

        let mut out = [0u8; 4];
        let (h_new, st, esc) = parse_rm_alloc_inline_packet(&alloc_pkt, &mut out).unwrap();
        assert_eq!((h_new, st, esc), (0xC1D0_0001, 0, 1));
        assert_eq!(u32::from_le_bytes(out), 0xC1D0_0001);

        let speed_params = build_set_pcie_speed_params(3);
        let ctrl_pkt = build_rm_control_inline_packet(
            0xC1D0_0001,
            0x2000_0001,
            NV2080_CTRL_BUS_SET_PCIE_SPEED,
            &speed_params,
        );
        assert_eq!(ctrl_pkt.len(), 0x48);
        assert_eq!(get_u32(&ctrl_pkt, 0x38), NV2080_CTRL_BUS_SET_PCIE_SPEED);

        let free_pkt = build_rm_free_packet(0xC1D0_0001, 0x1000_0001, 0x2000_0001);
        assert_eq!(free_pkt.len(), 0x40);
        assert_eq!(get_u32(&free_pkt, 0x10), ESC_RM_FREE);

        let alloc21 = build_rm_alloc21_packet(1, 2, 3, NV01_DEVICE_0, 0x1234_5678);
        assert_eq!(alloc21.len(), 0x50);
        let ctrl54 = build_rm_control54_packet(1, 2, NV2080_CTRL_BUS_GET_INFO_V2, 0xCAFE, 420);
        assert_eq!(ctrl54.len(), 0x50);
    }

    #[test]
    fn bus_info_bar_info_adapters_and_transient_helpers() {
        let mut buf = build_bus_get_info_v2_params();
        assert_eq!(buf.len(), 420);
        put_u32(&mut buf, 8, (16 << 4) | 3);
        put_u32(&mut buf, 16, (16 << 20) | (3 << 16));
        put_u32(&mut buf, 24, (2 << 20) | (2 << 16) | (2 << 12));
        let info = parse_bus_get_info_v2_params(&buf).unwrap();
        assert_eq!(
            (
                info.max_speed,
                info.max_width,
                info.cur_speed,
                info.cur_width
            ),
            (3, 16, 3, 16)
        );
        assert_eq!((info.cap_gen, info.curr_gen, info.gpu_gen), (3, 3, 3));

        let mut bar_buf = build_bus_get_pci_bar_info_params();
        assert_eq!(bar_buf.len(), 200);
        put_u32(&mut bar_buf, 0, 3);
        put_u32(&mut bar_buf, 36, 8192);
        put_u64(&mut bar_buf, 40, 8192u64 << 20);
        assert_eq!(parse_bus_get_pci_bar_info_bar1_mib(&bar_buf), Some(8192));

        let mut enum_buf = build_nv_admin_enum_adapters(NV_ADMIN_MODE_WDDM);
        put_u32(&mut enum_buf, 0x04, 2);
        put_u32(&mut enum_buf, 0x08, 0x101);
        put_u32(&mut enum_buf, 0x0C, 0x202);
        assert_eq!(
            parse_nv_admin_enum_adapters(&enum_buf).unwrap(),
            vec![0x101, 0x202]
        );

        let wrapped = wrap_nv_admin_escape(0x101, &[1, 2, 3, 4]);
        assert_eq!(wrapped.len(), 16);
        assert_eq!(get_u32(&wrapped, 0), 0x101);
        assert_eq!(get_u32(&wrapped, 8), 4);

        assert!(is_transient_rm_status(0x0C));
        assert!(is_transient_rm_status(0x53));
        assert!(is_transient_rm_status(0x56));
        assert!(is_transient_rm_status(0x5E));
        assert!(!is_transient_rm_status(0x00));
        assert!(!is_transient_rm_status(0x01));

        assert_eq!(pcie_link_status_string(3, 3), "gen3_reached");
        assert_eq!(pcie_link_status_string(2, 3), "gen2_reached");
        assert_eq!(pcie_link_status_string(1, 3), "gen1_gen3_capable");
        assert_eq!(pcie_link_status_string(1, 1), "gen1");
        assert_eq!(pcie_link_status_string(0, 0), "unknown");
    }
}
