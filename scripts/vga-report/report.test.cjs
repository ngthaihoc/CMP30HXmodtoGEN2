'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const {
  validateReport,
  findPii,
  renderSummary,
  identifyGpuProfile,
  getGpuProfileDetails,
  NVIDIA_REQUIRED_FIELDS,
  NVIDIA_EXTENDED_FIELDS,
} = require('./report.cjs');

function makeField(value, source = 'test', unit = null, status = 'ok') {
  return { value, source, unit, status };
}

function makeUnsupportedField(source = 'test', unit = null, status = 'unsupported') {
  return { value: null, source, unit, status };
}

function makeNvidiaBlock({ complete = true, overrides = {} } = {}) {
  const sampleValues = {
    name: makeField('NVIDIA GeForce RTX 2070', 'nvidia-smi'),
    driver_version: makeField('621.01', 'nvidia-smi'),
    vbios_version: makeField('90.06.18.80.06', 'nvidia-smi'),
    'pci.bus_id': makeField('0000:01:00.0', 'nvidia-smi'),
    'pci.device_id': makeField('0x1F0710DE', 'nvidia-smi'),
    'pci.sub_device_id': makeField('0x86701043', 'nvidia-smi'),
    'memory.total': makeField(8192, 'nvidia-smi', 'MiB'),
    compute_cap: makeField('7.5', 'nvidia-smi'),
    'pcie.link.gen.max': makeField(3, 'nvidia-smi', 'gen'),
    'pcie.link.gen.gpucurrent': makeField(3, 'nvidia-smi', 'gen'),
    'pcie.link.width.max': makeField(16, 'nvidia-smi', 'lanes'),
    'pcie.link.width.current': makeField(16, 'nvidia-smi', 'lanes'),
    'temperature.gpu': makeField(35.7, 'nvidia-smi', 'C'),
    'power.draw': makeField(40.04, 'nvidia-smi', 'W'),
    'clocks.sm': makeField(300, 'nvidia-smi', 'MHz'),
    'clocks.mem': makeField(405, 'nvidia-smi', 'MHz'),
    'clocks.max.sm': makeField(2175, 'nvidia-smi', 'MHz'),
    pstate: makeField('P8', 'nvidia-smi'),
  };

  const fields = {};
  const missing = [];
  for (const key of NVIDIA_REQUIRED_FIELDS) {
    fields[key] = overrides[key] || sampleValues[key];
    if (fields[key].status !== 'ok') {
      missing.push(key);
    }
  }

  return {
    complete: missing.length === 0 ? complete : false,
    missing,
    fields,
  };
}

function makeGpu(overrides = {}) {
  return {
    bdf: makeField('0000:01:00.0', 'pnp'),
    vendor_id: makeField('10DE', 'pnp'),
    device_id: makeField('1F07', 'pnp'),
    subsystem_id: makeField('86701043', 'pnp'),
    revision: makeField('A1', 'pnp'),
    name: makeField('NVIDIA GeForce RTX 2070', 'cim'),
    pnp_status: makeField('OK', 'pnp'),
    driver_version: makeField('32.0.16.2101', 'cim'),
    pcie: {
      max_gen: makeField(3, 'pnp', 'gen'),
      current_gen: makeField(3, 'pnp', 'gen'),
      max_width: makeField(16, 'pnp', 'lanes'),
      current_width: makeField(16, 'pnp', 'lanes'),
    },
    ...overrides,
  };
}

function makeValidReport(overrides = {}) {
  return {
    schema_version: 1,
    collector_version: '1.0.0',
    report_id: '11111111-2222-4333-8444-555555555555',
    created_utc: '2026-11-21T07:00:00Z',
    experiment_id: 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee',
    consent: true,
    gpus: [makeGpu()],
    nvidia: makeNvidiaBlock(),
    pcie: {
      max_gen: makeField(3, 'pnp', 'gen'),
      current_gen: makeField(3, 'pnp', 'gen'),
      max_width: makeField(16, 'pnp', 'lanes'),
      current_width: makeField(16, 'pnp', 'lanes'),
    },
    platform: {
      cpu: makeField('AMD Ryzen 5 5600GT', 'cim'),
      mainboard_model: makeField('ASUSTeK COMPUTER INC. TUF GAMING B450M-PRO S', 'cim'),
      bios_version: makeField('4655', 'cim'),
      os_build: makeField('10.0.26100', 'cim'),
    },
    context: {
      mod_state: 'stock',
      riser: 'direct',
      slot: 'cpu_x16',
      stage: 'baseline',
      notes: 'Clean test sample',
    },
    ...overrides,
  };
}

test('validateReport_accepts_unsupported_fields_without_zero', () => {
  const report = makeValidReport({
    nvidia: makeNvidiaBlock({
      overrides: {
        compute_cap: makeUnsupportedField('nvidia-smi'),
        'power.draw': makeUnsupportedField('nvidia-smi', 'W'),
      },
    }),
    pcie: {
      max_gen: makeUnsupportedField('pnp', 'gen'),
      current_gen: makeUnsupportedField('pnp', 'gen'),
      max_width: makeUnsupportedField('pnp', 'lanes'),
      current_width: makeUnsupportedField('pnp', 'lanes'),
    },
  });

  const result = validateReport(report);
  assert.equal(result.ok, true, `Expected valid report, got errors: ${result.errors.join('; ')}`);
  assert.deepEqual(result.errors, []);

  // Using 0 when status is unsupported must be rejected
  const zeroReport = makeValidReport({
    nvidia: makeNvidiaBlock({
      overrides: {
        'power.draw': { value: 0, source: 'nvidia-smi', unit: 'W', status: 'unsupported' },
      },
    }),
  });
  const zeroRes = validateReport(zeroReport);
  assert.equal(zeroRes.ok, false);
});

test('validateReport_rejects_extra_property', () => {
  const report = makeValidReport({ unexpected_root: 'bad' });
  const resRoot = validateReport(report);
  assert.equal(resRoot.ok, false);
  assert.ok(resRoot.errors.some((e) => e.includes('unexpected_root')));

  const nestedExtra = makeValidReport({
    context: {
      mod_state: 'stock',
      riser: 'direct',
      slot: 'cpu_x16',
      stage: 'baseline',
      notes: 'ok',
      extra_context: 123,
    },
  });
  const resNested = validateReport(nestedExtra);
  assert.equal(resNested.ok, false);
  assert.ok(resNested.errors.some((e) => e.includes('extra_context')));
});

test('validateReport_rejects_more_than_16_gpus', () => {
  const gpus = [];
  for (let i = 0; i < 17; i += 1) {
    const hexBus = i.toString(16).padStart(2, '0');
    gpus.push(makeGpu({ bdf: makeField(`0000:${hexBus}:00.0`, 'pnp') }));
  }
  const report = makeValidReport({ gpus });
  const result = validateReport(report);
  assert.equal(result.ok, false);
  assert.ok(result.errors.some((e) => e.includes('16') || e.includes('gpus')));
});

test('findPii_flags_user_path_mac_ipv4', () => {
  const report = makeValidReport({
    context: {
      mod_state: 'modded',
      riser: 'riser',
      slot: 'other',
      stage: 'troubleshooting',
      notes: 'Log at C:\\Users\\ngthaihoc\\Desktop\\log.txt mac 00:1A:2B:3C:4D:5E ip 192.168.1.45',
    },
  });

  const findings = findPii(report);
  assert.ok(findings.includes('path_user'));
  assert.ok(findings.includes('mac'));
  assert.ok(findings.includes('ipv4'));

  const spacedReport = makeValidReport({
    context: {
      mod_state: 'unknown',
      riser: 'unknown',
      slot: 'unknown',
      stage: 'unknown',
      notes: 'UNC \\\\file server\\shared logs\\vga.txt',
    },
  });
  assert.ok(findPii(spacedReport).includes('path_user'));

  // Valid hardware versions like 90.06.18.80.06 or 32.0.16.2101 must NOT trigger ipv4
  const cleanReport = makeValidReport();
  assert.deepEqual(findPii(cleanReport), []);
});

function versionLocations(value) {
  return [
    { gpus: [{ driver_version: value }] },
    { gpus: [{}, { driver_version: value }] },
    { nvidia: { fields: { driver_version: value, vbios_version: value } } },
    { gpus: [{ nvidia: { fields: { driver_version: value, vbios_version: value } } }] },
    { platform: { os_version: value } },
  ];
}

