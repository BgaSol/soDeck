import {t} from './localization.js';
import {createRenderer} from './render.js';
import {createInterfacePicker} from './interface-picker.js';
import {firstPage, readProjection} from './projection.js';

SoDeckMotion.observeMotion(document);
const $ = id => document.getElementById(id);
const event = data => sodeck.request('event', data);
const groups = ['device', 'collection', 'disks', 'other-mounts'];
const restoredToggles = new Set();
const emptyHistory = {cpu: [], memory: [], receive: [], send: []};
let snapshot, projection, expectedContext, picker, appliedSettings;
let visible = false, ready = false, supported = false, frozen = false, restoreScroll = false;
let contextEpoch = 0, epoch = 0, pending, queued = false, writes = 0;
let ageTimer, navigationTimer, savedScroll, retryTimer, failures = 0, wanted = -1n;
let filesystemMode, cursors, filesChanged;
let controlError = '', selectionError = '', pollError = '', controlPending = false;
let historyEnd = Date.now();
const renderer = createRenderer(() => ({
  snapshot, actionError: controlError || selectionError, pollError, controlPending, canRetry: supported && !!pollError,
  histories: projection?.histories ?? emptyHistory, historyEnd
}));
const {render, renderHistory, reconcileFiles, options, text} = renderer;
const active = () => ready && visible && !frozen && supported;
const matchesContext = data => !expectedContext ||
  Object.entries(expectedContext).every(([key, value]) => data.context?.[key] === value);

function renderFiles(files) {
  const summary = snapshot.filesystemSummary;
  text('filesystem-warnings', summary.warnings ? t('status.spaceWarnings',{count:summary.warnings},'{count} 项空间偏紧') : '');
  const hidden = summary.auxiliary + summary.system;
  $('other-mounts').hidden = !hidden;
  text('other-mounts-label', t('status.otherMounts',{count:hidden},'其他挂载（{count}）'));
  for (const name of ['auxiliary', 'system']) {
    if (!files[name]) $(name + '-section').hidden = true;
  }
  const focused = document.activeElement, focusedRow = focused?.closest('.filesystem'), previousParent = focusedRow?.parentElement;
  for (const [name, page] of Object.entries(files)) {
    const prefix = name === filesystemMode ? '' : name + '-';
    cursors[name] = page;
    $(prefix + 'previous').disabled = !page.previous.length;
    $(prefix + 'next').disabled = page.next == null;
    $(prefix + 'paging').hidden = !page.offset && page.next == null;
    text(prefix + 'page-label', page.total ? (page.offset + 1) + '–' + (page.offset + page.items.length) + ' / ' + page.total : '');
    if (prefix) $(name + '-section').hidden = !page.total;
    reconcileFiles($(prefix + 'filesystems'), page.items);
  }
  $('all-filesystems').hidden = !summary.primary || (filesystemMode === 'overview' && summary.primary <= files.overview.total);
  text('all-filesystems', filesystemMode === 'overview' ? t('status.primaryStorage',{count:summary.primary},'展开主要存储（{count}）') : t("ui.hide.primary.storage",{},"收起主要存储"));
  if (focusedRow?.isConnected && previousParent !== focusedRow.parentElement && document.activeElement === document.body && focused.getClientRects().length) focused.focus({ preventScroll: true });
}

function restoreNavigation() {
  const expanded = snapshot?.navigation?.expandedGroups ?? ['device', 'disks'];
  for (const id of groups) {
    const open = expanded.includes(id);
    if ($(id).open !== open) { restoredToggles.add(id); $(id).open = open; }
  }
}

function commit(next) {
  const previous = projection;
  projection = next;
  snapshot = next.snapshot;
  if (restoreScroll) restoreNavigation();
  if (next.interfaces !== previous?.interfaces || snapshot.network.device?.id !== previous?.snapshot.network.device?.id) {
    picker.update(next.interfaces, snapshot.network.device);
  }
  if (next.disks !== previous?.disks || snapshot.disk.device?.id !== previous?.snapshot.disk.device?.id) {
    options($('disk'), next.disks, snapshot.disk.device);
  }
  if (next.files !== previous?.files) renderFiles(next.files);
  filesChanged = false;
  render();
  updateClock();
  if (next.histories !== previous?.histories || snapshot.intervalSeconds !== previous?.snapshot.intervalSeconds ||
      snapshot.paused !== previous?.snapshot.paused || snapshot.connected !== previous?.snapshot.connected) {
    historyEnd = Date.now();
    renderHistory();
  }
  if (restoreScroll) {
    $('scroll').scrollTop = snapshot.navigation?.scrollTop || 0;
    savedScroll = $('scroll').scrollTop;
    restoreScroll = false;
  }
}

// Only relative ages, uptime and the history window advance locally.
function updateClock() {
  const needed = active() && snapshot?.groups.some(group => group.observedAt);
  if (needed && ageTimer == null) ageTimer = setInterval(freshness, 1000);
  if (!needed) { clearInterval(ageTimer); ageTimer = undefined; }
}

