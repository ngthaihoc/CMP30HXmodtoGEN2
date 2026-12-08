// Telemetry & Hardware Matrix Visualizer
function telemetryT(key, params, fallback) {
  if (typeof window !== 'undefined' && window.AioI18n && typeof window.AioI18n.t === 'function') {
    return window.AioI18n.t(key, params, fallback);
  }
  if (!params || typeof fallback !== 'string') return fallback;
  return fallback.replace(/\{([a-zA-Z0-9_.-]+)\}/g, (m, k) => (Object.prototype.hasOwnProperty.call(params, k) ? String(params[k]) : m));
}

const Telemetry = {
  lastData: null,

  init() {
    this.initLaneGrid();

    if (window.runtime && window.runtime.EventsOn) {
      window.runtime.EventsOn('telemetry:tick', (data) => {
        this.render(data);
      });
    }
  },

  initLaneGrid() {
    const grid = document.getElementById('lanePinsGrid');
    if (!grid) return;
    grid.innerHTML = '';
    for (let i = 1; i <= 16; i++) {
      const pin = document.createElement('div');
      pin.id = `lanePin_${i}`;
      pin.className = 'lane-pin';
      pin.textContent = i;
      pin.title = telemetryT('aio.hud.lane_inactive', { index: i }, `PCIe Làn #${i}: Chưa kích hoạt`);
      grid.appendChild(pin);
    }
  },

  rerender() {
    if (this.lastData) {
      this.render(this.lastData);
      return;
    }
    const laneCountText = document.getElementById('laneCountText');
    if (laneCountText) {
      laneCountText.textContent = telemetryT('aio.hud.lanes_count', { count: '--' }, '--/16 Làn');
    }
    for (let i = 1; i <= 16; i++) {
      const pin = document.getElementById(`lanePin_${i}`);
      if (pin) {
        pin.title = telemetryT('aio.hud.lane_inactive', { index: i }, `PCIe Làn #${i}: Chưa kích hoạt`);
      }
    }
  },

  render(data) {
    if (!data) return;
    this.lastData = data;

    // 1. Hardware Information
    const gpuBadge = document.getElementById('hudGpuBadge');
    if (gpuBadge) {
      if (data.gpuDetected) {
        gpuBadge.textContent = data.gpuName;
        gpuBadge.style.color = "var(--accent-emerald)";
        gpuBadge.style.borderColor = "var(--accent-emerald)";
      } else {
        gpuBadge.textContent = telemetryT('aio.hud.not_detected', null, "Chưa phát hiện GPU CMP");
        gpuBadge.style.color = "var(--accent-crimson)";
        gpuBadge.style.borderColor = "var(--accent-crimson)";
      }
    }

    const busEl = document.getElementById('specBusId');
    if (busEl) busEl.textContent = data.pciBusId || "--";

    const gspEl = document.getElementById('specGspStatus');
    if (gspEl) {
      if (data.is30HX) {
        gspEl.textContent = telemetryT('aio.hud.gsp_na_30hx', null, "Không áp dụng cho CMP 30HX");
        gspEl.style.color = "var(--accent-emerald)";
      } else if (!data.gpuDetected) {
        gspEl.textContent = telemetryT('aio.hud.gpu_unknown', null, "Chưa xác định GPU");
        gspEl.style.color = "var(--accent-amber)";
      } else {
        gspEl.textContent = data.gspActive
          ? telemetryT('aio.hud.gsp_enabled', null, "Đã bật (GSP-RM)")
          : telemetryT('aio.hud.gsp_disabled', null, "Tắt (CPU-RM)");
        gspEl.style.color = data.gspActive ? "var(--accent-emerald)" : "var(--accent-amber)";
      }
    }

    const mrrsEl = document.getElementById('specMrrsVal');
    if (mrrsEl) {
      mrrsEl.textContent = data.mrrs
        ? telemetryT('aio.hud.mrrs_bytes', { mrrs: data.mrrs }, `${data.mrrs} Bytes`)
        : telemetryT('aio.hud.mrrs_unknown', null, "Chưa biết");
      mrrsEl.style.color = data.mrrs === 512 ? "var(--accent-emerald)" : "var(--accent-amber)";
    }

    const clockTempEl = document.getElementById('specClockTempVal');
    if (clockTempEl) {
      if (data.clockMHz > 0 || data.temperatureC > 0) {
        clockTempEl.textContent = telemetryT(
          'aio.hud.clock_temp_val',
          { clock: data.clockMHz || '--', temp: data.temperatureC || '--' },
          `${data.clockMHz || '--'} MHz / ${data.temperatureC || '--'} °C`
        );
      } else {
        clockTempEl.textContent = telemetryT('aio.hud.idle_mode', null, "Chế độ chờ (Idle)");
      }
    }

    const stratEl = document.getElementById('specStratVal');
    if (stratEl) {
      const stratKeys = ['aio.hud.strat_0', 'aio.hud.strat_1', 'aio.hud.strat_2'];
      const stratDefaults = ["Dùng xong gỡ ngay", "Tự thử lại khi lỗi", "Thường trú (Resident Guard)"];
      const idx = data.driverStrategy;
      stratEl.textContent = (idx >= 0 && idx < stratKeys.length)
        ? telemetryT(stratKeys[idx], null, stratDefaults[idx])
        : telemetryT('aio.hud.strat_default', null, "Mặc định");
    }

    // 2. 16-Lane PCIe Matrix
    const activeLanesCount = (data.lanes || []).filter(Boolean).length;
    const laneCountText = document.getElementById('laneCountText');
    if (laneCountText) {
      laneCountText.textContent = telemetryT('aio.hud.lanes_count', { count: activeLanesCount }, `${activeLanesCount}/16 Làn`);
    }

    for (let i = 1; i <= 16; i++) {
      const pin = document.getElementById(`lanePin_${i}`);
      if (pin) {
        const isActive = data.lanes && data.lanes[i - 1];
        if (isActive) {
          pin.classList.add('active');
          pin.title = telemetryT('aio.hud.lane_active', { index: i, gen: data.linkSpeed || 1 }, `PCIe Làn #${i}: Hoạt động (Gen${data.linkSpeed || 1})`);
        } else {
          pin.classList.remove('active');
          pin.title = telemetryT('aio.hud.lane_inactive', { index: i }, `PCIe Làn #${i}: Chưa kích hoạt`);
        }
      }
    }

    // 3. Bandwidth Throughput & Gauges
    const tpNumber = document.getElementById('throughputNumber');
    const tpSub = document.getElementById('throughputSubtext');
    const gaugeFill = document.getElementById('gaugeFill');
    const boostTag = document.getElementById('boostTag');

    const mb = data.throughputMBs || 0;
    if (tpNumber) {
      if (mb >= 1000) {
        tpNumber.innerHTML = `${(mb / 1000).toFixed(1)} <span class="throughput-unit">GB/s</span>`;
      } else {
        tpNumber.innerHTML = `${mb} <span class="throughput-unit">MB/s</span>`;
      }
    }

    if (tpSub) {
      const unknownTime = telemetryT('aio.hud.unknown_time', null, "Không rõ thời điểm");
      tpSub.textContent = telemetryT(
        'aio.hud.bw_subtext',
        { gen: data.linkSpeed || "?", width: data.linkWidth || "?", time: data.timestamp || unknownTime },
        `Kết quả trước: Gen${data.linkSpeed || "?"} x${data.linkWidth || "?"} · ${data.timestamp || "Không rõ thời điểm"} · Băng thông lý thuyết`
      );
    }

    // Tỉ lệ thanh đo (Gen2 x16 lý thuyết là 8000 MB/s = 100%)
    const pct = Math.min(100, Math.max(0, Math.round((mb / 8000) * 100)));
    if (gaugeFill) {
      gaugeFill.style.width = `${pct}%`;
    }

    if (boostTag) {
      if (data.isGen2 && data.linkSpeed >= 2 && data.linkWidth === 16) {
        boostTag.textContent = telemetryT('aio.hud.boost_max', null, "✓ TỐI ĐA GEN2 x16");
        boostTag.className = "boost-tag max";
      } else {
        boostTag.textContent = data.isGen2
          ? telemetryT('aio.hud.boost_configured', null, "ĐÃ CẤU HÌNH GEN2")
          : telemetryT('aio.hud.boost_none', null, "CHƯA CÓ KẾT QUẢ GEN2");
        boostTag.className = "boost-tag";
      }
    }
  }
};
