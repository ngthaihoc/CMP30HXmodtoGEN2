use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const FP32_SAXPY_PTX: &str = r#".version 6.0
.target sm_50
.address_size 64

.visible .entry fp32_saxpy(
    .param .u64 param_a,
    .param .u64 param_b,
    .param .u64 param_out,
    .param .f32 param_alpha,
    .param .u32 param_n
)
{
    .reg .pred %p<2>;
    .reg .b32 %r<5>;
    .reg .f32 %f<5>;
    .reg .b64 %rd<7>;

    ld.param.u64 %rd1, [param_a];
    ld.param.u64 %rd2, [param_b];
    ld.param.u64 %rd3, [param_out];
    ld.param.f32 %f1, [param_alpha];
    ld.param.u32 %r1, [param_n];

    mov.u32 %r2, %ctaid.x;
    mov.u32 %r3, %ntid.x;
    mov.u32 %r4, %tid.x;
    mad.lo.u32 %r2, %r2, %r3, %r4;
    setp.ge.u32 %p1, %r2, %r1;
    @%p1 bra DONE;

    cvta.to.global.u64 %rd1, %rd1;
    cvta.to.global.u64 %rd2, %rd2;
    cvta.to.global.u64 %rd3, %rd3;
    mul.wide.u32 %rd4, %r2, 4;
    add.s64 %rd5, %rd1, %rd4;
    add.s64 %rd6, %rd2, %rd4;
    ld.global.f32 %f2, [%rd5];
    ld.global.f32 %f3, [%rd6];
    fma.rn.f32 %f4, %f1, %f2, %f3;
    add.s64 %rd5, %rd3, %rd4;
    st.global.f32 [%rd5], %f4;

DONE:
    ret;
}
"#;

