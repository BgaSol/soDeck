// One client per Surface; resource ownership is always checked again by the core.
(() => {
  const channel = 'sodeck-ui-v2';
  const messages={'zh-CN':{closed:'页面挂载已结束',unmounted:'页面尚未挂载或已经结束',busy:'页面请求队列已满',timeout:'组件交互超时，结果待确认',send:'无法发送页面请求'},en:{closed:'Page mount ended',unmounted:'Page has not mounted or has already ended',busy:'Page request queue is full',timeout:'Component request timed out; result is unconfirmed',send:'Unable to send page request'}};
  const text=key=>messages[localeStore?.get().language??'en'][key];
  const localeStore=globalThis.SoDeckLocalization?.createLocaleStore();
  let sequence = 0, surface, parentOrigin, released = false, changes;
  const pending = new Map();
  class ApiError extends Error {
    constructor(error) {
      super(error.message);
      this.name = 'SoDeckApiError';
      this.code = error.code;
      this.data = error.data;
    }
  }
  const failure = (code, message, dispatch = 'notSent') => new ApiError({code, message, data: {dispatch}});
  const post = message => parent.postMessage({channel, surfaceId: surface, ...message}, parentOrigin);
  const closePending = () => {
    for (const request of pending.values()) { clearTimeout(request.timeout); request.reject(failure('surfaceClosed', text('closed'), 'unknown')); }
    pending.clear();
  };
  window.sodeck = {
    channel,
    get locale(){return localeStore?.get()??{preference:'system',language:'en',revision:'0'};},
    createTranslator(catalogs){return globalThis.SoDeckLocalization.createTranslator(catalogs,()=>this.locale.language);},
    request(method, params) {
      if (!surface || released) return Promise.reject(failure('surfaceClosed', text('unmounted')));
      if (pending.size >= 64) return Promise.reject(failure('resourceBusy', text('busy')));
      const id = String(++sequence);
      return new Promise((resolve, reject) => {
        const timeout = setTimeout(() => { pending.delete(id); reject(failure('requestTimeout', text('timeout'), 'unknown')); }, method === 'data' ? 45000 : 8000);
        pending.set(id, {resolve, reject, timeout});
        try { post({type: 'request', id, method, params}); }
        catch { clearTimeout(timeout); pending.delete(id); reject(failure('transportUnavailable', text('send'), 'unknown')); }
      });
    },
    prepared(flush = false, localFiles = false) { post({type: 'prepared', flush, localFiles}); },
    flushed(id, error) { post({type: 'flushed', id, ...(error ? {error: String(error.message ?? error)} : {})}); },
    interaction() { if (surface && !released) post({type: 'interaction'}); }
  };
  addEventListener('message', event => {
    if (event.source !== parent || event.data?.channel !== channel) return;
    const message = event.data;
    if (message.type === 'mount') {
      if (surface) closePending();
      surface = message.surfaceId;
      parentOrigin = event.origin === 'null' ? '*' : event.origin;
      released = false;
      changes = message.capabilities?.viewChanged && message.context && message.viewId
        ? {viewId:message.viewId,context:{...message.context},highest:-1n} : undefined;
    }
    if (!surface || released || message.surfaceId !== surface || (parentOrigin !== '*' && event.origin !== parentOrigin)) return;
    if (message.type === 'viewChanged') {
      const {viewId,context,revision} = message;
      if (!changes || viewId !== changes.viewId || !context ||
          ['workspaceId','serverId','connectionId','generation'].some(key=>context[key] !== changes.context[key]) ||
          typeof revision !== 'string' || !/^(0|[1-9][0-9]{0,19})$/.test(revision)) return;
      const next = BigInt(revision);
      if (next > 18446744073709551615n) return;
      const ack = {type:'viewChangedAck',surfaceId:surface,viewId,context:changes.context,revision};
      try {
        if (next > changes.highest) {
          changes.highest = next;
          dispatchEvent(new CustomEvent('sodeck:viewChanged', {detail:{viewId,context,revision}}));
        }
      } finally {
        post(ack);
      }
      return;
    }
    if(message.type==='mount'||message.type==='localeChanged'){
      if(message.locale&&localeStore){
        const changed=localeStore.accept(message.locale,next=>{document.documentElement.lang=next.language;});
        if(message.type==='localeChanged'&&!changed)return;
      }
    }
    if (message.type === 'response') {
      const request = pending.get(message.id);
      if (!request) return;
      clearTimeout(request.timeout); pending.delete(message.id);
      message.error ? request.reject(new ApiError(message.error)) : request.resolve(message.data);
      return;
    }
    if (message.type === 'contextChanged') changes = undefined;
    if (message.type === 'unmount') { released = true; changes = undefined; closePending(); }
    dispatchEvent(new CustomEvent('sodeck:' + message.type, {detail: message}));
  });
  const ready = () => parent.postMessage({channel, type: 'ready'}, '*');
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', ready, {once: true}); else ready();
})();
