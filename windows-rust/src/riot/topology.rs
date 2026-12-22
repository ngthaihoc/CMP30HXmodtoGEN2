use serde::{Deserialize, Serialize};

use crate::error::{CmpError, CmpResult};
use crate::hardware::{GPU_CLASS_PATH, GPU_VEN_DEV_30HX, GPU_VEN_DEV_40HX};
use crate::platform::{RegHive, RegistryStore};

pub const SHORT_DID_30HX: &str = "10DE&2189";
pub const SHORT_DID_40HX: &str = "10DE&1F0B";

/// Role of a display adapter within Microsoft Hybrid Graphics (MSHybrid / CASO).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdapterRole {
    Unknown,
    NvidiaRender,
    DisplayHost,
}

/// Active desktop display output target (e.g. from `EnumDisplayDevicesW`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveDisplayTarget {
    pub device_id: String,
    pub state_flags: u32,
    pub is_attached: bool,
}

/// Metadata for a single display class adapter under `GPU_CLASS_PATH`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterInfo {
    pub class_index: String,
    pub matching_id: String,
    pub desc: String,
    pub provider: String,
    pub role: AdapterRole,
    pub is_attached: bool,
    pub did: String,
}

/// Separated display-host (iGPU / monitor-attached) and headless render GPU topology.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuTopology {
    pub display_hosts: Vec<AdapterInfo>,
    pub render_gpus: Vec<AdapterInfo>,
    pub high_perf_did: String,
}

/// Classifies an adapter using its MatchingDeviceId, DriverDesc, and ProviderName.
pub fn classify_adapter(match_id: &str, desc: &str, provider: &str) -> AdapterRole {
    let combined = format!("{match_id} {desc} {provider}").to_ascii_uppercase();

    if combined.contains("BASIC DISPLAY") || combined.contains("MICROSOFT") {
        return AdapterRole::Unknown;
    }

    if combined.contains("VEN_10DE")
        || combined.contains("NVIDIA")
        || combined.contains("CMP 40HX")
        || combined.contains("CMP 30HX")
        || combined.contains("GEFORCE")
    {
        return AdapterRole::NvidiaRender;
    }

    if combined.contains("VEN_1002")
        || combined.contains("VEN_8086")
        || combined.contains("RADEON")
        || combined.contains("INTEL")
        || combined.contains("UHD GRAPHICS")
        || combined.contains("HD GRAPHICS")
        || combined.contains("IRIS")
    {
        return AdapterRole::DisplayHost;
    }

    AdapterRole::Unknown
}

/// Extracts short `VVVV&DDDD` vendor/device identifier used by DirectX routing.
pub fn extract_short_did(hardware_id: &str) -> String {
    let upper = hardware_id.to_ascii_uppercase();
    if let (Some(ven_idx), Some(dev_idx)) = (upper.find("VEN_"), upper.find("DEV_")) {
        let ven = upper.get(ven_idx + 4..ven_idx + 8).unwrap_or("");
        let dev = upper.get(dev_idx + 4..dev_idx + 8).unwrap_or("");
        if ven.len() == 4 && dev.len() == 4 {
            return format!("{ven}&{dev}");
        }
    }

    let mut ven = "";
    let mut dev = "";
    for tok in upper.split('&') {
        if let Some(v) = tok.strip_prefix("VEN_") {
            ven = v;
        } else if let Some(d) = tok.strip_prefix("DEV_") {
            dev = d;
        }
    }
    if !ven.is_empty() && !dev.is_empty() {
        format!("{ven}&{dev}")
    } else {
        String::new()
    }
}

pub fn is_cmp_short_did(did: &str) -> bool {
    did.eq_ignore_ascii_case(SHORT_DID_30HX) || did.eq_ignore_ascii_case(SHORT_DID_40HX)
}

pub fn is_cmp_hardware_id(device_key: &str) -> bool {
    let upper = device_key.to_ascii_uppercase();
    upper.contains(GPU_VEN_DEV_30HX) || upper.contains(GPU_VEN_DEV_40HX)
}

/// Pure registry scan classifying DisplayHost vs NvidiaRender GPUs without live Win32 calls.
pub fn scan_gpu_topology(reg: &dyn RegistryStore) -> CmpResult<GpuTopology> {
    scan_gpu_topology_with_targets(reg, &[])
}

