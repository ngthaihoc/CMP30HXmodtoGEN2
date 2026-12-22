use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CmpError, CmpResult};
use crate::hardware::{firmware_allowed, GpuProfile};
use crate::platform::{CommandRunner, EspMounter};

const CERT_FILE_NAME: &str = "CMP40HX_Key.cer";
const EFI_FILE_NAME: &str = "40HXUNLK.EFI";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SigningResult {
    pub cert_path_c: PathBuf,
    pub cert_path_desktop: PathBuf,
    pub cert_path_esp: Option<PathBuf>,
    pub signed_efi_path: PathBuf,
}

struct EspGuard<'a> {
    mounter: &'a dyn EspMounter,
    mount_point: PathBuf,
}

impl Drop for EspGuard<'_> {
    fn drop(&mut self) {
        self.mounter.unmount(&self.mount_point);
    }
}

/// Escapes a string for safe inclusion inside a single-quoted PowerShell literal.
pub fn escape_ps_single_quoted(s: &str) -> String {
    s.replace('\'', "''")
}

/// Builds the PowerShell script that creates/reuses the personal code-signing cert,
/// exports `.cer`, copies it to Desktop/ESP, and Authenticode-signs `40HXUNLK.EFI`.
pub fn build_signing_script(
    cert_c: &Path,
    cert_desktop: &Path,
    cert_esp: Option<&Path>,
    efi_target: &Path,
) -> String {
    let esp_block = match cert_esp {
        Some(p) => format!(
            "$espPath = '{}'\nCopy-Item -Path $cPath -Destination $espPath -Force -ErrorAction SilentlyContinue\n",
            escape_ps_single_quoted(&p.to_string_lossy())
        ),
        None => String::new(),
    };

    format!(
        "$ErrorActionPreference = 'Stop'\n\
$certSubject = 'CN=CMP40HX Custom UEFI Key'\n\
$cert = Get-ChildItem Cert:\\CurrentUser\\My | Where-Object {{ $_.Subject -like \"*$certSubject*\" }} | Select-Object -First 1\n\
if (-not $cert) {{\n\
    $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject $certSubject -CertStoreLocation \"Cert:\\CurrentUser\\My\" -NotAfter (Get-Date).AddYears(10)\n\
}}\n\
$cPath = '{}'\n\
Export-Certificate -Cert $cert -FilePath $cPath -Type CERT -Force | Out-Null\n\
$deskPath = '{}'\n\
Copy-Item -Path $cPath -Destination $deskPath -Force -ErrorAction SilentlyContinue\n\
{esp_block}\
$efiTarget = '{}'\n\
if (Test-Path $efiTarget) {{\n\
    Set-AuthenticodeSignature -FilePath $efiTarget -Certificate $cert | Out-Null\n\
}}\n",
        escape_ps_single_quoted(&cert_c.to_string_lossy()),
        escape_ps_single_quoted(&cert_desktop.to_string_lossy()),
        escape_ps_single_quoted(&efi_target.to_string_lossy()),
    )
}

