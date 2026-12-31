import {viewRefresh} from './view-refresh.js';
import {t} from './localization.js';
import {createLogClient} from './logs-client.js';
import {createLogRenderer} from './logs-renderer.js';
import {createLogRangeForm} from './logs-range.js';
import {exportLogs} from './logs-export.js';
import {$, bindMenus, controls, notice, present, readConditions, showDetail, theme, writeConditions} from './logs-view.js';

export function installLogPage() {
  const ranges = createLogRangeForm(document);
  let dispose;
  addEventListener('sodeck:mount', event => {
    dispose?.();
    if (event.detail.data.kind === 'logs') dispose = mount(event.detail, ranges);
  });
}

function mount(surface, ranges) {
  const snapshot = surface.data;
  const listeners = new AbortController();
  const supported = surface.capabilities?.viewRead && surface.capabilities?.viewChanged;
  let enabled = false, visible = surface.visible !== false, frozen = false, epoch = 0;
  let state = snapshot.logCapture || {}, pending, initialized = false, opened = false;
  let hold, submitting, saving, flush, frame, drawing, previous, rangeRequest;
  let selected, ordinal, detail, detailVersion = 0, composing = false, queryTimer, querying;
  const valid = () => enabled && !frozen && !listeners.signal.aborted;
  const showing = () => valid() && visible;
  const client = createLogClient(valid, showing);
  const viewport = $('viewport');
  const menus = bindMenus(on);
  const compact = matchMedia('(width < 720px)');
  on(compact, 'change', () => viewport.inert = compact.matches && !$('detail').hidden);
  const renderer = createLogRenderer(viewport, $('lines'), schedule);
  const update = () => controls(state, {enabled:valid(), submitting, saving, detail});
  const presentState = () => { present(state, snapshot, ordinal); update(); };
  const report = error => notice(error.message, true);
  function safe(fn) {
    const local = epoch;
    return Promise.resolve().then(fn).catch(error => {
      if (local === epoch && !listeners.signal.aborted) report(error);
    });
  }
  function on(node, type, fn) {
    node.addEventListener(type, fn, {signal:listeners.signal});
  }
  function click(id, fn) {
    on($(id), 'click', () => { if (showing()) void safe(fn); });
  }
  function lifecycle(type, fn) {
    on(window, 'sodeck:' + type, e => { e.stopImmediatePropagation(); void safe(() => fn(e.detail)); });
  }

  function displayOptions(nav) {
    if (nav) {
      $('wrap').checked = nav.wrap !== false;
      $('show-source').checked = !!nav.showSource;
      $('show-time').checked = nav.showTime !== false;
    }
    $('toggle-wrap').setAttribute('aria-pressed', String($('wrap').checked));
    viewport.classList.toggle('no-wrap', !$('wrap').checked);
    renderer.reflow();
  }

  // Keep the last complete window on screen until its replacement has been read.
  function schedule() {
    if (frame || !showing()) return;
    frame = requestAnimationFrame(() => {
      frame = undefined;
      if (showing() && !renderer.selection()) void draw().catch(() => sync.refresh());
    });
  }
  async function draw() {
    if (drawing) return;
    const next = pending || state, local = epoch;
    if (!showing() || (hold && next.following) || renderer.selection()) return;
    drawing = true;
    try {
      if (next.revision && !await renderer.paint(client, next, $('show-source').checked, $('show-time').checked)) {
        if (showing() && !renderer.selection()) schedule();
        return;
      }
      if (local !== epoch || !showing() || (pending && pending !== next)) return;
      if (!pending) return;
      const old = state;
      state = next;
      pending = undefined;
      const restore = state.ready && !initialized || previous && !state.loading && !state.hasPrevious;
      if (state.ready) initialized = true;
      const changedRange = !sameRange(old.selection?.range, state.selection?.range);
      const settled = rangeRequest && !state.active && !state.loading && !submitting;
      if (restore || changedRange || settled) ranges.restore(state.selection?.range || {kind:'latest'});
      if (settled) rangeRequest = undefined;
      if (restore) {
        if (previous) clearSelection();
        previous = false;
        writeConditions(state.conditions);
        const nav = state.navigation;
        if (nav?.version === 2) {
          displayOptions(nav);
          if (!state.following && nav.anchor?.id && !renderer.jump(nav.anchor.id, nav.anchor.pixel))
            notice(t('logs.reposition', {}, '原位置已移出窗口，已定位到可用记录'));
          selected = renderer.has(nav.selected) ? nav.selected : undefined;
          renderer.select(selected);
        }
      }
      if (state.source?.tty) $('source').value = '';
      if (old.revision !== state.revision) {
        ordinal = undefined;
        if (selected && (state.following || !renderer.has(selected))) clearSelection();
      }
      presentState();
      if (state.focusTime && state.focusTime !== old.focusTime && !restore) {
        const target = await client.read({op:'locateTime', at:state.focusTime});
        if (target && local === epoch && showing()) renderer.jump(target.id);
      }
    } finally {
      drawing = false;
      if (pending && pending !== next) schedule();
    }
  }
  const sync = viewRefresh(showing, async current => {
    const answer = await client.read({op:'status'});
    if (!current()) return;
    client.update(answer);
    pending = answer;
    await draw();
    if (!current()) return;
    if (!answer.ready && !answer.targetBusy && answer.targetState === 'ready' && !opened) {
      opened = true;
      void safe(() => submit('logs.open'));
    }
    if (!$('refresh').hidden && !pending) notice();
    return answer.changeRevision;
  }, error => notice(error.message, true, true));

  function protect() {
    if (hold) return hold;
    if (!showing()) return;
    if (!state.following || !state.selection) return;
    renderer.hold();
    hold = client.command('logs.hold', {revision:state.revision})
      .then(() => sync.refresh()).finally(() => { hold = undefined; schedule(); });
    return hold;
  }
  function remember() {
    return client.command('logs.navigation', {state:{
      version:2, anchor:renderer.anchor(), selected, query:state.conditions,
      range:state.selection?.range, wrap:$('wrap').checked,
      showSource:$('show-source').checked, showTime:$('show-time').checked
    }});
  }

  function closeDetail() {
    detailVersion++;
    detail = undefined;
    $('detail').hidden = true;
    viewport.inert = false;
    showDetail();
    update();
  }
  function clearSelection() {
    closeDetail();
    selected = ordinal = undefined;
    renderer.select();
  }
  async function select(id, open = false, index) {
    const version = ++detailVersion;
    selected = id;
    ordinal = index;
    renderer.select(id);
    const inspect = open || !$('detail').hidden;
    if (inspect) {
      detail = undefined;
      showDetail();
      if ($('detail').hidden && !compact.matches) {
        const row = [...$('lines').querySelectorAll('.log-line')].find(n => n.dataset.id === id);
        if (row) renderer.jump(id, viewport.getBoundingClientRect().top - row.getBoundingClientRect().top);
      }
      $('detail').hidden = false;
      viewport.inert = compact.matches;
      $('detail').scrollTop = 0;
      if (open) $('detail-close').focus({preventScroll:true});
    }
    presentState();
    await protect();
    const current = () => showing() && detailVersion === version && selected === id;
    if (!inspect || !current()) return;
    const result = await client.detail(id, current);
    if (!result || !current()) return;
    detail = result;
    showDetail(detail);
    update();
  }
  async function navigate(direction, kind = 'match', first = false) {
    const local = epoch;
    if (!first && (queryTimer || querying)) { await applyQuery(); return; }
    if (kind === 'match' && !state.conditions?.query) return find();
    await protect();
    if (local !== epoch || !showing()) return;
    const target = await client.read({op:'navigate', record:first ? null : selected ?? null, direction, kind});
    if (!target || local !== epoch || !showing() || target.revision !== state.revision) return;
    if (renderer.jump(target.id)) await select(target.id, false, kind === 'match' ? target.ordinal : undefined);
  }

  function applyQuery() {
    clearTimeout(queryTimer);
    queryTimer = undefined;
    if (composing || !showing() || !state.selection || state.active || state.loading) return;
    if (querying) return querying.then(applyQuery);
    const conditions = readConditions(), local = epoch;
    const old = state.conditions;
    if (sameConditions(old, conditions)) return;
    querying = (async () => {
      await protect();
      if (!showing() || local !== epoch || !sameConditions(conditions, readConditions())) return;
      await client.command('logs.query', {conditions});
      if (local !== epoch) return;
      await sync.refresh();
      if (showing() && local === epoch && conditions.query && conditions.query !== old?.query &&
          sameConditions(conditions, readConditions()) && state.matches)
        await navigate(1, 'match', true);
    })().finally(() => querying = undefined);
    return querying;
  }
  function debounce() {
    if (!$('query').value) $('only').checked = false;
    clearTimeout(queryTimer);
    if (composing) return;
    queryTimer = setTimeout(() => void safe(applyQuery), 120);
  }

  async function submit(action, resume = false) {
    if (!showing() || submitting || composing || flush) return;
    const search = action === 'logs.search';
    let range = search || action === 'logs.open' ? ranges.read() : undefined;
    if (search && range.kind === 'latest') range = {kind:'recent', seconds:86400};
    const local = epoch;
    const current = () => local === epoch && showing();
    submitting = true;
    update();
    notice();
    try {
      await applyQuery();
      if (!current()) return;
      if (state.selection) {
        await protect();
        if (!current()) return;
        if (!resume && ['logs.open','logs.search','logs.latest'].includes(action)) await remember();
      }
      if (!current()) return;
      if (action === 'logs.previous') previous = true;
      if (range || action === 'logs.latest') rangeRequest = action;
      if (['logs.previous','logs.latest'].includes(action)) await client.command(action);
      else await client.intent(action, range ? {range,...(search ? {conditions:readConditions(), resume} : {})} : {});
      if (!current()) return;
    } catch (error) {
      if (current()) {
        previous = false;
        ranges.restore(state.selection?.range || {kind:'latest'});
      }
      throw error;
    } finally {
      if (local === epoch) {
        submitting = false;
        update();
        await sync.refresh();
      }
    }
  }

  async function save(one) {
    if (saving || flush || one && (!detail || detail.incomplete || detail.id !== selected)) return;
    const target = one ? {record:selected, context:$('export-context').checked} : {};
    const local = epoch, operation = new AbortController();
    saving = operation;
    update();
    notice();
    $('export-progress').textContent = t('logs.waitSave', {}, '等待保存');
    try {
      await applyQuery();
      if (local !== epoch || !showing()) return;
      await protect();
      if (local !== epoch || !showing() || one && target.record !== selected) return;
      const saved = await exportLogs(client, state, target, operation.signal, percent => {
        if (local === epoch && !operation.signal.aborted)
          $('export-progress').textContent = t('ui.export.value', {p0:percent}, '导出 {p0}%');
      });
      if (local === epoch) notice(saved ? t('ui.logs.exported', {}, '日志已导出') : t('ui.export.cancelled', {}, '导出已取消'));
    } finally {
      saving = undefined;
      if (!listeners.signal.aborted) update();
    }
  }
  click('copy', async () => {
    const row = detail;
    const current = () => showing() && row === detail && row.id === selected;
    if (!row || !current()) return;
    if (await sodeckClipboard.writeText(row.raw, current) !== false && current())
      document.getElementById('copy-label').textContent = t('ui.copied', {}, '已复制');
  });
  click('export', () => save(false));
  click('export-one', () => save(true));
  click('export-cancel', () => saving?.abort());

  function find() {
    document.querySelector('.log-tools').classList.add('finding');
    $('query').focus();
    $('query').select();
  }
  function clear() {
    $('query').value = '';
    $('only').checked = false;
    document.querySelector('.log-tools').classList.remove('finding');
    if ($('find').offsetWidth) $('find').focus();
    else $('query').focus();
    return applyQuery();
  }
  click('clear', clear);
  click('find', find);
  on($('query'), 'compositionstart', () => { composing = true; clearTimeout(queryTimer); });
  on($('query'), 'compositionend', () => { composing = false; debounce(); });
  on($('query'), 'input', debounce);
  for (const id of ['only','level','source']) on($(id), 'change', () => void safe(applyQuery));
  for (const id of ['level','source']) on(document.getElementById(id + '-chip'), 'click', () => {
    $(id).value = '';
    void safe(applyQuery);
  });
  click('prev-match', () => navigate(-1));
  click('next-match', () => navigate(1));
  click('warnings', () => navigate(1,'warning'));
  click('errors', () => navigate(1,'error'));
  click('hold', protect);
  click('detail-close', () => { closeDetail(); viewport.focus(); });
  click('dismiss', () => notice());
  click('refresh', sync.refresh);
  click('toggle-wrap', () => { $('wrap').checked = !$('wrap').checked; displayOptions(); });
  for (const id of ['wrap','show-source','show-time']) on($(id), 'change', () => displayOptions());
  on($('range'), 'change', () => {
    const kind = $('range').value;
    $('custom').hidden = kind !== 'custom';
    $('at-range').hidden = kind !== 'at';
    presentState();
    if (!['custom','at'].includes(kind)) void safe(() => submit(kind === 'latest' ? 'logs.latest' : 'logs.open'));
  });
  for (const id of ['read-custom','read-at','reload','retry']) click(id, () => submit('logs.open'));
  for (const action of ['earlier','later','previous','latest']) click(action, () => submit('logs.' + action));
  click('search-history', () => submit('logs.search'));
  click('resume-search', () => submit('logs.search', true));
  for (const id of ['stop','stop-all']) click(id, async () => {
    await client.command('logs.stop', {all:id === 'stop-all'});
    await sync.refresh();
  });

  on(viewport, 'scroll', () => {
    if (!showing()) return;
    if (renderer.scroll() && viewport.scrollTop + viewport.clientHeight < viewport.scrollHeight - 1)
      void safe(protect);
  });
  on(viewport, 'wheel', e => { if (showing() && e.deltaY < 0) void safe(protect); });
  on(viewport, 'keydown', e => { if (['Home','ArrowUp','PageUp'].includes(e.key)) void safe(protect); });
  on(document, 'selectionchange', () => {
    if (!showing()) return;
    if (renderer.selection()) void safe(protect);
    else schedule();
  });
  on($('lines'), 'click', e => {
    const id = e.target.closest('.log-line')?.dataset.id;
    if (!id || renderer.selection() || !showing()) return;
    void safe(async () => {
      if (e.target.closest('.expand')) {
        await protect();
        await client.command('logs.context', {record:id});
        await sync.refresh();
      } else await select(id, !!e.target.closest('button,.log-level'));
    });
  });
  on(window, 'keydown', e => {
    if (!showing() || composing || e.isComposing) return;
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
      e.preventDefault();
      find();
    } else if (e.key === 'F3' || e.key === 'Enter' && e.target === $('query')) {
      e.preventDefault();
      void safe(() => navigate(e.shiftKey ? -1 : 1));
    } else if (e.key === 'Escape') {
      e.preventDefault();
      if (menus.open) menus.close(true);
      else if (!$('detail').hidden) $('detail-close').click();
      else if ($('query').value || e.target === $('query')) void safe(clear);
    }
  });

  function suspend() {
    sync.invalidate();
    cancelAnimationFrame(frame);
    frame = pending = undefined;
    menus.close();
    renderer.hold();
    detailVersion++;
    clearTimeout(queryTimer);
    queryTimer = undefined;
  }
  async function resume() {
    await sync.refresh();
    if (showing() && selected && !$('detail').hidden && !detail) await select(selected);
  }
  lifecycle('viewChanged', sync.changed);
  lifecycle('resumed', resume);
  lifecycle('surfaceReady', async () => {
    if (!supported) return;
    await sodeck.request('event', {action:'resumeInput'});
    if (listeners.signal.aborted) return;
    enabled = true;
    update();
    await resume();
  });
  lifecycle('visibilityChanged', e => {
    visible = e.visible !== false;
    suspend();
    if (visible) return resume();
  });
  lifecycle('themeChanged', e => { theme(e.tokens); renderer.reflow(); });
  lifecycle('localeChanged', () => {
    presentState();
    if (detail) showDetail(detail);
    renderer.reflow();
    return sync.refresh();
  });
  lifecycle('connectionChanged', () => { suspend(); return resume(); });
  lifecycle('contextChanged', () => {
    epoch++;
    submitting = previous = false;
    saving?.abort();
    suspend();
    sync.reset();
    update();
    notice(t('ui.connection.changed.old.logs.are.retained.the.original.engine', {}, '连接已变化，保留旧日志；恢复前将核对原 Engine 和容器'));
    return resume();
  });
  lifecycle('flush', async e => {
    if (!valid()) return sodeck.flushed(e.id, t('ui.log.page.cannot.be.operated.now', {}, '日志页面当前不可操作'));
    if (saving) return sodeck.flushed(e.id, t('ui.logs.are.being.exported.finish.or.cancel.before.moving', {}, '日志正在导出，请完成或取消后移动'));
    if (submitting || querying || flush) return sodeck.flushed(e.id, t('ui.log.range.request.is.being.submitted.move.the.page', {}, '日志范围请求正在提交，请稍后再移动'));
    if (composing) return sodeck.flushed(e.id, t('ui.finish.composing.text.before.moving', {}, '请完成输入法组合后移动'));
    flush = e;
    try {
      await applyQuery();
      await hold;
      if (flush !== e || !valid()) return;
      suspend();
      frozen = true;
      update();
      if (state.ready) await remember();
      if (flush !== e) return;
      frozen = !!e.freeze;
      sodeck.flushed(e.id);
    } catch (error) {
      if (flush !== e) return;
      frozen = false;
      sodeck.flushed(e.id, error.message);
    } finally {
      if (flush === e) {
        flush = undefined;
        update();
        if (!frozen) void resume();
      }
    }
  });
  lifecycle('transferCancelled', async () => {
    if (flush?.freeze) sodeck.flushed(flush.id, t('runtime.request.cancelled.or.context.changed', {}, '请求已取消或上下文已改变'));
    flush = undefined;
    if (enabled) await sodeck.request('event', {action:'resumeInput'});
    if (listeners.signal.aborted) return;
    frozen = false;
    update();
    await resume();
  });
  function dispose() {
    epoch++;
    flush = undefined;
    listeners.abort();
    suspend();
    saving?.abort();
    renderer.dispose();
    client.dispose();
  }
  on(window, 'sodeck:unmount', dispose);
  theme(surface.tokens);
  document.getElementById('logs').hidden = false;
  document.querySelector('.log-tools').classList.remove('finding');
  ranges.restore(state.selection?.range || {kind:'latest'});
  renderer.reset();
  displayOptions({});
  writeConditions(state.conditions);
  $('export-context').checked = false;
  clearSelection();
  notice();
  presentState();
  if (!supported) notice(t('ui.requiresViewChanges', {}, '此 Docker 版本需要支持只读页面查询和变化通知的核心，请升级 SoDeck 后重启'), true);
  sodeck.prepared(true);
  return dispose;
}

function sameConditions(a, b) {
  return a?.query === b.query && a.only === b.only && a.levels[0] === b.levels[0] && a.sources[0] === b.sources[0];
}
function sameRange(a, b) {
  return a?.kind === b?.kind && a?.seconds === b?.seconds && a?.from === b?.from && a?.to === b?.to && a?.at === b?.at;
}