test('findPii_giu_phien_ban_thuan_o_dung_truong_va_metric_value', () => {
  for (const value of ['1.2', '1.2.3', '10.0.31.1', '31.0.15.173', '90.06.18.80.06', '1.2.3.4.5']) {
    for (const field of [value, makeField(value)]) {
      for (const report of versionLocations(field)) {
        assert.deepEqual(findPii(report), [], JSON.stringify(report));
      }
    }
  }
  const report = makeValidReport();
  report.gpus[0].driver_version.value = '31.0.15.173';
  report.nvidia.fields.driver_version.value = '10.0.31.1';
  report.nvidia.fields.vbios_version.value = '90.06.18.80';
  report.gpus[0].nvidia = makeNvidiaBlock();
  report.gpus[0].nvidia.fields.driver_version.value = '10.0.31.1';
  assert.equal(validateReport(report).ok, true);
  assert.deepEqual(findPii(report), []);
  report.platform.os_version = makeField('10.0.31.1');
  assert.equal(validateReport(report).ok, false, 'Không mở rộng schema cho os_version');
});

test('findPii_khong_mien_chuoi_lan_khoang_trang_newline_unicode', () => {
  for (const value of [
    ' 10.0.31.1', '10.0.31.1 ', '10.0.31.1\n', '10.0.31.1\r', '10.0.31.1\r\n',
    '10.0.31.1\u2028', '10.0.31.1\u2029', '10.0.31.1\0', 'ip=10.0.31.1',
    '10.0.31.1 lỗi', '10.0.31.1.2.3', '10.0.31.1.\u0661', '\u0661 10.0.31.1',
  ]) {
    const expected = findPii({ notes: value });
    for (const field of [value, makeField(value)]) {
      for (const report of versionLocations(field)) {
        assert.deepEqual(findPii(report), expected, JSON.stringify(report));
      }
    }
  }
});

test('findPii_khong_mien_object_tuy_y_mang_metadata_log_va_error_report', () => {
  const ip = '10.0.31.1';
  for (const key of ['driver_version', 'os_version', 'vbios_version']) {
    for (const report of [
      { [key]: ip }, { arbitrary: { [key]: ip } }, { context: { [key]: ip } },
      { notes: { [key]: makeField(ip) } }, { log: { [key]: ip } },
      { error_report: { [key]: makeField(ip), raw_error: ip } },
      { gpus: [{ arbitrary: { [key]: ip } }] },
      { nvidia: { extended: { [key]: makeField(ip) } } },
    ]) {
      assert.ok(findPii(report).includes('ipv4'), JSON.stringify(report));
    }
  }
  for (const field of [[ip], [makeField(ip)], { value: [ip] }, { value: { value: ip } },
    makeField('1.2', ip), makeField('1.2', 'test', ip)]) {
    for (const report of versionLocations(field)) {
      assert.ok(findPii(report).includes('ipv4'), JSON.stringify(report));
    }
  }
  for (const report of [
    { context: { notes: ip } }, { error_report: { excerpts: [{ content: ip }] } },
    { 'gpus[0]': { driver_version: ip } },
    { 'nvidia.fields': { driver_version: ip } },
    { nvidia: { fields: { 'driver_version.value': ip } } },
    { platform: { 'os_version\n': ip } },
    { gpus: [{ DRIVER_VERSION: ip }] },
    { gpus: [{ 'driver.version': ip }] },
    { nvidia: { fields: { 'vbios.version': ip } } },
    { platform: { 'os.version': ip } },
  ]) {
    assert.ok(findPii(report).includes('ipv4'), JSON.stringify(report));
  }
});

test('findPii_khong_noi_cac_quy_tac_PII_khac_trong_truong_phien_ban', () => {
  for (const [value, category] of [
    ['C:\\Users\\Test\\a.txt', 'path_user'], ['00:1A:2B:3C:4D:5E', 'mac'],
    ['serial=ABCD1234', 'serial'], ['GPU-12345678-1234-1234-1234-123456789abc', 'uuid_gpu'],
    ['2001:db8::1', 'ipv6'],
  ]) {
    for (const report of versionLocations(makeField(value))) {
      assert.ok(findPii(report).includes(category), JSON.stringify(report));
    }
  }
});

test('findPii_returns_names_not_values', () => {
  const secretPath = 'C:\\Users\\AliceSecretUser\\Documents\\dump.txt';
  const secretMac = 'AA-BB-CC-DD-EE-FF';
  const secretIp = '10.24.56.78';
  const secretUuid = 'GPU-12345678-1234-1234-1234-123456789abc';
  const secretSerial = 'serial=SN123456789012';

  const report = makeValidReport({
    context: {
      mod_state: 'unknown',
      riser: 'unknown',
      slot: 'unknown',
      stage: 'unknown',
      notes: `${secretPath} ${secretMac} ${secretIp} ${secretUuid} ${secretSerial}`,
    },
  });

  const findings = findPii(report);
  const serialized = JSON.stringify(findings);
  for (const needle of ['AliceSecretUser', secretMac, secretIp, secretUuid, 'SN123456789012']) {
    assert.equal(serialized.includes(needle), false, `Must not echo leaked value: ${needle}`);
  }
  assert.deepEqual(
    findings.slice().sort(),
    ['ipv4', 'mac', 'path_user', 'serial', 'uuid_gpu'].sort(),
  );
});

test('renderSummary_escapes_mention_html_link_and_expression', () => {
  const report = makeValidReport({
    context: {
      mod_state: 'modded',
      riser: 'direct',
      slot: 'cpu_x16',
      stage: 'after_unlock',
      notes: 'Ping @admin <script>alert(1)</script> [click](https://evil.example) ${{ secrets.GITHUB_TOKEN }}',
    },
  });

  const summary = renderSummary(report);
  assert.equal(summary.includes('@admin'), false);
  assert.equal(summary.includes('<script>'), false);
  assert.equal(summary.includes('[click](https://evil.example)'), false);
  assert.equal(summary.includes('${{'), false);
  assert.ok(summary.includes('&#64;admin'));
  assert.ok(summary.includes('&lt;script&gt;'));
  assert.ok(summary.includes('&#36;&#123;&#123;'));
});

test('renderSummary_handles_gpu_with_missing_driver', () => {
  const report = makeValidReport({
    gpus: [
      makeGpu({
        pnp_status: makeField('Error (Code 43)', 'pnp'),
        driver_version: makeUnsupportedField('cim'),
      }),
    ],
    nvidia: makeNvidiaBlock({
      overrides: Object.fromEntries(
        NVIDIA_REQUIRED_FIELDS.map((k) => [k, makeUnsupportedField('nvidia-smi', null, 'skipped')]),
      ),
    }),
  });

  const summary = renderSummary(report);
  assert.ok(summary.includes('unsupported'));
  assert.ok(summary.includes('skipped'));
  assert.ok(summary.includes('Error &#40;Code 43&#41;') || summary.includes('Error (Code 43)'));
});

test('renderSummary_handles_noncontiguous_bdf', () => {
  const report = makeValidReport({
    gpus: [
      makeGpu({
        bdf: makeField('0000:00:02.0', 'pnp'),
        vendor_id: makeField('1002', 'pnp'),
        device_id: makeField('1638', 'pnp'),
        name: makeField('AMD Radeon Graphics', 'cim'),
      }),
      makeGpu({
        bdf: makeField('0000:07:00.0', 'pnp'),
        vendor_id: makeField('10DE', 'pnp'),
        device_id: makeField('2189', 'pnp'),
        name: makeField('NVIDIA CMP 30HX', 'cim'),
      }),
    ],
  });

  const summary = renderSummary(report);
  assert.ok(summary.includes('0000:00:02.0'));
  assert.ok(summary.includes('0000:07:00.0'));
  assert.ok(summary.includes('NVIDIA CMP 30HX'));
});

test('findPii_flags_ipv6_without_leaking_values', () => {
  for (const address of [
    '2001:db8:1234:5678:90ab:cdef:1234:5678',
    '2001:db8::1', '::1', '::', 'fe80::1234%12',
    '::ffff:192.0.2.128', '[2001:db8::1]:443',
    'https://[2001:db8::1]/report',
  ]) {
    const report = makeValidReport();
    report.context.notes = `Địa chỉ ${address}, cần xóa.`;
    const findings = findPii(report);
    assert.ok(findings.includes('ipv6'), `Missing IPv6 category for ${address}`);
    assert.equal(JSON.stringify(findings).includes(address), false);
  }
});

test('findPii_does_not_confuse_pci_identifiers_or_versions_with_ipv6', () => {
  for (const notes of [
    '0000:01:00.0', '00000000:07:00.0', '10DE:2189',
    '90.06.18.80.06', '32.0.16.2101', 'abc:def:ghi',
  ]) {
    const report = makeValidReport();
    report.context.notes = notes;
    assert.deepEqual(findPii(report), [], notes);
  }
});

