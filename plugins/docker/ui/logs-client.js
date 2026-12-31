import {t} from './localization.js';

export function createLogClient(valid, showing = valid) {
  let next = 1n, reading = Promise.resolve(), disposed = false;
  // The host tracks in-flight calls per surface. Check ownership when dequeuing.
  function read(query) {
    const result = reading.then(() => {
      if (disposed || (query.op !== 'export' && !showing()))
        throw Error(t('ui.log.page.has.been.unmounted', {}, '日志页面已卸载'));
      return sodeck.request('read', query);
    });
    reading = result.catch(() => {});
    return result;
  }
  async function command(action, params = {}) {
    if (disposed || (!valid() && action !== 'logs.navigation'))
      throw Error(t('ui.log.page.cannot.be.operated.now', {}, '日志页面当前不可操作'));
    return sodeck.request('event', {action, ...params});
  }
  async function pages(op, revision, start, count, current) {
    const items = [];
    let total;
    while (items.length < count && (total === undefined || start + items.length < total)) {
      const offset = start + items.length;
      const page = await read({op, revision, start:offset, ...(op === 'window' ? {count:count - items.length} : {})});
      if (!current()) return null;
      const batch = op === 'layout' ? page.ids : page.rows;
      if (revision !== page.revision || (total !== undefined && total !== page.total))
        throw Error(t('ui.log.projection.changed', {}, '日志投影已更新'));
      total = page.total;
      if (!Number.isSafeInteger(total) || !Array.isArray(batch) || offset + batch.length > total ||
          (!batch.length && offset < total) || page.next !== offset + batch.length || items.length + batch.length > count)
        throw Error(t('ui.log.layout.pages.are.not.contiguous', {}, '日志布局页不连续'));
      items.push(...batch);
    }
    return items;
  }
  return {
    read, command,
    dispose() { disposed = true; },
    update(state) {
      const observed = BigInt(state.nextIntent || 1);
      if (observed > next) next = observed;
    },
    intent(action, params = {}) {
      return command(action, {requestId:crypto.randomUUID(), intentSequence:String(next++), ...params});
    },
    layout:(revision, current = () => true) => pages('layout', revision, 0, Infinity, current),
    rows:(revision, start, count, current = () => true) => pages('window', revision, start, count, current),
    async detail(record, current = () => true) {
      let offset = 0, raw, info;
      do {
        info = await read({op:'detail', record, offset});
        if (!current()) return null;
        const bytes = decode(info.dataBase64);
        if (info.id !== record || !Number.isSafeInteger(info.length) ||
            info.length < 0 || info.length > 1024 * 1024 || (raw && info.length !== raw.length) ||
            info.nextOffset !== offset + bytes.length || info.nextOffset > info.length ||
            info.done !== (info.nextOffset === info.length) || (!info.done && !bytes.length))
          throw Error(t('ui.log.detail.bytes.are.not.contiguous', {}, '日志详情字节不连续'));
        raw ??= new Uint8Array(info.length);
        raw.set(bytes, offset);
        offset = info.nextOffset;
      } while (!info.done);
      return {...info, raw:new TextDecoder().decode(raw)};
    }
  };
}

export function decode(value) {
  return Uint8Array.from(atob(value), c => c.charCodeAt(0));
}
