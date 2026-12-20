const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

class Element {
  constructor() {
    this.style = {};
    this.attributes = {};
    this.listeners = {};
    this.classes = new Set(['hidden']);
    this.classList = {
      add: name => this.classes.add(name),
      remove: name => this.classes.delete(name),
      contains: name => this.classes.has(name)
    };
    this.value = '';
    this.textContent = '';
    this.disabled = false;
    this.hidden = false;
  }
  addEventListener(type, fn) { this.listeners[type] = fn; }
  setAttribute(name, value) { this.attributes[name] = value; }
  focus() {
    this.focused = true;
    const doc = this.ownerDocument;
    if (doc) for (const node of doc.nodes.values()) node.focused = node === this;
  }
  click(event = {}) { return this.onclick?.({ target: this, ...event }); }
}

const prompt = {
  sessionId: 'session-123',
  defaultLang: 'en',
  texts: {
    vi: { lang: 'vi', title: 'Báo cáo lỗi', summary: 'Lỗi Gen2', body: 'Chi tiết VI', disclosure: 'Dữ liệu công khai VI', sendLabel: 'Gửi', saveLabel: 'Chỉ lưu', skipLabel: 'Bỏ qua', openFolderLabel: 'Mở thư mục' },
    en: { lang: 'en', title: 'Failure report', summary: 'Gen2 failed', body: '<img src=x onerror=alert(1)>', disclosure: 'Public destination and data', sendLabel: 'Send', saveLabel: 'Save locally', skipLabel: 'Skip', openFolderLabel: 'Open folder' },
    zh: { lang: 'zh', title: '错误报告', summary: 'Gen2 失败', body: '中文详情', disclosure: '公开位置和数据', sendLabel: '发送', saveLabel: '仅本地保存', skipLabel: '跳过', openFolderLabel: '打开文件夹' }
  }
};

function loadModal() {
  const ids = ['failureModal', 'failurePromptView', 'failureResultView', 'failureTitle', 'failureSummary', 'failureBody', 'failureDisclosure', 'failureLang', 'failureSendNotice', 'failureXp3gRetry', 'failureSend', 'failureSave', 'failureSkip', 'failureResult', 'failureRetry', 'failureOpenFolder', 'failureDone'];
  const nodes = new Map(ids.map(id => [id, new Element()]));
  const document = { nodes, getElementById: id => nodes.get(id) };
  for (const node of nodes.values()) node.ownerDocument = document;
  const context = vm.createContext({ document });
  vm.runInContext(fs.readFileSync(path.join(__dirname, '../frontend/js/modals.js'), 'utf8') + '\nthis.modal = Modal;', context);
  return { modal: context.modal, nodes };
}

test('failure modal localizes, enables send, and saves ZIP locally', async () => {
  const { modal, nodes } = loadModal();
  const calls = [];
  modal.showFailure(prompt, async (action, lang, pendingPath) => {
    calls.push([action, lang, pendingPath || '']);
    return { action, status: 'saved', zip_ok: true, zip_path: 'C:\\diagnostics\\report.zip' };
  }, async target => { calls.push(['open', target]); return { success: true }; });

  assert.equal(nodes.get('failureModal').classList.contains('hidden'), false);
  assert.equal(nodes.get('failureTitle').textContent, 'Failure report');
  assert.equal(nodes.get('failureBody').textContent, '<img src=x onerror=alert(1)>');
  assert.equal(nodes.get('failureSend').disabled, false);
  assert.equal(nodes.get('failureSendNotice').textContent, '');
  nodes.get('failureLang').value = 'vi';
  nodes.get('failureLang').onchange({ target: nodes.get('failureLang') });
  assert.equal(nodes.get('failureTitle').textContent, 'Báo cáo lỗi');
  await nodes.get('failureSave').click();
  assert.equal(nodes.get('failureSkip').focused, false);
  assert.equal(nodes.get('failureOpenFolder').focused, true);
  assert.deepEqual(calls[0], ['save', 'vi', '']);
  assert.match(nodes.get('failureResult').textContent, /report\.zip/);
  await nodes.get('failureOpenFolder').click();
  assert.deepEqual(calls[1], ['open', 'C:\\diagnostics\\report.zip']);
  await nodes.get('failureDone').click();
  assert.equal(nodes.get('failureModal').hidden, true);
});