test('identifyGpuProfile_matches_40hxcore_and_leaves_1f06_unknown', () => {
  assert.equal(identifyGpuProfile('10DE', '1F0B'), 'CMP 40HX (TU106)');
  assert.equal(identifyGpuProfile('10de', '2189'), 'CMP 30HX (TU116)');
  assert.equal(identifyGpuProfile('10DE', '1F06'), null);
  assert.equal(identifyGpuProfile('10DE', '1F07'), null);
  assert.equal(identifyGpuProfile(null, '1F0B'), null);
});

test('renderSummary_marks_target_gpu_profile_and_unknown_1f06', () => {
  const report = makeValidReport({
    gpus: [
      makeGpu({
        bdf: makeField('0000:01:00.0', 'pnp'),
        vendor_id: makeField('10DE', 'pnp'),
        device_id: makeField('1F06', 'pnp'),
        name: makeField('NVIDIA GeForce RTX 2060 SUPER', 'cim'),
      }),
      makeGpu({
        bdf: makeField('0000:02:00.0', 'pnp'),
        vendor_id: makeField('10DE', 'pnp'),
        device_id: makeField('1F0B', 'pnp'),
        name: makeField('NVIDIA CMP 40HX', 'cim'),
      }),
    ],
    nvidia: makeNvidiaBlock({
      overrides: {
        name: makeField('NVIDIA CMP 40HX', 'nvidia-smi'),
        'pci.bus_id': makeField('0000:02:00.0', 'nvidia-smi'),
        'pci.device_id': makeField('0x1F0B10DE', 'nvidia-smi'),
      },
    }),
  });

  const summary = renderSummary(report);
  assert.ok(summary.includes('GPU mục tiêu:'));
  assert.ok(summary.includes('0000:02:00.0'));
  assert.ok(summary.includes('CMP 40HX &#40;TU106&#41;') || summary.includes('CMP 40HX (TU106)'));
  assert.ok(summary.includes('(mục tiêu)'));
  assert.ok(summary.includes('chưa nhận diện'));
});

test('renderSummary_normalizes_gen_and_warns_only_on_source_conflict', () => {
  const conflictReport = makeValidReport({
    pcie: {
      max_gen: makeField(3, 'pnp', 'gen'),
      current_gen: makeField(1, 'pnp', 'gen'),
      max_width: makeField(16, 'pnp', 'lanes'),
      current_width: makeField(16, 'pnp', 'lanes'),
    },
  });
  const conflictSummary = renderSummary(conflictReport);
  assert.ok(conflictSummary.includes('Gen1 ×16'));
  assert.ok(conflictSummary.includes('Gen3 ×16'));
  assert.ok(conflictSummary.includes('Cảnh báo'));

  const alignedReport = makeValidReport();
  const alignedSummary = renderSummary(alignedReport);
  assert.ok(alignedSummary.includes('Gen3 ×16'));
  assert.equal(alignedSummary.includes('Cảnh báo:'), false);
});

test('renderSummary_shows_basic_nvidia_count_and_caveat', () => {
  const partialReport = makeValidReport({
    nvidia: makeNvidiaBlock({
      overrides: {
        compute_cap: makeUnsupportedField('nvidia-smi'),
      },
    }),
  });
  const summary = renderSummary(partialReport);
  assert.ok(summary.includes('17/18'));
  assert.ok(summary.includes('Trường NVIDIA cơ bản (nvidia-smi):'));
  assert.ok(summary.includes('không phải đủ dữ liệu nghiên cứu/mod'));
  assert.equal(validateReport(partialReport).ok, true);
});

function makeNvidiaExtendedBlock({ overrides = {} } = {}) {
  const sampleValues = {
    'power.limit': makeField(215, 'nvidia-smi', 'W'),
    'enforced.power.limit': makeField(140, 'nvidia-smi', 'W'),
    'power.default_limit': makeField(215, 'nvidia-smi', 'W'),
    'power.min_limit': makeField(105, 'nvidia-smi', 'W'),
    'power.max_limit': makeField(269, 'nvidia-smi', 'W'),
    'temperature.gpu.tlimit': makeField(45, 'nvidia-smi', 'C'),
    'temperature.memory': makeUnsupportedField('nvidia-smi', 'C'),
    'fan.speed': makeField(30, 'nvidia-smi', '%'),
    'utilization.gpu': makeField(12, 'nvidia-smi', '%'),
    'utilization.memory': makeField(8, 'nvidia-smi', '%'),
    'memory.used': makeField(512, 'nvidia-smi', 'MiB'),
    'memory.free': makeField(7680, 'nvidia-smi', 'MiB'),
    'ecc.mode.current': makeUnsupportedField('nvidia-smi'),
    'clocks_throttle_reasons.active': makeField('0x0000000000000001', 'nvidia-smi'),
    'clocks_throttle_reasons.sw_power_cap': makeField('Not Active', 'nvidia-smi'),
    'clocks_throttle_reasons.hw_slowdown': makeField('Not Active', 'nvidia-smi'),
    'clocks_throttle_reasons.hw_thermal_slowdown': makeField('Not Active', 'nvidia-smi'),
    'clocks_throttle_reasons.hw_power_brake_slowdown': makeField('Not Active', 'nvidia-smi'),
  };
  const extended = {};
  const extended_missing = [];
  for (const key of NVIDIA_EXTENDED_FIELDS) {
    extended[key] = overrides[key] || sampleValues[key];
    if (extended[key].status !== 'ok') {
      extended_missing.push(key);
    }
  }
  return { extended, extended_missing };
}

function makeValidV2Report(overrides = {}) {
  const ext = makeNvidiaExtendedBlock();
  const base = makeValidReport({
    schema_version: 2,
    collector_version: '1.1.0',
    previous_report_id: '22222222-3333-4444-8555-666666666666',
    target_bdf: '0000:01:00.0',
    collection_started_utc: '2026-11-21T07:00:00Z',
    collection_finished_utc: '2026-11-21T07:00:03Z',
    source_timestamps: {
      pnp_utc: '2026-11-21T07:00:01Z',
      cim_utc: '2026-11-21T07:00:01Z',
      nvidia_smi_utc: '2026-11-21T07:00:02Z',
      security_utc: '2026-11-21T07:00:02Z',
    },
    evidence_level: 'reported',
    gpus: [
      makeGpu({
        profile: {
          id: null,
          name: null,
          family: null,
          category: 'unknown',
          target_pcie_gen: null,
          tensor_applicable: 'unknown',
          identity_note: null,
        },
        driver: {
          provider: makeField('NVIDIA', 'pnp'),
          date: makeField('2026-10-19', 'pnp'),
          inf_name: makeField('oem2.inf', 'pnp'),
          service: makeField('nvlddmkm', 'pnp'),
          problem_code: makeField(0, 'pnp'),
          location_path: makeField('PCIROOT(0)#PCI(0101)#PCI(0000)', 'pnp'),
        },
      }),
    ],
    nvidia: {
      ...makeNvidiaBlock(),
      ...ext,
    },
    security: {
      boot_mode: makeField('UEFI', 'windows_env'),
      secure_boot: makeField(false, 'registry'),
      hvci_running: makeField(false, 'cim'),
      test_signing: makeField(false, 'registry'),
    },
    completeness: {
      inventory: { complete: true, status: 'ok', missing: [], reason: '' },
      topology: { complete: false, status: 'partial', missing: ['upstream_root_port', 'tls'], reason: 'P3 read-only PCIe topology helper not in P1' },
      link_idle: { complete: true, status: 'ok', missing: [], reason: '' },
      link_load: { complete: false, status: 'skipped', missing: ['h2d_d2h', 'load_timeseries'], reason: 'P2 load benchmark skipped in basic mode' },
      compute: { complete: false, status: 'skipped', missing: ['cuda_runtime', 'tensor_check'], reason: 'P2 CUDA helper not invoked' },
      stability: { complete: false, status: 'skipped', missing: ['whea_events', 'tdr_events'], reason: 'Stability window requires load mode' },
      comparison: { complete: false, status: 'partial', missing: ['paired_diff'], reason: 'Previous report linked without P2 baseline metrics' },
    },
    legacy_status: {
      present: true,
      source: 'gen2_status',
      status_code: 'GEN2_SUCCESS',
      error_code: 'NONE',
      speed_current: 2,
      width_current: 16,
      tls_target: 2,
      device_id: '2189',
      mrrs_bytes: 512,
      observed_utc: '2026-11-21T06:50:00Z',
    },
    context: {
      mod_state: 'modded',
      mod_type: 'efi',
      riser: 'direct',
      slot: 'cpu_x16',
      stage: 'after_unlock',
      notes: 'Clean P1 v2 sample',
    },
  });
  return { ...base, ...overrides };
}

