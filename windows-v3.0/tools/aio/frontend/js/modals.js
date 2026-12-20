// Modal & Safety Confirmation System
function modalT(key, params, fallback) {
  if (typeof window !== 'undefined' && window.AioI18n && typeof window.AioI18n.t === 'function') {
    return window.AioI18n.t(key, params, fallback);
  }
  if (!params || typeof fallback !== 'string') return fallback;
  return fallback.replace(/\{([a-zA-Z0-9_.-]+)\}/g, (m, k) => (Object.prototype.hasOwnProperty.call(params, k) ? String(params[k]) : m));
}

const Modal = {
  activeTimer: null,
  activeCountdown: 0,

  show({ title, subtitle, level = 'warning', description, rollback, requiresPhrase = false, phrase = '', onConfirm }) {
    const backdrop = document.getElementById('riskModal');
    const titleEl = document.getElementById('modalTitle');
    const subEl = document.getElementById('modalSubtitle');
    const iconBadge = document.getElementById('modalIconBadge');
    const descEl = document.getElementById('modalDescription');
    const rollbackEl = document.getElementById('modalRollback');
    const phraseBox = document.getElementById('modalPhraseBox');
    const phraseInput = document.getElementById('modalPhraseInput');
    const btnConfirm = document.getElementById('modalBtnConfirm');
    const btnCancel = document.getElementById('modalBtnCancel');

    if (!backdrop) return;

    if (this.activeTimer) {
      clearInterval(this.activeTimer);
      this.activeTimer = null;
    }

    titleEl.textContent = title || modalT('aio.modal.default_title', null, "Cảnh Báo Thao Tác An Toàn");
    subEl.textContent = subtitle || modalT('aio.modal.default_subtitle', null, "Vui lòng xem xét các rủi ro hệ thống trước khi tiếp tục");
    descEl.textContent = description || "";
    rollbackEl.textContent = rollback
      ? modalT('aio.modal.rollback_prefix', { rollback }, `Khôi phục: ${rollback}`)
      : modalT('aio.modal.default_rollback', null, "Có thể khôi phục từ cài đặt hoặc khởi động lại máy.");

    iconBadge.className = `modal-icon-badge ${level}`;
    iconBadge.textContent = level === 'crimson' ? '⚠️' : '⚡';

    btnConfirm.className = level === 'crimson' ? 'btn btn-crimson' : 'btn btn-primary';

    if (requiresPhrase) {
      this.activeCountdown = 0;
      phraseBox.style.display = 'block';
      phraseInput.value = '';
      btnConfirm.disabled = true;
      btnConfirm.textContent = modalT('aio.modal.confirm', null, "Xác nhận");

      phraseInput.oninput = () => {
        btnConfirm.disabled = phraseInput.value.trim() !== phrase;
      };
    } else {
      phraseBox.style.display = 'none';
      btnConfirm.disabled = true;
      this.activeCountdown = 2;
      btnConfirm.textContent = modalT('aio.modal.wait_seconds', { seconds: this.activeCountdown }, `Đợi (${this.activeCountdown}s)...`);

      this.activeTimer = setInterval(() => {
        this.activeCountdown--;
        if (this.activeCountdown <= 0) {
          clearInterval(this.activeTimer);
          this.activeTimer = null;
          btnConfirm.disabled = false;
          btnConfirm.textContent = modalT('aio.modal.agree', null, "Tôi hiểu và đồng ý");
        } else {
          btnConfirm.textContent = modalT('aio.modal.wait_seconds', { seconds: this.activeCountdown }, `Đợi (${this.activeCountdown}s)...`);
        }
      }, 1000);
    }

    const close = () => {
      if (this.activeTimer) {
        clearInterval(this.activeTimer);
        this.activeTimer = null;
      }
      this.activeCountdown = 0;
      backdrop.classList.add('hidden');
    };

    btnCancel.onclick = close;

    btnConfirm.onclick = () => {
      close();
      if (typeof onConfirm === 'function') {
        onConfirm(requiresPhrase ? phraseInput.value.trim() : null);
      }
    };

    backdrop.classList.remove('hidden');
  }
};


function safeText(node, value) {
  if (node) node.textContent = value || '';
}

