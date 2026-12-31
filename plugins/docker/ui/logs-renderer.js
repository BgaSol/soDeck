import {language, t} from './localization.js';
import {LogLayout} from './logs-layout.js';

function element(tag, className, text) {
  const node = document.createElement(tag);
  node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function highlight(node, row, start, end) {
  let at = start;
  for (const [a,b] of row.matches) {
    if (a >= end) break;
    if (b <= start) continue;
    if (a > at) node.append(row.text.slice(at, a));
    at = Math.min(end, b);
    node.append(element('mark', '', row.text.slice(Math.max(a, start), at)));
  }
  node.append(row.text.slice(at, end));
}

function lines(rows, showSource, contextual, showTime) {
  const clock = new Intl.DateTimeFormat(language(), {hourCycle:'h23', hour:'2-digit', minute:'2-digit', second:'2-digit'});
  const date = new Intl.DateTimeFormat(language(), {year:'numeric', month:'2-digit', day:'2-digit'});
  let previous;
  return rows.map(row => {
    const node = element('div', 'log-line' + (row.context ? ' is-context' : ''));
    node.dataset.id = row.id;
    node.dataset.level = row.level;
    const time = element('button', 'log-time');
    const stamp = new Date(row.time ?? row.receivedAt);
    const day = date.format(stamp);
    const origin = row.time ? t('ui.source.time', {}, '源时间：') : t('ui.received.time.2', {}, '接收时间');
    time.title = origin + (row.time || stamp.toISOString());
    time.setAttribute('aria-label', t('logs.open', {}, '查看记录详情') + ' · ' + time.title);
    if (showTime) {
      if (previous && previous !== day) {
        time.classList.add('cross-day');
        time.append(element('span', 'date', day));
      }
      if (!row.time) time.append(t('logs.received', {}, '收'));
      time.append(clock.format(stamp), element('small', '', '.' + String(stamp.getMilliseconds()).padStart(3,'0')));
    } else {
      time.classList.add('compact');
      time.textContent = '›';
    }
    previous = day;
    const body = element('div', 'log-body');
    if (row.context) body.append(element('span', 'context-label', t('logs.context', {}, '上下文')));
    if (showSource) body.append(element('span', 'log-origin', row.source));
    const text = element('span', 'log-text');
    const prefix = row.levelSpan?.[1] || 0;
    if (row.level) {
      const level = element('span', 'log-level');
      if (prefix) highlight(level, row, 0, prefix);
      else level.textContent = row.level + ' ';
      text.append(level);
    }
    highlight(text, row, prefix, row.text.length);
    body.append(text);
    if (row.length > row.text.length || row.incomplete) {
      const label = row.incomplete ? t('ui.view.retained.portion', {}, '查看已保留部分')
        : row.matched && !row.matches.length ? t('logs.after', {}, '命中在预览之后') : t('ui.view.full.text', {}, '查看全文');
      body.append(element('button', 'log-context', label));
    }
    if (contextual && row.matched && !row.context)
      body.append(element('button', 'log-context expand', t('ui.context', {}, '上下文')));
    node.append(time, body);
    return node;
  });
}

export function createLogRenderer(viewport, root, schedule = () => {}) {
  let layout = new LogLayout(), lastHeight;
  let revision, generation = 0, dirty = true, anchor, selected, windowKey, corrected;
  let lastTop = 0, lastAnchor, width = viewport.clientWidth;
  const visibleAnchor = () => layout.anchor(viewport.scrollTop - root.offsetTop);
  const selection = () => {
    const range = getSelection();
    return !range?.isCollapsed && root.contains(range?.anchorNode);
  };
  function select(id) {
    selected = id;
    for (const node of root.querySelectorAll('.log-line'))
      node.classList.toggle('selected', node.dataset.id === id);
  }
  function reflow() {
    anchor ??= lastTop === viewport.scrollTop ? lastAnchor : visibleAnchor();
    generation++;
    dirty = true;
    schedule();
  }
  const resize = new ResizeObserver(() => {
    if (width !== viewport.clientWidth) reflow();
    else schedule();
  });
  resize.observe(viewport);

  async function paint(client, state, showSource, showTime = true) {
    if (!state.revision || selection()) return false;
    // requestAnimationFrame can precede ResizeObserver when a details rail opens.
    if (width !== viewport.clientWidth) {
      width = viewport.clientWidth;
      dirty = true;
    }
    const local = ++generation;
    const current = () => generation === local;
    const changed = revision !== state.revision;
    if (!changed && !dirty && !anchor && viewport.scrollTop === lastTop && lastHeight === viewport.clientHeight) return true;
    const ids = changed ? await client.layout(state.revision, current) : layout.ids;
    if (!current() || !ids) return false;
    const old = anchor || visibleAnchor();
    const startTop = viewport.scrollTop;
    // Layout, rows and revision become visible together, including after a failed page.
    const next = changed || dirty ? new LogLayout() : layout;
    if (next !== layout) {
      if (state.total !== undefined && state.total !== ids.length)
        throw Error(t('ui.log.projection.changed', {}, '日志投影已更新'));
      if (!dirty) next.heights = new Map(layout.heights);
      next.reset(ids, false, parseFloat(getComputedStyle(root).lineHeight) || 25);
    }
    const height = viewport.clientHeight;
    const bottom = Math.max(0, next.offset(ids.length) - height);
    const restore = next.restore(old);
    const position = state.following ? bottom : Math.min(bottom, Math.max(0, restore ?? startTop - root.offsetTop));
    const start = Math.max(0, next.index(position) - 8);
    const end = Math.min(ids.length, next.index(position + height) + 16);
    const key = [state.revision, start, end, showSource, showTime].join(':');
    if (key !== windowKey || next !== layout) {
      const rows = await client.rows(state.revision, start, end - start, current);
      if (!current() || !rows || selection()) return false;
      if (rows.length !== end - start || rows.some((row,i) => row.id !== ids[start+i]))
        throw Error(t('ui.log.projection.changed', {}, '日志投影已更新'));
      const before = element('div', 'log-spacer'), after = element('div', 'log-spacer');
      const nodes = lines(rows, showSource, state.mode === 'search' || state.conditions?.only, showTime);
      before.style.height = next.offset(start) + 'px';
      after.style.height = next.offset(ids.length) - next.offset(end) + 'px';
      root.replaceChildren(before, ...nodes, after);
      select(selected);
      nodes.forEach((node,i) => next.measure(start+i, node.getBoundingClientRect().height));
      windowKey = key;
      revision = state.revision;
      layout = next;
      dirty = false;
    }
    // Write once. A fractional target rounded by the WebView must not drive a second paint.
    const target = state.following ? viewport.scrollHeight : (next.restore(old) ?? position) + root.offsetTop;
    if (Math.abs(viewport.scrollTop - target) >= .5) viewport.scrollTop = target;
    lastHeight = height;
    corrected = lastTop = viewport.scrollTop;
    lastAnchor = visibleAnchor();
    anchor = undefined;
    return true;
  }
  return {
    paint, reflow, select, selection, anchor:visibleAnchor,
    has:id => layout.ids.includes(id),
    scroll() {
      if (viewport.scrollTop === corrected) return false;
      corrected = lastHeight = undefined;
      lastTop = viewport.scrollTop;
      lastAnchor = visibleAnchor();
      generation++;
      anchor = undefined;
      schedule();
      return true;
    },
    jump(id, pixel) {
      if (!id || !layout.ids.includes(id)) return false;
      const row = [...root.querySelectorAll('.log-line')].find(n => n.dataset.id === id);
      const rect = row?.getBoundingClientRect(), bounds = viewport.getBoundingClientRect();
      if (pixel === undefined && rect && rect.top >= bounds.top && rect.bottom <= bounds.bottom) return true;
      anchor = {id, pixel:pixel ?? -Math.round(viewport.clientHeight / 3)};
      generation++;
      schedule();
      return true;
    },
    hold() { generation++; },
    reset() {
      generation++;
      revision = windowKey = lastAnchor = anchor = undefined;
      layout.reset([], true);
      dirty = true;
      root.replaceChildren();
    },
    dispose() { generation++; resize.disconnect(); }
  };
}