test('getGpuProfileDetails_covers_p106_p100_cmp_and_p100_name_ambiguity', () => {
  const cmp40 = getGpuProfileDetails('10DE', '1F0B');
  assert.equal(cmp40.name, 'CMP 40HX (TU106)');
  assert.equal(cmp40.target_pcie_gen, 2);
  assert.equal(cmp40.tensor_applicable, 'unverified');

  const cmp30 = getGpuProfileDetails('10DE', '2189');
  assert.equal(cmp30.name, 'CMP 30HX (TU116)');
  assert.equal(cmp30.tensor_applicable, 'no');

  const p106_100 = getGpuProfileDetails('10DE', '1C07');
  assert.equal(p106_100.name, 'P106-100 (GP106)');
  assert.equal(p106_100.category, 'mining');
  assert.equal(p106_100.tensor_applicable, 'no');
  assert.equal(identifyGpuProfile('10DE', '1C07'), 'P106-100 (GP106)');

  const p106_090 = getGpuProfileDetails('10DE', '1C09');
  assert.equal(p106_090.name, 'P106-090 (GP106)');
  assert.equal(p106_090.tensor_applicable, 'no');

  const p100_16 = getGpuProfileDetails('10DE', '15F8');
  assert.equal(p100_16.name, 'Tesla P100 PCIe 16GB (GP100)');
  assert.equal(p100_16.target_pcie_gen, 3);
  assert.equal(p100_16.tensor_applicable, 'no');

  assert.equal(getGpuProfileDetails('10DE', '15F7').name, 'Tesla P100 PCIe 12GB (GP100)');
  assert.equal(getGpuProfileDetails('10DE', '15F9').name, 'Tesla P100 SXM2 (GP100)');

  const ambiguous = getGpuProfileDetails('10DE', '9999', 'NVIDIA P100 Modded');
  assert.equal(ambiguous.name, null);
  assert.equal(ambiguous.category, 'unknown');
  assert.ok(ambiguous.identity_note && ambiguous.identity_note.includes('P100'));
});

test('validateReport_accepts_v2_full_contract_and_rejects_unallowlisted_v2_fields', () => {
  const validV2 = makeValidV2Report();
  const resValid = validateReport(validV2);
  assert.equal(resValid.ok, true, `Expected valid v2 report, got: ${resValid.errors.join('; ')}`);
  assert.deepEqual(findPii(validV2), []);

  const extraSecurity = makeValidV2Report({
    security: { ...validV2.security, extra_sec: makeField('bad') },
  });
  assert.equal(validateReport(extraSecurity).ok, false);

  const extraTimestamps = makeValidV2Report({
    source_timestamps: { ...validV2.source_timestamps, extra_ts: '2026-11-21T07:00:00Z' },
  });
  assert.equal(validateReport(extraTimestamps).ok, false);

  const badEvidence = makeValidV2Report({ evidence_level: 'magical' });
  assert.equal(validateReport(badEvidence).ok, false);

  const missingCompleteness = makeValidV2Report();
  delete missingCompleteness.completeness;
  assert.equal(validateReport(missingCompleteness).ok, false);

  const v1WithV2Field = makeValidReport({ security: validV2.security });
  assert.equal(validateReport(v1WithV2Field).ok, false);
});

test('validateReport_rejects_driver_inf_with_path_or_unallowlisted_legacy_error_code', () => {
  const validV2 = makeValidV2Report();

  const winPathInf = makeValidV2Report({
    gpus: [
      {
        ...validV2.gpus[0],
        driver: {
          ...validV2.gpus[0].driver,
          inf_name: makeField('C:\\Windows\\INF\\oem2.inf', 'pnp'),
        },
      },
    ],
  });
  assert.equal(validateReport(winPathInf).ok, false);

  const slashInf = makeValidV2Report({
    gpus: [
      {
        ...validV2.gpus[0],
        driver: {
          ...validV2.gpus[0].driver,
          inf_name: makeField('dir/oem2.inf', 'pnp'),
        },
      },
    ],
  });
  assert.equal(validateReport(slashInf).ok, false);

  const badLegacyErr = makeValidV2Report({
    legacy_status: {
      ...validV2.legacy_status,
      error_code: 'free text with spaces',
    },
  });
  assert.equal(validateReport(badLegacyErr).ok, false);

  const badLegacyCode = makeValidV2Report({
    legacy_status: {
      ...validV2.legacy_status,
      status_code: 'ARBITRARY_TEXT',
    },
  });
  assert.equal(validateReport(badLegacyCode).ok, false);
});

test('renderSummary_v2_includes_timestamps_security_extended_power_completeness_and_legacy', () => {
  const report = makeValidV2Report();
  const summary = renderSummary(report);
  assert.ok(summary.includes('22222222-3333-4444-8555-666666666666'));
  assert.ok(summary.includes('reported'));
  assert.ok(summary.includes('pnp_utc'));
  assert.ok(summary.includes('nvidia_smi_utc'));
  assert.ok(summary.includes('Secure Boot'));
  assert.ok(summary.includes('HVCI'));
  assert.ok(summary.includes('Test Signing'));
  assert.ok(summary.includes('oem2.inf'));
  assert.ok(summary.includes('enforced.power.limit'));
  assert.ok(summary.includes('140 W'));
  assert.ok(summary.includes('GEN2_SUCCESS'));
  assert.ok(summary.includes('link_load'));
});

test('renderSummary_v2_includes_4_layer_summary_experiment_window_profile_details_and_owner_checklist', () => {
  const cmpProfile = getGpuProfileDetails('10DE', '1F0B');
  const report = makeValidV2Report({
    previous_report_id: null,
    target_bdf: '0000:02:00.0',
    gpus: [
      makeGpu({
        bdf: makeField('0000:00:02.0', 'pnp'),
        vendor_id: makeField('1002', 'pnp'),
        device_id: makeField('1638', 'pnp'),
        name: makeField('AMD Radeon Graphics', 'cim'),
        pcie: {
          max_gen: makeField(3, 'pnp', 'gen'),
          current_gen: makeField(3, 'pnp', 'gen'),
          max_width: makeField(16, 'pnp', 'lanes'),
          current_width: makeField(16, 'pnp', 'lanes'),
        },
        profile: getGpuProfileDetails('1002', '1638', 'AMD Radeon Graphics'),
        driver: {
          provider: makeField('AMD', 'pnp'),
          date: makeField('2026-09-01', 'pnp'),
          inf_name: makeField('oem1.inf', 'pnp'),
          service: makeField('amdkmdag', 'pnp'),
          problem_code: makeField(0, 'pnp'),
          location_path: makeField('PCIROOT(0)#PCI(0801)#PCI(0000)', 'pnp'),
        },
      }),
      makeGpu({
        bdf: makeField('0000:02:00.0', 'pnp'),
        vendor_id: makeField('10DE', 'pnp'),
        device_id: makeField('1F0B', 'pnp'),
        name: makeField('NVIDIA CMP 40HX', 'cim'),
        pcie: {
          max_gen: makeField(3, 'pnp', 'gen'),
          current_gen: makeField(2, 'pnp', 'gen'),
          max_width: makeField(16, 'pnp', 'lanes'),
          current_width: makeField(16, 'pnp', 'lanes'),
        },
        profile: cmpProfile,
        driver: {
          provider: makeField('NVIDIA', 'pnp'),
          date: makeField('2026-10-19', 'pnp'),
          inf_name: makeField('oem2.inf', 'pnp'),
          service: makeField('nvlddmkm', 'pnp'),
          problem_code: makeField(0, 'pnp'),
          location_path: makeField('PCIROOT(0)#PCI(0101)#PCI(0000)', 'pnp'),
        },
      }),
    ],
    nvidia: {
      ...makeNvidiaBlock({
        overrides: {
          name: makeField('NVIDIA CMP 40HX', 'nvidia-smi'),
          'pci.bus_id': makeField('0000:02:00.0', 'nvidia-smi'),
          'pci.device_id': makeField('0x1F0B10DE', 'nvidia-smi'),
        },
      }),
      ...makeNvidiaExtendedBlock(),
    },
  });

  const summary = renderSummary(report);
  assert.ok(summary.includes(report.experiment_id));
  assert.ok(summary.includes('báo cáo đầu tiên trong chuỗi thử nghiệm'));
  assert.ok(summary.includes('2026-11-21T07:00:00Z'));
  assert.ok(summary.includes('2026-11-21T07:00:03Z'));
  assert.ok(summary.includes('Tóm tắt 4 lớp kết luận tách biệt'));
  for (const layerNum of ['1. Nhận diện', '2. Cấu hình', '3. Trạng thái đo', '4. Workload']) {
    const row = summary.split('\n').find((l) => l.includes(layerNum));
    assert.ok(row, `Missing row for ${layerNum}`);
    assert.equal(row.split('|').length - 1, 3, `Row must keep 2 GFM columns (3 pipes): ${row}`);
  }
  assert.ok(summary.includes('TU106'));
  assert.ok(summary.includes('cmp'));
  assert.ok(summary.includes('Gen2'));
  assert.ok(summary.includes('unverified'));
  assert.ok(summary.includes('Gen2 ×16 / Gen3 ×16'));
  assert.ok(summary.includes('Tối đa (nvidia-smi):'));
  assert.ok(summary.includes('Hiện tại (nvidia-smi):'));
  assert.ok(summary.includes('16/18'));
  assert.ok(summary.includes('temperature.memory'));
  assert.ok(summary.includes('ecc.mode.current'));
  assert.ok(summary.includes('Tóm tắt Công suất'));
  assert.ok(summary.includes('Tóm tắt Xung, Nhiệt & VRAM'));
  assert.ok(summary.includes('2189'));
  assert.ok(summary.includes('512'));
  assert.ok(summary.split('\n').includes('### Hồ sơ phần cứng & thử nghiệm cần chủ card bổ sung'));
  assert.ok(summary.includes('<details>'));
  assert.equal(summary.includes('Lưu ý tái lập phép thử'), false);
  assert.equal(summary.includes('Cảnh báo:'), false);

  const reportNoLegacyAndUnknownCtx = makeValidV2Report({
    legacy_status: {
      present: false,
      source: 'none',
      status_code: 'NONE',
      error_code: 'NONE',
      speed_current: null,
      width_current: null,
      tls_target: null,
      device_id: null,
      mrrs_bytes: null,
      observed_utc: null,
    },
    context: {
      mod_state: 'unknown',
      mod_type: 'unknown',
      riser: 'unknown',
      slot: 'unknown',
      stage: 'baseline',
      notes: '',
    },
  });
  const summary2 = renderSummary(reportNoLegacyAndUnknownCtx);
  assert.ok(summary2.includes('present=false'));
  assert.ok(summary2.includes('Lưu ý tái lập phép thử'));
  assert.equal(summary2.includes('Cảnh báo:'), false);
});