/// Generates a personal code-signing certificate, exports `CMP40HX_Key.cer`, and
/// Authenticode-signs `40HXUNLK.EFI`.
///
/// Safety gates:
/// - Strictly rejects `!firmware_allowed(profile)` (never signs EFI for CMP 30HX or unknown GPUs).
/// - Requires explicit `confirmed == true` before touching ESP or invoking PowerShell.
#[allow(clippy::too_many_arguments)]
pub fn prepare_and_sign_efi(
    profile: Option<&GpuProfile>,
    _is_win11: bool,
    confirmed: bool,
    esp: &dyn EspMounter,
    cmd: &dyn CommandRunner,
    c_dir: &Path,
    desktop_dir: &Path,
) -> CmpResult<SigningResult> {
    if !firmware_allowed(profile) {
        return Err(CmpError::SafetyRejected(
            "EFI signing is permitted strictly for CMP 40HX (10DE:1F0B); blocked for 30HX/unknown GPU"
                .to_string(),
        ));
    }
    if !confirmed {
        return Err(CmpError::ConfirmationRequired(
            "explicit confirmation required before generating certificate and signing 40HXUNLK.EFI"
                .to_string(),
        ));
    }

    let esp_guard = esp.mount().map(|mount_point| EspGuard {
        mounter: esp,
        mount_point,
    });

    let local_efi = c_dir.join(EFI_FILE_NAME);
    let (efi_target, cert_path_esp) = match &esp_guard {
        Some(guard) => {
            let esp_efi_dir = guard.mount_point.join("EFI").join("40HX");
            fs::create_dir_all(&esp_efi_dir)?;
            let target = esp_efi_dir.join(EFI_FILE_NAME);
            if !target.is_file() && local_efi.is_file() {
                fs::copy(&local_efi, &target)?;
            }
            (target, Some(guard.mount_point.join(CERT_FILE_NAME)))
        }
        None => (local_efi, None),
    };

    if !efi_target.is_file() {
        return Err(CmpError::Efi(format!(
            "cannot find {EFI_FILE_NAME} to sign at {}",
            efi_target.display()
        )));
    }

    let cert_path_c = c_dir.join(CERT_FILE_NAME);
    let cert_path_desktop = desktop_dir.join(CERT_FILE_NAME);
    let script = build_signing_script(
        &cert_path_c,
        &cert_path_desktop,
        cert_path_esp.as_deref(),
        &efi_target,
    );

    let output = cmd.run(
        "powershell.exe",
        &["-NoProfile", "-NonInteractive", "-Command", &script],
    )?;
    if !output.success() {
        return Err(CmpError::Command {
            program: "powershell.exe".to_string(),
            message: output.combined(),
        });
    }

    if !cert_path_c.is_file() {
        return Err(CmpError::Efi(format!(
            "expected exported certificate not found at {}",
            cert_path_c.display()
        )));
    }

    Ok(SigningResult {
        cert_path_c,
        cert_path_desktop,
        cert_path_esp,
        signed_efi_path: efi_target,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::{
        lookup_gpu_profile, PCI_DEV_CMP_30HX, PCI_DEV_CMP_40HX, PCI_VENDOR_NVIDIA,
    };
    use crate::platform::{CommandOutput, MockCommandRunner, MockEspMounter};

    #[test]
    fn rejects_30hx_unknown_and_unconfirmed_without_side_effects() {
        let p30 = lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_30HX).unwrap();
        let p40 = lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_40HX).unwrap();
        let esp_dir = tempfile::tempdir().unwrap();
        let c_dir = tempfile::tempdir().unwrap();
        let desk_dir = tempfile::tempdir().unwrap();

        let esp = MockEspMounter::new(Some(esp_dir.path().to_path_buf()));
        let cmd = MockCommandRunner::new();

        let err30 = prepare_and_sign_efi(
            Some(&p30),
            true,
            true,
            &esp,
            &cmd,
            c_dir.path(),
            desk_dir.path(),
        )
        .unwrap_err();
        assert!(matches!(err30, CmpError::SafetyRejected(_)));

        let err_none =
            prepare_and_sign_efi(None, true, true, &esp, &cmd, c_dir.path(), desk_dir.path())
                .unwrap_err();
        assert!(matches!(err_none, CmpError::SafetyRejected(_)));

        let err_unconfirmed = prepare_and_sign_efi(
            Some(&p40),
            true,
            false,
            &esp,
            &cmd,
            c_dir.path(),
            desk_dir.path(),
        )
        .unwrap_err();
        assert!(matches!(err_unconfirmed, CmpError::ConfirmationRequired(_)));

        assert_eq!(esp.unmount_count(), 0);
        assert!(cmd.calls().is_empty());
    }

    #[test]
    fn signs_40hx_efi_with_confirmation_and_always_unmounts_esp() {
        let p40 = lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_40HX).unwrap();
        let esp_dir = tempfile::tempdir().unwrap();
        let c_dir = tempfile::tempdir().unwrap();
        let desk_dir = tempfile::tempdir().unwrap();

        let esp_efi = esp_dir.path().join("EFI").join("40HX").join(EFI_FILE_NAME);
        fs::create_dir_all(esp_efi.parent().unwrap()).unwrap();
        fs::write(&esp_efi, b"MZ-MOCK-EFI").unwrap();

        // Simulate PowerShell having exported the certificate.
        let cert_c = c_dir.path().join(CERT_FILE_NAME);
        fs::write(&cert_c, b"CERT-BYTES").unwrap();

        let script = build_signing_script(
            &cert_c,
            &desk_dir.path().join(CERT_FILE_NAME),
            Some(&esp_dir.path().join(CERT_FILE_NAME)),
            &esp_efi,
        );
        let cmd = MockCommandRunner::new();
        cmd.set_response(
            "powershell.exe",
            &["-NoProfile", "-NonInteractive", "-Command", &script],
            CommandOutput {
                status_code: 0,
                stdout: "ok".to_string(),
                stderr: String::new(),
            },
        );
        let esp = MockEspMounter::new(Some(esp_dir.path().to_path_buf()));

        let res = prepare_and_sign_efi(
            Some(&p40),
            true,
            true,
            &esp,
            &cmd,
            c_dir.path(),
            desk_dir.path(),
        )
        .unwrap();

        assert_eq!(res.signed_efi_path, esp_efi);
        assert_eq!(res.cert_path_c, cert_c);
        assert_eq!(res.cert_path_esp, Some(esp_dir.path().join(CERT_FILE_NAME)));
        assert_eq!(esp.unmount_count(), 1);
        assert_eq!(cmd.calls().len(), 1);
        assert_eq!(cmd.calls()[0].0, "powershell.exe");
    }

    #[test]
    fn escape_ps_single_quoted_doubles_apostrophes() {
        assert_eq!(escape_ps_single_quoted("O'Brien's Dir"), "O''Brien''s Dir");
        let script = build_signing_script(
            Path::new(r"C:\O'Brien\CMP40HX_Key.cer"),
            Path::new(r"C:\Desk\CMP40HX_Key.cer"),
            None,
            Path::new(r"S:\EFI\40HX\40HXUNLK.EFI"),
        );
        assert!(script.contains(r"C:\O''Brien\CMP40HX_Key.cer"));
        assert!(script.contains("Set-AuthenticodeSignature"));
    }

    #[test]
    fn fails_if_exported_cert_missing_and_still_unmounts_esp() {
        let p40 = lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_40HX).unwrap();
        let esp_dir = tempfile::tempdir().unwrap();
        let c_dir = tempfile::tempdir().unwrap();
        let desk_dir = tempfile::tempdir().unwrap();

        let esp_efi = esp_dir.path().join("EFI").join("40HX").join(EFI_FILE_NAME);
        fs::create_dir_all(esp_efi.parent().unwrap()).unwrap();
        fs::write(&esp_efi, b"MZ-MOCK-EFI").unwrap();

        let cert_c = c_dir.path().join(CERT_FILE_NAME);
        let script = build_signing_script(
            &cert_c,
            &desk_dir.path().join(CERT_FILE_NAME),
            Some(&esp_dir.path().join(CERT_FILE_NAME)),
            &esp_efi,
        );
        let cmd = MockCommandRunner::new();
        cmd.set_response(
            "powershell.exe",
            &["-NoProfile", "-NonInteractive", "-Command", &script],
            CommandOutput {
                status_code: 0,
                stdout: String::new(),
                stderr: String::new(),
            },
        );
        let esp = MockEspMounter::new(Some(esp_dir.path().to_path_buf()));

        let err = prepare_and_sign_efi(
            Some(&p40),
            true,
            true,
            &esp,
            &cmd,
            c_dir.path(),
            desk_dir.path(),
        )
        .unwrap_err();
        assert!(matches!(err, CmpError::Efi(_)));
        assert_eq!(esp.unmount_count(), 1);
    }
}