const failureActionLabels = {
  vi: {
    sent: 'Đã gửi báo cáo lỗi lên GitHub Issue:',
    duplicate: 'Báo cáo đã tồn tại trên GitHub Issue:',
    offline: 'Không thể gửi lúc này (mất mạng hoặc timeout). Đã lưu bản chờ gửi lại:',
    retryLater: 'Máy chủ đang bận (503/429). Đã lưu bản chờ gửi lại:',
    rejected: 'Máy chủ từ chối báo cáo (422/401). Vui lòng giữ gói ZIP cục bộ:',
    retryBtn: 'Thử gửi lại',
    saved: 'Đã lưu ZIP cục bộ.',
    failed: 'Không thể lưu gói chẩn đoán.',
    skipped: 'Đã bỏ qua; không có kết nối mạng.',
    done: 'Đóng'
  },
  en: {
    sent: 'Failure report sent to GitHub Issue:',
    duplicate: 'Report already exists on GitHub Issue:',
    offline: 'Could not send now (offline or timeout). Saved pending report for retry:',
    retryLater: 'Server busy (503/429). Saved pending report for retry:',
    rejected: 'Server rejected report (422/401). Please keep the local ZIP:',
    retryBtn: 'Retry sending',
    saved: 'Diagnostic ZIP saved locally.',
    failed: 'Could not save the diagnostic package.',
    skipped: 'Skipped; no network request was made.',
    done: 'Close'
  },
  zh: {
    sent: '错误报告已发送至 GitHub Issue：',
    duplicate: '报告已存在于 GitHub Issue：',
    offline: '暂时无法发送（离线或超时），已保存待重发文件：',
    retryLater: '服务器繁忙（503/429），已保存待重发文件：',
    rejected: '服务器拒绝了报告（422/401），请保留本地 ZIP：',
    retryBtn: '重试发送',
    saved: '诊断 ZIP 已保存在本地。',
    failed: '无法保存诊断包。',
    skipped: '已跳过；未发起网络请求。',
    done: '关闭'
  }
};

function failureMessage(result, lang) {
  const text = failureActionLabels[lang] || failureActionLabels.vi;
  if (!result || result.status === 'skipped') return text.skipped;
  if (result.status === 'sent' || result.status === 'duplicate') {
    const prefix = result.status === 'duplicate' ? text.duplicate : text.sent;
    const parts = [prefix];
    if (result.issue_url) parts.push(result.issue_url);
    if (result.zip_path) parts.push(`${text.saved} ${result.zip_path}`);
    return parts.join('\n');
  }
  if (result.status === 'offline' || result.status === 'retry_later') {
    const prefix = result.status === 'retry_later' ? text.retryLater : text.offline;
    const parts = [prefix];
    if (result.pending_path) parts.push(result.pending_path);
    if (result.zip_path) parts.push(result.zip_path);
    if (result.error) parts.push(result.error);
    return parts.join('\n');
  }
  if (result.status === 'rejected') {
    const parts = [text.rejected];
    if (result.zip_path) parts.push(result.zip_path);
    if (result.error) parts.push(result.error);
    return parts.join('\n');
  }
  if (result.status === 'saved' && result.zip_ok && result.zip_path) return `${text.saved}\n${result.zip_path}`;
  if (result.status === 'collector_launch_failed' || result.status === 'zip_failed') {
    const files = (result.saved_files || []).join('\n');
    const error = result.error || result.zip_error || '';
    return `${text.failed}${error ? `\n${error}` : ''}${files ? `\n${files}` : ''}`;
  }
  return result.error || text.failed;
}

