import {decode} from './logs-client.js';
import {t} from './localization.js';

// The plugin owns the frozen records. The host owns the local save transaction.
export async function exportLogs(client, state, target, signal, progress) {
  const request = (action, params) => sodeck.request('data', {op:'contentExport', action, ...params});
  const check = () => {
    if (signal.aborted) throw Error(t('ui.export.cancelled', {}, '导出已取消'));
  };
  let id, token;
  try {
    check();
    const frozen = await client.command('logs.export.begin', {
      ...target, revision:state.revision,
      header:t('ui.sodeck.docker.logs.exported.retained.results.this.is.not', {},
        'SoDeck Docker 日志\n导出的是当前保留结果；不代表容器全部历史。')
    });
    token = frozen.token;
    check();
    const name = (state.source?.name || 'container').replace(/[\\/:*?"<>|]/g, '_') + '-logs.txt';
    const save = await request('begin', {requestId:crypto.randomUUID(), name, byteLength:String(frozen.length)});
    id = save.id;
    let status;
    do {
      check();
      status = await request('status', {id});
      if (status.state === 'waitingInput') await new Promise(resolve => setTimeout(resolve, 150));
    } while (status.state === 'waitingInput');
    if (status.state === 'cancelled') return false;
    if (status.state !== 'receiving') throw Error(status.error || t('ui.export.not.ready', {}, '导出未就绪'));
    let offset = 0;
    while (offset < frozen.length) {
      check();
      const page = await client.read({op:'export', token, offset});
      const bytes = decode(page.dataBase64);
      if (!bytes.length || page.nextOffset !== offset + bytes.length || page.nextOffset > frozen.length ||
          page.done !== (page.nextOffset === frozen.length))
        throw Error(t('ui.log.export.pages.are.not.contiguous', {}, '日志导出页不连续'));
      const chunk = {id, offset:String(offset), data:[...bytes]};
      for (let retry = 0; ; retry++) {
        check();
        try {
          status = await request('append', chunk);
          break;
        } catch (error) {
          if (retry === 2) throw error;
        }
      }
      if (status.state !== 'receiving' || status.receivedBytes !== String(page.nextOffset))
        throw Error(status.error || t('ui.export.incomplete', {}, '导出未完成'));
      offset = page.nextOffset;
      progress(Math.floor(offset / frozen.length * 100));
    }
    check();
    status = await request('finish', {id});
    if (status.state !== 'completed') throw Error(status.error || t('ui.export.incomplete', {}, '导出未完成'));
    return true;
  } catch (error) {
    if (id) {
      const end = await request('cancel', {id}).catch(() => null);
      if (end?.state === 'completed') return true;
    }
    throw error;
  } finally {
    if (token) await client.command('logs.export.end', {token});
  }
}