test('validateReport_v2_optional_phase2_3_sections_allowlisted_and_rendered', () => {
  const fullV2 = makeValidV2Report({
    evidence_level: 'compared',
    topology: {
      target_bdf: '0000:01:00.0',
      collected_utc: '2026-11-22T02:00:00Z',
      upstream_chain: [
        {
          role: 'endpoint',
          bdf: '0000:01:00.0',
          vendor_id: '10DE',
          device_id: '1F07',
          subsystem_id: '86701043',
          revision: 'A1',
          name: 'NVIDIA GeForce RTX 2070',
          device_type: 'endpoint',
          source: 'pnp',
          status: 'ok',
          max_gen: makeField(3, 'pnp', 'gen'),
          current_gen: makeField(1, 'pnp', 'gen'),
          max_width: makeField(16, 'pnp', 'lanes'),
          current_width: makeField(16, 'pnp', 'lanes'),
        },
        {
          role: 'root_port',
          bdf: null,
          vendor_id: '1022',
          device_id: '1633',
          subsystem_id: '88091043',
          revision: '00',
          name: 'PCI-to-PCI Bridge',
          device_type: 'root_port',
          source: 'pnp',
          status: 'ok',
          max_gen: makeField(null, 'pnp', 'gen', 'unsupported'),
          current_gen: makeField(null, 'pnp', 'gen', 'unsupported'),
          max_width: makeField(null, 'pnp', 'lanes', 'unsupported'),
          current_width: makeField(null, 'pnp', 'lanes', 'unsupported'),
        },
      ],
      root_port: {
        identified: true,
        bdf: null,
        vendor_id: '1022',
        device_id: '1633',
        name: 'PCI-to-PCI Bridge',
        slot_type: 'unknown',
        source: 'pnp',
        reason: 'Đã nhận diện nút cha bridge 1022:1633; loại khe vật lý cần xác nhận',
      },
      aspm: {
        policy_scheme_guid: 'e0e0e0e0-5600-4ec0-9999-000000000001',
        policy_ac: makeField('maximum_power_savings', 'powercfg'),
        policy_dc: makeField('maximum_power_savings', 'powercfg'),
        endpoint_link_control: makeField(null, 'pnp', null, 'unsupported'),
        upstream_link_control: makeField(null, 'pnp', null, 'unsupported'),
        policy_note: 'Chỉ số powercfg phản ánh chính sách Windows; chưa đọc thanh ghi LnkCtl phần cứng.',
      },
      pcie_caps: {
        mps_supported_bytes: makeField(256, 'pnp', 'bytes'),
        mps_current_bytes: makeField(128, 'pnp', 'bytes'),
        mrrs_current_bytes: makeField(512, 'pnp', 'bytes'),
        aer_capable: makeField(true, 'pnp'),
        replay_counter: makeField(0, 'nvidia-smi-xml', 'count'),
        replay_rollover_counter: makeField(0, 'nvidia-smi-xml', 'count'),
        link_gen_host_max: makeField(3, 'nvidia-smi-xml', 'gen'),
        tls_target: makeField(null, 'pnp', 'gen', 'unsupported'),
      },
      rebar: {
        bar1_total_mib: makeField(256, 'nvidia-smi-xml', 'MiB'),
        bar1_used_mib: makeField(2, 'nvidia-smi-xml', 'MiB'),
        bar1_free_mib: makeField(254, 'nvidia-smi-xml', 'MiB'),
        allocated_memory_bars: [
          { index: 0, size_mib: 256, above_4g: false, source: 'cim_memory' },
        ],
        rebar_capability_status: 'unknown',
        rebar_status_reason: 'Chỉ có BAR1 Total từ nvidia-smi; chưa đọc PCIe ReBAR Extended Capability.',
      },
    },
    load_test: {
      status: 'ok',
      reason: 'Idle 1s -> Load 2s -> Recovery 1s completed',
      helper_name: 'vgabench',
      helper_version: '1.0.0',
      target_bdf: '0000:01:00.0',
      started_utc: '2026-11-22T02:00:01Z',
      finished_utc: '2026-11-22T02:00:05Z',
      stop_reason: 'completed',
      schedule: {
        idle_sec: 1,
        load_sec: 2,
        recovery_sec: 1,
        sample_interval_ms: 1000,
        warmup_included: true,
      },
      actual_duration_ms: 4120,
      thresholds: { max_temp_c: 85, max_power_w: 269, timeout_ms: 15000 },
      pcie_bandwidth: {
        method: 'nvcuda_pinned_host',
        pinned_host: true,
        transfer_size_mb: 64,
        iterations: 5,
        h2d_median_gbps: makeField(12.03, 'vgabench', 'GB/s'),
        h2d_min_gbps: makeField(11.8, 'vgabench', 'GB/s'),
        h2d_max_gbps: makeField(12.2, 'vgabench', 'GB/s'),
        d2h_median_gbps: makeField(12.59, 'vgabench', 'GB/s'),
        d2h_min_gbps: makeField(12.1, 'vgabench', 'GB/s'),
        d2h_max_gbps: makeField(12.8, 'vgabench', 'GB/s'),
      },
      compute_test: {
        driver_api_version: 13050,
        compute_capability: '7.5',
        fp32_kernel_name: 'fp32_saxpy',
        fp32_kernel_ok: true,
        fp32_gflops: makeField(41.93, 'vgabench', 'GFLOPS'),
        tensor_check_status: 'skipped',
        tensor_reason: 'Chưa chạy bài thử Tensor chuyên biệt',
      },
      timeseries: {
        total_samples: 3,
        included_samples: 3,
        truncated_to_local: false,
        samples: [
          {
            phase: 'idle',
            rel_ms: 0,
            utc: '2026-11-22T02:00:01Z',
            pcie_gen: 1,
            pcie_width: 16,
            temp_c: 39.5,
            power_w: 38.0,
            clocks_sm_mhz: 300,
            clocks_mem_mhz: 405,
            util_gpu_pct: 0,
            pstate: 'P8',
          },
          {
            phase: 'load',
            rel_ms: 1500,
            utc: '2026-11-22T02:00:02Z',
            pcie_gen: 3,
            pcie_width: 16,
            temp_c: 44.0,
            power_w: 85.2,
            clocks_sm_mhz: 1620,
            clocks_mem_mhz: 7000,
            util_gpu_pct: 48,
            pstate: 'P0',
          },
          {
            phase: 'recovery',
            rel_ms: 3500,
            utc: '2026-11-22T02:00:04Z',
            pcie_gen: 1,
            pcie_width: 16,
            temp_c: 40.2,
            power_w: 41.0,
            clocks_sm_mhz: 300,
            clocks_mem_mhz: 405,
            util_gpu_pct: 1,
            pstate: 'P8',
          },
        ],
      },
    },
    stability: {
      window_started_utc: '2026-11-22T02:00:00Z',
      window_finished_utc: '2026-11-22T02:00:06Z',
      query_status: 'ok',
      query_error: null,
      whea: {
        query_status: 'ok',
        total_in_window: 0,
        pcie_matched_count: 0,
        other_whea_count: 0,
        out_of_window_count: 1,
        events: [],
      },
      tdr: {
        query_status: 'ok',
        provider: 'nvlddmkm',
        total_in_window: 0,
        candidate_tdr_count: 0,
        display_reset_count: 0,
        unattributed_count: 0,
        events: [],
      },
    },
    comparison: {
      status: 'ok',
      previous_report_id: '00000000-0000-4000-8000-000000000001',
      previous_experiment_id: '22222222-3333-4444-8555-666666666666',
      experiment_matched: true,
      gpu_identity_matched: true,
      stage_transition: 'before_unlock -> after_unlock',
      stage_order_valid: true,
      intentional_changes: ['context.mod_state', 'context.stage'],
      confounders: [],
      deltas: [
        {
          metric: 'h2d_median_gbps',
          unit: 'GB/s',
          before: 6.02,
          after: 12.03,
          delta: 6.01,
          compatible: true,
          note: '',
        },
      ],
      reason: 'Đối chứng hợp lệ cùng GPU và cấu hình thử',
    },
  });

  const val = validateReport(fullV2);
  assert.equal(val.ok, true, `Expected full v2 report valid, got: ${val.errors.join('; ')}`);
  assert.deepEqual(findPii(fullV2), []);

  const badTopo = makeValidV2Report({
    topology: { ...fullV2.topology, unexpected: 1 },
  });
  assert.equal(validateReport(badTopo).ok, false);

  const v1Topo = makeValidReport({ topology: fullV2.topology });
  assert.equal(validateReport(v1Topo).ok, false);

  const overSamples = makeValidV2Report({
    load_test: {
      ...fullV2.load_test,
      timeseries: {
        total_samples: 121,
        included_samples: 121,
        truncated_to_local: false,
        samples: Array.from({ length: 121 }, (_, idx) => ({
          ...fullV2.load_test.timeseries.samples[0],
          rel_ms: idx * 1000,
        })),
      },
    },
  });
  assert.equal(validateReport(overSamples).ok, false);

  const summary = renderSummary(fullV2);
  assert.ok(summary.includes('PCI-to-PCI Bridge'));
  assert.ok(summary.includes('maximum_power_savings'));
  assert.ok(summary.includes('512 bytes'));
  assert.ok(summary.includes('256 MiB'));
  assert.ok(summary.includes('12.03 GB/s'));
  assert.ok(summary.includes('41.93 GFLOPS'));
  assert.ok(summary.includes('WHEA'));
  assert.ok(summary.includes('before_unlock -&gt; after_unlock') || summary.includes('before_unlock -> after_unlock'));
  assert.ok(summary.length <= 60000);
});

