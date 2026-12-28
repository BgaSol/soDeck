// The fixture multiplexes notifications and command replies on stdout. A
// notification must never consume a pending command, including during reload.
export function forwardCloseEvent(item, pages) {
  if (item.event !== 'core-close-redelivery' && item.event !== 'core-close-changed') return false;
  for (const page of pages) {
    if (page.isClosed()) continue;
    void page.evaluate(({event, payload}) => {
      if (event === 'core-close-redelivery') {
        const id = window.manager?.state?.window?.id ?? window.__TAURI_INTERNALS__?.metadata?.currentWindow?.label ?? 'main';
        if (!payload.windows.includes(id)) return;
        payload = payload.operation;
      }
      window.emitTestEvent?.('core-close-changed', payload);
    }, item).catch(error => {
      if (!page.isClosed() && !/Execution context was destroyed/.test(error.message)) throw error;
    });
  }
  return true;
}

export function forwardConnectionEvent(item,page) {
  if (item.event !== 'connections-changed' && item.event !== 'server-catalog-changed') return false;
  if (page && !page.isClosed()) {
    void page.evaluate(({event,payload})=>window.emitTestEvent?.(event,payload),item).catch(error=>{
      if (!page.isClosed() && !/Execution context was destroyed/.test(error.message)) throw error;
    });
  }
  return true;
}

// Keep the terminal fixture's channel callbacks and its serial allocation.
export function installFixtureEvents() {
  const listeners = new Map();
  const callbacks = window.callbacks ?? new Map();
  let sequence = 0;
  if (!window.callbacks) {
    window.__TAURI_INTERNALS__.transformCallback = callback => {
      const id = ++sequence;
      callbacks.set(id, callback);
      return id;
    };
  }
  window.emitTestEvent = (event, payload) => {
    for (const [id, item] of listeners) {
      if (item.event === event) callbacks.get(item.handler)?.({event, id, payload});
    }
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: (_event, id) => {
      callbacks.delete(listeners.get(id)?.handler);
      listeners.delete(id);
    },
  };
  window.__TAURI_INTERNALS__.invoke = async (command, args) => {
    if (command === 'plugin:event|listen') {
      const id = ++sequence;
      listeners.set(id, args);
      return id;
    }
    if (command === 'plugin:event|unlisten') return;
    return window.adapter(command, args);
  };
}