/// Scans `GPU_CLASS_PATH` and uses attached display `targets` to mark host adapters.
pub fn scan_gpu_topology_with_targets(
    reg: &dyn RegistryStore,
    targets: &[ActiveDisplayTarget],
) -> CmpResult<GpuTopology> {
    let mut topo = GpuTopology::default();
    let subkeys = reg
        .enum_subkeys(RegHive::LocalMachine, GPU_CLASS_PATH)
        .map_err(|e| CmpError::Registry(format!("failed to enumerate GPU class keys: {e}")))?;

    for sub in subkeys {
        if sub.len() != 4 || !sub.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let sub_path = format!(r"{GPU_CLASS_PATH}\{sub}");
        let match_id = reg
            .get_string(RegHive::LocalMachine, &sub_path, "MatchingDeviceId")
            .ok()
            .flatten()
            .unwrap_or_default();
        let desc = reg
            .get_string(RegHive::LocalMachine, &sub_path, "DriverDesc")
            .ok()
            .flatten()
            .unwrap_or_default();
        let provider = reg
            .get_string(RegHive::LocalMachine, &sub_path, "ProviderName")
            .ok()
            .flatten()
            .unwrap_or_default();

        let role = classify_adapter(&match_id, &desc, &provider);
        if role == AdapterRole::Unknown {
            continue;
        }

        let short_did = extract_short_did(&match_id);
        let upper_match = match_id.to_ascii_uppercase();
        let is_attached = targets.iter().any(|tgt| {
            if !tgt.is_attached || tgt.device_id.is_empty() {
                return false;
            }
            let upper_tgt = tgt.device_id.to_ascii_uppercase();
            if !short_did.is_empty() && extract_short_did(&upper_tgt) == short_did {
                return true;
            }
            !upper_match.is_empty()
                && (upper_tgt.contains(&upper_match) || upper_match.contains(&upper_tgt))
        });

        let mut adapter = AdapterInfo {
            class_index: sub,
            matching_id: match_id,
            desc,
            provider,
            role,
            is_attached,
            did: short_did.clone(),
        };

        if is_attached || role == AdapterRole::DisplayHost {
            adapter.role = AdapterRole::DisplayHost;
            topo.display_hosts.push(adapter);
        } else if role == AdapterRole::NvidiaRender {
            topo.render_gpus.push(adapter);
            if topo.high_perf_did.is_empty() && is_cmp_short_did(&short_did) {
                topo.high_perf_did = short_did;
            }
        }
    }

    Ok(topo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::MemoryRegistryStore;

    #[test]
    fn classify_adapter_distinguishes_roles_and_rejects_basic_display() {
        assert_eq!(
            classify_adapter(r"pci\ven_10de&dev_1f0b", "NVIDIA CMP 40HX", "NVIDIA"),
            AdapterRole::NvidiaRender
        );
        assert_eq!(
            classify_adapter(r"pci\ven_10de&dev_2189", "NVIDIA CMP 30HX", "NVIDIA"),
            AdapterRole::NvidiaRender
        );
        assert_eq!(
            classify_adapter(
                r"pci\ven_8086&dev_3e92",
                "Intel(R) UHD Graphics 630",
                "Intel Corporation"
            ),
            AdapterRole::DisplayHost
        );
        assert_eq!(
            classify_adapter(r"pci\ven_1002&dev_15d8", "AMD Radeon(TM) Vega 8", "AMD"),
            AdapterRole::DisplayHost
        );
        assert_eq!(
            classify_adapter(
                r"pci\ven_10de&dev_1f0b",
                "Microsoft Basic Display Adapter",
                "Microsoft"
            ),
            AdapterRole::Unknown
        );
        assert_eq!(
            classify_adapter(r"pci\ven_1234&dev_1111", "Unknown GPU", "Other"),
            AdapterRole::Unknown
        );
    }

    #[test]
    fn extract_short_did_handles_standard_and_fallback_formats() {
        assert_eq!(
            extract_short_did(r"PCI\VEN_10DE&DEV_1F0B&SUBSYS_000010DE&REV_A1"),
            "10DE&1F0B"
        );
        assert_eq!(extract_short_did("ven_10de&dev_2189"), "10DE&2189");
        assert_eq!(extract_short_did("NO_IDS_HERE"), "");
    }

    #[test]
    fn scan_gpu_topology_separates_host_and_render_and_respects_targets() {
        let reg = MemoryRegistryStore::new();
        let k0 = format!(r"{GPU_CLASS_PATH}\0000");
        let k1 = format!(r"{GPU_CLASS_PATH}\0001");
        let k2 = format!(r"{GPU_CLASS_PATH}\0002");
        let k_props = format!(r"{GPU_CLASS_PATH}\Properties");
        reg.insert_key(RegHive::LocalMachine, &k_props);

        reg.set_string(
            RegHive::LocalMachine,
            &k0,
            "MatchingDeviceId",
            r"pci\ven_8086&dev_3e92",
        )
        .unwrap();
        reg.set_string(
            RegHive::LocalMachine,
            &k0,
            "DriverDesc",
            "Intel UHD Graphics 630",
        )
        .unwrap();
        reg.set_string(RegHive::LocalMachine, &k0, "ProviderName", "Intel")
            .unwrap();

        reg.set_string(
            RegHive::LocalMachine,
            &k1,
            "MatchingDeviceId",
            r"pci\ven_10de&dev_1f0b",
        )
        .unwrap();
        reg.set_string(RegHive::LocalMachine, &k1, "DriverDesc", "NVIDIA CMP 40HX")
            .unwrap();
        reg.set_string(RegHive::LocalMachine, &k1, "ProviderName", "NVIDIA")
            .unwrap();

        reg.set_string(
            RegHive::LocalMachine,
            &k2,
            "MatchingDeviceId",
            r"pci\ven_10de&dev_2206",
        )
        .unwrap();
        reg.set_string(
            RegHive::LocalMachine,
            &k2,
            "DriverDesc",
            "NVIDIA GeForce RTX 3080",
        )
        .unwrap();
        reg.set_string(RegHive::LocalMachine, &k2, "ProviderName", "NVIDIA")
            .unwrap();

        let topo = scan_gpu_topology(&reg).unwrap();
        assert_eq!(topo.display_hosts.len(), 1);
        assert_eq!(topo.display_hosts[0].class_index, "0000");
        assert_eq!(topo.render_gpus.len(), 2);
        assert_eq!(topo.high_perf_did, "10DE&1F0B");

        // When the RTX 3080 has an attached monitor, it becomes a DisplayHost.
        let targets = [ActiveDisplayTarget {
            device_id: r"PCI\VEN_10DE&DEV_2206&SUBSYS_123410DE".to_string(),
            state_flags: 1,
            is_attached: true,
        }];
        let topo_attached = scan_gpu_topology_with_targets(&reg, &targets).unwrap();
        assert_eq!(topo_attached.display_hosts.len(), 2);
        assert_eq!(topo_attached.render_gpus.len(), 1);
        assert_eq!(topo_attached.render_gpus[0].class_index, "0001");
        assert_eq!(topo_attached.high_perf_did, "10DE&1F0B");
    }
}