test('closing failure modal records skip without network action', async () => {
  const { modal, nodes } = loadModal();
  const calls = [];
  modal.showFailure(prompt, async action => calls.push(action), async () => { });
  await nodes.get('failureSkip').click();
  assert.deepEqual(calls, ['skip']);
  assert.equal(nodes.get('failureModal').hidden, true);
  assert.equal(nodes.get('failureModal').classList.contains('hidden'), true);
});

test('unlock failure and startup pending failure display the prompt', async () => {
  const calls = [];
  const shown = [];
  const app = {
    GetDefaultLanguage: async () => 'zh',
    GetFailurePromptBySession: async (id, lang) => { calls.push(['failure', id, lang]); return prompt; },
    GetPendingFailurePrompt: async lang => { calls.push(['pending', lang]); return prompt; },
    HandleFailureReportAction: async (...args) => { calls.push(['action', ...args]); return { status: 'skipped' }; }
  };
  const context = vm.createContext({
    window: { go: { main: { App: app } } },
    Modal: { showFailure: (data, onAction) => shown.push({ data, onAction }) },
    Logger: { append() { } },
    document: { querySelectorAll: () => [], getElementById: () => null }
  });
  vm.runInContext(fs.readFileSync(path.join(__dirname, '../frontend/js/actions.js'), 'utf8') + '\nthis.actions = Actions;', context);
  context.actions.refreshAudit = () => { };

  await context.actions.handleUnlockResult({ success: false, sessionId: 'session-123', message: 'failed' });
  assert.deepEqual(calls[0], ['failure', 'session-123', 'zh']);
  assert.equal(shown[0].data.sessionId, 'session-123');
  await shown[0].onAction('skip', 'en');
  assert.deepEqual(calls[1], ['action', 'session-123', 'skip', 'en', '']);

  context.actions.bindTabs = () => { };
  context.actions.bindButtons = () => { };
  context.actions.init();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(calls[2], ['pending', 'zh']);
  assert.equal(shown.length, 2);
});

test('frontend loads each shared script only once', () => {
  const html = fs.readFileSync(path.join(__dirname, '../frontend/index.html'), 'utf8');
  for (const script of ['wails-bridge.js', 'modals.js', 'logger.js', 'telemetry.js', 'actions.js', 'app.js']) {
    const matches = html.match(new RegExp(`<script src="js/${script}"></script>`, 'g')) || [];
    assert.equal(matches.length, 1, `${script} should load once`);
  }
});

test('skip and open-folder failures do not produce rejected UI promises', async () => {
  const { modal, nodes } = loadModal();
  modal.showFailure(prompt, async action => ({ action, status: 'saved', zip_ok: true, zip_path: 'C:\\diagnostics\\report.zip' }), async () => { throw new Error('open failed'); });
  await nodes.get('failureSave').click();
  await assert.doesNotReject(nodes.get('failureOpenFolder').click());
  assert.match(nodes.get('failureResult').textContent, /open failed/i);

  modal.showFailure(prompt, async () => { throw new Error('skip failed'); }, async () => { });
  await assert.doesNotReject(nodes.get('failureSkip').click());
  assert.match(nodes.get('failureResult').textContent, /skip failed/i);
});