test('issue19_20_reported_hardware_fixtures_preserve_unknown_rebar', () => {
  const fixtures = [
    {
      issue: 19,
      bdf: '0000:03:00.0',
      subsystem: '408A1458',
      board: 'HUANANZHI X99-8M-T',
      bios: '5.11',
      cpu: 'Intel(R) Xeon(R) CPU E5-2673 v3 @ 2.40GHz',
      boot: 'UEFI',
      pnpName: 'NVIDIA GTX 1660S (30HX) mod by Hieu PC',
      pnpDriverVersion: '27.21.14.6089',
      pnp: { maxGen: 1, currentGen: 1, maxWidth: 16, currentWidth: 16 },
      nvidiaDriverVersion: '460.89',
      nvidiaName: null,
      vbiosVersion: '90.16.58.00.1B',
      nvidia: { maxGen: 1, currentGen: null, maxWidth: 16, currentWidth: 16 },
      rootBdf: '0000:00:03.0',
      rootDeviceId: '2F08',
      rootName: 'Intel Root Port 3 - 2F08',
      legacyCode: 'UNKNOWN',
      legacyError: 'NONE',
      legacySpeed: null,
      legacyWidth: null,
      legacyTls: null,
      legacyDeviceId: null,
      legacyMrrsBytes: null,
      legacyObservedUtc: null,
      hostMaxGen: null,
      memoryTotal: 64,
      memoryUsed: 35,
      memoryFree: 29,
    },
    {
      issue: 20,
      bdf: '0000:01:00.0',
      subsystem: '218910DE',
      board: 'Gigabyte Technology Co., Ltd. Z170M-D3H DDR3-CF',
      bios: 'F20d',
      cpu: 'Genuine Intel(R) CPU 0000 @ 2.00GHz',
      boot: 'Legacy',
      pnpName: 'NVIDIA GeForce GTX 1660 SUPER',
      pnpDriverVersion: '32.0.16.2114',
      pnp: { maxGen: 1, currentGen: 1, maxWidth: 16, currentWidth: 4 },
      nvidiaName: 'NVIDIA CMP 30HX',
      nvidiaDriverVersion: '621.14',
      vbiosVersion: '90.16.58.00.0e',
      nvidia: { maxGen: 1, currentGen: 1, maxWidth: 16, currentWidth: 4 },
      rootBdf: '0000:00:01.0',
      rootDeviceId: '1901',
      rootName: 'PCI-to-PCI Bridge',
      legacyCode: 'DRV_FAIL',
      legacyError: 'THROTTLESTOP_DRIVER_FAILED',
      legacySpeed: 0,
      legacyWidth: 0,
      legacyTls: 0,
      legacyDeviceId: null,
      legacyMrrsBytes: null,
      legacyObservedUtc: null,
      hostMaxGen: 3,
      memoryTotal: 64,
      memoryUsed: 2,
      memoryFree: 62,
    },
  ];

  for (const fixture of fixtures) {
    const unreportedNvidiaFields = Object.fromEntries(
      NVIDIA_REQUIRED_FIELDS.map((key) => [key, makeUnsupportedField('issue_report')]),
    );
    const report = makeValidV2Report({
      target_bdf: fixture.bdf,
      evidence_level: 'reported',
      gpus: [makeGpu({
        bdf: makeField(fixture.bdf, 'pnp'),
        vendor_id: makeField('10DE', 'pnp'),
        device_id: makeField('2189', 'pnp'),
        subsystem_id: makeField(fixture.subsystem, 'pnp'),
        revision: makeField('A1', 'pnp'),
        name: makeField(fixture.pnpName, 'pnp'),
        driver_version: makeField(fixture.pnpDriverVersion, 'cim'),
        pcie: {
          max_gen: makeField(fixture.pnp.maxGen, 'pnp', 'gen'),
          current_gen: makeField(fixture.pnp.currentGen, 'pnp', 'gen'),
          max_width: makeField(fixture.pnp.maxWidth, 'pnp', 'lanes'),
          current_width: makeField(fixture.pnp.currentWidth, 'pnp', 'lanes'),
        },
      })],
      nvidia: makeNvidiaBlock({
        overrides: {
          ...unreportedNvidiaFields,
          name: fixture.nvidiaName === null
            ? makeUnsupportedField('nvidia-smi')
            : makeField(fixture.nvidiaName, 'nvidia-smi'),
          driver_version: makeField(fixture.nvidiaDriverVersion, 'nvidia-smi'),
          vbios_version: makeField(fixture.vbiosVersion, 'nvidia-smi'),
          'pci.bus_id': makeField(fixture.bdf, 'nvidia-smi'),
          'pci.device_id': makeField('0x218910DE', 'nvidia-smi'),
          'pci.sub_device_id': makeField(`0x${fixture.subsystem}`, 'nvidia-smi'),
          'memory.total': makeField(6144, 'nvidia-smi', 'MiB'),
          compute_cap: makeUnsupportedField('nvidia-smi'),
          'pcie.link.gen.max': makeField(fixture.nvidia.maxGen, 'nvidia-smi', 'gen'),
          'pcie.link.gen.gpucurrent': fixture.nvidia.currentGen === null
            ? makeUnsupportedField('nvidia-smi', 'gen')
            : makeField(fixture.nvidia.currentGen, 'nvidia-smi', 'gen'),
          'pcie.link.width.max': makeField(fixture.nvidia.maxWidth, 'nvidia-smi', 'lanes'),
          'pcie.link.width.current': makeField(fixture.nvidia.currentWidth, 'nvidia-smi', 'lanes'),
        },
      }),
      platform: {
        cpu: makeField(fixture.cpu, 'cim'),
        mainboard_model: makeField(fixture.board, 'cim'),
        bios_version: makeField(fixture.bios, 'cim'),
        os_build: makeField(fixture.issue === 19 ? '10.0.19045' : '10.0.17763', 'cim'),
      },
      security: {
        boot_mode: makeField(fixture.boot, 'windows_env'),
        secure_boot: makeUnsupportedField('registry'),
        hvci_running: makeField(false, 'cim'),
        test_signing: makeField(false, 'registry'),
      },
      legacy_status: {
        present: true,
        source: 'gen2_status',
        status_code: fixture.legacyCode,
        error_code: fixture.legacyError,
        speed_current: fixture.legacySpeed,
        width_current: fixture.legacyWidth,
        tls_target: fixture.legacyTls,
        device_id: fixture.legacyDeviceId,
        mrrs_bytes: fixture.legacyMrrsBytes,
        observed_utc: fixture.legacyObservedUtc,
      },
      topology: {
        target_bdf: fixture.bdf,
        collected_utc: '2026-12-08T13:42:58Z',
        upstream_chain: [],
        root_port: {
          identified: true,
          bdf: fixture.rootBdf,
          vendor_id: '8086',
          device_id: fixture.rootDeviceId,
          name: fixture.rootName,
          slot_type: 'unknown',
          source: 'pnp',
          reason: 'Issue hardware report; physical slot details unknown',
        },
        aspm: {
          policy_scheme_guid: null,
          policy_ac: makeUnsupportedField('issue_report'),
          policy_dc: makeUnsupportedField('issue_report'),
          endpoint_link_control: makeUnsupportedField('issue_report'),
          upstream_link_control: makeUnsupportedField('issue_report'),
          policy_note: 'Not included in issue hardware evidence.',
        },
        pcie_caps: {
          mps_supported_bytes: makeUnsupportedField('issue_report', 'bytes'),
          mps_current_bytes: makeUnsupportedField('issue_report', 'bytes'),
          mrrs_current_bytes: makeUnsupportedField('issue_report', 'bytes'),
          aer_capable: makeUnsupportedField('issue_report'),
          replay_counter: makeUnsupportedField('issue_report', 'count'),
          replay_rollover_counter: makeUnsupportedField('issue_report', 'count'),
          link_gen_host_max: fixture.hostMaxGen === null
            ? makeUnsupportedField('issue_report', 'gen')
            : makeField(fixture.hostMaxGen, 'nvidia-smi-xml', 'gen'),
          tls_target: makeUnsupportedField('issue_report', 'gen'),
        },
        rebar: {
          bar1_total_mib: makeField(fixture.memoryTotal, 'nvidia-smi', 'MiB'),
          bar1_used_mib: makeField(fixture.memoryUsed, 'nvidia-smi', 'MiB'),
          bar1_free_mib: makeField(fixture.memoryFree, 'nvidia-smi', 'MiB'),
          allocated_memory_bars: [],
          rebar_capability_status: 'unknown',
          rebar_status_reason: 'Issue reports BAR1 only; PCIe ReBAR capability was not read.',
        },
      },
    });

    const result = validateReport(report);
    assert.equal(result.ok, true, `Issue #${fixture.issue}: ${result.errors.join('; ')}`);
    assert.equal(report.evidence_level, 'reported');
    assert.equal(report.target_bdf, fixture.bdf);
    assert.equal(report.topology.rebar.bar1_total_mib.value, fixture.memoryTotal);
    assert.equal(report.topology.rebar.rebar_capability_status, 'unknown');
    assert.equal(report.security.boot_mode.value, fixture.boot);
    assert.equal(report.legacy_status.status_code, fixture.legacyCode);
    assert.equal(report.legacy_status.error_code, fixture.legacyError);
    assert.equal(report.gpus[0].bdf.value, fixture.bdf);
    assert.equal(report.nvidia.fields.name.value, fixture.nvidiaName);
    assert.equal(report.gpus[0].subsystem_id.value, fixture.subsystem);
    assert.equal(report.gpus[0].name.value, fixture.pnpName);
    assert.equal(report.gpus[0].driver_version.value, fixture.pnpDriverVersion);
    assert.equal(report.platform.cpu.value, fixture.cpu);
    assert.equal(report.platform.bios_version.value, fixture.bios);
    assert.equal(report.nvidia.fields.driver_version.value, fixture.nvidiaDriverVersion);
    assert.equal(report.nvidia.fields.vbios_version.value, fixture.vbiosVersion);
    assert.equal(report.nvidia.fields['pci.bus_id'].value, fixture.bdf);
    assert.equal(report.gpus[0].pcie.max_gen.value, fixture.pnp.maxGen);
    assert.equal(report.gpus[0].pcie.current_gen.value, fixture.pnp.currentGen);
    assert.equal(report.gpus[0].pcie.max_width.value, fixture.pnp.maxWidth);
    assert.equal(report.gpus[0].pcie.current_width.value, fixture.pnp.currentWidth);
    assert.equal(report.nvidia.fields['pcie.link.gen.max'].value, fixture.nvidia.maxGen);
    assert.equal(report.nvidia.fields['pcie.link.gen.gpucurrent'].value, fixture.nvidia.currentGen);
    assert.equal(report.nvidia.fields['pcie.link.gen.gpucurrent'].status, fixture.nvidia.currentGen === null ? 'unsupported' : 'ok');
    assert.equal(report.nvidia.fields['pcie.link.width.max'].value, fixture.nvidia.maxWidth);
    assert.equal(report.nvidia.fields['compute_cap'].status, 'unsupported');
    assert.equal(report.nvidia.fields['pcie.link.width.current'].value, fixture.nvidia.currentWidth);
    assert.equal(report.legacy_status.speed_current, fixture.legacySpeed);
    assert.equal(report.legacy_status.width_current, fixture.legacyWidth);
    assert.equal(report.legacy_status.tls_target, fixture.legacyTls);
    assert.equal(report.legacy_status.device_id, fixture.legacyDeviceId);
    assert.equal(report.legacy_status.mrrs_bytes, fixture.legacyMrrsBytes);
    assert.equal(report.legacy_status.observed_utc, fixture.legacyObservedUtc);
    assert.equal(report.topology.root_port.bdf, fixture.rootBdf);
    assert.equal(report.topology.root_port.device_id, fixture.rootDeviceId);
    assert.equal(report.topology.pcie_caps.mps_supported_bytes.status, 'unsupported');
    assert.equal(report.topology.pcie_caps.mps_current_bytes.status, 'unsupported');
    assert.equal(report.topology.pcie_caps.mrrs_current_bytes.status, 'unsupported');
    assert.equal(report.topology.pcie_caps.link_gen_host_max.value, fixture.hostMaxGen);
    assert.equal(report.topology.rebar.bar1_used_mib.value, fixture.memoryUsed);
    assert.equal(report.topology.rebar.bar1_free_mib.value, fixture.memoryFree);

    const summary = renderSummary(report);
    assert.ok(summary.includes(fixture.board));
    assert.ok(summary.includes('BAR1 Total=64 MiB'));
    assert.ok(summary.includes('ReBAR=`unknown`'));
    assert.ok(summary.includes('Mức bằng chứng: `reported`'));
  }
});

