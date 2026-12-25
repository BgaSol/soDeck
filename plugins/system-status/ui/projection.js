import {t} from './localization.js';

// A failed request still has a sibling occupying the second Surface slot.
// Drain both before another round can start.
async function pair(a, b) {
  const results = await Promise.allSettled([a, b]);
  for (const result of results) if (result.status === 'rejected') throw result.reason;
  return results.map(result => result.value);
}

function invalidPage() {
  return new Error(t('ui.invalidPage'));
}

function revision(value) {
  return typeof value === 'string' && /^(0|[1-9]\d{0,19})$/.test(value) && BigInt(value) <= 18446744073709551615n;
}

async function devices(list, kind) {
  const rows = [];
  let page;
  do {
    page = await list(kind, rows.length);
    rows.push(...page.items);
  } while (page.nextOffset != null);
  return rows;
}

export function firstPage() {
  return {offset: 0, previous: [], next: null, revision: null};
}

async function filesystem(list, group, cursor) {
  let page;
  try { page = await list('filesystems', cursor.offset, group); }
  catch (error) {
    if (!cursor.offset || error.data?.code !== 'cursorExpired') throw error;
  }
  if (!page || (cursor.offset && page.listRevision !== cursor.revision)) {
    cursor = firstPage();
    page = await list('filesystems', 0, group);
  }
  return {...cursor, revision: page.listRevision, items: page.items, total: page.total, next: page.nextOffset};
}

// The projection is returned only after all the visible pages belong to one
// snapshot. A collecting/paused transition can reuse the completed data.
export async function readProjection(read, previous, {mode, cursors, expanded, filesChanged, minimum}) {
  const answer = await read({action: 'snapshot', knownRevision: previous?.snapshot.revision});
  if (!revision(answer.revision) || answer.changeRevision !== answer.revision ||
      BigInt(answer.revision) < minimum || (answer.unchanged && answer.revision !== previous?.snapshot.revision)) {
    throw invalidPage();
  }
  if (answer.unchanged && !filesChanged) return previous;
  const snapshot = answer.unchanged ? previous.snapshot : answer;
  if (!revision(snapshot.dataRevision)) throw invalidPage();
  const query = async params => {
    const page = await read({...params, expectedRevision: snapshot.revision});
    if (page.revision !== snapshot.revision) throw invalidPage();
    return page;
  };
  const list = async (kind, offset, group) => {
    const page = await query({action: 'list', kind, offset, group});
    if (!Array.isArray(page.items)) throw invalidPage();
    const end = offset + page.items.length;
    if (page.offset !== offset || !Number.isSafeInteger(page.total) || page.total > 512 ||
        end > page.total || (page.nextOffset == null ? end !== page.total : page.nextOffset !== end || end <= offset)) {
      throw invalidPage();
    }
    return page;
  };
  const series = async seriesKey => {
    const {points} = await query({action: 'history', seriesKey});
    if (!Array.isArray(points)) throw invalidPage();
    return points;
  };
  const changed = snapshot.dataRevision !== previous?.snapshot.dataRevision;
  const next = {...previous, snapshot};
  if (changed) {
    [next.interfaces, next.disks] = await pair(devices(list, 'interfaces'), devices(list, 'disks'));
  }
  if (changed || filesChanged) {
    const files = {[mode]: await filesystem(list, mode, cursors[mode])};
    const summary = snapshot.filesystemSummary;
    if ((expanded ?? snapshot.navigation?.expandedGroups?.includes('other-mounts')) && (summary.auxiliary || summary.system)) {
      [files.auxiliary, files.system] = await pair(
        filesystem(list, 'auxiliary', cursors.auxiliary),
        filesystem(list, 'system', cursors.system)
      );
    }
    next.files = files;
  }
  const device = snapshot.network.device?.id;
  if (changed || device !== previous?.snapshot.network.device?.id) {
    const histories = {...previous?.histories};
    const sampled = snapshot.groups.find(g => g.name === 'dynamic')?.observedAt;
    if (changed) [histories.cpu, histories.memory] = sampled ? await pair(series('cpu'), series('memory')) : [[], []];
    [histories.receive, histories.send] = sampled && device ?
      await pair(series('net:' + device + ':first'), series('net:' + device + ':second')) : [[], []];
    next.histories = histories;
  }
  return next;
}