Modal.showFailure = function(payload, onAction, onOpenPath, options = {}) {
  const backdrop = document.getElementById('failureModal');
  const promptView = document.getElementById('failurePromptView');
  const resultView = document.getElementById('failureResultView');
  const language = document.getElementById('failureLang');
  const xp3gBtn = document.getElementById('failureXp3gRetry');
  const send = document.getElementById('failureSend');
  const save = document.getElementById('failureSave');
  const skip = document.getElementById('failureSkip');
  const open = document.getElementById('failureOpenFolder');
  const retry = document.getElementById('failureRetry');
  const sendNotice = document.getElementById('failureSendNotice');
  if (!backdrop || !payload?.texts) return;

  let lang = payload.defaultLang || 'vi';
  let completed = false;
  let savedPath = '';
  let pendingPath = '';
  const getText = () => payload.texts[lang] || payload.texts.vi || payload.texts.en || {};
  const render = () => {
    const text = getText();
    const labels = failureActionLabels[lang] || failureActionLabels.vi;
    safeText(document.getElementById('failureTitle'), text.title);
    safeText(document.getElementById('failureSummary'), text.summary);
    safeText(document.getElementById('failureBody'), text.body);
    safeText(document.getElementById('failureDisclosure'), text.disclosure);
    safeText(send, text.sendLabel);
    safeText(save, text.saveLabel);
    safeText(skip, text.skipLabel);
    safeText(xp3gBtn, options?.xp3gLabel || modalT('aio.xp3g.btn_label', null, 'Thử XP3G (1 lần)'));
    safeText(document.getElementById('failureDone'), labels.done);
    safeText(open, text.openFolderLabel);
    safeText(retry, labels.retryBtn);
    safeText(sendNotice, '');
    if (sendNotice) sendNotice.hidden = true;
  };
  const close = () => {
    backdrop.hidden = true;
    backdrop.classList.add('hidden');
    backdrop.setAttribute('aria-hidden', 'true');
  };
  const choose = async action => {
    if (completed && action !== 'resend') return close();
    if (action === 'skip') {
      close();
      try {
        await onAction?.('skip', lang, '');
      } catch (err) {
        const result = document.getElementById('failureResult');
        safeText(result, err?.message || (failureActionLabels[lang] || failureActionLabels.vi).failed);
        if (result) result.hidden = false;
        if (promptView) promptView.hidden = true;
        if (resultView) resultView.hidden = false;
        if (retry) retry.hidden = true;
        completed = true;
        render();
        backdrop.hidden = false;
        backdrop.classList.remove('hidden');
        backdrop.setAttribute('aria-hidden', 'false');
        document.getElementById('failureDone')?.focus();
      }
      return;
    }
    if ((action !== 'save' && action !== 'send' && action !== 'resend') || !onAction) return;
    if (send) send.disabled = true;
    if (save) save.disabled = true;
    if (retry) retry.disabled = true;
    try {
      const targetPending = action === 'resend' ? pendingPath : '';
      const outcome = await onAction(action, lang, targetPending);
      safeText(document.getElementById('failureResult'), failureMessage(outcome, lang));
      savedPath = outcome?.zip_path || outcome?.pending_path || outcome?.saved_files?.[0] || '';
      const canRetry = Boolean(outcome?.pending_path && (outcome.status === 'offline' || outcome.status === 'retry_later'));
      pendingPath = canRetry ? outcome.pending_path : '';
      const result = document.getElementById('failureResult');
      if (result) result.hidden = false;
      if (promptView) promptView.hidden = true;
      if (resultView) resultView.hidden = false;
      if (retry) retry.hidden = !canRetry;
      if (open) open.hidden = !savedPath;
      completed = true;
      render();
      (canRetry && retry ? retry : (open && !open.hidden ? open : document.getElementById('failureDone')))?.focus();
    } catch (err) {
      safeText(document.getElementById('failureResult'), err?.message || (failureActionLabels[lang] || failureActionLabels.vi).failed);
      const result = document.getElementById('failureResult');
      if (result) result.hidden = false;
      if (promptView) promptView.hidden = true;
      if (resultView) resultView.hidden = false;
      if (retry) retry.hidden = true;
      completed = true;
      render();
      document.getElementById('failureDone')?.focus();
    } finally {
      if (send) send.disabled = false;
      if (save) save.disabled = false;
      if (retry) retry.disabled = false;
    }
  };

  if (language) {
    language.value = lang;
    language.onchange = () => {
      lang = payload.texts[language.value] ? language.value : (payload.defaultLang || 'vi');
      render();
    };
  }
  if (xp3gBtn) {
    const showXp3g = Boolean(options?.canRetryXP3G && typeof options?.onRetryXP3G === 'function');
    xp3gBtn.hidden = !showXp3g;
    xp3gBtn.onclick = showXp3g ? () => {
      close();
      options.onRetryXP3G();
    } : null;
  }
  if (send) {
    send.disabled = false;
    send.onclick = () => choose('send');
  }
  if (save) save.onclick = () => choose('save');
  if (skip) skip.onclick = () => choose('skip');
  if (retry) {
    retry.hidden = true;
    retry.onclick = () => choose('resend');
  }
  if (open) open.onclick = async () => {
    if (savedPath) {
      try {
        const opened = await onOpenPath?.(savedPath);
        if (opened?.success === false) safeText(document.getElementById('failureResult'), opened.error || (failureActionLabels[lang] || failureActionLabels.vi).failed);
      } catch (err) {
        safeText(document.getElementById('failureResult'), err?.message || (failureActionLabels[lang] || failureActionLabels.vi).failed);
      }
    }
  };
  const done = document.getElementById('failureDone');
  if (done) done.onclick = close;
  backdrop.onclick = event => {
    if (event.target === backdrop) choose('skip');
  };
  backdrop.onkeydown = event => {
    if (event.key === 'Escape') choose('skip');
  };
  if (promptView) promptView.hidden = false;
  if (resultView) resultView.hidden = true;
  completed = false;
  if (document.getElementById('failureSkip')) document.getElementById('failureSkip').focused = undefined;
  if (document.getElementById('failureOpenFolder')) document.getElementById('failureOpenFolder').focused = undefined;
  render();
  backdrop.hidden = false;
  backdrop.classList.remove('hidden');
  backdrop.setAttribute('aria-hidden', 'false');
  skip?.focus();
};