test('findPii_flags_prefixed_ipv6_without_breaking_bdf_or_cpp_colons', () => {
  for (const text of [
    'IPv6:2001:db8::1',
    'ip:fe80::1234',
    'addr:::1',
    'host:::1',
    'cafe:1:2:3:4:5:6:7::',
  ]) {
    const report = makeValidReport();
    report.context.notes = text;
    const findings = findPii(report);
    assert.ok(findings.includes('ipv6'), `Expected ipv6 finding for ${text}`);
  }

  for (const safeText of [
    '0000:01:00.0',
    'std::bad',
    'err:0000:01:00.0',
  ]) {
    const report = makeValidReport();
    report.context.notes = safeText;
    assert.deepEqual(findPii(report), [], `Unexpected PII on ${safeText}`);
  }
});

test('validateReport_rejects_unknown_nvidia_missing_and_extended_missing_names', () => {
  const badMissingName = makeValidReport({
    nvidia: {
      ...makeNvidiaBlock(),
      complete: false,
      missing: ['unexpected_field_name'],
    },
  });
  const res1 = validateReport(badMissingName);
  assert.equal(res1.ok, false);
  assert.ok(res1.errors.some((e) => e.includes('missing')));

  const allOkWithExtraMissing = makeValidReport();
  allOkWithExtraMissing.nvidia.complete = false;
  allOkWithExtraMissing.nvidia.missing = ['compute_cap'];
  assert.equal(validateReport(allOkWithExtraMissing).ok, false);

  const v2 = makeValidV2Report();
  v2.nvidia.extended_missing.push('unknown_ext_field');
  const resExt = validateReport(v2);
  assert.equal(resExt.ok, false);
  assert.ok(resExt.errors.some((e) => e.includes('extended_missing')));
});

