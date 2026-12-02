// Plain-script build for independently packaged plugin pages; no browser globals required.
(() => {
  const languages = ['zh-CN', 'en'];
  const preferences = ['system', ...languages];
  const initial = Object.freeze({preference:'system', language:'en', revision:'0'});
  const valid = value => value && preferences.includes(value.preference) && languages.includes(value.language) && typeof value.revision === 'string' && /^(0|[1-9][0-9]*)$/.test(value.revision) && (!value.systemFallback || ['unsupported','unavailable'].includes(value.systemFallback));
  function createLocaleStore() {
    let state = initial, received = false;
    const subscribers = new Set();
    return {
      get: () => state,
      accept(next, beforeNotify) {
        if (!valid(next) || received && BigInt(next.revision) <= BigInt(state.revision)) return false;
        state = Object.freeze({...next}); received = true;
        beforeNotify?.(state);
        for (const change of subscribers) change(state);
        return true;
      },
      subscribe(change) { subscribers.add(change); return () => subscribers.delete(change); },
    };
  }
  function createTranslator(catalogs, language = () => 'en') {
    return (key, args = {}, fallback = '') => {
      const selected = typeof language === 'function' ? language() : language;
      const select = entry => typeof entry === 'string' ? entry : entry && typeof entry === 'object' ? entry[selected === 'en' && args.count === 1 ? 'one' : 'other'] : undefined;
      const message = select(catalogs?.[selected]?.[key]) ?? select(catalogs?.['zh-CN']?.[key]) ?? fallback;
      return String(message).replace(/\{([A-Za-z][A-Za-z0-9_]*)\}/g, (token, name) => Object.hasOwn(args, name) ? String(args[name]) : token);
    };
  }
  // Display projection only: protocol identifiers, values and schema stay untouched.
  function localizeDeclaration(declaration, catalogs, language, pageId) {
    const t = createTranslator(catalogs, language), page = structuredClone(declaration);
    const base = `settings.${pageId}`;
    page.title = t(`${base}.title`, {}, page.title);
    for (const group of page.groups ?? []) {
      group.title = t(`${base}.groups.${group.id}.title`, {}, group.title);
      for (const field of group.fields ?? []) {
        const prefix = `${base}.fields.${field.key}`;
        for (const name of ['title','description','unit']) if (typeof field[name] === 'string') field[name] = t(`${prefix}.${name}`, {}, field[name]);
        for (const [index, option] of (field.options ?? []).entries()) option.title = t(`${prefix}.options.${index}.title`, {}, option.title);
        for (const preset of field.presets ?? []) preset.title = t(`${prefix}.presets.${preset.id}.title`, {}, preset.title);
      }
    }
    return page;
  }
  globalThis.SoDeckLocalization = Object.freeze({initial, valid, createLocaleStore, createTranslator, localizeDeclaration});
})();