test('failure modal supports send (sent) and offline retry (resend)', async () => {
  const { modal, nodes } = loadModal();
  const calls = [];
  modal.showFailure(prompt, async (action, lang, pendingPath) => {
    calls.push([action, lang, pendingPath || '']);
    return { action, status: 'sent', issue_url: 'https://github.com/example/issues/42', zip_path: 'C:\\diagnostics\\report.zip' };
  }, async () => ({ success: true }));

  await nodes.get('failureSend').click();
  assert.deepEqual(calls[0], ['send', 'en', '']);
  assert.match(nodes.get('failureResult').textContent, /https:\/\/github\.com\/example\/issues\/42/);
  assert.equal(nodes.get('failureRetry').hidden, true);
  assert.equal(nodes.get('failureOpenFolder').hidden, false);

  const retryCalls = [];
  modal.showFailure(prompt, async (action, lang, pendingPath) => {
    retryCalls.push([action, lang, pendingPath || '']);
    if (action === 'send') {
      return { action, status: 'offline', pending_path: 'C:\\diagnostics\\r.pending.json', zip_path: 'C:\\diagnostics\\report.zip', error: 'timeout' };
    }
    return { action, status: 'sent', issue_url: 'https://github.com/example/issues/99', zip_path: 'C:\\diagnostics\\report.zip' };
  }, async () => ({ success: true }));

  await nodes.get('failureSend').click();
  assert.deepEqual(retryCalls[0], ['send', 'en', '']);
  assert.equal(nodes.get('failureRetry').hidden, false);
  await nodes.get('failureRetry').click();
  assert.deepEqual(retryCalls[1], ['resend', 'en', 'C:\\diagnostics\\r.pending.json']);
  assert.equal(nodes.get('failureRetry').hidden, true);
  assert.match(nodes.get('failureResult').textContent, /https:\/\/github\.com\/example\/issues\/99/);
});

test('failure modal hides XP3G retry by default and invokes callback without skip when eligible', async () => {
  const { modal, nodes } = loadModal();
  const calls = [];
  modal.showFailure(prompt, async action => calls.push(['action', action]), async () => ({ success: true }));
  assert.equal(nodes.get('failureXp3gRetry').hidden, true);

  let retried = 0;
  modal.showFailure(prompt, async action => calls.push(['action', action]), async () => ({ success: true }), {
    canRetryXP3G: true,
    xp3gLabel: 'Thử XP3G (1 lần)',
    onRetryXP3G: () => { retried++; }
  });
  const btn = nodes.get('failureXp3gRetry');
  assert.equal(btn.hidden, false);
  assert.equal(btn.textContent, 'Thử XP3G (1 lần)');
  await btn.click();
  assert.equal(retried, 1);
  assert.equal(calls.length, 0);
  assert.equal(nodes.get('failureModal').hidden, true);

  // Reopening without canRetryXP3G hides the button and clears stale handler
  modal.showFailure(prompt, async action => calls.push(['action', action]), async () => ({ success: true }));
  assert.equal(btn.hidden, true);
  await btn.click();
  assert.equal(retried, 1);
});

test('actions show XP3G confirmation modal only on eligible unlock failure, never on pending prompt', async () => {
  const shownFailures = [];
  const shownRisks = [];
  const calls = [];
  const app = {
    GetDefaultLanguage: async () => 'vi',
    GetFailurePromptBySession: async id => ({ ...prompt, sessionId: id }),
    GetPendingFailurePrompt: async () => prompt,
    RetryGen2WithXP3G: async confirmed => {
      calls.push(['xp3g', confirmed]);
      return { success: false, sessionId: 'session-after', message: 'still gen1', canRetryXP3G: false };
    }
  };
  const context = vm.createContext({
    window: { go: { main: { App: app } } },
    Modal: {
      showFailure: (data, onAction, onOpen, options) => shownFailures.push({ data, options }),
      show: cfg => shownRisks.push(cfg)
    },
    Logger: { append() { } },
    document: { querySelectorAll: () => [], getElementById: () => null }
  });
  vm.runInContext(fs.readFileSync(path.join(__dirname, '../frontend/js/actions.js'), 'utf8') + '\nthis.actions = Actions;', context);
  context.actions.refreshAudit = () => { };

  await context.actions.checkPendingFailurePrompt();
  assert.equal(Boolean(shownFailures[0].options?.canRetryXP3G), false);

  await context.actions.handleUnlockResult({ success: false, sessionId: 'session-1', message: 'locked', canRetryXP3G: true });
  assert.equal(shownFailures[1].options.canRetryXP3G, true);
  shownFailures[1].options.onRetryXP3G();
  assert.equal(shownRisks.length, 1);
  assert.equal(shownRisks[0].level, 'crimson');
  assert.match(shownRisks[0].description, /XP3G_PLM/);
  assert.equal(calls.length, 0);

  shownRisks[0].onConfirm();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(calls, [['xp3g', true]]);
  assert.equal(Boolean(shownFailures[2].options?.canRetryXP3G), false);
});
