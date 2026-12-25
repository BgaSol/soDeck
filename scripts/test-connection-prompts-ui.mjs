import assert from 'node:assert/strict';

const fingerprint = 'SHA256:AA/vpBl/rEYlJo0zjXuowyRCPTOCFmLi180agXrtDP8';
const previousFingerprint = 'SHA256:k1v9ceCtbgFWG9RUcnRmE4Nk7MSFZOmJJFVLGfy1yu4';
const host = { kind: 'hostKey', algorithm: 'ssh-ed25519', fingerprint, previousFingerprint };
const credentials = { kind: 'credentials', authentication: 'password', username: 'ops', remember: true, privateKeyPath: null, message: null };
function attempt(id, question = host, windowId = 'secondary') {
  return {
    attemptId: id, serverId: 'server-' + id, windowId, state: 'connecting',
    stage: question.kind === 'credentials' ? 'credentials' : 'sshHandshake',
    nodeIndex: 1, nodeCount: 3, endpoint: 'target.example:22', context: null, error: null, sentBytes: '0', receivedBytes: '0',
    question: { id: 'question-' + id, nodeIndex: 1, name: '跳板', endpoint: 'jump.example:2222', ...question },
  };
}

// Capture the result before delaying a call, just as a late IPC reply can carry an old snapshot.
async function mount(page, url) {
  await page.route(url, route => route.fulfill({
    contentType: 'text/html',
    body: '<!doctype html><meta charset="utf-8"><link rel="stylesheet" href="/style.css"><body></body>',
  }));
  await page.goto(url);
  await page.evaluate(async () => {
    const { ConnectionsUi } = await import('/connections.ts');
    const { acceptLocale } = await import('/localization.ts');
    let revision = 0;
    const f = window.fixture = {
      views: [], presented: [], writes: [], copied: [], failedReads: 0,
      language(language) { acceptLocale({ preference: language, language, revision: String(++revision) }); },
      refresh(views = f.views) { f.views = views; return f.ui.refresh(); },
    };
    const call = async (command, args) => {
      if (command === 'clipboard_text') { f.copied.push(args.text); return; }
      const op = command === 'connection' ? args.command.op : command;
      if (op === 'desktop_present') {
        f.presented.push(args.attemptId);
        if (f.failPresent) throw new Error('Window unavailable');
      } else if (op === 'snapshot') {
        if (f.failRead) { f.failedReads++; throw new Error('Snapshot unavailable'); }
      } else if (op === 'answer' || op === 'cancel') {
        f.writes.push(args.command);
        if (!f.rejectWrite) {
          f.views = f.views.map(view => view.attemptId === args.command.attemptId
            ? { ...view, state: op === 'cancel' ? 'cancelled' : 'connecting', question: null } : view);
        }
        if (f.loseReceipt) throw new Error('Reply unavailable');
      } else throw new Error('Unexpected command ' + op);
      const result = structuredClone(f.views);
      if (f.hold === op) {
        f.hold = null;
        await new Promise(resolve => { f.release = resolve; });
      }
      return result;
    };
    f.language('zh-CN');
    f.ui = new ConnectionsUi('secondary', () => {}, () => {}, call);
  });
}