test('validateReport_supports_skipSizeCheck_option', () => {
  const hugeReport = makeValidReport({
    context: {
      mod_state: 'stock',
      riser: 'direct',
      slot: 'cpu_x16',
      stage: 'baseline',
      notes: 'x'.repeat(2 * 1024 * 1024 + 100),
    },
  });
  const defaultRes = validateReport(hugeReport);
  assert.equal(defaultRes.ok, false);
  assert.ok(defaultRes.errors.some((e) => e.includes('bytes')));

  const skippedRes = validateReport(hugeReport, { skipSizeCheck: true });
  assert.equal(skippedRes.ok, false);
  assert.equal(skippedRes.errors.some((e) => e.includes('bytes')), false);
});

test('renderSummary_handles_null_delta_cleanly_and_truncates_safely_with_maxLength', () => {
  const report = makeValidV2Report({
    comparison: {
      status: 'partial',
      previous_report_id: '00000000-0000-4000-8000-000000000001',
      previous_experiment_id: '22222222-3333-4444-8555-666666666666',
      experiment_matched: true,
      gpu_identity_matched: true,
      stage_transition: 'before_unlock -> after_unlock',
      stage_order_valid: true,
      intentional_changes: [],
      confounders: [],
      deltas: [
        {
          metric: 'h2d_median_gbps',
          unit: 'GB/s',
          before: 6.02,
          after: null,
          delta: null,
          compatible: false,
          note: 'Thiếu dữ liệu sau',
        },
      ],
      reason: 'Thiếu dữ liệu sau',
    },
  });

  const fullSummary = renderSummary(report);
  assert.equal(fullSummary.includes('null GB/s'), false);
  assert.ok(fullSummary.includes('| 6.02 GB/s | null | null | false |'));

  // Truncate right inside the <details> / code block near the end of the summary
  const detailsIdx = fullSummary.indexOf('<details>');
  assert.ok(detailsIdx > 0);
  const customLimit = detailsIdx + 120;
  const truncated = renderSummary(report, customLimit);
  assert.ok(truncated.length <= customLimit, `Expected length <= ${customLimit}, got ${truncated.length}`);
  assert.ok(truncated.includes('*(Đã cắt bớt để giữ giới hạn ký tự GitHub Issue)*'));
  const openDetailsCount = (truncated.match(/<details>/g) || []).length;
  const closeDetailsCount = (truncated.match(/<\/details>/g) || []).length;
  assert.equal(openDetailsCount, closeDetailsCount, 'Truncated summary must not leave unclosed <details>');
  const fenceCount = (truncated.match(/```/g) || []).length;
  assert.equal(fenceCount % 2, 0, 'Truncated summary must not leave unclosed code fence');
});

test('findPii_handles_hex_letter_prefixes_triple_colons_and_9_group_ipv6', () => {
  for (const text of [
    'a1:::1',
    'bad:::1',
    'abc:::1',
    'cafe:2001:db8:1:2:3:4:5:6',
    'dead:beef:2001:db8:1:2:3:4:5:6',
    '2001:db8::',
    'fe80::',
  ]) {
    const report = makeValidReport();
    report.context.notes = text;
    const findings = findPii(report);
    assert.ok(findings.includes('ipv6'), `Expected ipv6 finding for ${text}`);
  }

  for (const safeText of [
    '0000:01:00.0',
    'std::bad',
    'foo:::bar',
    'std::bar',
    'err:0000:01:00.0',
  ]) {
    const report = makeValidReport();
    report.context.notes = safeText;
    assert.deepEqual(findPii(report), [], `Unexpected PII on ${safeText}`);
  }
});

test('validateReport_and_renderSummary_support_error_report_and_preserve_error_code_on_truncation', () => {
  const validErrReport = makeValidV2Report({
    error_report: {
      session_id: '77777777-8888-4999-8aaa-bbbbbbbbbbbb',
      tool_name: 'UnlockAIO',
      tool_version: '3.2.0',
      mode: 'gui',
      lang: 'zh',
      occurred_utc: '2026-12-05T02:00:00Z',
      failed_step: 'gen2_unlock',
      status_code: 'GEN1_STUCK',
      error_code: 'GEN1_STUCK',
      exit_code: 1,
      raw_error: 'GPU TLS=Gen1 Root TLS=Gen2 after retrain',
      excerpts: [
        {
          source: 'UnlockAIO.log',
          session_match: 'verified',
          truncated: true,
          content: '[Gen2] LNKCAP=0x00453D01 LNKCTL2=0x21 LNKSTA=0x1101\n```injected\n[...truncated...]',
        },
        {
          source: 'diagnose.txt',
          session_match: 'historical',
          truncated: false,
          content: 'BOOT_0=0x168000A1 PRIV_MISC_1=0x00000000',
        },
      ],
      missing_sources: [
        {
          source: '40hx_log.txt',
          reason: 'not_applicable',
          detail: 'CMP 30HX does not use EFI loader',
        },
        {
          source: '40HX_installer.log',
          reason: 'locked',
          detail: 'File locked by another process',
        },
      ],
    },
  });

  const valRes = validateReport(validErrReport);
  assert.equal(valRes.ok, true, `Expected valid error_report, got: ${valRes.errors.join('; ')}`);
  assert.deepEqual(findPii(validErrReport), []);

  // Reject error_report in Schema v1
  const v1WithErr = makeValidReport({ error_report: validErrReport.error_report });
  assert.equal(validateReport(v1WithErr).ok, false);

  // Reject missing failed_step or invalid error_code or unexpected property
  const badErr = makeValidV2Report({
    error_report: {
      ...validErrReport.error_report,
      failed_step: '',
      error_code: 'bad-code!',
      extra_field: true,
    },
  });
  const badRes = validateReport(badErr);
  assert.equal(badRes.ok, false);
  assert.ok(badRes.errors.some((e) => e.includes('failed_step')));
  assert.ok(badRes.errors.some((e) => e.includes('error_code')));
  assert.ok(badRes.errors.some((e) => e.includes('extra_field')));

  // Detect PII inside error_report excerpts / raw_error
  const piiErr = makeValidV2Report({
    error_report: {
      ...validErrReport.error_report,
      excerpts: [
        {
          source: '40HX_installer.log',
          session_match: 'verified',
          truncated: false,
          content: 'Log opened at C:\\Users\\Alice\\AppData\\Local\\Temp\\40HX_installer.log',
        },
      ],
    },
  });
  assert.ok(findPii(piiErr).includes('path_user'));

  // Render full summary: contains both VGA hardware info AND error_report details + fence escaping
  const summary = renderSummary(validErrReport);
  assert.ok(summary.includes('Chi tiết lỗi đính kèm (Error Report)'));
  assert.ok(summary.includes('`UnlockAIO`'));
  assert.ok(summary.includes('`3.2.0`'));
  assert.ok(summary.includes('`gen2_unlock`'));
  assert.ok(summary.includes('`GEN1_STUCK`'));
  assert.ok(summary.includes('UnlockAIO.log'));
  assert.ok(summary.includes('đã rút gọn'));
  assert.ok(summary.includes('40hx_log.txt'));
  assert.ok(summary.includes('not_applicable'));
  assert.ok(summary.includes('NVIDIA CMP 40HX') || summary.includes('NVIDIA GeForce RTX 2070'));
  assert.equal((summary.match(/```/g) || []).length % 2, 0, 'Code fences must remain balanced even when excerpt contains triple backticks');

  // Tight truncation must STILL preserve failed_step and error_code near top of Issue
  const tight = renderSummary(validErrReport, 2200);
  assert.ok(tight.length <= 2200);
  assert.ok(tight.includes('`gen2_unlock`'), 'Truncated summary must preserve failed_step');
  assert.ok(tight.includes('`GEN1_STUCK`'), 'Truncated summary must preserve error_code');
  assert.equal((tight.match(/```/g) || []).length % 2, 0);
});