function freshness() {
  renderer.freshness();
  if (projection && Date.now() - historyEnd >= 5000) {
    const priorStart = historyEnd - 300000;
    historyEnd = Date.now();
    if (Object.values(projection.histories).some(points => points.some(p => p.at >= priorStart))) renderHistory();
  }
}

async function readRound(round, minimum) {
  const read = async query => {
    // In particular a cursorExpired reply can otherwise start a new page
    // request after we have hidden, frozen or replaced this Context.
    if (round !== epoch) throw new Error();
    const data = await sodeck.request('read', query);
    if (round !== epoch) throw new Error();
    if (query.action === 'snapshot' && !data.unchanged && !matchesContext(data)) {
      // During handoff an older snapshot can arrive on a still-valid
      // Surface. Discard its contents and retry the current Context only.
      // A host rejection with staleContext below is terminal.
      throw new Error(t('backend.staleContext'));
    }
    return data;
  };
  try {
    const next = await readProjection(read, projection, {
      minimum, mode: filesystemMode, cursors, filesChanged, expanded: restoreScroll ? undefined : $('other-mounts').open
    });
    if (round !== epoch) return;
    const recovered = !!pollError;
    pollError = '';
    if (projection !== next) commit(next);
    else if (recovered) freshness();
    failures = 0;
    const applied = BigInt(next.snapshot.changeRevision);
    if (applied > wanted) wanted = applied;
  } catch (error) {
    if (round !== epoch) return;
    const code = error.data?.code ?? error.code;
    const delay = [250, 1000, 3000][failures++];
    if (delay && !['surfaceClosed', 'staleContext', 'invalidParams'].includes(code)) {
      retryTimer = setTimeout(readCurrent, delay);
      // New samples can supersede a page. Keep the last complete projection
      // on screen without flashing an error while retries are available.
      if (code === 'revisionExpired') return;
    }
    pollError = error.message || String(error);
    freshness();
  }
}

function readCurrent() {
  if (!active() || writes) return;
  if (pending) return pending;
  clearTimeout(retryTimer);
  queued = false;
  pending = readRound(epoch, wanted).finally(() => {
    pending = undefined;
    if (queued || (!failures && projection && wanted > BigInt(projection.snapshot.changeRevision))) return readCurrent();
  });
  return pending;
}

// Invalidate both successful and failed reads. Existing IPC still consumes
// its original slot until completion, even if another Context has taken over.
function invalidate() {
  epoch++;
  clearTimeout(retryTimer);
  failures = 0;
  queued = true;
}

function reload() {
  invalidate();
  return readCurrent();
}

function schedule() {
  updateClock();
  clearTimeout(navigationTimer);
  navigationTimer = undefined;
  invalidate();
  if (!active()) return;
  freshness();
  void readCurrent();
}

async function change(data) {
  if (!active()) return;
  const scope = contextEpoch;
  const control = data.action !== 'navigation';
  if (control && controlPending) return;
  invalidate();
  writes++;
  if (control) { controlPending = true; freshness(); }
  let message = '';
  try {
    await event(data);
  } catch (error) {
    message = error.message || String(error);
  } finally {
    if (scope === contextEpoch) {
      if (control) controlError = message;
      else selectionError = message;
      writes--;
      await readCurrent();
      if (scope === contextEpoch) {
        if (control) controlPending = false;
        if (active()) freshness();
      }
    }
  }
}

const navigate = state => change({action: 'navigation', state});
$('refresh').onclick = () => pollError ? void reload() : void change({action: 'refresh'});
$('pause').onclick = () => void change({action: snapshot?.paused ? 'resume' : 'pause'});
$('disk').onchange = () => {
  const diskId = $('disk').value;
  $('disk').value = snapshot.disk.device?.id ?? '';
  void navigate({diskId});
};
function showFiles() {
  filesChanged = true;
  void reload();
}
for (const prefix of ['', 'auxiliary-', 'system-']) {
  const name = () => prefix ? prefix.slice(0, -1) : filesystemMode;
  $(prefix + 'previous').onclick = () => {
    const page = cursors[name()];
    cursors[name()] = {...page, offset: page.previous.at(-1) ?? 0, previous: page.previous.slice(0, -1)};
    showFiles();
  };
  $(prefix + 'next').onclick = () => {
    const page = cursors[name()];
    if (page.next == null || page.next <= page.offset) return;
    cursors[name()] = {...page, offset: page.next, previous: [...page.previous, page.offset]};
    showFiles();
  };
}
$('all-filesystems').onclick = () => { filesystemMode = filesystemMode === 'overview' ? 'primary' : 'overview'; showFiles(); };
function saveScroll() {
  clearTimeout(navigationTimer);
  navigationTimer = undefined;
  if (!active() || restoreScroll || savedScroll === $('scroll').scrollTop) return;
  savedScroll = $('scroll').scrollTop;
  void event({action: 'navigation', state: {scrollTop: savedScroll}}).catch(() => {});
}
$('scroll').onscroll = () => {
  picker?.close();
  clearTimeout(navigationTimer);
  navigationTimer = undefined;
  if (active() && !restoreScroll && savedScroll !== $('scroll').scrollTop) navigationTimer = setTimeout(saveScroll, 300);
};
for (const id of groups) $(id).addEventListener('toggle', () => {
  if (restoredToggles.delete(id) || restoreScroll || !active()) return;
  if (id === 'other-mounts' && $(id).open) showFiles();
  void event({action: 'navigation', state: {expandedGroups: groups.filter(name => $(name).open)}}).catch(() => {});
});
$('history-details').addEventListener('toggle', renderHistory);
function tokens(values) {
  for (const [key, value] of Object.entries(values || {})) {
    if (key === 'color-scheme') document.documentElement.style.colorScheme = value;
    else document.documentElement.style.setProperty('--' + key, value);
  }
}
function settingsApplied(settings) {
  appliedSettings = settings;
  if (settings) void sodeck.request('settings', { op: 'applied', pageId: settings.pageId, definitionToken: settings.definitionToken, revision: settings.revision }).catch(() => {});
}