export async function testConnectionPromptsUi(page, url) {
  const errors = [];
  page.on('pageerror', error => errors.push(String(error)));
  await mount(page, url);
  const refresh = (...views) => page.evaluate(views => fixture.refresh(views), views);
  const presented = () => page.evaluate(() => fixture.presented);
  const writes = () => page.evaluate(() => fixture.writes);
  const dialog = page.getByRole('dialog');
  const secret = dialog.locator('[name="secret"]');
  const remember = dialog.locator('[name="remember"]');
  const accept = dialog.locator('[data-prompt-accept]');
  const cancel = dialog.locator('[data-prompt-cancel]');
  const retry = page.getByRole('button', { name: '重新读取', exact: true });
  const closed = () => dialog.waitFor({ state: 'hidden' });
  const focused = locator => locator.evaluate(node => document.activeElement === node);
  const otherWindow = attempt('foreign', host, 'main');

  // A reordering alone cannot preempt A. Once A expires, its late success cannot replace B.
  await page.evaluate(() => { fixture.hold = 'desktop_present'; });
  const a = attempt('A'), b = attempt('B', credentials), c = attempt('C');
  await refresh(otherWindow, a);
  await refresh(b, a);
  assert.deepEqual(await presented(), ['A']);
  await refresh({ ...a, windowId: 'main' }, b);
  await remember.uncheck();
  await secret.fill('transient');
  await secret.evaluate(node => node.setSelectionRange(2, 5));
  const field = await secret.elementHandle();
  await page.evaluate(() => fixture.release());
  await refresh(c, b);
  await page.evaluate(() => fixture.language('en'));
  assert.deepEqual(await presented(), ['A', 'B']);
  assert.equal(await dialog.count(), 1);
  assert.equal(await secret.inputValue(), 'transient');
  assert.deepEqual(await secret.evaluate(node => [node.selectionStart, node.selectionEnd]), [2, 5]);
  assert.equal(await remember.isChecked(), false);
  assert(await focused(secret));
  await page.evaluate(() => fixture.language('zh-CN'));
  await page.keyboard.press('Escape');
  await page.getByRole('dialog', { name: 'SSH 主机密钥已变化' }).waitFor();
  assert.equal(await field.evaluate(node => node.value), '', 'Closing clears the detached password input');
  assert.deepEqual(await presented(), ['A', 'B', 'C']);
  await refresh();
  await closed();

  // Failed presentation remains recoverable in a secondary window, even without a catalog.
  await page.evaluate(() => { fixture.failPresent = true; });
  await refresh(attempt('review'));
  const resume = page.getByRole('button', { name: '继续确认', exact: true });
  await resume.waitFor();
  const progress = await page.getByRole('status', { name: '连接进度' }).innerText();
  assert.match(progress, /第 2 \/ 3 站 · 核对新指纹/);
  assert(progress.includes('jump.example:2222') && progress.includes('target.example:22'));
  await page.evaluate(() => { fixture.failPresent = false; });
  await refresh(attempt('review'));
  assert.deepEqual((await presented()).slice(3), ['review']);
  await resume.press('Enter');
  await cancel.waitFor();
  assert(await focused(cancel));
  const body = dialog.locator('.connection-prompt-body');
  assert.match(await body.innerText(), /jump\.example:2222/);
  assert.match(await body.innerText(), /ssh-ed25519/);
  for (const [language, theme] of [['zh-CN', 'dopamine'], ['en', 'dark'], ['zh-CN', 'light']]) {
    await page.evaluate(([language, theme]) => {
      document.documentElement.dataset.theme = theme;
      fixture.language(language);
    }, [language, theme]);
    const english = language === 'en';
    await page.getByRole('dialog', { name: english ? 'SSH host key changed' : 'SSH 主机密钥已变化' }).waitFor();
    assert.equal(await accept.innerText(), english ? 'Update fingerprint and continue' : '更新指纹并继续');
    assert.deepEqual(await body.locator('[data-copy-fingerprint]').evaluateAll(buttons => buttons.map(b => b.dataset.copyFingerprint)), [fingerprint, previousFingerprint]);
    assert.deepEqual(await body.locator('code').allTextContents(), [fingerprint, previousFingerprint]);
    assert(await body.evaluate(node => {
      const bounds = node.getBoundingClientRect();
      return node.scrollWidth <= node.clientWidth && [...node.querySelectorAll('code,[data-copy-fingerprint]')].every(item => {
        const rect = item.getBoundingClientRect();
        return rect.height > 0 && rect.top >= bounds.top && rect.bottom <= bounds.bottom;
      });
    }), 'Both fingerprints and copy controls fit at 720 × 480');
    assert(await dialog.evaluate(node => node.getBoundingClientRect().bottom <= innerHeight));
    await page.screenshot({ path: 'artifacts/connection-ui/host-key-' + theme + '.png' });
  }
  await dialog.getByRole('button', { name: '复制原指纹' }).click();
  await dialog.getByRole('button', { name: '复制新指纹' }).press('Enter');
  assert.deepEqual(await page.evaluate(() => fixture.copied), [previousFingerprint, fingerprint]);
  assert.deepEqual(await body.locator('[data-copy-fingerprint]').allInnerTexts(), ['已复制', '复制原指纹']);
  assert.deepEqual(await writes(), [{ op: 'cancel', attemptId: 'B' }], 'Copying never submits trust');
  await page.keyboard.press('Escape');
  await closed();
  assert.deepEqual((await writes()).at(-1), { op: 'cancel', attemptId: 'review' });

  // A pre-submit read arrives after success. A follow-up read fails. Neither permits resubmission.
  await refresh(attempt('update'));
  await page.evaluate(() => {
    fixture.hold = 'snapshot';
    fixture.pending = fixture.refresh().catch(error => {
      if (error.message !== 'Snapshot unavailable') throw error;
    });
    fixture.failRead = true;
  });
  await accept.evaluate(button => { button.click(); button.click(); });
  await page.evaluate(async () => { fixture.release(); await fixture.pending; });
  assert.equal(await page.evaluate(() => fixture.failedReads), 1);
  await closed();
  assert.equal(await retry.count(), 0);
  assert.deepEqual((await writes()).slice(2), [{ op: 'answer', attemptId: 'update', questionId: 'question-update', answer: { kind: 'hostKey', accept: true } }]);
  assert.equal((await presented()).filter(id => id === 'update').length, 1);
  await page.evaluate(() => { fixture.failRead = false; });

  // The next question may surface through refresh before the preceding answer reaches the UI.
  await refresh(attempt('next'));
  await page.evaluate(() => { fixture.hold = 'answer'; });
  await accept.click();
  const next = attempt('next', { ...credentials, id: 'second-question' });
  await refresh(next);
  await secret.fill('keep-me');
  await page.evaluate(() => fixture.release());
  assert.equal(await secret.inputValue(), 'keep-me');
  assert.equal((await presented()).filter(id => id === 'next').length, 2);
  await refresh();
  await closed();

  // Losing a receipt is harmless when the immediate read shows the target change was accepted.
  const changed = attempt('change');
  changed.question = { kind: 'targetChange', id: 'new-target', previousEndpoint: 'old.example:22', endpoint: 'new.example:22' };
  await refresh(changed);
  await page.evaluate(() => { fixture.loseReceipt = true; });
  await dialog.getByRole('button', { name: '按新资料重连' }).click();
  await closed();
  assert.deepEqual((await writes()).at(-1).answer, { kind: 'targetChange', accept: true });

  // An unavailable read leaves two possible outcomes. Only rereading can distinguish them.
  for (const rejectWrite of [false, true]) {
    const id = rejectWrite ? 'not-delivered' : 'delivered';
    await refresh(attempt(id, { ...host, previousFingerprint: null }));
    await page.getByRole('dialog', { name: '确认 SSH 主机身份' }).waitFor();
    assert.equal(await body.locator('[data-copy-fingerprint]').count(), 1);
    assert.equal(await accept.innerText(), '信任并继续');
    const before = (await writes()).length;
    await page.evaluate(rejectWrite => { Object.assign(fixture, { rejectWrite, loseReceipt: true, failRead: true }); }, rejectWrite);
    await accept.click();
    await retry.waitFor();
    assert.equal(await dialog.locator('[data-prompt-accept]:enabled').count(), 0);
    await page.evaluate(() => { fixture.loseReceipt = fixture.rejectWrite = fixture.failRead = false; });
    await retry.click();
    if (rejectWrite) {
      await dialog.locator('[data-prompt-accept]:enabled').waitFor();
      assert.equal((await writes()).length, before + 1, 'Rereading cannot resubmit the answer');
      await cancel.click();
    }
    await closed();
    assert.deepEqual((await writes()).slice(before).map(c => c.op), rejectWrite ? ['answer', 'cancel'] : ['answer']);
  }

  // Closing an uncertain prompt is local. A later manual resume revalidates the original question.
  await refresh(attempt('uncertain'));
  await page.evaluate(() => { fixture.loseReceipt = fixture.failRead = true; });
  await accept.click();
  await retry.waitFor();
  await page.keyboard.press('Escape');
  await resume.waitFor();
  await page.evaluate(() => { fixture.loseReceipt = fixture.failRead = false; });
  await resume.click();
  await resume.waitFor({ state: 'hidden' });
  assert.equal(await dialog.count(), 0);
  assert.deepEqual((await writes()).filter(c => c.attemptId === 'uncertain').map(c => c.op), ['answer']);

  const ipv6 = '[2001:0db8:1234:5678:90ab:cdef:1234:5678]:2222';
  await refresh(attempt('long', { ...host, endpoint: ipv6, name: 'long-host-'.repeat(25) }));
  assert((await body.innerText()).includes(ipv6));
  assert(await body.evaluate(node => node.scrollWidth <= node.clientWidth));
  assert(await cancel.evaluate(node => node.getBoundingClientRect().bottom <= innerHeight));
  await cancel.click();
  await closed();

  await page.evaluate(() => { fixture.hold = 'desktop_present'; });
  await refresh(attempt('disposed'));
  assert.equal((await presented()).at(-1), 'disposed');
  await page.evaluate(() => { fixture.ui.dispose(); fixture.release(); });
  assert.equal(await dialog.count(), 0);
  assert.deepEqual(errors, []);
}
