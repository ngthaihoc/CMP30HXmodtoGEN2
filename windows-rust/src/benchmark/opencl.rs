use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::cuda::{
    build_saxpy_vectors, encode_f32_slice, median_f64, normalize_and_validate_bdf, round2, round4,
    verify_fp32_saxpy, SAXPY_ALPHA, SAXPY_ELEM_COUNT, SAXPY_LAUNCHES,
};

pub const NVIDIA_VENDOR_ID: u32 = 0x10DE;
pub const CL_DEVICE_PCI_BUS_ID_NV: u32 = 0x4008;
const FP16_TOLERANCE: f64 = 1e-2;

#[allow(dead_code)]
const FP32_OPENCL_KERNEL_SRC: &str = r#"
__kernel void fp32_saxpy(
    __global const float* a,
    __global const float* b,
    __global float* out,
    const float alpha,
    const uint n
) {
    uint i = get_global_id(0);
    if (i < n) {
        out[i] = fma(alpha, a[i], b[i]);
    }
}
"#;

#[allow(dead_code)]
const FP16_OPENCL_KERNEL_SRC: &str = r#"
#pragma OPENCL EXTENSION cl_khr_fp16 : enable
__kernel void fp16_saxpy(
    __global const half* a,
    __global const half* b,
    __global half* out,
    const float alpha,
    const uint n
) {
    uint i = get_global_id(0);
    if (i < n) {
        half ah = convert_half(alpha);
        out[i] = ah * a[i] + b[i];
    }
}
"#;

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum OpenClError {
    #[error("OpenCL.dll unavailable: {0}")]
    Unavailable(String),
    #[error("{0}")]
    Failed(String),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct OpenClDeviceInfo {
    pub platform_name: String,
    pub platform_vendor: String,
    pub device_name: String,
    pub vendor_id: u32,
    pub pci_bus_id: Option<u8>,
    pub device_version: String,
    pub extensions: String,
    pub compute_units: u32,
    pub max_clock_mhz: u32,
    pub global_mem_mb: u64,
    pub supports_fp16: bool,
}

impl OpenClDeviceInfo {
    pub fn has_extension(&self, ext: &str) -> bool {
        self.extensions.split_whitespace().any(|tok| tok == ext)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OpenClBenchConfig {
    pub target_pci_bus: Option<u8>,
    pub size_mb: u32,
    pub iterations: u32,
    pub timeout_ms: u64,
}

impl Default for OpenClBenchConfig {
    fn default() -> Self {
        Self {
            target_pci_bus: None,
            size_mb: 64,
            iterations: 5,
            timeout_ms: 15_000,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct OpenClBenchResult {
    pub status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub platform_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub device_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pci_bus_id: Option<u8>,
    pub transfer_size_mb: u32,
    pub iterations: u32,
    pub h2d_bandwidth_gbps: f64,
    pub d2h_bandwidth_gbps: f64,
    pub fp32_kernel_ok: bool,
    pub fp32_gflops: f64,
    pub fp32_tflops: f64,
    pub fp16_supported: bool,
    pub fp16_kernel_ok: bool,
    pub fp16_gflops: f64,
    pub fp16_tflops: f64,
    pub duration_ms: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

pub trait OpenClRuntime {
    fn init(&mut self) -> Result<(), OpenClError>;
    fn enumerate_devices(&mut self) -> Result<Vec<OpenClDeviceInfo>, OpenClError>;
    fn open_context(&mut self, device_index: usize) -> Result<(), OpenClError>;
    fn close_context(&mut self);
    fn alloc_buffer(&mut self, bytes: usize) -> Result<usize, OpenClError>;
    fn free_buffer(&mut self, buf: usize) -> Result<(), OpenClError>;
    fn write_buffer(&mut self, buf: usize, data: &[u8]) -> Result<(), OpenClError>;
    fn read_buffer(&mut self, buf: usize, dst: &mut [u8]) -> Result<(), OpenClError>;
    fn finish(&mut self) -> Result<(), OpenClError>;
    fn build_fp32_kernel(&mut self) -> Result<(), OpenClError>;
    fn run_fp32_kernel(
        &mut self,
        a: usize,
        b: usize,
        out: usize,
        alpha: f32,
        n: u32,
    ) -> Result<(), OpenClError>;
    fn build_fp16_kernel(&mut self) -> Result<(), OpenClError>;
    fn run_fp16_kernel(
        &mut self,
        a: usize,
        b: usize,
        out: usize,
        alpha: f32,
        n: u32,
    ) -> Result<(), OpenClError>;
}

pub fn normalize_opencl_config(mut cfg: OpenClBenchConfig) -> OpenClBenchConfig {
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
    cfg
}

pub fn parse_pci_bus_id(bdf: &str) -> Option<u8> {
    let norm = normalize_and_validate_bdf(bdf).ok()?;
    let bus_hex = norm.get(5..7)?;
    u8::from_str_radix(bus_hex, 16).ok()
}

/// Converts IEEE-754 binary32 to binary16 (round-to-nearest-even).
pub fn f32_to_f16(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let mant = bits & 0x007F_FFFF;

    if exp == 255 {
        return if mant != 0 {
            sign | 0x7E00
        } else {
            sign | 0x7C00
        };
    }

    let half_exp = exp - 127 + 15;
    if half_exp >= 31 {
        return sign | 0x7C00;
    }
    if half_exp <= 0 {
        if half_exp < -10 {
            return sign;
        }
        let m = mant | 0x0080_0000;
        let shift = (14 - half_exp) as u32;
        let rounded = m + ((1u32 << (shift - 1)) - 1) + ((m >> shift) & 1);
        return sign | (rounded >> shift) as u16;
    }

    let rounded = mant + 0x0000_0FFF + ((mant >> 13) & 1);
    let mut out_exp = half_exp as u16;
    let mut out_mant = (rounded >> 13) as u16;
    if out_mant == 0x0400 {
        out_mant = 0;
        out_exp += 1;
        if out_exp >= 31 {
            return sign | 0x7C00;
        }
    }
    sign | (out_exp << 10) | out_mant
}

/// Converts IEEE-754 binary16 to binary32.
pub fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits & 0x8000) as u32) << 16;
    let exp = ((bits >> 10) & 0x1F) as u32;
    let mant = (bits & 0x03FF) as u32;

    let out_bits = if exp == 0 {
        if mant == 0 {
            sign
        } else {
            let mut m = mant;
            let mut e = -14i32;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x03FF;
            sign | (((e + 127) as u32) << 23) | (m << 13)
        }
    } else if exp == 31 {
        if mant == 0 {
            sign | 0x7F80_0000
        } else {
            sign | 0x7FC0_0000
        }
    } else {
        sign | ((exp + 112) << 23) | (mant << 13)
    };
    f32::from_bits(out_bits)
}

fn encode_f16_slice(vals: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vals.len() * 2);
    for &v in vals {
        out.extend_from_slice(&f32_to_f16(v).to_le_bytes());
    }
    out
}

fn decode_f16_at(buf: &[u8], idx: usize) -> f32 {
    let off = idx * 2;
    f16_to_f32(u16::from_le_bytes([buf[off], buf[off + 1]]))
}

fn verify_fp16_saxpy(out_bytes: &[u8], a: &[f32], b: &[f32], alpha: f32) -> Result<(), String> {
    for i in 0..a.len() {
        let got = decode_f16_at(out_bytes, i) as f64;
        if !got.is_finite() {
            return Err(format!("fp16_non_finite_at_{i}_got_{got}"));
        }
        let want = (alpha * a[i] + b[i]) as f64;
        if (got - want).abs() > FP16_TOLERANCE {
            return Err(format!("fp16_mismatch_at_{i}_got_{got}_want_{want}"));
        }
    }
    Ok(())
}

/// Runs an isolated OpenCL 1.2 bandwidth + FP32 (+ optional FP16) benchmark on an NVIDIA GPU.
pub fn run_opencl_benchmark(
    rt: &mut dyn OpenClRuntime,
    cfg: OpenClBenchConfig,
) -> OpenClBenchResult {
    let cfg = normalize_opencl_config(cfg);
    let start = Instant::now();
    let deadline = start + Duration::from_millis(cfg.timeout_ms);

    let mut res = OpenClBenchResult {
        status: "error".to_string(),
        transfer_size_mb: cfg.size_mb,
        iterations: cfg.iterations,
        ..OpenClBenchResult::default()
    };

    if let Err(err) = rt.init() {
        if matches!(err, OpenClError::Unavailable(_)) {
            res.status = "unsupported".to_string();
        }
        res.reason = err.to_string();
        res.duration_ms = start.elapsed().as_millis() as u64;
        return res;
    }

    let devices = match rt.enumerate_devices() {
        Ok(d) => d,
        Err(err) => {
            res.reason = format!("device_enum_failed: {err}");
            res.duration_ms = start.elapsed().as_millis() as u64;
            return res;
        }
    };

    let nvidia: Vec<(usize, &OpenClDeviceInfo)> = devices
        .iter()
        .enumerate()
        .filter(|(_, d)| d.vendor_id == NVIDIA_VENDOR_ID)
        .collect();
    if nvidia.is_empty() {
        res.status = "unsupported".to_string();
        res.reason = "no_nvidia_opencl_device".to_string();
        res.duration_ms = start.elapsed().as_millis() as u64;
        return res;
    }

    let (selected_idx, selected) = if let Some(target_bus) = cfg.target_pci_bus {
        let mut matches = nvidia
            .iter()
            .copied()
            .filter(|(_, d)| d.pci_bus_id == Some(target_bus));
        match matches.next() {
            Some(pair) if matches.next().is_none() => pair,
            Some(_) => {
                res.reason = format!("nvidia_device_pci_bus_ambiguous: {target_bus:#04x}");
                res.duration_ms = start.elapsed().as_millis() as u64;
                return res;
            }
            None => {
                res.reason = format!("nvidia_device_pci_bus_not_found: {target_bus:#04x}");
                res.duration_ms = start.elapsed().as_millis() as u64;
                return res;
            }
        }
    } else {
        nvidia[0]
    };

    res.platform_name = selected.platform_name.clone();
    res.device_name = selected.device_name.clone();
    res.pci_bus_id = selected.pci_bus_id;
    let fp16_cap = selected.supports_fp16 || selected.has_extension("cl_khr_fp16");

    if let Err(err) = rt.open_context(selected_idx) {
        res.reason = format!("context_create_failed: {err}");
        res.duration_ms = start.elapsed().as_millis() as u64;
        return res;
    }

    let mut bufs = Vec::with_capacity(7);
    run_opencl_inside_context(rt, &cfg, fp16_cap, deadline, &mut res, &mut bufs);

    for b in bufs.into_iter().rev() {
        let _ = rt.free_buffer(b);
    }
    rt.close_context();
    res.duration_ms = start.elapsed().as_millis() as u64;
    res
}

fn run_opencl_inside_context(
    rt: &mut dyn OpenClRuntime,
    cfg: &OpenClBenchConfig,
    fp16_cap: bool,
    deadline: Instant,
    res: &mut OpenClBenchResult,
    bufs: &mut Vec<usize>,
) {
    let transfer_bytes = (cfg.size_mb as usize) * 1024 * 1024;
    let mut host_buf = vec![0u8; transfer_bytes];
    for i in (0..host_buf.len()).step_by(4096) {
        host_buf[i] = i as u8;
    }
    let bw_buf = match rt.alloc_buffer(transfer_bytes) {
        Ok(b) => {
            bufs.push(b);
            b
        }
        Err(err) => {
            res.reason = format!("buffer_alloc_failed: {err}");
            return;
        }
    };

    if let Err(err) = rt
        .write_buffer(bw_buf, &host_buf)
        .and_then(|_| rt.read_buffer(bw_buf, &mut host_buf))
        .and_then(|_| rt.finish())
    {
        res.reason = format!("warmup_failed: {err}");
        return;
    }

    let mut h2d_rates = Vec::with_capacity(cfg.iterations as usize);
    let mut d2h_rates = Vec::with_capacity(cfg.iterations as usize);
    for _ in 0..cfg.iterations {
        if Instant::now() > deadline {
            res.status = "timeout".to_string();
            res.reason = "watchdog_timeout_during_opencl_copy".to_string();
            return;
        }
        let t0 = Instant::now();
        if let Err(err) = rt.write_buffer(bw_buf, &host_buf).and_then(|_| rt.finish()) {
            res.reason = format!("h2d_failed: {err}");
            return;
        }
        let s0 = t0.elapsed().as_secs_f64();
        if s0 > 0.0 {
            h2d_rates.push(transfer_bytes as f64 / s0 / 1e9);
        }

        let t1 = Instant::now();
        if let Err(err) = rt
            .read_buffer(bw_buf, &mut host_buf)
            .and_then(|_| rt.finish())
        {
            res.reason = format!("d2h_failed: {err}");
            return;
        }
        let s1 = t1.elapsed().as_secs_f64();
        if s1 > 0.0 {
            d2h_rates.push(transfer_bytes as f64 / s1 / 1e9);
        }
    }
    res.h2d_bandwidth_gbps = round2(median_f64(&h2d_rates));
    res.d2h_bandwidth_gbps = round2(median_f64(&d2h_rates));

    let (a_vals, b_vals) = build_saxpy_vectors(SAXPY_ELEM_COUNT);
    let a_f32 = encode_f32_slice(&a_vals);
    let b_f32 = encode_f32_slice(&b_vals);
    let mut out_f32 = vec![0u8; a_f32.len()];

    let (d_a, d_b, d_out) = match (
        rt.alloc_buffer(a_f32.len()),
        rt.alloc_buffer(b_f32.len()),
        rt.alloc_buffer(out_f32.len()),
    ) {
        (Ok(a), Ok(b), Ok(o)) => {
            bufs.extend([a, b, o]);
            (a, b, o)
        }
        (a, b, o) => {
            if let Ok(x) = a {
                bufs.push(x);
            }
            if let Ok(x) = b {
                bufs.push(x);
            }
            if let Ok(x) = o {
                bufs.push(x);
            }
            res.reason = "fp32_buffer_alloc_failed".to_string();
            return;
        }
    };

    if let Err(err) = rt
        .write_buffer(d_a, &a_f32)
        .and_then(|_| rt.write_buffer(d_b, &b_f32))
        .and_then(|_| rt.build_fp32_kernel())
        .and_then(|_| rt.run_fp32_kernel(d_a, d_b, d_out, SAXPY_ALPHA, SAXPY_ELEM_COUNT as u32))
        .and_then(|_| rt.finish())
    {
        res.reason = format!("fp32_setup_failed: {err}");
        return;
    }

    let tk32 = Instant::now();
    for _ in 0..SAXPY_LAUNCHES {
        if Instant::now() > deadline {
            res.status = "timeout".to_string();
            res.reason = "watchdog_timeout_during_fp32_kernel".to_string();
            return;
        }
        if let Err(err) = rt.run_fp32_kernel(d_a, d_b, d_out, SAXPY_ALPHA, SAXPY_ELEM_COUNT as u32)
        {
            res.reason = format!("fp32_kernel_failed: {err}");
            return;
        }
    }
    if let Err(err) = rt.finish() {
        res.reason = format!("fp32_sync_failed: {err}");
        return;
    }
    let s32 = tk32.elapsed().as_secs_f64();

    if let Err(err) = rt.read_buffer(d_out, &mut out_f32) {
        res.reason = format!("fp32_readback_failed: {err}");
        return;
    }
    if let Err(reason) = verify_fp32_saxpy(&out_f32, &a_vals, &b_vals, SAXPY_ALPHA) {
        res.fp32_kernel_ok = false;
        res.reason = reason;
        return;
    }
    res.fp32_kernel_ok = true;
    if s32 > 0.0 {
        let gflops = SAXPY_ELEM_COUNT as f64 * 2.0 * SAXPY_LAUNCHES as f64 / s32 / 1e9;
        res.fp32_gflops = round2(gflops);
        res.fp32_tflops = round4(gflops / 1000.0);
    }

    if fp16_cap {
        res.fp16_supported = true;
        let a_f16 = encode_f16_slice(&a_vals);
        let b_f16 = encode_f16_slice(&b_vals);
        let mut out_f16 = vec![0u8; a_f16.len()];

        let (h_a, h_b, h_out) = match (
            rt.alloc_buffer(a_f16.len()),
            rt.alloc_buffer(b_f16.len()),
            rt.alloc_buffer(out_f16.len()),
        ) {
            (Ok(a), Ok(b), Ok(o)) => {
                bufs.extend([a, b, o]);
                (a, b, o)
            }
            (a, b, o) => {
                if let Ok(x) = a {
                    bufs.push(x);
                }
                if let Ok(x) = b {
                    bufs.push(x);
                }
                if let Ok(x) = o {
                    bufs.push(x);
                }
                res.reason = "fp16_buffer_alloc_failed".to_string();
                return;
            }
        };

        if let Err(err) = rt
            .write_buffer(h_a, &a_f16)
            .and_then(|_| rt.write_buffer(h_b, &b_f16))
            .and_then(|_| rt.build_fp16_kernel())
            .and_then(|_| rt.run_fp16_kernel(h_a, h_b, h_out, SAXPY_ALPHA, SAXPY_ELEM_COUNT as u32))
            .and_then(|_| rt.finish())
        {
            res.reason = format!("fp16_setup_failed: {err}");
            return;
        }

        let tk16 = Instant::now();
        for _ in 0..SAXPY_LAUNCHES {
            if Instant::now() > deadline {
                res.status = "timeout".to_string();
                res.reason = "watchdog_timeout_during_fp16_kernel".to_string();
                return;
            }
            if let Err(err) =
                rt.run_fp16_kernel(h_a, h_b, h_out, SAXPY_ALPHA, SAXPY_ELEM_COUNT as u32)
            {
                res.reason = format!("fp16_kernel_failed: {err}");
                return;
            }
        }
        if let Err(err) = rt.finish() {
            res.reason = format!("fp16_sync_failed: {err}");
            return;
        }
        let s16 = tk16.elapsed().as_secs_f64();

        if let Err(err) = rt.read_buffer(h_out, &mut out_f16) {
            res.reason = format!("fp16_readback_failed: {err}");
            return;
        }
        if let Err(reason) = verify_fp16_saxpy(&out_f16, &a_vals, &b_vals, SAXPY_ALPHA) {
            res.fp16_kernel_ok = false;
            res.reason = reason;
            return;
        }
        res.fp16_kernel_ok = true;
        if s16 > 0.0 {
            let gflops = SAXPY_ELEM_COUNT as f64 * 2.0 * SAXPY_LAUNCHES as f64 / s16 / 1e9;
            res.fp16_gflops = round2(gflops);
            res.fp16_tflops = round4(gflops / 1000.0);
        }
    }

    res.status = "ok".to_string();
}

/// Deterministic mock OpenCL runtime for offline unit/integration tests.
#[derive(Default)]
pub struct MockOpenClRuntime {
    pub init_err: Option<OpenClError>,
    pub devices: Vec<OpenClDeviceInfo>,
    pub corrupt_fp32: bool,
    pub non_finite_fp32: bool,
    pub corrupt_fp16: bool,
    pub copy_delay: Duration,
    pub selected_device: Option<usize>,
    pub context_closed: bool,
    next_buf_id: usize,
    bufs: BTreeMap<usize, Vec<u8>>,
    last_fp32_key: Option<(usize, usize, usize, u32, u32)>,
    last_fp16_key: Option<(usize, usize, usize, u32, u32)>,
    pub freed_buf_count: usize,
}

impl MockOpenClRuntime {
    pub fn new(devices: Vec<OpenClDeviceInfo>) -> Self {
        Self {
            devices,
            next_buf_id: 1,
            ..Self::default()
        }
    }
}

impl OpenClRuntime for MockOpenClRuntime {
    fn init(&mut self) -> Result<(), OpenClError> {
        match &self.init_err {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }

    fn enumerate_devices(&mut self) -> Result<Vec<OpenClDeviceInfo>, OpenClError> {
        Ok(self.devices.clone())
    }

    fn open_context(&mut self, device_index: usize) -> Result<(), OpenClError> {
        if device_index >= self.devices.len() {
            return Err(OpenClError::Failed("invalid device index".to_string()));
        }
        self.selected_device = Some(device_index);
        Ok(())
    }

    fn close_context(&mut self) {
        self.context_closed = true;
    }

    fn alloc_buffer(&mut self, bytes: usize) -> Result<usize, OpenClError> {
        let id = self.next_buf_id;
        self.next_buf_id += 1;
        self.bufs.insert(id, vec![0u8; bytes]);
        Ok(id)
    }

    fn free_buffer(&mut self, buf: usize) -> Result<(), OpenClError> {
        self.bufs.remove(&buf);
        if let Some((a, b, o, _, _)) = self.last_fp32_key {
            if buf == a || buf == b || buf == o {
                self.last_fp32_key = None;
            }
        }
        if let Some((a, b, o, _, _)) = self.last_fp16_key {
            if buf == a || buf == b || buf == o {
                self.last_fp16_key = None;
            }
        }
        self.freed_buf_count += 1;
        Ok(())
    }

    fn write_buffer(&mut self, buf: usize, data: &[u8]) -> Result<(), OpenClError> {
        if !self.copy_delay.is_zero() {
            std::thread::sleep(self.copy_delay);
        }
        if let Some((a, b, o, _, _)) = self.last_fp32_key {
            if buf == a || buf == b || buf == o {
                self.last_fp32_key = None;
            }
        }
        if let Some((a, b, o, _, _)) = self.last_fp16_key {
            if buf == a || buf == b || buf == o {
                self.last_fp16_key = None;
            }
        }
        let dst = self
            .bufs
            .get_mut(&buf)
            .ok_or_else(|| OpenClError::Failed("invalid buffer".to_string()))?;
        let n = dst.len().min(data.len());
        dst[..n].copy_from_slice(&data[..n]);
        Ok(())
    }

    fn read_buffer(&mut self, buf: usize, dst: &mut [u8]) -> Result<(), OpenClError> {
        if !self.copy_delay.is_zero() {
            std::thread::sleep(self.copy_delay);
        }
        let src = self
            .bufs
            .get(&buf)
            .ok_or_else(|| OpenClError::Failed("invalid buffer".to_string()))?;
        let n = dst.len().min(src.len());
        dst[..n].copy_from_slice(&src[..n]);
        Ok(())
    }

    fn finish(&mut self) -> Result<(), OpenClError> {
        Ok(())
    }

    fn build_fp32_kernel(&mut self) -> Result<(), OpenClError> {
        Ok(())
    }

    fn run_fp32_kernel(
        &mut self,
        a: usize,
        b: usize,
        out: usize,
        alpha: f32,
        n: u32,
    ) -> Result<(), OpenClError> {
        let key = (a, b, out, n, alpha.to_bits());
        if self.last_fp32_key == Some(key) {
            return Ok(());
        }
        let mut res = self
            .bufs
            .remove(&out)
            .ok_or_else(|| OpenClError::Failed("missing out".to_string()))?;
        let status = (|| {
            let a_buf = self
                .bufs
                .get(&a)
                .ok_or_else(|| OpenClError::Failed("missing a".to_string()))?;
            let b_buf = self
                .bufs
                .get(&b)
                .ok_or_else(|| OpenClError::Failed("missing b".to_string()))?;
            let count = (n as usize)
                .min(a_buf.len() / 4)
                .min(b_buf.len() / 4)
                .min(res.len() / 4);
            for (i, ((ac, bc), oc)) in a_buf
                .as_chunks::<4>()
                .0
                .iter()
                .zip(b_buf.as_chunks::<4>().0.iter())
                .zip(res.as_chunks_mut::<4>().0.iter_mut())
                .take(count)
                .enumerate()
            {
                let av = f32::from_le_bytes(*ac);
                let bv = f32::from_le_bytes(*bc);
                let val = if self.non_finite_fp32 && i == 10 {
                    f32::NAN
                } else if self.corrupt_fp32 && i == 20 {
                    12_345.0
                } else {
                    alpha * av + bv
                };
                *oc = val.to_le_bytes();
            }
            Ok(())
        })();
        self.bufs.insert(out, res);
        status?;
        self.last_fp32_key = Some(key);
        Ok(())
    }

    fn build_fp16_kernel(&mut self) -> Result<(), OpenClError> {
        Ok(())
    }

    fn run_fp16_kernel(
        &mut self,
        a: usize,
        b: usize,
        out: usize,
        alpha: f32,
        n: u32,
    ) -> Result<(), OpenClError> {
        let key = (a, b, out, n, alpha.to_bits());
        if self.last_fp16_key == Some(key) {
            return Ok(());
        }
        let mut res = self
            .bufs
            .remove(&out)
            .ok_or_else(|| OpenClError::Failed("missing out".to_string()))?;
        let status = (|| {
            let a_buf = self
                .bufs
                .get(&a)
                .ok_or_else(|| OpenClError::Failed("missing a".to_string()))?;
            let b_buf = self
                .bufs
                .get(&b)
                .ok_or_else(|| OpenClError::Failed("missing b".to_string()))?;
            let count = (n as usize)
                .min(a_buf.len() / 2)
                .min(b_buf.len() / 2)
                .min(res.len() / 2);
            for (i, ((ac, bc), oc)) in a_buf
                .as_chunks::<2>()
                .0
                .iter()
                .zip(b_buf.as_chunks::<2>().0.iter())
                .zip(res.as_chunks_mut::<2>().0.iter_mut())
                .take(count)
                .enumerate()
            {
                let av = f16_to_f32(u16::from_le_bytes(*ac));
                let bv = f16_to_f32(u16::from_le_bytes(*bc));
                let val = if self.corrupt_fp16 && i == 15 {
                    999.0
                } else {
                    alpha * av + bv
                };
                *oc = f32_to_f16(val).to_le_bytes();
            }
            Ok(())
        })();
        self.bufs.insert(out, res);
        status?;
        self.last_fp16_key = Some(key);
        Ok(())
    }
}

#[cfg(windows)]
mod real {
    use super::super::cuda::{load_system_dll, resolve_proc};
    use super::*;
    use std::ffi::{c_char, c_void, CString};
    use windows::Win32::Foundation::{FreeLibrary, HMODULE};

    const CL_SUCCESS: i32 = 0;
    const CL_FALSE: u32 = 0;
    const CL_TRUE: u32 = 1;
    const CL_DEVICE_TYPE_GPU: u64 = 1 << 2;
    const CL_PLATFORM_NAME: u32 = 0x0902;
    const CL_PLATFORM_VENDOR: u32 = 0x0903;
    const CL_DEVICE_VENDOR_ID: u32 = 0x1001;
    const CL_DEVICE_MAX_COMPUTE_UNITS: u32 = 0x1002;
    const CL_DEVICE_MAX_CLOCK_FREQUENCY: u32 = 0x100C;
    const CL_DEVICE_GLOBAL_MEM_SIZE: u32 = 0x101F;
    const CL_DEVICE_NAME: u32 = 0x102B;
    const CL_DEVICE_VERSION: u32 = 0x102F;
    const CL_DEVICE_EXTENSIONS: u32 = 0x1030;
    const CL_MEM_READ_WRITE: u64 = 1 << 0;
    const CL_CONTEXT_PLATFORM: isize = 0x1084;

    type ClId = *mut c_void;
    type FnGetPlatformIDs = unsafe extern "system" fn(u32, *mut ClId, *mut u32) -> i32;
    type FnGetPlatformInfo =
        unsafe extern "system" fn(ClId, u32, usize, *mut c_void, *mut usize) -> i32;
    type FnGetDeviceIDs = unsafe extern "system" fn(ClId, u64, u32, *mut ClId, *mut u32) -> i32;
    type FnGetDeviceInfo =
        unsafe extern "system" fn(ClId, u32, usize, *mut c_void, *mut usize) -> i32;
    type FnCreateContext = unsafe extern "system" fn(
        *const isize,
        u32,
        *const ClId,
        Option<extern "system" fn()>,
        *mut c_void,
        *mut i32,
    ) -> ClId;
    type FnReleaseHandle = unsafe extern "system" fn(ClId) -> i32;
    type FnCreateQueue = unsafe extern "system" fn(ClId, ClId, u64, *mut i32) -> ClId;
    type FnCreateBuffer =
        unsafe extern "system" fn(ClId, u64, usize, *mut c_void, *mut i32) -> ClId;
    type FnEnqueueWrite = unsafe extern "system" fn(
        ClId,
        ClId,
        u32,
        usize,
        usize,
        *const c_void,
        u32,
        *const ClId,
        *mut ClId,
    ) -> i32;
    type FnEnqueueRead = unsafe extern "system" fn(
        ClId,
        ClId,
        u32,
        usize,
        usize,
        *mut c_void,
        u32,
        *const ClId,
        *mut ClId,
    ) -> i32;
    type FnCreateProgram =
        unsafe extern "system" fn(ClId, u32, *const *const c_char, *const usize, *mut i32) -> ClId;
    type FnBuildProgram = unsafe extern "system" fn(
        ClId,
        u32,
        *const ClId,
        *const c_char,
        Option<extern "system" fn()>,
        *mut c_void,
    ) -> i32;
    type FnCreateKernel = unsafe extern "system" fn(ClId, *const c_char, *mut i32) -> ClId;
    type FnSetKernelArg = unsafe extern "system" fn(ClId, u32, usize, *const c_void) -> i32;
    type FnEnqueueKernel = unsafe extern "system" fn(
        ClId,
        ClId,
        u32,
        *const usize,
        *const usize,
        *const usize,
        u32,
        *const ClId,
        *mut ClId,
    ) -> i32;

    struct ClProcs {
        get_platform_ids: FnGetPlatformIDs,
        get_platform_info: FnGetPlatformInfo,
        get_device_ids: FnGetDeviceIDs,
        get_device_info: FnGetDeviceInfo,
        create_context: FnCreateContext,
        release_context: FnReleaseHandle,
        create_queue: FnCreateQueue,
        release_queue: FnReleaseHandle,
        create_buffer: FnCreateBuffer,
        release_mem: FnReleaseHandle,
        enqueue_write: FnEnqueueWrite,
        enqueue_read: FnEnqueueRead,
        create_program: FnCreateProgram,
        build_program: FnBuildProgram,
        release_program: FnReleaseHandle,
        create_kernel: FnCreateKernel,
        set_kernel_arg: FnSetKernelArg,
        enqueue_kernel: FnEnqueueKernel,
        release_kernel: FnReleaseHandle,
        finish: FnReleaseHandle,
    }

    fn check_cl(name: &str, code: i32) -> Result<(), OpenClError> {
        if code != CL_SUCCESS {
            Err(OpenClError::Failed(format!(
                "{name} returned CL error {code}"
            )))
        } else {
            Ok(())
        }
    }

    /// Dynamically loads `System32\OpenCL.dll` and invokes raw OpenCL 1.2 C ABI.
    #[derive(Default)]
    pub struct RealOpenClRuntime {
        lib: Option<HMODULE>,
        procs: Option<ClProcs>,
        handles: Vec<(ClId, ClId)>,
        context: Option<ClId>,
        queue: Option<ClId>,
        active_device: Option<ClId>,
        fp32_program: Option<ClId>,
        fp32_kernel: Option<ClId>,
        fp16_program: Option<ClId>,
        fp16_kernel: Option<ClId>,
        next_buf_id: usize,
        buffers: BTreeMap<usize, ClId>,
    }

    impl RealOpenClRuntime {
        pub fn new() -> Self {
            Self::default()
        }

        fn procs(&self) -> Result<&ClProcs, OpenClError> {
            self.procs
                .as_ref()
                .ok_or_else(|| OpenClError::Unavailable("OpenCL not initialized".to_string()))
        }

        fn query_string(query: impl Fn(usize, *mut c_void, *mut usize) -> i32) -> String {
            let mut size = 0usize;
            if query(0, std::ptr::null_mut(), &mut size) != CL_SUCCESS || size == 0 {
                return String::new();
            }
            let mut buf = vec![0u8; size];
            if query(size, buf.as_mut_ptr() as *mut c_void, std::ptr::null_mut()) != CL_SUCCESS {
                return String::new();
            }
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            String::from_utf8_lossy(&buf[..end]).trim().to_string()
        }

        fn build_kernel_from_src(
            &self,
            source: &str,
            name: &str,
        ) -> Result<(ClId, ClId), OpenClError> {
            let procs = self.procs()?;
            let ctx = self
                .context
                .ok_or_else(|| OpenClError::Failed("no active OpenCL context".to_string()))?;
            let dev = self
                .active_device
                .ok_or_else(|| OpenClError::Failed("no active OpenCL device".to_string()))?;
            let c_src = CString::new(source).map_err(|e| OpenClError::Failed(e.to_string()))?;
            let src_ptr = c_src.as_ptr();
            let src_len = source.len();
            let mut err = 0i32;
            let prog = unsafe { (procs.create_program)(ctx, 1, &src_ptr, &src_len, &mut err) };
            check_cl("clCreateProgramWithSource", err)?;
            if prog.is_null() {
                return Err(OpenClError::Failed(
                    "clCreateProgramWithSource returned null".into(),
                ));
            }
            let build_rc = unsafe {
                (procs.build_program)(prog, 1, &dev, std::ptr::null(), None, std::ptr::null_mut())
            };
            if build_rc != CL_SUCCESS {
                unsafe {
                    let _ = (procs.release_program)(prog);
                }
                return Err(OpenClError::Failed(format!(
                    "clBuildProgram({name}) returned CL error {build_rc}"
                )));
            }
            let c_name = CString::new(name).map_err(|e| OpenClError::Failed(e.to_string()))?;
            let kernel = unsafe { (procs.create_kernel)(prog, c_name.as_ptr(), &mut err) };
            if err != CL_SUCCESS || kernel.is_null() {
                unsafe {
                    let _ = (procs.release_program)(prog);
                }
                return Err(OpenClError::Failed(format!(
                    "clCreateKernel({name}) returned CL error {err}"
                )));
            }
            Ok((prog, kernel))
        }

        fn enqueue_saxpy_kernel(
            &self,
            kernel: ClId,
            a: usize,
            b: usize,
            out: usize,
            alpha: f32,
            n: u32,
        ) -> Result<(), OpenClError> {
            let procs = self.procs()?;
            let queue = self
                .queue
                .ok_or_else(|| OpenClError::Failed("no active command queue".to_string()))?;
            let mut ma = *self
                .buffers
                .get(&a)
                .ok_or_else(|| OpenClError::Failed("invalid buffer a".to_string()))?;
            let mut mb = *self
                .buffers
                .get(&b)
                .ok_or_else(|| OpenClError::Failed("invalid buffer b".to_string()))?;
            let mut mo = *self
                .buffers
                .get(&out)
                .ok_or_else(|| OpenClError::Failed("invalid buffer out".to_string()))?;
            let alpha_val = alpha;
            let n_val = n;
            unsafe {
                check_cl(
                    "clSetKernelArg(0)",
                    (procs.set_kernel_arg)(
                        kernel,
                        0,
                        std::mem::size_of::<ClId>(),
                        (&mut ma as *mut ClId).cast(),
                    ),
                )?;
                check_cl(
                    "clSetKernelArg(1)",
                    (procs.set_kernel_arg)(
                        kernel,
                        1,
                        std::mem::size_of::<ClId>(),
                        (&mut mb as *mut ClId).cast(),
                    ),
                )?;
                check_cl(
                    "clSetKernelArg(2)",
                    (procs.set_kernel_arg)(
                        kernel,
                        2,
                        std::mem::size_of::<ClId>(),
                        (&mut mo as *mut ClId).cast(),
                    ),
                )?;
                check_cl(
                    "clSetKernelArg(3)",
                    (procs.set_kernel_arg)(
                        kernel,
                        3,
                        std::mem::size_of::<f32>(),
                        (&alpha_val as *const f32).cast(),
                    ),
                )?;
                check_cl(
                    "clSetKernelArg(4)",
                    (procs.set_kernel_arg)(
                        kernel,
                        4,
                        std::mem::size_of::<u32>(),
                        (&n_val as *const u32).cast(),
                    ),
                )?;
                let local = 256usize;
                let global = (n as usize).div_ceil(local) * local;
                check_cl(
                    "clEnqueueNDRangeKernel",
                    (procs.enqueue_kernel)(
                        queue,
                        kernel,
                        1,
                        std::ptr::null(),
                        &global,
                        &local,
                        0,
                        std::ptr::null(),
                        std::ptr::null_mut(),
                    ),
                )
            }
        }
    }

    impl Drop for RealOpenClRuntime {
        fn drop(&mut self) {
            self.close_context();
            if let Some(lib) = self.lib.take() {
                unsafe {
                    let _ = FreeLibrary(lib);
                }
            }
        }
    }

    impl OpenClRuntime for RealOpenClRuntime {
        fn init(&mut self) -> Result<(), OpenClError> {
            let lib = load_system_dll("OpenCL.dll").map_err(OpenClError::Unavailable)?;
            macro_rules! load {
                ($name:literal, $ty:ty) => {{
                    let p = match unsafe { resolve_proc(lib, $name) } {
                        Ok(p) => p,
                        Err(e) => {
                            unsafe {
                                let _ = FreeLibrary(lib);
                            }
                            return Err(OpenClError::Unavailable(e));
                        }
                    };
                    unsafe { std::mem::transmute::<*const c_void, $ty>(p) }
                }};
            }
            self.procs = Some(ClProcs {
                get_platform_ids: load!("clGetPlatformIDs", FnGetPlatformIDs),
                get_platform_info: load!("clGetPlatformInfo", FnGetPlatformInfo),
                get_device_ids: load!("clGetDeviceIDs", FnGetDeviceIDs),
                get_device_info: load!("clGetDeviceInfo", FnGetDeviceInfo),
                create_context: load!("clCreateContext", FnCreateContext),
                release_context: load!("clReleaseContext", FnReleaseHandle),
                create_queue: load!("clCreateCommandQueue", FnCreateQueue),
                release_queue: load!("clReleaseCommandQueue", FnReleaseHandle),
                create_buffer: load!("clCreateBuffer", FnCreateBuffer),
                release_mem: load!("clReleaseMemObject", FnReleaseHandle),
                enqueue_write: load!("clEnqueueWriteBuffer", FnEnqueueWrite),
                enqueue_read: load!("clEnqueueReadBuffer", FnEnqueueRead),
                create_program: load!("clCreateProgramWithSource", FnCreateProgram),
                build_program: load!("clBuildProgram", FnBuildProgram),
                release_program: load!("clReleaseProgram", FnReleaseHandle),
                create_kernel: load!("clCreateKernel", FnCreateKernel),
                set_kernel_arg: load!("clSetKernelArg", FnSetKernelArg),
                enqueue_kernel: load!("clEnqueueNDRangeKernel", FnEnqueueKernel),
                release_kernel: load!("clReleaseKernel", FnReleaseHandle),
                finish: load!("clFinish", FnReleaseHandle),
            });
            self.lib = Some(lib);
            self.next_buf_id = 1;
            Ok(())
        }

        fn enumerate_devices(&mut self) -> Result<Vec<OpenClDeviceInfo>, OpenClError> {
            let procs = self.procs()?;
            let mut num_platforms = 0u32;
            let rc =
                unsafe { (procs.get_platform_ids)(0, std::ptr::null_mut(), &mut num_platforms) };
            if rc != CL_SUCCESS || num_platforms == 0 {
                return Ok(Vec::new());
            }
            let mut platforms = vec![std::ptr::null_mut(); num_platforms as usize];
            check_cl("clGetPlatformIDs", unsafe {
                (procs.get_platform_ids)(
                    num_platforms,
                    platforms.as_mut_ptr(),
                    std::ptr::null_mut(),
                )
            })?;

            let mut new_handles = Vec::new();
            let mut out = Vec::new();
            for plat in platforms {
                let plat_name = Self::query_string(|sz, ptr, ret| unsafe {
                    (procs.get_platform_info)(plat, CL_PLATFORM_NAME, sz, ptr, ret)
                });
                let plat_vendor = Self::query_string(|sz, ptr, ret| unsafe {
                    (procs.get_platform_info)(plat, CL_PLATFORM_VENDOR, sz, ptr, ret)
                });
                let mut num_devs = 0u32;
                let drc = unsafe {
                    (procs.get_device_ids)(
                        plat,
                        CL_DEVICE_TYPE_GPU,
                        0,
                        std::ptr::null_mut(),
                        &mut num_devs,
                    )
                };
                if drc != CL_SUCCESS || num_devs == 0 {
                    continue;
                }
                let mut devs = vec![std::ptr::null_mut(); num_devs as usize];
                if unsafe {
                    (procs.get_device_ids)(
                        plat,
                        CL_DEVICE_TYPE_GPU,
                        num_devs,
                        devs.as_mut_ptr(),
                        std::ptr::null_mut(),
                    )
                } != CL_SUCCESS
                {
                    continue;
                }
                for dev in devs {
                    let mut vendor_id = 0u32;
                    unsafe {
                        let _ = (procs.get_device_info)(
                            dev,
                            CL_DEVICE_VENDOR_ID,
                            std::mem::size_of::<u32>(),
                            (&mut vendor_id as *mut u32).cast(),
                            std::ptr::null_mut(),
                        );
                    }
                    let mut pci_bus_raw = 0u32;
                    let pci_bus_id = unsafe {
                        if (procs.get_device_info)(
                            dev,
                            CL_DEVICE_PCI_BUS_ID_NV,
                            std::mem::size_of::<u32>(),
                            (&mut pci_bus_raw as *mut u32).cast(),
                            std::ptr::null_mut(),
                        ) == CL_SUCCESS
                        {
                            u8::try_from(pci_bus_raw).ok()
                        } else {
                            None
                        }
                    };
                    let mut cu = 0u32;
                    unsafe {
                        let _ = (procs.get_device_info)(
                            dev,
                            CL_DEVICE_MAX_COMPUTE_UNITS,
                            std::mem::size_of::<u32>(),
                            (&mut cu as *mut u32).cast(),
                            std::ptr::null_mut(),
                        );
                    }
                    let mut clock = 0u32;
                    unsafe {
                        let _ = (procs.get_device_info)(
                            dev,
                            CL_DEVICE_MAX_CLOCK_FREQUENCY,
                            std::mem::size_of::<u32>(),
                            (&mut clock as *mut u32).cast(),
                            std::ptr::null_mut(),
                        );
                    }
                    let mut mem = 0u64;
                    unsafe {
                        let _ = (procs.get_device_info)(
                            dev,
                            CL_DEVICE_GLOBAL_MEM_SIZE,
                            std::mem::size_of::<u64>(),
                            (&mut mem as *mut u64).cast(),
                            std::ptr::null_mut(),
                        );
                    }
                    let device_name = Self::query_string(|sz, ptr, ret| unsafe {
                        (procs.get_device_info)(dev, CL_DEVICE_NAME, sz, ptr, ret)
                    });
                    let device_version = Self::query_string(|sz, ptr, ret| unsafe {
                        (procs.get_device_info)(dev, CL_DEVICE_VERSION, sz, ptr, ret)
                    });
                    let extensions = Self::query_string(|sz, ptr, ret| unsafe {
                        (procs.get_device_info)(dev, CL_DEVICE_EXTENSIONS, sz, ptr, ret)
                    });
                    let supports_fp16 = extensions.split_whitespace().any(|t| t == "cl_khr_fp16");
                    new_handles.push((plat, dev));
                    out.push(OpenClDeviceInfo {
                        platform_name: plat_name.clone(),
                        platform_vendor: plat_vendor.clone(),
                        device_name,
                        vendor_id,
                        pci_bus_id,
                        device_version,
                        extensions,
                        compute_units: cu,
                        max_clock_mhz: clock,
                        global_mem_mb: mem / (1024 * 1024),
                        supports_fp16,
                    });
                }
            }
            self.handles = new_handles;
            Ok(out)
        }

        fn open_context(&mut self, device_index: usize) -> Result<(), OpenClError> {
            let &(plat, dev) = self
                .handles
                .get(device_index)
                .ok_or_else(|| OpenClError::Failed("invalid device index".to_string()))?;
            let procs = self.procs()?;
            let props = [CL_CONTEXT_PLATFORM, plat as isize, 0];
            let mut err = 0i32;
            let ctx = unsafe {
                (procs.create_context)(
                    props.as_ptr(),
                    1,
                    &dev,
                    None,
                    std::ptr::null_mut(),
                    &mut err,
                )
            };
            check_cl("clCreateContext", err)?;
            if ctx.is_null() {
                return Err(OpenClError::Failed(
                    "clCreateContext returned null".to_string(),
                ));
            }
            let queue = unsafe { (procs.create_queue)(ctx, dev, 0, &mut err) };
            if err != CL_SUCCESS || queue.is_null() {
                unsafe {
                    let _ = (procs.release_context)(ctx);
                }
                return Err(OpenClError::Failed(format!(
                    "clCreateCommandQueue returned CL error {err}"
                )));
            }
            self.context = Some(ctx);
            self.queue = Some(queue);
            self.active_device = Some(dev);
            Ok(())
        }

        fn close_context(&mut self) {
            if let Some(procs) = self.procs.as_ref() {
                if let Some(k) = self.fp16_kernel.take() {
                    unsafe {
                        let _ = (procs.release_kernel)(k);
                    }
                }
                if let Some(p) = self.fp16_program.take() {
                    unsafe {
                        let _ = (procs.release_program)(p);
                    }
                }
                if let Some(k) = self.fp32_kernel.take() {
                    unsafe {
                        let _ = (procs.release_kernel)(k);
                    }
                }
                if let Some(p) = self.fp32_program.take() {
                    unsafe {
                        let _ = (procs.release_program)(p);
                    }
                }
                for (_, m) in std::mem::take(&mut self.buffers) {
                    unsafe {
                        let _ = (procs.release_mem)(m);
                    }
                }
                if let Some(q) = self.queue.take() {
                    unsafe {
                        let _ = (procs.release_queue)(q);
                    }
                }
                if let Some(c) = self.context.take() {
                    unsafe {
                        let _ = (procs.release_context)(c);
                    }
                }
            }
            self.active_device = None;
        }

        fn alloc_buffer(&mut self, bytes: usize) -> Result<usize, OpenClError> {
            let procs = self.procs()?;
            let ctx = self
                .context
                .ok_or_else(|| OpenClError::Failed("no active OpenCL context".to_string()))?;
            let mut err = 0i32;
            let mem = unsafe {
                (procs.create_buffer)(
                    ctx,
                    CL_MEM_READ_WRITE,
                    bytes,
                    std::ptr::null_mut(),
                    &mut err,
                )
            };
            check_cl("clCreateBuffer", err)?;
            if mem.is_null() {
                return Err(OpenClError::Failed(
                    "clCreateBuffer returned null".to_string(),
                ));
            }
            let id = self.next_buf_id;
            self.next_buf_id += 1;
            self.buffers.insert(id, mem);
            Ok(id)
        }

        fn free_buffer(&mut self, buf: usize) -> Result<(), OpenClError> {
            let Some(mem) = self.buffers.remove(&buf) else {
                return Ok(());
            };
            let rc = unsafe { (self.procs()?.release_mem)(mem) };
            check_cl("clReleaseMemObject", rc)
        }

        fn write_buffer(&mut self, buf: usize, data: &[u8]) -> Result<(), OpenClError> {
            let procs = self.procs()?;
            let queue = self
                .queue
                .ok_or_else(|| OpenClError::Failed("no active command queue".to_string()))?;
            let mem = *self
                .buffers
                .get(&buf)
                .ok_or_else(|| OpenClError::Failed("invalid buffer".to_string()))?;
            let rc = unsafe {
                (procs.enqueue_write)(
                    queue,
                    mem,
                    CL_TRUE,
                    0,
                    data.len(),
                    data.as_ptr() as *const c_void,
                    0,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                )
            };
            check_cl("clEnqueueWriteBuffer", rc)
        }

        fn read_buffer(&mut self, buf: usize, dst: &mut [u8]) -> Result<(), OpenClError> {
            let procs = self.procs()?;
            let queue = self
                .queue
                .ok_or_else(|| OpenClError::Failed("no active command queue".to_string()))?;
            let mem = *self
                .buffers
                .get(&buf)
                .ok_or_else(|| OpenClError::Failed("invalid buffer".to_string()))?;
            let blocking = if dst.is_empty() { CL_FALSE } else { CL_TRUE };
            let rc = unsafe {
                (procs.enqueue_read)(
                    queue,
                    mem,
                    blocking,
                    0,
                    dst.len(),
                    dst.as_mut_ptr() as *mut c_void,
                    0,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                )
            };
            check_cl("clEnqueueReadBuffer", rc)
        }

        fn finish(&mut self) -> Result<(), OpenClError> {
            let queue = self
                .queue
                .ok_or_else(|| OpenClError::Failed("no active command queue".to_string()))?;
            let rc = unsafe { (self.procs()?.finish)(queue) };
            check_cl("clFinish", rc)
        }

        fn build_fp32_kernel(&mut self) -> Result<(), OpenClError> {
            let (prog, kern) = self.build_kernel_from_src(FP32_OPENCL_KERNEL_SRC, "fp32_saxpy")?;
            self.fp32_program = Some(prog);
            self.fp32_kernel = Some(kern);
            Ok(())
        }

        fn run_fp32_kernel(
            &mut self,
            a: usize,
            b: usize,
            out: usize,
            alpha: f32,
            n: u32,
        ) -> Result<(), OpenClError> {
            let kern = self
                .fp32_kernel
                .ok_or_else(|| OpenClError::Failed("FP32 kernel not built".to_string()))?;
            self.enqueue_saxpy_kernel(kern, a, b, out, alpha, n)
        }

        fn build_fp16_kernel(&mut self) -> Result<(), OpenClError> {
            let (prog, kern) = self.build_kernel_from_src(FP16_OPENCL_KERNEL_SRC, "fp16_saxpy")?;
            self.fp16_program = Some(prog);
            self.fp16_kernel = Some(kern);
            Ok(())
        }

        fn run_fp16_kernel(
            &mut self,
            a: usize,
            b: usize,
            out: usize,
            alpha: f32,
            n: u32,
        ) -> Result<(), OpenClError> {
            let kern = self
                .fp16_kernel
                .ok_or_else(|| OpenClError::Failed("FP16 kernel not built".to_string()))?;
            self.enqueue_saxpy_kernel(kern, a, b, out, alpha, n)
        }
    }
}

#[cfg(windows)]
pub use real::RealOpenClRuntime;

#[cfg(not(windows))]
#[derive(Default)]
pub struct RealOpenClRuntime;

#[cfg(not(windows))]
impl RealOpenClRuntime {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(not(windows))]
impl OpenClRuntime for RealOpenClRuntime {
    fn init(&mut self) -> Result<(), OpenClError> {
        Err(OpenClError::Unavailable("Windows only".to_string()))
    }
    fn enumerate_devices(&mut self) -> Result<Vec<OpenClDeviceInfo>, OpenClError> {
        Err(OpenClError::Unavailable("Windows only".to_string()))
    }
    fn open_context(&mut self, _device_index: usize) -> Result<(), OpenClError> {
        Err(OpenClError::Unavailable("Windows only".to_string()))
    }
    fn close_context(&mut self) {}
    fn alloc_buffer(&mut self, _bytes: usize) -> Result<usize, OpenClError> {
        Err(OpenClError::Unavailable("Windows only".to_string()))
    }
    fn free_buffer(&mut self, _buf: usize) -> Result<(), OpenClError> {
        Err(OpenClError::Unavailable("Windows only".to_string()))
    }
    fn write_buffer(&mut self, _buf: usize, _data: &[u8]) -> Result<(), OpenClError> {
        Err(OpenClError::Unavailable("Windows only".to_string()))
    }
    fn read_buffer(&mut self, _buf: usize, _dst: &mut [u8]) -> Result<(), OpenClError> {
        Err(OpenClError::Unavailable("Windows only".to_string()))
    }
    fn finish(&mut self) -> Result<(), OpenClError> {
        Err(OpenClError::Unavailable("Windows only".to_string()))
    }
    fn build_fp32_kernel(&mut self) -> Result<(), OpenClError> {
        Err(OpenClError::Unavailable("Windows only".to_string()))
    }
    fn run_fp32_kernel(
        &mut self,
        _a: usize,
        _b: usize,
        _out: usize,
        _alpha: f32,
        _n: u32,
    ) -> Result<(), OpenClError> {
        Err(OpenClError::Unavailable("Windows only".to_string()))
    }
    fn build_fp16_kernel(&mut self) -> Result<(), OpenClError> {
        Err(OpenClError::Unavailable("Windows only".to_string()))
    }
    fn run_fp16_kernel(
        &mut self,
        _a: usize,
        _b: usize,
        _out: usize,
        _alpha: f32,
        _n: u32,
    ) -> Result<(), OpenClError> {
        Err(OpenClError::Unavailable("Windows only".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_nvidia(bus: u8, extensions: &str) -> OpenClDeviceInfo {
        OpenClDeviceInfo {
            platform_name: "NVIDIA CUDA".to_string(),
            platform_vendor: "NVIDIA Corporation".to_string(),
            device_name: "NVIDIA CMP 40HX".to_string(),
            vendor_id: NVIDIA_VENDOR_ID,
            pci_bus_id: Some(bus),
            device_version: "OpenCL 3.0 CUDA".to_string(),
            extensions: extensions.to_string(),
            compute_units: 36,
            max_clock_mhz: 1545,
            global_mem_mb: 8192,
            supports_fp16: extensions.split_whitespace().any(|t| t == "cl_khr_fp16"),
        }
    }

    #[test]
    fn f16_roundtrip_and_specials() {
        for v in [0.0f32, 0.5, 2.5, 24.5, -3.25, 1.0] {
            assert_eq!(f16_to_f32(f32_to_f16(v)), v);
        }
        assert!(f16_to_f32(f32_to_f16(f32::NAN)).is_nan());
        assert!(f16_to_f32(f32_to_f16(f32::INFINITY)).is_infinite());
    }

    #[test]
    fn parse_pci_bus_id_cases() {
        assert_eq!(parse_pci_bus_id("0000:02:00.0"), Some(2));
        assert_eq!(parse_pci_bus_id("0a:00.0"), Some(0x0A));
        assert_eq!(parse_pci_bus_id("bad"), None);
        assert_eq!(parse_pci_bus_id("0000:02:20.0"), None);
    }

    #[test]
    fn unavailable_dll_returns_unsupported() {
        let mut rt = MockOpenClRuntime::new(vec![]);
        rt.init_err = Some(OpenClError::Unavailable("missing".to_string()));
        let res = run_opencl_benchmark(&mut rt, OpenClBenchConfig::default());
        assert_eq!(res.status, "unsupported");
    }

    #[test]
    fn no_nvidia_device_returns_unsupported() {
        let intel = OpenClDeviceInfo {
            device_name: "Intel UHD".to_string(),
            vendor_id: 0x8086,
            ..OpenClDeviceInfo::default()
        };
        let mut rt = MockOpenClRuntime::new(vec![intel]);
        let res = run_opencl_benchmark(&mut rt, OpenClBenchConfig::default());
        assert_eq!(res.status, "unsupported");
        assert_eq!(res.reason, "no_nvidia_opencl_device");
    }

    #[test]
    fn fp32_and_fp16_success_with_bus_match() {
        let other = OpenClDeviceInfo {
            vendor_id: 0x8086,
            pci_bus_id: Some(0),
            ..OpenClDeviceInfo::default()
        };
        let dev1 = sample_nvidia(1, "cl_khr_fp16");
        let dev2 = sample_nvidia(5, "cl_khr_fp16 cl_nv_device_attribute_query");
        let mut rt = MockOpenClRuntime::new(vec![other, dev1, dev2]);
        rt.copy_delay = Duration::from_millis(2);
        let res = run_opencl_benchmark(
            &mut rt,
            OpenClBenchConfig {
                target_pci_bus: Some(5),
                size_mb: 4,
                iterations: 2,
                timeout_ms: 10_000,
            },
        );
        assert_eq!(res.status, "ok", "reason={}", res.reason);
        assert_eq!(rt.selected_device, Some(2));
        assert_eq!(res.pci_bus_id, Some(5));
        assert!(res.h2d_bandwidth_gbps > 0.0 && res.d2h_bandwidth_gbps > 0.0);
        assert!(res.fp32_kernel_ok && res.fp32_gflops > 0.0 && res.fp32_tflops >= 0.0);
        assert!(res.fp16_supported && res.fp16_kernel_ok && res.fp16_gflops > 0.0);
        assert!(rt.context_closed);
        assert_eq!(rt.freed_buf_count, 7);
    }

    #[test]
    fn fp32_only_when_fp16_extension_absent() {
        // Substring decoy must not enable FP16.
        let dev = sample_nvidia(2, "cl_khr_fp16_fake cl_nv_device_attribute_query");
        let mut rt = MockOpenClRuntime::new(vec![dev]);
        let res = run_opencl_benchmark(
            &mut rt,
            OpenClBenchConfig {
                target_pci_bus: Some(2),
                size_mb: 4,
                iterations: 1,
                timeout_ms: 10_000,
            },
        );
        assert_eq!(res.status, "ok", "reason={}", res.reason);
        assert!(res.fp32_kernel_ok);
        assert!(!res.fp16_supported);
        assert!(!res.fp16_kernel_ok);
        assert_eq!(res.fp16_gflops, 0.0);
        assert_eq!(rt.freed_buf_count, 4);
    }

    #[test]
    fn numerical_mismatch_and_nan_fail_closed() {
        let mut rt32 = MockOpenClRuntime::new(vec![sample_nvidia(1, "cl_khr_fp16")]);
        rt32.corrupt_fp32 = true;
        let r32 = run_opencl_benchmark(
            &mut rt32,
            OpenClBenchConfig {
                size_mb: 4,
                iterations: 1,
                ..OpenClBenchConfig::default()
            },
        );
        assert_eq!(r32.status, "error");
        assert!(!r32.fp32_kernel_ok);
        assert!(r32.reason.contains("fp32_mismatch"));
        assert_eq!((r32.fp32_gflops, r32.fp32_tflops), (0.0, 0.0));

        let mut rt_nan = MockOpenClRuntime::new(vec![sample_nvidia(1, "cl_khr_fp16")]);
        rt_nan.non_finite_fp32 = true;
        let r_nan = run_opencl_benchmark(
            &mut rt_nan,
            OpenClBenchConfig {
                size_mb: 4,
                iterations: 1,
                ..OpenClBenchConfig::default()
            },
        );
        assert_eq!(r_nan.status, "error");
        assert!(!r_nan.fp32_kernel_ok);
        assert!(r_nan.reason.contains("fp32_non_finite"));

        let mut rt16 = MockOpenClRuntime::new(vec![sample_nvidia(1, "cl_khr_fp16")]);
        rt16.corrupt_fp16 = true;
        let r16 = run_opencl_benchmark(
            &mut rt16,
            OpenClBenchConfig {
                size_mb: 4,
                iterations: 1,
                ..OpenClBenchConfig::default()
            },
        );
        assert_eq!(r16.status, "error");
        assert!(r16.fp32_kernel_ok);
        assert!(r16.fp16_supported);
        assert!(!r16.fp16_kernel_ok);
        assert!(r16.reason.contains("fp16_mismatch"));
        assert_eq!((r16.fp16_gflops, r16.fp16_tflops), (0.0, 0.0));
    }

    #[test]
    fn ambiguous_pci_bus_rejected_before_opening_context() {
        let mut rt = MockOpenClRuntime::new(vec![sample_nvidia(3, ""), sample_nvidia(3, "")]);
        let res = run_opencl_benchmark(
            &mut rt,
            OpenClBenchConfig {
                target_pci_bus: Some(3),
                size_mb: 4,
                iterations: 1,
                ..OpenClBenchConfig::default()
            },
        );
        assert_eq!(res.status, "error");
        assert!(res.reason.contains("ambiguous"));
        assert_eq!(rt.selected_device, None);
    }

    #[test]
    fn pci_bus_mismatch_returns_error() {
        let mut rt = MockOpenClRuntime::new(vec![sample_nvidia(3, "")]);
        let res = run_opencl_benchmark(
            &mut rt,
            OpenClBenchConfig {
                target_pci_bus: Some(9),
                size_mb: 4,
                iterations: 1,
                ..OpenClBenchConfig::default()
            },
        );
        assert_eq!(res.status, "error");
        assert!(res.reason.contains("nvidia_device_pci_bus_not_found"));
    }
}