function reset(context, initial) {
  contextEpoch++;
  wanted = -1n;
  writes = 0;
  controlPending = false;
  expectedContext = context;
  snapshot = initial && matchesContext(initial) ? initial : undefined;
  projection = undefined;
  controlError = selectionError = '';
  pollError = supported ? '' : t('ui.updateCore');
  restoreScroll = true;
  filesystemMode = 'overview';
  cursors = Object.fromEntries(['overview', 'primary', 'auxiliary', 'system'].map(name => [name, firstPage()]));
  filesChanged = false;
  text('filesystem-warnings', '');
  renderer.resetFiles();
  for (const id of ['filesystems','auxiliary-filesystems','system-filesystems','group-details','history-values']) $(id).replaceChildren();
  for (const id of ['paging', 'other-mounts', 'all-filesystems']) $(id).hidden = true;
  picker.close(); picker.update([], null); options($('disk'), [], null);
  restoreNavigation();
  render(); renderHistory();
  schedule();
}

addEventListener('sodeck:mount', ({detail}) => {
  picker?.dispose();
  picker = createInterfacePicker(id => void navigate({interfaceId: id}));
  ready = frozen = false;
  supported = detail.capabilities?.viewRead === true && detail.capabilities?.viewChanged === true;
  visible = detail.visible !== false;
  tokens(detail.tokens);
  settingsApplied(detail.settings);
  reset(detail.context ?? detail.data?.context, supported ? detail.data : undefined);
  sodeck.prepared(true);
});
addEventListener('sodeck:surfaceReady', () => {
  if (!picker || ready) return;
  ready = true;
  schedule();
});
addEventListener('sodeck:viewChanged', ({detail}) => {
  if (!picker) return;
  const revision = BigInt(detail.revision);
  if (revision <= wanted) return;
  wanted = revision;
  void readCurrent();
});
addEventListener('sodeck:resumed', () => {
  // A read started before activation cannot rule out a lost notification.
  if (active() && pending) queued = true;
  else void readCurrent();
});
addEventListener('sodeck:localeChanged', () => {
  if (!picker) return;
  if (!supported) pollError = t('ui.updateCore');
  render(); renderHistory(); picker.localize();
  for (const id of ['filesystems','auxiliary-filesystems','system-filesystems']) renderer.localizeFiles($(id));
});
addEventListener('sodeck:themeChanged', e => { picker?.close(); tokens(e.detail.tokens); });
addEventListener('sodeck:settingsChanged', ({detail: {settings}}) => {
  if (!picker || !settings) return;
  // The host also sends the current settings on every reveal.
  const changed = ['pageId', 'definitionToken', 'revision'].some(key => appliedSettings?.[key] !== settings[key]);
  settingsApplied(settings);
  if (changed) void reload();
});
addEventListener('sodeck:visibilityChanged', e => {
  if (!picker || visible === e.detail.visible) return;
  picker.close();
  if (!e.detail.visible) saveScroll();
  visible = e.detail.visible;
  schedule();
});
addEventListener('sodeck:contextChanged', e => {
  if (!picker) return;
  // The host replaces this Surface. Its old token cannot read the new Context.
  ready = false;
  reset(e.detail.context);
  picker.dispose();
  picker = undefined;
});
addEventListener('sodeck:flush', ({detail}) => {
  if (!picker) return;
  saveScroll();
  if (detail.freeze) { frozen = true; picker.close(); schedule(); }
  sodeck.flushed(detail.id);
});
addEventListener('sodeck:transferCancelled', () => { if (frozen) { frozen = false; schedule(); } });
addEventListener('sodeck:unmount', () => {
  contextEpoch++;
  ready = visible = false;
  picker?.dispose();
  picker = undefined;
  schedule();
});
