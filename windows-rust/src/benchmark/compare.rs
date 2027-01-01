use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CmpError, CmpResult};
use crate::platform::utc_now_rfc3339;

use super::cuda::{round2, BenchResult};
use super::opencl::OpenClBenchResult;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BenchmarkSnapshot {
    pub timestamp: String,
    pub gpu_bdf: String,
    pub gpu_model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pcie_speed_gen: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pcie_width: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cuda: Option<BenchResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opencl: Option<OpenClBenchResult>,
}

impl BenchmarkSnapshot {
    pub fn new(
        gpu_bdf: String,
        gpu_model: String,
        pcie_speed_gen: Option<u8>,
        pcie_width: Option<u8>,
        cuda: Option<BenchResult>,
        opencl: Option<OpenClBenchResult>,
    ) -> Self {
        Self {
            timestamp: utc_now_rfc3339(),
            gpu_bdf,
            gpu_model,
            pcie_speed_gen,
            pcie_width,
            cuda,
            opencl,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MetricDelta {
    pub before: f64,
    pub after: f64,
    pub delta: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent_change: Option<f64>,
}

impl MetricDelta {
    pub fn compute(before: f64, after: f64) -> Self {
        let b = if before.is_finite() { before } else { 0.0 };
        let a = if after.is_finite() { after } else { 0.0 };
        let delta = round2(a - b);
        let percent_change = if b.abs() > 0.0 {
            Some(round2(((a - b) / b) * 100.0))
        } else {
            None
        };
        Self {
            before: round2(b),
            after: round2(a),
            delta,
            percent_change,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BenchmarkDiff {
    pub before_timestamp: String,
    pub after_timestamp: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cuda_h2d_gbps: Option<MetricDelta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cuda_d2h_gbps: Option<MetricDelta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cuda_fp32_gflops: Option<MetricDelta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opencl_h2d_gbps: Option<MetricDelta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opencl_d2h_gbps: Option<MetricDelta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opencl_fp32_gflops: Option<MetricDelta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opencl_fp16_gflops: Option<MetricDelta>,
}

pub fn benchmarks_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("benchmarks")
}

fn sanitize_snapshot_name(name: &str) -> CmpResult<String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains(['/', '\\', '\0'])
        || trimmed.contains("..")
        || trimmed.contains(':')
    {
        return Err(CmpError::Other(format!(
            "invalid benchmark snapshot name: {name}"
        )));
    }
    if trimmed.ends_with(".json") {
        Ok(trimmed.to_string())
    } else {
        Ok(format!("{trimmed}.json"))
    }
}

pub fn save_snapshot(
    data_dir: &Path,
    name: &str,
    snapshot: &BenchmarkSnapshot,
) -> CmpResult<PathBuf> {
    let file_name = sanitize_snapshot_name(name)?;
    let dir = benchmarks_dir(data_dir);
    fs::create_dir_all(&dir)?;
    let path = dir.join(file_name);
    let data = serde_json::to_vec_pretty(snapshot)?;
    fs::write(&path, data)?;
    Ok(path)
}

pub fn load_snapshot(path: &Path) -> CmpResult<BenchmarkSnapshot> {
    let raw = fs::read(path)?;
    Ok(serde_json::from_slice(&raw)?)
}

pub fn list_snapshots(data_dir: &Path) -> CmpResult<Vec<PathBuf>> {
    let dir = benchmarks_dir(data_dir);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

pub fn compare_snapshots(before: &BenchmarkSnapshot, after: &BenchmarkSnapshot) -> BenchmarkDiff {
    let (cuda_h2d_gbps, cuda_d2h_gbps, cuda_fp32_gflops) = match (&before.cuda, &after.cuda) {
        (Some(b), Some(a)) if b.status == "ok" && a.status == "ok" => (
            Some(MetricDelta::compute(
                b.h2d_bandwidth_gbps,
                a.h2d_bandwidth_gbps,
            )),
            Some(MetricDelta::compute(
                b.d2h_bandwidth_gbps,
                a.d2h_bandwidth_gbps,
            )),
            Some(MetricDelta::compute(b.fp32_gflops, a.fp32_gflops)),
        ),
        _ => (None, None, None),
    };

    let (opencl_h2d_gbps, opencl_d2h_gbps, opencl_fp32_gflops, opencl_fp16_gflops) =
        match (&before.opencl, &after.opencl) {
            (Some(b), Some(a)) if b.status == "ok" && a.status == "ok" => {
                let fp16 = if b.fp16_supported && a.fp16_supported {
                    Some(MetricDelta::compute(b.fp16_gflops, a.fp16_gflops))
                } else {
                    None
                };
                (
                    Some(MetricDelta::compute(
                        b.h2d_bandwidth_gbps,
                        a.h2d_bandwidth_gbps,
                    )),
                    Some(MetricDelta::compute(
                        b.d2h_bandwidth_gbps,
                        a.d2h_bandwidth_gbps,
                    )),
                    Some(MetricDelta::compute(b.fp32_gflops, a.fp32_gflops)),
                    fp16,
                )
            }
            _ => (None, None, None, None),
        };

    BenchmarkDiff {
        before_timestamp: before.timestamp.clone(),
        after_timestamp: after.timestamp.clone(),
        cuda_h2d_gbps,
        cuda_d2h_gbps,
        cuda_fp32_gflops,
        opencl_h2d_gbps,
        opencl_d2h_gbps,
        opencl_fp32_gflops,
        opencl_fp16_gflops,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_cuda(h2d: f64, d2h: f64, fp32: f64) -> BenchResult {
        BenchResult {
            status: "ok".to_string(),
            bdf: "0000:01:00.0".to_string(),
            device_name: "NVIDIA CMP 40HX".to_string(),
            h2d_bandwidth_gbps: h2d,
            d2h_bandwidth_gbps: d2h,
            fp32_kernel_ok: true,
            fp32_gflops: fp32,
            ..BenchResult::default()
        }
    }

    fn sample_opencl(
        h2d: f64,
        d2h: f64,
        fp32: f64,
        fp16_supported: bool,
        fp16: f64,
    ) -> OpenClBenchResult {
        OpenClBenchResult {
            status: "ok".to_string(),
            device_name: "NVIDIA CMP 40HX".to_string(),
            h2d_bandwidth_gbps: h2d,
            d2h_bandwidth_gbps: d2h,
            fp32_kernel_ok: true,
            fp32_gflops: fp32,
            fp16_supported,
            fp16_kernel_ok: fp16_supported,
            fp16_gflops: fp16,
            ..OpenClBenchResult::default()
        }
    }

    #[test]
    fn save_load_and_list_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        assert!(list_snapshots(dir.path()).unwrap().is_empty());

        let snap = BenchmarkSnapshot::new(
            "0000:01:00.0".to_string(),
            "NVIDIA CMP 40HX".to_string(),
            Some(2),
            Some(16),
            Some(sample_cuda(6.0, 5.5, 1000.0)),
            Some(sample_opencl(5.8, 5.2, 950.0, true, 1800.0)),
        );
        let saved = save_snapshot(dir.path(), "baseline", &snap).unwrap();
        assert!(saved.starts_with(benchmarks_dir(dir.path())));
        assert_eq!(saved.extension().and_then(|s| s.to_str()), Some("json"));

        let loaded = load_snapshot(&saved).unwrap();
        assert_eq!(loaded, snap);

        let listed = list_snapshots(dir.path()).unwrap();
        assert_eq!(listed, vec![saved]);
    }

    #[test]
    fn reject_path_traversal_names() {
        let dir = tempfile::tempdir().unwrap();
        let snap = BenchmarkSnapshot::new(
            "0000:01:00.0".to_string(),
            "CMP 30HX".to_string(),
            None,
            None,
            None,
            None,
        );
        for bad in ["", "../escape", "sub/file", r"sub\file", "C:evil"] {
            assert!(
                save_snapshot(dir.path(), bad, &snap).is_err(),
                "accepted {bad}"
            );
        }
    }

    #[test]
    fn compare_snapshots_deltas_and_zero_guard() {
        let before = BenchmarkSnapshot {
            timestamp: "2026-01-01T00:00:00Z".to_string(),
            gpu_bdf: "0000:01:00.0".to_string(),
            gpu_model: "CMP 40HX".to_string(),
            pcie_speed_gen: Some(1),
            pcie_width: Some(16),
            cuda: Some(sample_cuda(3.0, 0.0, 500.0)),
            opencl: Some(sample_opencl(2.5, 2.0, 400.0, true, 800.0)),
        };
        let after = BenchmarkSnapshot {
            timestamp: "2026-01-02T00:00:00Z".to_string(),
            gpu_bdf: "0000:01:00.0".to_string(),
            gpu_model: "CMP 40HX".to_string(),
            pcie_speed_gen: Some(2),
            pcie_width: Some(16),
            cuda: Some(sample_cuda(6.0, 5.5, 550.0)),
            opencl: Some(sample_opencl(5.0, 1.5, 400.0, true, 1200.0)),
        };

        let diff = compare_snapshots(&before, &after);
        let h2d = diff.cuda_h2d_gbps.unwrap();
        assert_eq!(h2d.delta, 3.0);
        assert_eq!(h2d.percent_change, Some(100.0));

        let d2h_zero = diff.cuda_d2h_gbps.unwrap();
        assert_eq!(d2h_zero.delta, 5.5);
        assert_eq!(d2h_zero.percent_change, None);

        assert_eq!(diff.cuda_fp32_gflops.unwrap().percent_change, Some(10.0));
        assert_eq!(diff.opencl_h2d_gbps.unwrap().percent_change, Some(100.0));
        assert_eq!(diff.opencl_d2h_gbps.unwrap().percent_change, Some(-25.0));
        assert_eq!(diff.opencl_fp32_gflops.unwrap().percent_change, Some(0.0));
        assert_eq!(diff.opencl_fp16_gflops.unwrap().percent_change, Some(50.0));
    }

    #[test]
    fn compare_skips_failed_runs_on_either_side() {
        let good = BenchmarkSnapshot::new(
            "0000:01:00.0".into(),
            "CMP 40HX".into(),
            None,
            None,
            Some(sample_cuda(6.0, 5.5, 1000.0)),
            Some(sample_opencl(5.8, 5.2, 950.0, true, 1800.0)),
        );
        let mut failed = good.clone();
        failed.cuda = Some(BenchResult {
            status: "unsupported".into(),
            ..BenchResult::default()
        });
        let cl = failed.opencl.as_mut().unwrap();
        cl.status = "error".into();
        cl.fp16_kernel_ok = false;
        cl.fp16_gflops = 0.0;
        for diff in [
            compare_snapshots(&good, &failed),
            compare_snapshots(&failed, &good),
        ] {
            assert!(diff.cuda_h2d_gbps.is_none() && diff.cuda_d2h_gbps.is_none());
            assert!(diff.cuda_fp32_gflops.is_none());
            assert!(diff.opencl_fp16_gflops.is_none());
        }
    }

    #[test]
    fn compare_handles_missing_sections_and_fp16_absent() {
        let before = BenchmarkSnapshot::new(
            "0000:01:00.0".to_string(),
            "CMP 30HX".to_string(),
            Some(2),
            Some(16),
            Some(sample_cuda(5.0, 5.0, 100.0)),
            Some(sample_opencl(4.0, 4.0, 90.0, false, 0.0)),
        );
        let after = BenchmarkSnapshot::new(
            "0000:01:00.0".to_string(),
            "CMP 30HX".to_string(),
            Some(2),
            Some(16),
            None,
            Some(sample_opencl(4.5, 4.5, 95.0, true, 150.0)),
        );
        let diff = compare_snapshots(&before, &after);
        assert!(diff.cuda_h2d_gbps.is_none());
        assert!(diff.opencl_h2d_gbps.is_some());
        assert!(diff.opencl_fp16_gflops.is_none());
    }
}
