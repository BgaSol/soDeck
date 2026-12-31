import {language, t, time} from './localization.js';

export const $ = id => document.getElementById('log-' + id);
const value = (id, text) => {
  if ($(id).textContent !== text) $(id).textContent = text;
};
const zone = () => Intl.DateTimeFormat().resolvedOptions().timeZone;
const span = (from, to) => from && to ? time(from) + ' – ' + time(to) : '';

export function notice(message = '', failure = false, retry = false) {
  $('message').hidden = !message;
  $('message').classList.toggle('failure', failure);
  value('notice', message);
  $('refresh').hidden = !retry;
}

export function theme(tokens) {
  for (const [key, color] of Object.entries(tokens || {}))
    document.documentElement.style.setProperty('--' + key, color);
  document.documentElement.style.colorScheme = tokens?.['color-scheme'] || 'light';
}

export function readConditions() {
  const query = $('query').value;
  const selected = id => $(id).value ? [$(id).value] : [];
  return {query, only:!!query && $('only').checked, levels:selected('level'),
    sources:$('source').hidden ? [] : selected('source')};
}

export function writeConditions(conditions) {
  $('query').value = conditions?.query || '';
  $('only').checked = !!conditions?.only;
  $('level').value = conditions?.levels?.[0] || '';
  $('source').value = conditions?.sources?.[0] || '';
}

export function controls(state, {enabled, submitting, saving, detail}) {
  const busy = submitting || state.loading || state.active;
  document.getElementById('logs').inert = !enabled;
  for (const id of ['range','from','to','at','read-custom','read-at','reload','search-history',
    'resume-search','latest','earlier','later','previous','retry'])
    $(id).disabled = !enabled || !!busy;
  for (const id of ['query','level','source','only','clear'])
    $(id).disabled = !enabled || !!busy;
  $('only').disabled ||= !$('query').value;
  for (const id of ['level-chip','source-chip'])
    document.getElementById(id).disabled = !!busy;
  $('export').disabled = !!saving || !!busy || !state.total;
  $('export-one').disabled = !!saving || !!busy || !detail || detail.incomplete;
  $('copy').disabled = !detail;
  $('saving').hidden = !saving;
  $('stop-all').disabled = !state.receiving && !state.active && !state.loading;
  $('previous').hidden = !state.hasPrevious;
  $('source').hidden = !!state.source?.tty;
  document.getElementById('merged').hidden = !$('source').hidden;
}

function status(state) {
  if (state.stopped) return t('logs.idle', {}, '读取已停止');
  if (!state.selection && (!state.ready || state.loading || state.active)) return t('ui.connecting.to.logs', {}, '正在连接日志');
  if (state.receiving) return state.following ? t('ui.following', {}, '正在跟随') : t('logs.held', {}, '阅读位置已固定');
  if (state.mode !== 'latest') return t('logs.history', {}, '历史记录');
  if (state.source?.status === 'exited') return t('ui.stopped', {}, '已停止');
  return t('logs.retainedOnly', {}, '仅显示已读内容');
}

function coverage(state) {
  const c = state.coverage || {};
  const pending = state.pending;
  const parts = [];
  if (c.searched) {
    parts.push(c.state === 'complete' ? t('ui.searched.readable.logs.in.the.selected.time.range', {}, '已搜索所选时段内当前可读日志')
      : c.state === 'reading' ? t('ui.searching.history', {}, '正在搜索历史') : t('ui.search.incomplete', {}, '搜索未完成'));
    if (c.checkedFrom) parts.push(span(c.checkedFrom, c.to));
    if (c.reason) parts.push(c.reason);
  } else if (c.state === 'retained') parts.push(t('logs.retained', {}, '仅查找保留的记录，未重新搜索历史'));
  else if (c.reason && !c.to) parts.push(c.reason);
  if (state.retainedPartial || c.retainedPartial) parts.push(t('logs.partial', {}, '部分日志未完整保留'));
  $('coverage').hidden = !parts.length;
  $('coverage').classList.toggle('failure', c.state === 'partial' || !!(c.retainedPartial || state.retainedPartial));
  value('coverage', parts.join(' · '));
  $('task').hidden = !state.active && !state.loading;
  const checking = pending?.checkingFrom ? pending : c;
  const progress = pending?.action === 'logs.search' && checking.checkingFrom ? t('logs.checking', {from:time(checking.checkingFrom),to:time(checking.checkedFrom)}, '正在检查 {from} – {to}')
    : pending?.action === 'logs.search' ? t('ui.searching.history', {}, '正在搜索历史')
    : pending?.reason || t('ui.reading.logs', {}, '正在读取日志…');
  const range = pending?.range;
  const kind = range?.kind === 'recent' ? String(range.seconds) : range?.kind;
  const label = Array.from($('range').options).find(option => option.value === kind)?.textContent;
  value('progress', [progress, label].filter(Boolean).join(' · '));
  const error = state.targetError?.message || state.targetError || state.error;
  $('problem').hidden = !error;
  value('error', error || '');
}