#[cfg(not(test))]
pub(crate) const SAXPY_ELEM_COUNT: usize = 1024 * 1024;
#[cfg(test)]
pub(crate) const SAXPY_ELEM_COUNT: usize = 65_536;
pub(crate) const SAXPY_ALPHA: f32 = 2.5;
pub(crate) const SAXPY_LAUNCHES: usize = 20;
pub(crate) const FP32_TOLERANCE: f64 = 1e-4;

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum CudaError {
    #[error("nvcuda.dll unavailable: {0}")]
    Unavailable(String),
    #[error("{0}")]
    Failed(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BenchConfig {
    pub bdf: String,
    pub size_mb: u32,
    pub iterations: u32,
    pub timeout_ms: u64,
    pub duration_ms: u64,
}

impl Default for BenchConfig {
    fn default() -> Self {
        Self {
            bdf: String::new(),
            size_mb: 64,
            iterations: 5,
            timeout_ms: 15_000,
            duration_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct BenchResult {
    pub status: String,
    pub bdf: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub device_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub compute_capability: String,
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub driver_version: i32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub benchmark_method: String,
    pub warmup_included: bool,
    pub transfer_size_mb: u32,
    pub iterations: u32,
    pub pinned_host: bool,
    pub h2d_bandwidth_gbps: f64,
    pub h2d_min_gbps: f64,
    pub h2d_max_gbps: f64,
    pub d2h_bandwidth_gbps: f64,
    pub d2h_min_gbps: f64,
    pub d2h_max_gbps: f64,
    pub fp32_kernel_ok: bool,
    pub fp32_gflops: f64,
    pub duration_ms: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

fn is_zero_i32(v: &i32) -> bool {
    *v == 0
}

pub trait CudaDriver {
    fn init(&mut self) -> Result<(), CudaError>;
    fn driver_version(&self) -> Result<i32, CudaError>;
    fn device_by_pci_bus_id(&self, bdf: &str) -> Result<i32, CudaError>;
    fn device_name(&self, dev: i32) -> Result<String, CudaError>;
    fn compute_capability(&self, dev: i32) -> Result<(i32, i32), CudaError>;
    fn create_context(&mut self, dev: i32) -> Result<usize, CudaError>;
    fn destroy_context(&mut self, ctx: usize) -> Result<(), CudaError>;
    fn alloc_host(&mut self, bytes: usize) -> Result<usize, CudaError>;
    fn free_host(&mut self, host: usize) -> Result<(), CudaError>;
    fn host_slice_mut(&mut self, host: usize) -> Result<&mut [u8], CudaError>;
    fn alloc_device(&mut self, bytes: usize) -> Result<u64, CudaError>;
    fn free_device(&mut self, dptr: u64) -> Result<(), CudaError>;
    fn memcpy_htod(&mut self, dst: u64, src: &[u8]) -> Result<(), CudaError>;
    fn memcpy_dtoh(&mut self, dst: &mut [u8], src: u64) -> Result<(), CudaError>;
    fn memcpy_htod_host(
        &mut self,
        dst: u64,
        src_host: usize,
        bytes: usize,
    ) -> Result<(), CudaError>;
    fn memcpy_dtoh_host(
        &mut self,
        dst_host: usize,
        src: u64,
        bytes: usize,
    ) -> Result<(), CudaError>;
    fn synchronize(&mut self) -> Result<(), CudaError>;
    fn load_module(&mut self, ptx: &str) -> Result<usize, CudaError>;
    fn unload_module(&mut self, module: usize) -> Result<(), CudaError>;
    fn get_function(&mut self, module: usize, name: &str) -> Result<usize, CudaError>;
    fn launch_saxpy(
        &mut self,
        func: usize,
        n: u32,
        d_a: u64,
        d_b: u64,
        d_out: u64,
        alpha: f32,
    ) -> Result<(), CudaError>;
}

pub fn normalize_config(mut cfg: BenchConfig) -> BenchConfig {
    cfg.bdf = cfg.bdf.trim().to_string();
    cfg.size_mb = if cfg.size_mb == 0 {
        64
    } else {
        cfg.size_mb.clamp(4, 512)
    };
    cfg.iterations = if cfg.iterations == 0 {
        5
    } else {
        cfg.iterations.clamp(1, 50)
    };
    cfg.timeout_ms = if cfg.timeout_ms == 0 {
        15_000
    } else {
        cfg.timeout_ms.clamp(1_000, 60_000)
    };
    cfg.duration_ms = cfg.duration_ms.min(60_000);
    cfg
}

pub(crate) fn round2(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 100.0).round() / 100.0
}

pub(crate) fn round4(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 10_000.0).round() / 10_000.0
}

pub(crate) fn min_max_f64(vals: &[f64]) -> (f64, f64) {
    let Some(&first) = vals.first() else {
        return (0.0, 0.0);
    };
    vals.iter()
        .skip(1)
        .fold((first, first), |(lo, hi), &v| (lo.min(v), hi.max(v)))
}

pub(crate) fn median_f64(vals: &[f64]) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    let mut cp = vals.to_vec();
    cp.sort_by(|a, b| a.total_cmp(b));
    let mid = cp.len() / 2;
    if cp.len() % 2 == 1 {
        cp[mid]
    } else {
        (cp[mid - 1] + cp[mid]) / 2.0
    }
}

pub(crate) fn is_valid_full_bdf(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 12
        && b[4] == b':'
        && b[7] == b':'
        && b[10] == b'.'
        && matches!(b[8], b'0' | b'1')
        && [0, 1, 2, 3, 5, 6, 9]
            .iter()
            .all(|&i| b[i].is_ascii_hexdigit())
        && (b'0'..=b'7').contains(&b[11])
}

pub(crate) fn is_valid_short_bdf(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 7
        && b[2] == b':'
        && b[5] == b'.'
        && matches!(b[3], b'0' | b'1')
        && [0, 1, 4].iter().all(|&i| b[i].is_ascii_hexdigit())
        && (b'0'..=b'7').contains(&b[6])
}

pub fn normalize_and_validate_bdf(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("missing_target_bdf".to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("0000") && lower.len() == 16 && is_valid_full_bdf(&lower[4..]) {
        return Ok(lower[4..].to_string());
    }
    if is_valid_short_bdf(&lower) {
        return Ok(format!("0000:{lower}"));
    }
    if is_valid_full_bdf(&lower) {
        return Ok(lower);
    }
    Err(format!("invalid_target_bdf: {trimmed}"))
}

pub(crate) fn system_dll_path(system_dir: &str, dll_name: &str) -> Result<PathBuf, String> {
    let dir = system_dir.trim();
    if dir.is_empty() {
        return Err("empty System32 path".to_string());
    }
    if dll_name.is_empty() || dll_name.contains(['/', '\\']) || dll_name.contains("..") {
        return Err(format!("invalid DLL name: {dll_name}"));
    }
    Ok(PathBuf::from(dir).join(dll_name))
}

pub(crate) fn build_saxpy_vectors(elem_count: usize) -> (Vec<f32>, Vec<f32>) {
    let mut a = Vec::with_capacity(elem_count);
    let mut b = Vec::with_capacity(elem_count);
    for i in 0..elem_count {
        a.push(((i % 17) + 1) as f32 * 0.5);
        b.push(((i % 13) + 1) as f32 * 0.25);
    }
    (a, b)
}

pub(crate) fn encode_f32_slice(vals: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vals.len() * 4);
    for &v in vals {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

pub(crate) fn decode_f32_at(buf: &[u8], idx: usize) -> f32 {
    let off = idx * 4;
    f32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

pub(crate) fn verify_fp32_saxpy(
    out_bytes: &[u8],
    a: &[f32],
    b: &[f32],
    alpha: f32,
) -> Result<(), String> {
    for i in 0..a.len() {
        let got = decode_f32_at(out_bytes, i);
        let got64 = got as f64;
        if !got64.is_finite() {
            return Err(format!("fp32_non_finite_at_{i}_got_{got}"));
        }
        let want = alpha * a[i] + b[i];
        if (got64 - want as f64).abs() > FP32_TOLERANCE {
            return Err(format!("fp32_mismatch_at_{i}_got_{got}_want_{want}"));
        }
    }
    Ok(())
}

/// Runs an isolated user-mode CUDA PCIe H2D/D2H bandwidth test and FP32 PTX kernel check.
pub fn run_benchmark(drv: &mut dyn CudaDriver, cfg: BenchConfig) -> BenchResult {
    let cfg = normalize_config(cfg);
    let start = Instant::now();
    let deadline = start + Duration::from_millis(cfg.timeout_ms);

    let mut res = BenchResult {
        status: "error".to_string(),
        bdf: cfg.bdf.clone(),
        transfer_size_mb: cfg.size_mb,
        iterations: cfg.iterations,
        ..BenchResult::default()
    };

    let norm_bdf = match normalize_and_validate_bdf(&cfg.bdf) {
        Ok(b) => b,
        Err(reason) => {
            res.reason = reason;
            res.duration_ms = start.elapsed().as_millis() as u64;
            return res;
        }
    };
    res.bdf = norm_bdf.clone();

    if let Err(err) = drv.init() {
        if matches!(err, CudaError::Unavailable(_)) {
            res.status = "unsupported".to_string();
        }
        res.reason = err.to_string();
        res.duration_ms = start.elapsed().as_millis() as u64;
        return res;
    }

    if let Ok(ver) = drv.driver_version() {
        res.driver_version = ver;
    }

    let dev = match drv.device_by_pci_bus_id(&norm_bdf) {
        Ok(d) => d,
        Err(err) => {
            res.reason = format!("device_lookup_failed: {err}");
            res.duration_ms = start.elapsed().as_millis() as u64;
            return res;
        }
    };

    if let Ok(name) = drv.device_name(dev) {
        res.device_name = name.trim().to_string();
    }
    if let Ok((maj, min)) = drv.compute_capability(dev) {
        res.compute_capability = format!("{maj}.{min}");
    }

    let ctx = match drv.create_context(dev) {
        Ok(c) => c,
        Err(err) => {
            res.reason = format!("context_create_failed: {err}");
            res.duration_ms = start.elapsed().as_millis() as u64;
            return res;
        }
    };

    let mut host_handle: Option<usize> = None;
    let mut dev_bufs: Vec<u64> = Vec::with_capacity(4);
    let mut module_handle: Option<usize> = None;

    run_inside_context(
        drv,
        &cfg,
        start,
        deadline,
        &mut res,
        &mut host_handle,
        &mut dev_bufs,
        &mut module_handle,
    );

    if let Some(m) = module_handle {
        let _ = drv.unload_module(m);
    }
    for d in dev_bufs.into_iter().rev() {
        let _ = drv.free_device(d);
    }
    if let Some(h) = host_handle {
        let _ = drv.free_host(h);
    }
    let _ = drv.destroy_context(ctx);
    res.duration_ms = start.elapsed().as_millis() as u64;
    res
}

#[allow(clippy::too_many_arguments)]
fn run_inside_context(
    drv: &mut dyn CudaDriver,
    cfg: &BenchConfig,
    start: Instant,
    deadline: Instant,
    res: &mut BenchResult,
    host_handle: &mut Option<usize>,
    dev_bufs: &mut Vec<u64>,
    module_handle: &mut Option<usize>,
) {
    let transfer_bytes = (cfg.size_mb as usize) * 1024 * 1024;
    let mut pageable_buf: Option<Vec<u8>> = None;
    let mut pinned_note = String::new();

    match drv.alloc_host(transfer_bytes) {
        Ok(h) => match drv.host_slice_mut(h) {
            Ok(slice) if slice.len() == transfer_bytes => {
                for i in (0..slice.len()).step_by(4096) {
                    slice[i] = i as u8;
                }
                *host_handle = Some(h);
                res.pinned_host = true;
                res.benchmark_method = "nvcuda_pinned_host".to_string();
            }
            Ok(_) => {
                let _ = drv.free_host(h);
                pinned_note =
                    "pinned_host_allocation_failed_fallback_pageable: short_buffer".into();
            }
            Err(err) => {
                let _ = drv.free_host(h);
                pinned_note = format!("pinned_host_allocation_failed_fallback_pageable: {err}");
            }
        },
        Err(err) => {
            pinned_note = format!("pinned_host_allocation_failed_fallback_pageable: {err}");
        }
    }

    if host_handle.is_none() {
        let mut buf = vec![0u8; transfer_bytes];
        for i in (0..buf.len()).step_by(4096) {
            buf[i] = i as u8;
        }
        pageable_buf = Some(buf);
        res.pinned_host = false;
        res.benchmark_method = "nvcuda_pageable_host".to_string();
    }

    let dev_buf = match drv.alloc_device(transfer_bytes) {
        Ok(d) => {
            dev_bufs.push(d);
            d
        }
        Err(err) => {
            res.reason = format!("device_alloc_failed: {err}");
            return;
        }
    };

    let copy_htod = |drv: &mut dyn CudaDriver, page: &Option<Vec<u8>>| -> Result<(), CudaError> {
        if let Some(h) = *host_handle {
            drv.memcpy_htod_host(dev_buf, h, transfer_bytes)
        } else {
            drv.memcpy_htod(dev_buf, page.as_deref().unwrap_or(&[]))
        }
    };
    let copy_dtoh =
        |drv: &mut dyn CudaDriver, page: &mut Option<Vec<u8>>| -> Result<(), CudaError> {
            if let Some(h) = *host_handle {
                drv.memcpy_dtoh_host(h, dev_buf, transfer_bytes)
            } else {
                drv.memcpy_dtoh(page.as_deref_mut().unwrap_or(&mut []), dev_buf)
            }
        };

    // Warmup copy before timing.
    if let Err(err) = copy_htod(drv, &pageable_buf) {
        res.reason = format!("warmup_htod_failed: {err}");
        return;
    }
    if let Err(err) = copy_dtoh(drv, &mut pageable_buf) {
        res.reason = format!("warmup_dtoh_failed: {err}");
        return;
    }
    if let Err(err) = drv.synchronize() {
        res.reason = format!("warmup_sync_failed: {err}");
        return;
    }

    let mut h2d_rates = Vec::with_capacity(cfg.iterations as usize);
    let mut d2h_rates = Vec::with_capacity(cfg.iterations as usize);
    for _ in 0..cfg.iterations {
        if Instant::now() > deadline {
            res.status = "timeout".to_string();
            res.reason = "watchdog_timeout_during_pcie_copy".to_string();
            return;
        }

        let t0 = Instant::now();
        if let Err(err) = copy_htod(drv, &pageable_buf) {
            res.reason = format!("htod_failed: {err}");
            return;
        }
        if let Err(err) = drv.synchronize() {
            res.reason = format!("htod_sync_failed: {err}");
            return;
        }
        let h2d_sec = t0.elapsed().as_secs_f64();
        if h2d_sec > 0.0 {
            h2d_rates.push(transfer_bytes as f64 / h2d_sec / 1e9);
        }

        let t1 = Instant::now();
        if let Err(err) = copy_dtoh(drv, &mut pageable_buf) {
            res.reason = format!("dtoh_failed: {err}");
            return;
        }
        if let Err(err) = drv.synchronize() {
            res.reason = format!("dtoh_sync_failed: {err}");
            return;
        }
        let d2h_sec = t1.elapsed().as_secs_f64();
        if d2h_sec > 0.0 {
            d2h_rates.push(transfer_bytes as f64 / d2h_sec / 1e9);
        }
    }

    res.warmup_included = true;
    res.h2d_bandwidth_gbps = round2(median_f64(&h2d_rates));
    let (h2d_min, h2d_max) = min_max_f64(&h2d_rates);
    res.h2d_min_gbps = round2(h2d_min);
    res.h2d_max_gbps = round2(h2d_max);
    res.d2h_bandwidth_gbps = round2(median_f64(&d2h_rates));
    let (d2h_min, d2h_max) = min_max_f64(&d2h_rates);
    res.d2h_min_gbps = round2(d2h_min);
    res.d2h_max_gbps = round2(d2h_max);

    // FP32 correctness and lightweight compute check using embedded PTX.
    let (a_vals, b_vals) = build_saxpy_vectors(SAXPY_ELEM_COUNT);
    let a_bytes = encode_f32_slice(&a_vals);
    let b_bytes = encode_f32_slice(&b_vals);
    let mut out_bytes = vec![0u8; a_bytes.len()];
    let vec_bytes = a_bytes.len();

    let d_a = match drv.alloc_device(vec_bytes) {
        Ok(d) => {
            dev_bufs.push(d);
            d
        }
        Err(err) => {
            res.reason = format!("compute_alloc_a_failed: {err}");
            return;
        }
    };
    let d_b = match drv.alloc_device(vec_bytes) {
        Ok(d) => {
            dev_bufs.push(d);
            d
        }
        Err(err) => {
            res.reason = format!("compute_alloc_b_failed: {err}");
            return;
        }
    };
    let d_out = match drv.alloc_device(vec_bytes) {
        Ok(d) => {
            dev_bufs.push(d);
            d
        }
        Err(err) => {
            res.reason = format!("compute_alloc_out_failed: {err}");
            return;
        }
    };

    if let Err(err) = drv.memcpy_htod(d_a, &a_bytes) {
        res.reason = format!("compute_htod_a_failed: {err}");
        return;
    }
    if let Err(err) = drv.memcpy_htod(d_b, &b_bytes) {
        res.reason = format!("compute_htod_b_failed: {err}");
        return;
    }

    let module = match drv.load_module(FP32_SAXPY_PTX) {
        Ok(m) => {
            *module_handle = Some(m);
            m
        }
        Err(err) => {
            res.reason = format!("ptx_load_failed: {err}");
            return;
        }
    };

    let func = match drv.get_function(module, "fp32_saxpy") {
        Ok(f) => f,
        Err(err) => {
            res.reason = format!("ptx_func_failed: {err}");
            return;
        }
    };

    // Warmup launch.
    if let Err(err) = drv.launch_saxpy(func, SAXPY_ELEM_COUNT as u32, d_a, d_b, d_out, SAXPY_ALPHA)
    {
        res.reason = format!("kernel_warmup_failed: {err}");
        return;
    }
    if let Err(err) = drv.synchronize() {
        res.reason = format!("kernel_warmup_sync_failed: {err}");
        return;
    }

    let tk = Instant::now();
    for _ in 0..SAXPY_LAUNCHES {
        if Instant::now() > deadline {
            res.status = "timeout".to_string();
            res.reason = "watchdog_timeout_during_kernel".to_string();
            return;
        }
        if let Err(err) =
            drv.launch_saxpy(func, SAXPY_ELEM_COUNT as u32, d_a, d_b, d_out, SAXPY_ALPHA)
        {
            res.reason = format!("kernel_launch_failed: {err}");
            return;
        }
    }
    if let Err(err) = drv.synchronize() {
        res.reason = format!("kernel_sync_failed: {err}");
        return;
    }
    let kernel_sec = tk.elapsed().as_secs_f64();

    if cfg.duration_ms > 0 {
        let sustained_end = start + Duration::from_millis(cfg.duration_ms);
        loop {
            let now = Instant::now();
            if now >= deadline {
                res.status = "timeout".to_string();
                res.reason = "watchdog_timeout_during_sustained_load".to_string();
                return;
            }
            if now >= sustained_end {
                break;
            }
            if let Err(err) = copy_htod(drv, &pageable_buf) {
                res.reason = format!("sustained_htod_failed: {err}");
                return;
            }
            if let Err(err) =
                drv.launch_saxpy(func, SAXPY_ELEM_COUNT as u32, d_a, d_b, d_out, SAXPY_ALPHA)
            {
                res.reason = format!("sustained_kernel_failed: {err}");
                return;
            }
            if let Err(err) = drv.synchronize() {
                res.reason = format!("sustained_sync_failed: {err}");
                return;
            }
        }
    }

    if let Err(err) = drv.memcpy_dtoh(&mut out_bytes, d_out) {
        res.reason = format!("compute_dtoh_out_failed: {err}");
        return;
    }

    if let Err(reason) = verify_fp32_saxpy(&out_bytes, &a_vals, &b_vals, SAXPY_ALPHA) {
        res.fp32_kernel_ok = false;
        res.reason = reason;
        return;
    }

    res.fp32_kernel_ok = true;
    if kernel_sec > 0.0 {
        let flops = SAXPY_ELEM_COUNT as f64 * 2.0 * SAXPY_LAUNCHES as f64;
        res.fp32_gflops = round2(flops / kernel_sec / 1e9);
    }
    res.status = "ok".to_string();
    if !pinned_note.is_empty() {
        res.reason = pinned_note;
    }
}

/// Deterministic mock CUDA driver for offline unit/integration tests.
pub struct MockCudaDriver {
    pub init_err: Option<CudaError>,
    pub lookup_err: Option<String>,
    pub alloc_host_err: Option<String>,
    pub driver_ver: i32,
    pub device_name: String,
    pub cc_major: i32,
    pub cc_minor: i32,
    pub corrupt_out: bool,
    pub non_finite_value: Option<f32>,
    pub copy_delay: Duration,
    pub sustained_delay: Duration,
    next_host_id: usize,
    host_mem: BTreeMap<usize, Vec<u8>>,
    next_dev_ptr: u64,
    dev_mem: BTreeMap<u64, Vec<u8>>,
    launched_once: bool,
    last_saxpy_key: Option<(u64, u64, u64, u32, u32)>,
    pub destroyed_ctx: bool,
    pub freed_dev_count: usize,
    pub freed_host_count: usize,
    pub unloaded_mod_count: usize,
}

impl Default for MockCudaDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl MockCudaDriver {
    pub fn new() -> Self {
        Self {
            init_err: None,
            lookup_err: None,
            alloc_host_err: None,
            driver_ver: 12040,
            device_name: "NVIDIA CMP 40HX".to_string(),
            cc_major: 7,
            cc_minor: 5,
            corrupt_out: false,
            non_finite_value: None,
            copy_delay: Duration::ZERO,
            sustained_delay: Duration::ZERO,
            next_host_id: 1,
            host_mem: BTreeMap::new(),
            next_dev_ptr: 0x1000,
            dev_mem: BTreeMap::new(),
            launched_once: false,
            last_saxpy_key: None,
            destroyed_ctx: false,
            freed_dev_count: 0,
            freed_host_count: 0,
            unloaded_mod_count: 0,
        }
    }
}

impl CudaDriver for MockCudaDriver {
    fn init(&mut self) -> Result<(), CudaError> {
        match &self.init_err {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }

    fn driver_version(&self) -> Result<i32, CudaError> {
        Ok(self.driver_ver)
    }

    fn device_by_pci_bus_id(&self, _bdf: &str) -> Result<i32, CudaError> {
        match &self.lookup_err {
            Some(e) => Err(CudaError::Failed(e.clone())),
            None => Ok(0),
        }
    }

    fn device_name(&self, _dev: i32) -> Result<String, CudaError> {
        Ok(self.device_name.clone())
    }

    fn compute_capability(&self, _dev: i32) -> Result<(i32, i32), CudaError> {
        Ok((self.cc_major, self.cc_minor))
    }

    fn create_context(&mut self, _dev: i32) -> Result<usize, CudaError> {
        Ok(0xBEEF)
    }

    fn destroy_context(&mut self, _ctx: usize) -> Result<(), CudaError> {
        self.destroyed_ctx = true;
        Ok(())
    }

    fn alloc_host(&mut self, bytes: usize) -> Result<usize, CudaError> {
        if let Some(err) = &self.alloc_host_err {
            return Err(CudaError::Failed(err.clone()));
        }
        let id = self.next_host_id;
        self.next_host_id += 1;
        self.host_mem.insert(id, vec![0u8; bytes]);
        Ok(id)
    }

    fn free_host(&mut self, host: usize) -> Result<(), CudaError> {
        self.host_mem.remove(&host);
        self.freed_host_count += 1;
        Ok(())
    }

    fn host_slice_mut(&mut self, host: usize) -> Result<&mut [u8], CudaError> {
        self.host_mem
            .get_mut(&host)
            .map(Vec::as_mut_slice)
            .ok_or_else(|| CudaError::Failed("invalid host handle".to_string()))
    }

    fn alloc_device(&mut self, bytes: usize) -> Result<u64, CudaError> {
        let ptr = self.next_dev_ptr;
        self.next_dev_ptr += bytes as u64 + 4096;
        self.dev_mem.insert(ptr, vec![0u8; bytes]);
        Ok(ptr)
    }

    fn free_device(&mut self, dptr: u64) -> Result<(), CudaError> {
        self.dev_mem.remove(&dptr);
        self.last_saxpy_key = None;
        self.freed_dev_count += 1;
        Ok(())
    }

    fn memcpy_htod(&mut self, dst: u64, src: &[u8]) -> Result<(), CudaError> {
        let delay = if self.launched_once && !self.sustained_delay.is_zero() {
            self.sustained_delay
        } else {
            self.copy_delay
        };
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
        if let Some((a, b, o, _, _)) = self.last_saxpy_key {
            if dst == a || dst == b || dst == o {
                self.last_saxpy_key = None;
            }
        }
        let buf = self
            .dev_mem
            .get_mut(&dst)
            .ok_or_else(|| CudaError::Failed("invalid device pointer".to_string()))?;
        let n = buf.len().min(src.len());
        buf[..n].copy_from_slice(&src[..n]);
        Ok(())
    }

    fn memcpy_dtoh(&mut self, dst: &mut [u8], src: u64) -> Result<(), CudaError> {
        if !self.copy_delay.is_zero() {
            std::thread::sleep(self.copy_delay);
        }
        let buf = self
            .dev_mem
            .get(&src)
            .ok_or_else(|| CudaError::Failed("invalid device pointer".to_string()))?;
        let n = dst.len().min(buf.len());
        dst[..n].copy_from_slice(&buf[..n]);
        Ok(())
    }

    fn memcpy_htod_host(
        &mut self,
        dst: u64,
        src_host: usize,
        bytes: usize,
    ) -> Result<(), CudaError> {
        let delay = if self.launched_once && !self.sustained_delay.is_zero() {
            self.sustained_delay
        } else {
            self.copy_delay
        };
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
        if let Some((a, b, o, _, _)) = self.last_saxpy_key {
            if dst == a || dst == b || dst == o {
                self.last_saxpy_key = None;
            }
        }
        let src = self
            .host_mem
            .get(&src_host)
            .ok_or_else(|| CudaError::Failed("invalid host handle".to_string()))?;
        let buf = self
            .dev_mem
            .get_mut(&dst)
            .ok_or_else(|| CudaError::Failed("invalid device pointer".to_string()))?;
        let n = bytes.min(src.len()).min(buf.len());
        buf[..n].copy_from_slice(&src[..n]);
        Ok(())
    }

    fn memcpy_dtoh_host(
        &mut self,
        dst_host: usize,
        src: u64,
        bytes: usize,
    ) -> Result<(), CudaError> {
        if !self.copy_delay.is_zero() {
            std::thread::sleep(self.copy_delay);
        }
        let buf = self
            .dev_mem
            .get(&src)
            .ok_or_else(|| CudaError::Failed("invalid device pointer".to_string()))?;
        let dst = self
            .host_mem
            .get_mut(&dst_host)
            .ok_or_else(|| CudaError::Failed("invalid host handle".to_string()))?;
        let n = bytes.min(buf.len()).min(dst.len());
        dst[..n].copy_from_slice(&buf[..n]);
        Ok(())
    }

    fn synchronize(&mut self) -> Result<(), CudaError> {
        Ok(())
    }

    fn load_module(&mut self, ptx: &str) -> Result<usize, CudaError> {
        if !ptx.contains("fp32_saxpy") {
            return Err(CudaError::Failed("missing kernel symbol".to_string()));
        }
        Ok(0xCAFE)
    }

    fn unload_module(&mut self, _module: usize) -> Result<(), CudaError> {
        self.unloaded_mod_count += 1;
        Ok(())
    }

    fn get_function(&mut self, _module: usize, _name: &str) -> Result<usize, CudaError> {
        Ok(0xF00D)
    }

    fn launch_saxpy(
        &mut self,
        _func: usize,
        n: u32,
        d_a: u64,
        d_b: u64,
        d_out: u64,
        alpha: f32,
    ) -> Result<(), CudaError> {
        self.launched_once = true;
        let key = (d_a, d_b, d_out, n, alpha.to_bits());
        if self.last_saxpy_key == Some(key) {
            return Ok(());
        }
        let mut out_bytes = self
            .dev_mem
            .remove(&d_out)
            .ok_or_else(|| CudaError::Failed("invalid d_out".to_string()))?;
        let result = (|| {
            let a_bytes = self
                .dev_mem
                .get(&d_a)
                .ok_or_else(|| CudaError::Failed("invalid d_a".to_string()))?;
            let b_bytes = self
                .dev_mem
                .get(&d_b)
                .ok_or_else(|| CudaError::Failed("invalid d_b".to_string()))?;
            let count = (n as usize)
                .min(a_bytes.len() / 4)
                .min(b_bytes.len() / 4)
                .min(out_bytes.len() / 4);
            for (i, ((a_c, b_c), o_c)) in a_bytes
                .as_chunks::<4>()
                .0
                .iter()
                .zip(b_bytes.as_chunks::<4>().0.iter())
                .zip(out_bytes.as_chunks_mut::<4>().0.iter_mut())
                .take(count)
                .enumerate()
            {
                let av = f32::from_le_bytes(*a_c);
                let bv = f32::from_le_bytes(*b_c);
                let val = if i == 50 {
                    self.non_finite_value.unwrap_or(alpha * av + bv)
                } else if self.corrupt_out && i == 100 {
                    99_999.0
                } else {
                    alpha * av + bv
                };
                *o_c = val.to_le_bytes();
            }
            Ok(())
        })();
        self.dev_mem.insert(d_out, out_bytes);
        result?;
        self.last_saxpy_key = Some(key);
        Ok(())
    }
}

#[cfg(windows)]
pub(crate) fn load_system_dll(
    dll_name: &str,
) -> Result<windows::Win32::Foundation::HMODULE, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::LibraryLoader::{LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buf = vec![0u16; 260];
    let mut len = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    if len == 0 {
        return Err("GetSystemDirectoryW failed".to_string());
    }
    if len >= buf.len() {
        buf.resize(len + 1, 0);
        len = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
        if len == 0 || len >= buf.len() {
            return Err("GetSystemDirectoryW failed".to_string());
        }
    }
    let sys_dir = String::from_utf16_lossy(&buf[..len]);
    let dll_path = system_dll_path(&sys_dir, dll_name)?;
    if std::fs::metadata(&dll_path).is_err() {
        return Err(format!("missing {}", dll_path.display()));
    }
    let wide: Vec<u16> = dll_path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe { LoadLibraryExW(PCWSTR(wide.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .map_err(|e| format!("LoadLibraryExW failed: {e}"))
}

#[cfg(windows)]
pub(crate) unsafe fn resolve_proc(
    lib: windows::Win32::Foundation::HMODULE,
    name: &str,
) -> Result<*const std::ffi::c_void, String> {
    use windows::core::PCSTR;
    use windows::Win32::System::LibraryLoader::GetProcAddress;

    let mut cname = name.as_bytes().to_vec();
    cname.push(0);
    GetProcAddress(lib, PCSTR(cname.as_ptr()))
        .map(|f| f as *const std::ffi::c_void)
        .ok_or_else(|| format!("missing proc {name}"))
}

#[cfg(windows)]
mod real {
    use super::*;
    use std::ffi::{c_char, c_void, CString};
    use windows::Win32::Foundation::{FreeLibrary, HMODULE};

    const CU_ATTR_CC_MAJOR: i32 = 75;
    const CU_ATTR_CC_MINOR: i32 = 76;

    type FnCuInit = unsafe extern "system" fn(u32) -> u32;
    type FnCuDriverGetVersion = unsafe extern "system" fn(*mut i32) -> u32;
    type FnCuDeviceGetByPciBusId = unsafe extern "system" fn(*mut i32, *const c_char) -> u32;
    type FnCuDeviceGetName = unsafe extern "system" fn(*mut c_char, i32, i32) -> u32;
    type FnCuDeviceGetAttribute = unsafe extern "system" fn(*mut i32, i32, i32) -> u32;
    type FnCuCtxCreate = unsafe extern "system" fn(*mut usize, u32, i32) -> u32;
    type FnCuCtxDestroy = unsafe extern "system" fn(usize) -> u32;
    type FnCuMemAllocHost = unsafe extern "system" fn(*mut *mut c_void, usize) -> u32;
    type FnCuMemFreeHost = unsafe extern "system" fn(*mut c_void) -> u32;
    type FnCuMemAlloc = unsafe extern "system" fn(*mut u64, usize) -> u32;
    type FnCuMemFree = unsafe extern "system" fn(u64) -> u32;
    type FnCuMemcpyHtoD = unsafe extern "system" fn(u64, *const c_void, usize) -> u32;
    type FnCuMemcpyDtoH = unsafe extern "system" fn(*mut c_void, u64, usize) -> u32;
    type FnCuCtxSynchronize = unsafe extern "system" fn() -> u32;
    type FnCuModuleLoadData = unsafe extern "system" fn(*mut usize, *const c_void) -> u32;
    type FnCuModuleUnload = unsafe extern "system" fn(usize) -> u32;
    type FnCuModuleGetFunction = unsafe extern "system" fn(*mut usize, usize, *const c_char) -> u32;
    type FnCuLaunchKernel = unsafe extern "system" fn(
        usize,
        u32,
        u32,
        u32,
        u32,
        u32,
        u32,
        u32,
        usize,
        *mut *mut c_void,
        *mut *mut c_void,
    ) -> u32;

    struct CudaProcs {
        cu_init: FnCuInit,
        cu_driver_get_version: FnCuDriverGetVersion,
        cu_device_by_bus_id: FnCuDeviceGetByPciBusId,
        cu_device_get_name: FnCuDeviceGetName,
        cu_device_get_attr: FnCuDeviceGetAttribute,
        cu_ctx_create: FnCuCtxCreate,
        cu_ctx_destroy: FnCuCtxDestroy,
        cu_mem_alloc_host: FnCuMemAllocHost,
        cu_mem_free_host: FnCuMemFreeHost,
        cu_mem_alloc: FnCuMemAlloc,
        cu_mem_free: FnCuMemFree,
        cu_memcpy_htod: FnCuMemcpyHtoD,
        cu_memcpy_dtoh: FnCuMemcpyDtoH,
        cu_ctx_sync: FnCuCtxSynchronize,
        cu_module_load_data: FnCuModuleLoadData,
        cu_module_unload: FnCuModuleUnload,
        cu_module_get_func: FnCuModuleGetFunction,
        cu_launch_kernel: FnCuLaunchKernel,
    }

    fn check_cu(name: &str, code: u32) -> Result<(), CudaError> {
        if code != 0 {
            Err(CudaError::Failed(format!(
                "{name} returned CUresult {code}"
            )))
        } else {
            Ok(())
        }
    }

    /// Dynamically loads `System32\nvcuda.dll` with zero CUDA Toolkit dependency.
    #[derive(Default)]
    pub struct RealCudaDriver {
        lib: Option<HMODULE>,
        procs: Option<CudaProcs>,
        next_host_id: usize,
        pinned: BTreeMap<usize, (*mut u8, usize)>,
    }

    impl RealCudaDriver {
        pub fn new() -> Self {
            Self::default()
        }

        fn procs(&self) -> Result<&CudaProcs, CudaError> {
            self.procs
                .as_ref()
                .ok_or_else(|| CudaError::Unavailable("driver not initialized".to_string()))
        }
    }

    impl Drop for RealCudaDriver {
        fn drop(&mut self) {
            if let Some(procs) = self.procs.take() {
                for (_, (ptr, _)) in std::mem::take(&mut self.pinned) {
                    unsafe {
                        let _ = (procs.cu_mem_free_host)(ptr as *mut c_void);
                    }
                }
            }
            if let Some(lib) = self.lib.take() {
                unsafe {
                    let _ = FreeLibrary(lib);
                }
            }
        }
    }

    impl CudaDriver for RealCudaDriver {
        fn init(&mut self) -> Result<(), CudaError> {
            let lib = load_system_dll("nvcuda.dll").map_err(CudaError::Unavailable)?;
            macro_rules! load {
                ($name:literal, $ty:ty) => {{
                    let p = match unsafe { resolve_proc(lib, $name) } {
                        Ok(p) => p,
                        Err(e) => {
                            unsafe {
                                let _ = FreeLibrary(lib);
                            }
                            return Err(CudaError::Unavailable(e));
                        }
                    };
                    unsafe { std::mem::transmute::<*const c_void, $ty>(p) }
                }};
            }
            let procs = CudaProcs {
                cu_init: load!("cuInit", FnCuInit),
                cu_driver_get_version: load!("cuDriverGetVersion", FnCuDriverGetVersion),
                cu_device_by_bus_id: load!("cuDeviceGetByPCIBusId", FnCuDeviceGetByPciBusId),
                cu_device_get_name: load!("cuDeviceGetName", FnCuDeviceGetName),
                cu_device_get_attr: load!("cuDeviceGetAttribute", FnCuDeviceGetAttribute),
                cu_ctx_create: load!("cuCtxCreate_v2", FnCuCtxCreate),
                cu_ctx_destroy: load!("cuCtxDestroy_v2", FnCuCtxDestroy),
                cu_mem_alloc_host: load!("cuMemAllocHost_v2", FnCuMemAllocHost),
                cu_mem_free_host: load!("cuMemFreeHost", FnCuMemFreeHost),
                cu_mem_alloc: load!("cuMemAlloc_v2", FnCuMemAlloc),
                cu_mem_free: load!("cuMemFree_v2", FnCuMemFree),
                cu_memcpy_htod: load!("cuMemcpyHtoD_v2", FnCuMemcpyHtoD),
                cu_memcpy_dtoh: load!("cuMemcpyDtoH_v2", FnCuMemcpyDtoH),
                cu_ctx_sync: load!("cuCtxSynchronize", FnCuCtxSynchronize),
                cu_module_load_data: load!("cuModuleLoadData", FnCuModuleLoadData),
                cu_module_unload: load!("cuModuleUnload", FnCuModuleUnload),
                cu_module_get_func: load!("cuModuleGetFunction", FnCuModuleGetFunction),
                cu_launch_kernel: load!("cuLaunchKernel", FnCuLaunchKernel),
            };
            let rc = unsafe { (procs.cu_init)(0) };
            if let Err(err) = check_cu("cuInit", rc) {
                unsafe {
                    let _ = FreeLibrary(lib);
                }
                return Err(err);
            }
            self.lib = Some(lib);
            self.procs = Some(procs);
            self.next_host_id = 1;
            Ok(())
        }

        fn driver_version(&self) -> Result<i32, CudaError> {
            let mut ver = 0i32;
            let rc = unsafe { (self.procs()?.cu_driver_get_version)(&mut ver) };
            check_cu("cuDriverGetVersion", rc)?;
            Ok(ver)
        }

        fn device_by_pci_bus_id(&self, bdf: &str) -> Result<i32, CudaError> {
            let c = CString::new(bdf).map_err(|e| CudaError::Failed(e.to_string()))?;
            let mut dev = 0i32;
            let rc = unsafe { (self.procs()?.cu_device_by_bus_id)(&mut dev, c.as_ptr()) };
            check_cu("cuDeviceGetByPCIBusId", rc)?;
            Ok(dev)
        }

        fn device_name(&self, dev: i32) -> Result<String, CudaError> {
            let mut buf = vec![0u8; 256];
            let rc = unsafe {
                (self.procs()?.cu_device_get_name)(
                    buf.as_mut_ptr() as *mut c_char,
                    buf.len() as i32,
                    dev,
                )
            };
            check_cu("cuDeviceGetName", rc)?;
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            Ok(String::from_utf8_lossy(&buf[..end]).to_string())
        }

        fn compute_capability(&self, dev: i32) -> Result<(i32, i32), CudaError> {
            let procs = self.procs()?;
            let mut maj = 0i32;
            let mut min = 0i32;
            check_cu("cuDeviceGetAttribute(major)", unsafe {
                (procs.cu_device_get_attr)(&mut maj, CU_ATTR_CC_MAJOR, dev)
            })?;
            check_cu("cuDeviceGetAttribute(minor)", unsafe {
                (procs.cu_device_get_attr)(&mut min, CU_ATTR_CC_MINOR, dev)
            })?;
            Ok((maj, min))
        }

        fn create_context(&mut self, dev: i32) -> Result<usize, CudaError> {
            let mut ctx = 0usize;
            let rc = unsafe { (self.procs()?.cu_ctx_create)(&mut ctx, 0, dev) };
            check_cu("cuCtxCreate_v2", rc)?;
            Ok(ctx)
        }

        fn destroy_context(&mut self, ctx: usize) -> Result<(), CudaError> {
            let rc = unsafe { (self.procs()?.cu_ctx_destroy)(ctx) };
            check_cu("cuCtxDestroy_v2", rc)
        }

        fn alloc_host(&mut self, bytes: usize) -> Result<usize, CudaError> {
            if bytes == 0 {
                return Err(CudaError::Failed("zero byte host allocation".to_string()));
            }
            let mut ptr: *mut c_void = std::ptr::null_mut();
            let rc = unsafe { (self.procs()?.cu_mem_alloc_host)(&mut ptr, bytes) };
            check_cu("cuMemAllocHost_v2", rc)?;
            if ptr.is_null() {
                return Err(CudaError::Failed(
                    "cuMemAllocHost_v2 returned null".to_string(),
                ));
            }
            let id = self.next_host_id;
            self.next_host_id += 1;
            self.pinned.insert(id, (ptr as *mut u8, bytes));
            Ok(id)
        }

        fn free_host(&mut self, host: usize) -> Result<(), CudaError> {
            let Some((ptr, _)) = self.pinned.remove(&host) else {
                return Ok(());
            };
            let rc = unsafe { (self.procs()?.cu_mem_free_host)(ptr as *mut c_void) };
            check_cu("cuMemFreeHost", rc)
        }

        fn host_slice_mut(&mut self, host: usize) -> Result<&mut [u8], CudaError> {
            let &(ptr, len) = self
                .pinned
                .get(&host)
                .ok_or_else(|| CudaError::Failed("invalid host handle".to_string()))?;
            Ok(unsafe { std::slice::from_raw_parts_mut(ptr, len) })
        }

        fn alloc_device(&mut self, bytes: usize) -> Result<u64, CudaError> {
            let mut dptr = 0u64;
            let rc = unsafe { (self.procs()?.cu_mem_alloc)(&mut dptr, bytes) };
            check_cu("cuMemAlloc_v2", rc)?;
            Ok(dptr)
        }

        fn free_device(&mut self, dptr: u64) -> Result<(), CudaError> {
            let rc = unsafe { (self.procs()?.cu_mem_free)(dptr) };
            check_cu("cuMemFree_v2", rc)
        }

        fn memcpy_htod(&mut self, dst: u64, src: &[u8]) -> Result<(), CudaError> {
            if src.is_empty() {
                return Ok(());
            }
            let rc = unsafe {
                (self.procs()?.cu_memcpy_htod)(dst, src.as_ptr() as *const c_void, src.len())
            };
            check_cu("cuMemcpyHtoD_v2", rc)
        }

        fn memcpy_dtoh(&mut self, dst: &mut [u8], src: u64) -> Result<(), CudaError> {
            if dst.is_empty() {
                return Ok(());
            }
            let rc = unsafe {
                (self.procs()?.cu_memcpy_dtoh)(dst.as_mut_ptr() as *mut c_void, src, dst.len())
            };
            check_cu("cuMemcpyDtoH_v2", rc)
        }

        fn memcpy_htod_host(
            &mut self,
            dst: u64,
            src_host: usize,
            bytes: usize,
        ) -> Result<(), CudaError> {
            let &(ptr, len) = self
                .pinned
                .get(&src_host)
                .ok_or_else(|| CudaError::Failed("invalid host handle".to_string()))?;
            let copy_len = bytes.min(len);
            let rc = unsafe { (self.procs()?.cu_memcpy_htod)(dst, ptr as *const c_void, copy_len) };
            check_cu("cuMemcpyHtoD_v2", rc)
        }

        fn memcpy_dtoh_host(
            &mut self,
            dst_host: usize,
            src: u64,
            bytes: usize,
        ) -> Result<(), CudaError> {
            let &(ptr, len) = self
                .pinned
                .get(&dst_host)
                .ok_or_else(|| CudaError::Failed("invalid host handle".to_string()))?;
            let copy_len = bytes.min(len);
            let rc = unsafe { (self.procs()?.cu_memcpy_dtoh)(ptr as *mut c_void, src, copy_len) };
            check_cu("cuMemcpyDtoH_v2", rc)
        }

        fn synchronize(&mut self) -> Result<(), CudaError> {
            let rc = unsafe { (self.procs()?.cu_ctx_sync)() };
            check_cu("cuCtxSynchronize", rc)
        }

        fn load_module(&mut self, ptx: &str) -> Result<usize, CudaError> {
            let c = CString::new(ptx).map_err(|e| CudaError::Failed(e.to_string()))?;
            let mut module = 0usize;
            let rc = unsafe {
                (self.procs()?.cu_module_load_data)(&mut module, c.as_ptr() as *const c_void)
            };
            check_cu("cuModuleLoadData", rc)?;
            Ok(module)
        }

        fn unload_module(&mut self, module: usize) -> Result<(), CudaError> {
            let rc = unsafe { (self.procs()?.cu_module_unload)(module) };
            check_cu("cuModuleUnload", rc)
        }

        fn get_function(&mut self, module: usize, name: &str) -> Result<usize, CudaError> {
            let c = CString::new(name).map_err(|e| CudaError::Failed(e.to_string()))?;
            let mut func = 0usize;
            let rc = unsafe { (self.procs()?.cu_module_get_func)(&mut func, module, c.as_ptr()) };
            check_cu("cuModuleGetFunction", rc)?;
            Ok(func)
        }

        fn launch_saxpy(
            &mut self,
            func: usize,
            n: u32,
            d_a: u64,
            d_b: u64,
            d_out: u64,
            alpha: f32,
        ) -> Result<(), CudaError> {
            const BLOCK_X: u32 = 256;
            let grid_x = n.div_ceil(BLOCK_X);
            let mut p_a = d_a;
            let mut p_b = d_b;
            let mut p_out = d_out;
            let mut a_val = alpha;
            let mut n_val = n;
            let mut params: [*mut c_void; 5] = [
                (&mut p_a as *mut u64).cast(),
                (&mut p_b as *mut u64).cast(),
                (&mut p_out as *mut u64).cast(),
                (&mut a_val as *mut f32).cast(),
                (&mut n_val as *mut u32).cast(),
            ];
            let rc = unsafe {
                (self.procs()?.cu_launch_kernel)(
                    func,
                    grid_x,
                    1,
                    1,
                    BLOCK_X,
                    1,
                    1,
                    0,
                    0,
                    params.as_mut_ptr(),
                    std::ptr::null_mut(),
                )
            };
            check_cu("cuLaunchKernel", rc)
        }
    }
}

#[cfg(windows)]
pub use real::RealCudaDriver;

#[cfg(not(windows))]
#[derive(Default)]
pub struct RealCudaDriver;

#[cfg(not(windows))]
impl RealCudaDriver {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(not(windows))]
impl CudaDriver for RealCudaDriver {
    fn init(&mut self) -> Result<(), CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn driver_version(&self) -> Result<i32, CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn device_by_pci_bus_id(&self, _bdf: &str) -> Result<i32, CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn device_name(&self, _dev: i32) -> Result<String, CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn compute_capability(&self, _dev: i32) -> Result<(i32, i32), CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn create_context(&mut self, _dev: i32) -> Result<usize, CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn destroy_context(&mut self, _ctx: usize) -> Result<(), CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn alloc_host(&mut self, _bytes: usize) -> Result<usize, CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn free_host(&mut self, _host: usize) -> Result<(), CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn host_slice_mut(&mut self, _host: usize) -> Result<&mut [u8], CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn alloc_device(&mut self, _bytes: usize) -> Result<u64, CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn free_device(&mut self, _dptr: u64) -> Result<(), CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn memcpy_htod(&mut self, _dst: u64, _src: &[u8]) -> Result<(), CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn memcpy_dtoh(&mut self, _dst: &mut [u8], _src: u64) -> Result<(), CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn memcpy_htod_host(
        &mut self,
        _dst: u64,
        _src_host: usize,
        _bytes: usize,
    ) -> Result<(), CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn memcpy_dtoh_host(
        &mut self,
        _dst_host: usize,
        _src: u64,
        _bytes: usize,
    ) -> Result<(), CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn synchronize(&mut self) -> Result<(), CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn load_module(&mut self, _ptx: &str) -> Result<usize, CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn unload_module(&mut self, _module: usize) -> Result<(), CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn get_function(&mut self, _module: usize, _name: &str) -> Result<usize, CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
    fn launch_saxpy(
        &mut self,
        _func: usize,
        _n: u32,
        _d_a: u64,
        _d_b: u64,
        _d_out: u64,
        _alpha: f32,
    ) -> Result<(), CudaError> {
        Err(CudaError::Unavailable("Windows only".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_config_defaults_and_clamps() {
        let def = normalize_config(BenchConfig {
            bdf: " 01:00.0 ".to_string(),
            size_mb: 0,
            iterations: 0,
            timeout_ms: 0,
            duration_ms: 999_999,
        });
        assert_eq!(def.bdf, "01:00.0");
        assert_eq!(def.size_mb, 64);
        assert_eq!(def.iterations, 5);
        assert_eq!(def.timeout_ms, 15_000);
        assert_eq!(def.duration_ms, 60_000);

        let low = normalize_config(BenchConfig {
            bdf: "0000:01:00.0".to_string(),
            size_mb: 1,
            iterations: 1,
            timeout_ms: 50,
            duration_ms: 0,
        });
        assert_eq!(low.size_mb, 4);
        assert_eq!(low.iterations, 1);
        assert_eq!(low.timeout_ms, 1_000);

        let high = normalize_config(BenchConfig {
            bdf: "0000:01:00.0".to_string(),
            size_mb: 1024,
            iterations: 99,
            timeout_ms: 99_999,
            duration_ms: 500,
        });
        assert_eq!(high.size_mb, 512);
        assert_eq!(high.iterations, 50);
        assert_eq!(high.timeout_ms, 60_000);
    }

    #[test]
    fn normalize_and_validate_bdf_cases() {
        assert_eq!(
            normalize_and_validate_bdf("01:00.0").unwrap(),
            "0000:01:00.0"
        );
        assert_eq!(
            normalize_and_validate_bdf("0000:0A:00.0").unwrap(),
            "0000:0a:00.0"
        );
        assert_eq!(
            normalize_and_validate_bdf("00000000:02:00.0").unwrap(),
            "0000:02:00.0"
        );
        assert_eq!(
            normalize_and_validate_bdf("").unwrap_err(),
            "missing_target_bdf"
        );
        assert!(normalize_and_validate_bdf("not-a-bdf")
            .unwrap_err()
            .contains("invalid_target_bdf"));
        assert!(normalize_and_validate_bdf("0000:01:00.8").is_err());
        assert_eq!(
            normalize_and_validate_bdf("FF:1F.7").unwrap(),
            "0000:ff:1f.7"
        );
        for bad in ["01:20.0", "0000:01:20.0", "00000000:01:ff.7"] {
            assert!(normalize_and_validate_bdf(bad).is_err(), "accepted {bad}");
        }
    }

    #[test]
    fn system_dll_path_restricted() {
        let p = system_dll_path(r"C:\Windows\System32", "nvcuda.dll").unwrap();
        assert_eq!(
            p.to_string_lossy().to_ascii_lowercase(),
            r"c:\windows\system32\nvcuda.dll"
        );
        assert!(system_dll_path("", "nvcuda.dll").is_err());
        assert!(system_dll_path(r"C:\Windows\System32", "../nvcuda.dll").is_err());
    }

    #[test]
    fn success_pinned_and_fp32_correctness() {
        let mut drv = MockCudaDriver::new();
        drv.copy_delay = Duration::from_millis(2);
        let res = run_benchmark(
            &mut drv,
            BenchConfig {
                bdf: "0000:02:00.0".to_string(),
                size_mb: 4,
                iterations: 3,
                timeout_ms: 10_000,
                duration_ms: 0,
            },
        );
        assert_eq!(res.status, "ok", "reason={}", res.reason);
        assert!(res.pinned_host);
        assert!(res.fp32_kernel_ok);
        assert!(res.warmup_included);
        assert_eq!(res.device_name, "NVIDIA CMP 40HX");
        assert_eq!(res.compute_capability, "7.5");
        assert!(res.h2d_bandwidth_gbps > 0.0 && res.d2h_bandwidth_gbps > 0.0);
        assert!(res.h2d_min_gbps <= res.h2d_bandwidth_gbps);
        assert!(res.h2d_bandwidth_gbps <= res.h2d_max_gbps);
        assert!(drv.destroyed_ctx);
        assert_eq!(drv.freed_dev_count, 4);
        assert_eq!(drv.freed_host_count, 1);
        assert_eq!(drv.unloaded_mod_count, 1);
    }

    #[test]
    fn unavailable_dll_returns_unsupported() {
        let mut drv = MockCudaDriver::new();
        drv.init_err = Some(CudaError::Unavailable("missing".to_string()));
        let res = run_benchmark(
            &mut drv,
            BenchConfig {
                bdf: "0000:01:00.0".to_string(),
                ..BenchConfig::default()
            },
        );
        assert_eq!(res.status, "unsupported");
    }

    #[test]
    fn invalid_bdf_and_lookup_error() {
        let mut drv = MockCudaDriver::new();
        let bad = run_benchmark(
            &mut drv,
            BenchConfig {
                bdf: "not-a-bdf".to_string(),
                size_mb: 4,
                iterations: 1,
                ..BenchConfig::default()
            },
        );
        assert_eq!(bad.status, "error");
        assert!(bad.reason.contains("invalid_target_bdf"));

        drv.lookup_err = Some("no device at BDF".to_string());
        let missing = run_benchmark(
            &mut drv,
            BenchConfig {
                bdf: "0000:99:00.0".to_string(),
                ..BenchConfig::default()
            },
        );
        assert_eq!(missing.status, "error");
        assert!(missing.reason.contains("device_lookup_failed"));
    }

    #[test]
    fn pinned_fallback_to_pageable_host() {
        let mut drv = MockCudaDriver::new();
        drv.alloc_host_err = Some("page lock failed".to_string());
        let res = run_benchmark(
            &mut drv,
            BenchConfig {
                bdf: "01:00.0".to_string(),
                size_mb: 4,
                iterations: 2,
                ..BenchConfig::default()
            },
        );
        assert_eq!(res.status, "ok");
        assert!(!res.pinned_host);
        assert_eq!(res.bdf, "0000:01:00.0");
        assert!(res.reason.contains("pinned_host_allocation_failed"));
    }

    #[test]
    fn fp32_mismatch_fails_closed() {
        let mut drv = MockCudaDriver::new();
        drv.corrupt_out = true;
        let res = run_benchmark(
            &mut drv,
            BenchConfig {
                bdf: "0000:01:00.0".to_string(),
                size_mb: 4,
                iterations: 1,
                ..BenchConfig::default()
            },
        );
        assert_eq!(res.status, "error");
        assert!(!res.fp32_kernel_ok);
        assert!(res.reason.contains("fp32_mismatch"));
        assert_eq!(res.fp32_gflops, 0.0);
    }

    #[test]
    fn fp32_nan_and_inf_fail_closed() {
        for bad in [f32::NAN, f32::INFINITY] {
            let mut drv = MockCudaDriver::new();
            drv.non_finite_value = Some(bad);
            let res = run_benchmark(
                &mut drv,
                BenchConfig {
                    bdf: "0000:01:00.0".to_string(),
                    size_mb: 4,
                    iterations: 1,
                    ..BenchConfig::default()
                },
            );
            assert_eq!(res.status, "error");
            assert!(!res.fp32_kernel_ok);
            assert!(res.reason.contains("fp32_non_finite"));
        }
    }

    #[test]
    fn watchdog_timeout_during_copy_and_sustained_load() {
        let mut drv_copy = MockCudaDriver::new();
        drv_copy.copy_delay = Duration::from_millis(260);
        let r_copy = run_benchmark(
            &mut drv_copy,
            BenchConfig {
                bdf: "0000:01:00.0".to_string(),
                size_mb: 4,
                iterations: 10,
                timeout_ms: 1_000,
                duration_ms: 0,
            },
        );
        assert_eq!(r_copy.status, "timeout");
        assert_eq!(r_copy.reason, "watchdog_timeout_during_pcie_copy");

        let mut drv_sus = MockCudaDriver::new();
        drv_sus.sustained_delay = Duration::from_millis(80);
        let r_sus = run_benchmark(
            &mut drv_sus,
            BenchConfig {
                bdf: "0000:01:00.0".to_string(),
                size_mb: 4,
                iterations: 1,
                timeout_ms: 1_000,
                duration_ms: 3_000,
            },
        );
        assert_eq!(r_sus.status, "timeout");
        assert_eq!(r_sus.reason, "watchdog_timeout_during_sustained_load");
    }

    #[test]
    fn sustained_duration_completes_within_budget() {
        let mut drv = MockCudaDriver::new();
        let res = run_benchmark(
            &mut drv,
            BenchConfig {
                bdf: "0000:01:00.0".to_string(),
                size_mb: 4,
                iterations: 2,
                timeout_ms: 5_000,
                duration_ms: 200,
            },
        );
        assert_eq!(res.status, "ok");
        assert!(res.fp32_kernel_ok);
        assert!(res.duration_ms >= 180);
    }
}
