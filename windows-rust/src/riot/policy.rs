use serde::{Deserialize, Serialize};

use crate::hardware::{lookup_gpu_profile, PCI_DEV_CMP_30HX, PCI_DEV_CMP_40HX, PCI_VENDOR_NVIDIA};
use crate::i18n::{tr, tr_args, Lang};
use crate::riot::topology::GpuTopology;
use crate::riot::uefi_sign::SigningResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GpuModel {
    #[serde(rename = "CMP 40HX")]
    Cmp40hx,
    #[serde(rename = "CMP 30HX")]
    Cmp30hx,
    #[serde(rename = "Unknown")]
    Unknown,
}

impl std::fmt::Display for GpuModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GpuModel::Cmp40hx => f.write_str("CMP 40HX"),
            GpuModel::Cmp30hx => f.write_str("CMP 30HX"),
            GpuModel::Unknown => f.write_str("Unknown"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RiotStatus {
    pub model: GpuModel,
    pub is_win11: bool,
    pub secure_boot_on: bool,
    pub has_tensor_core: bool,
    pub can_play_valorant: bool,
    pub can_play_league_of_legends: bool,
    #[serde(rename = "needsEFISigning")]
    pub needs_efi_signing: bool,
    pub recommended_secure_boot: String,
    pub banner_text: String,
    pub completion_title: String,
    pub completion_detail: String,
    pub gpu_desc: String,
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub display_host_desc: String,
    pub os_desc: String,
    pub secure_boot_desc: String,
    pub valorant_desc: String,
    pub lol_desc: String,
    pub recommendation: String,
}

/// Identifies `CMP 40HX`, `CMP 30HX`, or `Unknown` from PCI Device ID and adapter name.
pub fn detect_gpu_model(device_id: u16, name: &str) -> GpuModel {
    if let Some(prof) = lookup_gpu_profile(PCI_VENDOR_NVIDIA, device_id) {
        return match prof.device_id {
            PCI_DEV_CMP_40HX => GpuModel::Cmp40hx,
            PCI_DEV_CMP_30HX => GpuModel::Cmp30hx,
            _ => GpuModel::Unknown,
        };
    }

    let upper = name.to_ascii_uppercase();
    if upper.contains("40HX") || upper.contains("VEN_10DE&DEV_1F0B") {
        GpuModel::Cmp40hx
    } else if upper.contains("30HX") || upper.contains("VEN_10DE&DEV_2189") {
        GpuModel::Cmp30hx
    } else {
        GpuModel::Unknown
    }
}

/// Evaluates Riot Vanguard / Valorant / League of Legends compatibility and recommendations
/// in `lang` (`vi`, `en`, `zh`) without calling live Win32 probes.
pub fn evaluate_riot_status(
    lang: Lang,
    device_id: u16,
    name: &str,
    sb_on: bool,
    is_win11: bool,
    topology: Option<&GpuTopology>,
) -> RiotStatus {
    let model = detect_gpu_model(device_id, name);
    let os_name = if is_win11 { "Windows 11" } else { "Windows 10" };
    let sb_text = tr(
        lang,
        if sb_on {
            "riot.status.sb_on"
        } else {
            "riot.status.sb_off"
        },
    );

    let mut banner = tr_args(
        lang,
        "riot.status.banner_os",
        &[("os", os_name), ("sb", sb_text)],
    );
    let mut display_host_desc = String::new();
    if let Some(topo) = topology {
        if let Some(host) = topo.display_hosts.first() {
            display_host_desc = host.desc.clone();
            banner.push_str(&tr_args(
                lang,
                "riot.status.banner_host",
                &[("desc", &host.desc)],
            ));
        }
        if let Some(render) = topo.render_gpus.first() {
            banner.push_str(&tr_args(
                lang,
                "riot.status.banner_render",
                &[("desc", &render.desc)],
            ));
        }
    }

    let mut status = RiotStatus {
        model,
        is_win11,
        secure_boot_on: sb_on,
        has_tensor_core: false,
        can_play_valorant: false,
        can_play_league_of_legends: true,
        needs_efi_signing: false,
        recommended_secure_boot: String::new(),
        banner_text: String::new(),
        completion_title: String::new(),
        completion_detail: String::new(),
        gpu_desc: String::new(),
        display_host_desc,
        os_desc: os_name.to_string(),
        secure_boot_desc: sb_text.to_string(),
        valorant_desc: String::new(),
        lol_desc: tr(lang, "riot.status.lol_ready").to_string(),
        recommendation: String::new(),
    };

    match model {
        GpuModel::Cmp40hx => {
            status.has_tensor_core = true;
            status.gpu_desc = tr(lang, "riot.status.40hx_gpu_desc").to_string();
            banner.push_str(tr(lang, "riot.status.40hx_detected_banner"));
            if !is_win11 {
                status.can_play_valorant = true;
                status.needs_efi_signing = false;
                status.recommended_secure_boot = "DISABLED".to_string();
                status.valorant_desc = tr(lang, "riot.status.40hx_w10_val").to_string();
                status.recommendation = tr(lang, "riot.status.40hx_w10_rec").to_string();
                status.completion_title = tr(lang, "riot.status.40hx_w10_comp_title").to_string();
                status.completion_detail = tr(lang, "riot.status.40hx_w10_comp_detail").to_string();
                banner.push_str(tr(lang, "riot.status.40hx_w10_banner"));
            } else {
                status.needs_efi_signing = true;
                status.recommended_secure_boot = "CUSTOM_ENROLL_ENABLED".to_string();
                status.completion_title = tr(lang, "riot.status.40hx_w11_comp_title").to_string();
                status.completion_detail = tr(lang, "riot.status.40hx_w11_comp_detail").to_string();
                if sb_on {
                    status.can_play_valorant = true;
                    status.valorant_desc = tr(lang, "riot.status.40hx_w11_sbon_val").to_string();
                    status.recommendation = tr(lang, "riot.status.40hx_w11_sbon_rec").to_string();
                    banner.push_str(tr(lang, "riot.status.40hx_w11_sbon_banner"));
                } else {
                    status.can_play_valorant = false;
                    status.valorant_desc = tr(lang, "riot.status.40hx_w11_sboff_val").to_string();
                    status.recommendation = tr(lang, "riot.status.40hx_w11_sboff_rec").to_string();
                    banner.push_str(tr(lang, "riot.status.40hx_w11_sboff_banner"));
                }
            }
        }
        GpuModel::Cmp30hx => {
            status.has_tensor_core = false;
            status.needs_efi_signing = false;
            status.recommended_secure_boot = "ENABLED".to_string();
            status.can_play_valorant = !is_win11 || sb_on;
            status.gpu_desc = tr(lang, "riot.status.30hx_gpu_desc").to_string();
            if status.can_play_valorant {
                status.valorant_desc = tr(lang, "riot.status.30hx_val_ready").to_string();
                status.recommendation = tr(lang, "riot.status.30hx_rec_ready").to_string();
            } else {
                status.valorant_desc = tr(lang, "riot.status.30hx_val_need_sb").to_string();
                status.recommendation = tr(lang, "riot.status.30hx_rec_need_sb").to_string();
            }
            status.completion_title = tr(lang, "riot.status.30hx_comp_title").to_string();
            status.completion_detail = tr(lang, "riot.status.30hx_comp_detail").to_string();
            banner.push_str(tr(lang, "riot.status.30hx_banner"));
        }
        GpuModel::Unknown => {
            status.has_tensor_core = false;
            status.needs_efi_signing = false;
            status.recommended_secure_boot = "ENABLED".to_string();
            status.can_play_valorant = !is_win11 || sb_on;
            status.gpu_desc = tr_args(lang, "riot.status.unknown_gpu_desc", &[("name", name)]);
            if status.can_play_valorant {
                status.valorant_desc = tr(lang, "riot.status.unknown_val_ready").to_string();
                status.recommendation = tr(lang, "riot.status.unknown_rec_ready").to_string();
            } else {
                status.valorant_desc = tr(lang, "riot.status.unknown_val_need_sb").to_string();
                status.recommendation = tr(lang, "riot.status.unknown_rec_need_sb").to_string();
            }
            status.completion_title = tr(lang, "riot.status.unknown_comp_title").to_string();
            status.completion_detail = tr(lang, "riot.status.unknown_comp_detail").to_string();
            banner.push_str(tr(lang, "riot.status.unknown_banner"));
        }
    }

    banner.push_str(tr(lang, "riot.status.banner_footer"));
    status.banner_text = banner;
    status
}

/// Returns the localized BIOS Secure Boot key-enrollment guide.
pub fn get_bios_reboot_guide(lang: Lang, res: Option<&SigningResult>) -> String {
    let (cert_c, cert_desktop, esp_line) = match res {
        Some(r) => {
            let esp = match &r.cert_path_esp {
                Some(p) => {
                    let s = p.to_string_lossy();
                    tr_args(lang, "riot.guide.bios_esp_line", &[("esp", &s)])
                }
                None => String::new(),
            };
            (
                r.cert_path_c.to_string_lossy().into_owned(),
                r.cert_path_desktop.to_string_lossy().into_owned(),
                esp,
            )
        }
        None => (String::new(), String::new(), String::new()),
    };

    tr_args(
        lang,
        "riot.guide.bios_reboot",
        &[
            ("cert_c", &cert_c),
            ("cert_desktop", &cert_desktop),
            ("esp_line", &esp_line),
        ],
    )
}

/// Returns the localized PCIe Gen 2 & Tensor Core preservation guide.
pub fn get_tensor_guide(lang: Lang, _is_win11: bool, _is_40hx: bool) -> String {
    tr(lang, "riot.guide.tensor").to_string()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::riot::topology::{AdapterInfo, AdapterRole};

    #[test]
    fn detect_gpu_model_matches_device_id_and_name() {
        assert_eq!(detect_gpu_model(0x1F0B, ""), GpuModel::Cmp40hx);
        assert_eq!(detect_gpu_model(0x2189, ""), GpuModel::Cmp30hx);
        assert_eq!(detect_gpu_model(0, "NVIDIA CMP 40HX"), GpuModel::Cmp40hx);
        assert_eq!(
            detect_gpu_model(0, "pci\\ven_10de&dev_2189"),
            GpuModel::Cmp30hx
        );
        assert_eq!(detect_gpu_model(0x2206, "RTX 3080"), GpuModel::Unknown);
    }

    #[test]
    fn evaluate_riot_status_covers_40hx_30hx_and_all_languages() {
        let topo = GpuTopology {
            display_hosts: vec![AdapterInfo {
                class_index: "0000".into(),
                matching_id: "pci\\ven_8086&dev_3e92".into(),
                desc: "Intel UHD 630".into(),
                provider: "Intel".into(),
                role: AdapterRole::DisplayHost,
                is_attached: true,
                did: "8086&3E92".into(),
            }],
            render_gpus: vec![],
            high_perf_did: "10DE&1F0B".into(),
        };

        for lang in Lang::ALL {
            let s40_w10 = evaluate_riot_status(lang, 0x1F0B, "CMP 40HX", false, false, Some(&topo));
            assert_eq!(s40_w10.model, GpuModel::Cmp40hx);
            assert!(s40_w10.has_tensor_core);
            assert!(s40_w10.can_play_valorant);
            assert!(!s40_w10.needs_efi_signing);
            assert_eq!(s40_w10.recommended_secure_boot, "DISABLED");
            assert_eq!(s40_w10.display_host_desc, "Intel UHD 630");
            assert!(!s40_w10.banner_text.contains("riot.status."));

            let s40_w11_off = evaluate_riot_status(lang, 0x1F0B, "CMP 40HX", false, true, None);
            assert!(s40_w11_off.needs_efi_signing);
            assert!(!s40_w11_off.can_play_valorant);
            assert_eq!(s40_w11_off.recommended_secure_boot, "CUSTOM_ENROLL_ENABLED");

            let s30_w11_off = evaluate_riot_status(lang, 0x2189, "CMP 30HX", false, true, None);
            assert_eq!(s30_w11_off.model, GpuModel::Cmp30hx);
            assert!(!s30_w11_off.has_tensor_core);
            assert!(!s30_w11_off.needs_efi_signing);
            assert!(!s30_w11_off.can_play_valorant);
            assert_eq!(s30_w11_off.recommended_secure_boot, "ENABLED");

            let s30_w11_on = evaluate_riot_status(lang, 0x2189, "CMP 30HX", true, true, None);
            assert!(s30_w11_on.can_play_valorant);
        }
    }

    #[test]
    fn guides_substitute_paths_in_all_languages() {
        let signing = SigningResult {
            cert_path_c: PathBuf::from(r"C:\CMP40HX_Key.cer"),
            cert_path_desktop: PathBuf::from(r"C:\Users\demo\Desktop\CMP40HX_Key.cer"),
            cert_path_esp: Some(PathBuf::from(r"S:\CMP40HX_Key.cer")),
            signed_efi_path: PathBuf::from(r"S:\EFI\40HX\40HXUNLK.EFI"),
        };

        for lang in Lang::ALL {
            let bios = get_bios_reboot_guide(lang, Some(&signing));
            assert!(bios.contains("CMP40HX_Key.cer"));
            assert!(bios.contains(r"S:\CMP40HX_Key.cer"));
            assert!(!bios.contains("{cert_c}"));
            assert!(!bios.contains("{esp_line}"));

            let tensor = get_tensor_guide(lang, true, true);
            assert!(tensor.contains("40HXUNLK.EFI"));
            assert!(!tensor.contains("riot.guide."));
        }
    }
}