export function present(state, snapshot, ordinal) {
  const source = state.source || snapshot;
  const name = source.name || snapshot.name || t('ui.container', {}, '容器');
  const server = snapshot.context?.serverId || source.context?.serverId || '';
  const title = document.getElementById('title');
  if (title.textContent !== name) title.textContent = name;
  value('server', server);
  value('name', name);
  document.getElementById('state').textContent = source.status === 'running' ? t('ui.running.2', {}, '运行中')
    : source.status === 'exited' ? t('ui.stopped', {}, '已停止') : source.status || t('logs.notReady', {}, '尚未核对目标');
  value('origin-label', [server, source.containerId, source.engine?.name, source.engine?.id, source.endpoint || snapshot.endpoint,
    source.tty === undefined ? '' : source.tty ? 'TTY · ' + t('logs.merged', {}, '已合并') : 'stdout / stderr'].filter(Boolean).join('\n'));
  const range = $('range').selectedOptions[0]?.textContent || '';
  document.getElementById('range-label').textContent = range;
  $('range').title = range + ' · ' + zone();
  const filter = state.conditions || {};
  const query = !!filter.query;
  const draft = !!$('query').value;
  const level = filter.levels?.[0], origin = filter.sources?.[0];
  $('conditions').hidden = !draft && !level && !origin && !query;
  $('filter').classList.toggle('active', !!(level || origin || filter.only));
  for (const [id, label] of [['level', level], ['source', origin]]) {
    const chip = document.getElementById(id + '-chip');
    chip.hidden = !label;
    if (label) {
      chip.textContent = (label === 'unknown' ? t('ui.not.labelled', {}, '未标注') : label) + ' ×';
      chip.title = t('logs.remove', {}, '移除条件');
    }
  }
  $('only').parentElement.hidden = !draft;
  $('search-history').hidden = !draft;
  $('search-history').querySelector('span').textContent = $('range').value === 'latest'
    ? t('logs.searchDay', {}, '搜索过去 24 小时') : t('ui.search.history', {}, '搜索历史…');
  $('resume-search').hidden = !state.coverage?.resumeBefore || !!state.active;
  const count = state.matches || 0;
  value('matches', !query ? '' : (ordinal ? ordinal + ' / ' : '') + t('logs.matches', {count}, '{count} 条匹配'));
  for (const id of ['next-match','prev-match']) {
    $(id).hidden = !draft;
    $(id).disabled = !count && filter.query === $('query').value;
  }
  $('earlier').hidden = !state.windowTotal;
  $('later').hidden = !state.windowTotal || state.mode === 'latest';
  $('empty').hidden = !!state.total;
  if (!state.total) value('empty', state.loading || state.active || !state.ready ? t('ui.reading.logs', {}, '正在读取日志…')
    : state.error ? t('ui.log.reading.incomplete.check.the.message.and.retry', {}, '日志读取未完成，请查看提示并重试')
    : query || level || origin ? t('ui.no.matches.in.loaded.logs.search.history.or.change', {}, '已加载日志中没有匹配，可搜索历史或调整条件')
    : t('ui.no.readable.stdout.stderr.logs.try.another.time.range', {}, '当前没有可读取的 stdout/stderr 日志，可选择其他时段；只写入文件的应用日志不在此处读取'));
  coverage(state);
  value('status', status(state));
  const live = state.receiving && state.following && !state.error && !state.targetError;
  $('status').classList.toggle('live', !!live);
  $('hold').hidden = !live;
  const total = state.total || 0, loaded = state.windowTotal || 0;
  const counts = t('logs.resultCount', {count:total,loaded}, '{count} 条结果 / {loaded} 条已加载');
  value('counts', counts);
  value('scope', total === loaded ? t('logs.loaded', {count:loaded}, '已加载 {count} 条') : counts);
  $('tail').hidden = state.coverage?.state !== 'preview';
  value('limits', state.coverage?.reason || '');
  const selection = state.selection;
  value('selected-range', selection?.from ? t('ui.selected.range.value.value', {p0:time(selection.from),p1:time(selection.to)}, '所选时段 {p0}–{p1}')
    : t('ui.latest.readable.output', {}, '最新可读输出'));
  value('bounds', span(state.first, state.last));
  value('timezone', t('logs.timezone', {zone:zone()}, '时间按 {zone} 显示与输入'));
  for (const [id, n] of [['warnings', state.warningCount], ['errors', state.errorCount]]) {
    $(id).disabled = !n;
    $(id).lastElementChild.textContent = String(n || 0);
  }
  $('latest').hidden = !state.selection || state.following && state.mode === 'latest' && !state.stopped;
  $('latest').lastElementChild.textContent = state.receiving && (state.newCount || !state.countKnown)
    ? state.countKnown ? t('logs.newCount', {count:state.newCount}, '{count} 条新日志 · 回到最新') : t('ui.new.logs.back.to.latest', {}, '有新日志 · 回到最新')
    : t('ui.back.to.latest', {}, '回到最新');
  $('last-output').hidden = !$('latest').hidden || !state.last;
  if (state.last) value('last-output', t('logs.time', {}, '最后输出') + ' ' + new Date(state.last).toLocaleString(language(),
    {month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',second:'2-digit',hourCycle:'h23',timeZoneName:'shortOffset'}));
}

export function showDetail(row) {
  value('detail-time', !row ? t('ui.reading.logs', {}, '正在读取日志…')
    : (row.time ? t('ui.source.time', {}, '源时间：') + row.time : t('ui.received.time.2', {}, '接收时间') + ' ' + time(row.receivedAt))
      + ' · ' + row.source + (row.incomplete ? t('ui.partially.retained', {}, ' · 未完整保留') : ''));
  value('detail-raw', row?.raw || '');
  document.getElementById('copy-label').textContent = row?.incomplete
    ? t('ui.copy.retained.portion', {}, '复制已保留部分') : t('ui.copy.original.text', {}, '复制原文');
  $('json').hidden = true;
  $('json').open = false;
  value('detail-json', '');
  if (row) {
    try {
      const data = JSON.parse(row.time ? row.raw.replace(/^\S+\s/,'') : row.raw);
      value('detail-json', JSON.stringify(data, null, 2));
      $('json').hidden = false;
    } catch { /* Plain text remains available. */ }
  }
}

export function bindMenus(on) {
  let menu;
  function closeMenu(focus = false) {
    if (!menu) return;
    const {panel, trigger, position} = menu;
    menu = undefined;
    position.dispose();
    panel.hidden = true;
    trigger.setAttribute('aria-expanded', 'false');
    if (focus) trigger.focus();
  }
  for (const trigger of document.querySelectorAll('#logs [aria-controls]')) {
    const panel = document.getElementById(trigger.getAttribute('aria-controls'));
    on(trigger, 'click', () => {
      if (menu?.trigger === trigger) return closeMenu(true);
      closeMenu();
      panel.hidden = false;
      trigger.setAttribute('aria-expanded', 'true');
      const position = SoDeckMenuPosition.attachMenuPosition(panel, trigger, {onInvalid:closeMenu});
      menu = {panel, trigger, position};
      position.ready.then(() => {
        if (menu?.panel === panel) (panel.querySelector('select:not([hidden]),input,button:enabled') || panel).focus();
      });
    });
    on(panel, 'click', e => { if (e.target.closest('button')) closeMenu(true); });
  }
  on(document, 'pointerdown', e => {
    if (menu && !menu.panel.contains(e.target) && !menu.trigger.contains(e.target)) closeMenu();
  });
  on(document, 'focusin', e => {
    if (menu && !menu.panel.contains(e.target) && !menu.trigger.contains(e.target)) closeMenu();
  });

  return {
    get open() { return !!menu; },
    close:closeMenu
  };
}
