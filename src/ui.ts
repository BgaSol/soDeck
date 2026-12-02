import {t,ht} from './localization.ts';
export const escape = (value: unknown) =>
  String(value ?? "").replace(
    /[&<>"']/g,
    (c) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        c
      ]!,
  );
export const statusText = {
  get unloaded(){return t("ui.not.loaded",{},"未加载");},
  get starting(){return t("ui.loading",{},"正在加载");},
  get running(){return t("ui.running",{},"运行中");},
  get stopping(){return t("ui.unloading",{},"正在卸载");},
  get failed(){return t("ui.failed",{},"失败");},
};
export type Icon = string | {url:string};
let iconSequence = 0;
const loadedIcons = new Set<string>();
const iconLoads = new Map<string,Promise<boolean>>();
export function observePluginIcons() {
  const load = (host: Element) => {
    const url=host.querySelector('image')?.getAttribute('href'); if(!url)return;
    let pending=iconLoads.get(url);
    if(!pending){
      pending=new Promise<boolean>(resolve=>{const image=new Image();image.onload=()=>{loadedIcons.add(url);resolve(true);};image.onerror=()=>{console.warn(t("ui.could.not.decode.the.plugin.icon",{},"插件图标无法解码"),url);resolve(false);};image.src=url;});
      iconLoads.set(url,pending);
    }
    void pending.then(ok=>{if(ok&&host.querySelector('image')?.getAttribute('href')===url)host.setAttribute('data-ready','true');});
  };
  const scan=(node:Element)=>{if(node.matches('.plugin-icon'))load(node);node.querySelectorAll('.plugin-icon').forEach(load);const host=node.closest('.plugin-icon');if(host)load(host);};
  scan(document.documentElement);
  new MutationObserver(records=>{for(const record of records){if(record.type==='attributes'&&record.target instanceof Element)scan(record.target);for(const node of record.addedNodes)if(node instanceof Element)scan(node);}}).observe(document.documentElement,{childList:true,subtree:true,attributes:true,attributeFilter:['href']});
}
export function icon(name: Icon) {
  const paths: Record<string, string> = {
    plus: '<path d="M12 5v14M5 12h14"/>',
    chevron: '<path d="m6 9 6 6 6-6"/>',
    'chevron-left': '<path d="m15 6-6 6 6 6"/>',
    'chevron-right': '<path d="m9 6 6 6-6 6"/>',
    list: '<path d="M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01"/>',
    more: '<circle cx="5" cy="12" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/>',
    box: '<path d="m12 3 9 5v9l-9 5-9-5V8zM3 8l9 5 9-5M12 13v9M7.5 5.5l9 5"/>',
    server: '<rect x="3" y="3" width="18" height="7" rx="2"/><rect x="3" y="14" width="18" height="7" rx="2"/><path d="M7 6.5h.01M7 17.5h.01M12 6.5h5M12 17.5h5"/>',
    network: '<circle cx="12" cy="5" r="3"/><circle cx="5" cy="19" r="3"/><circle cx="19" cy="19" r="3"/><path d="M12 8v5M5 16v-3h14v3"/>',
    search: '<circle cx="10.5" cy="10.5" r="6.5"/><path d="m16 16 5 5"/>',
    grid: '<rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><rect x="14" y="14" width="7" height="7" rx="1.5"/>',
    settings:
      '<path d="m9 3-1 3-3 1-1 4 2 2v3l3 2 3-1 3 1 3-2v-3l2-2-1-4-3-1-1-3z"/><circle cx="12" cy="11" r="3"/>',
    bell: '<path d="M5 17h14l-2-3V9a5 5 0 0 0-10 0v5zM10 21h4"/>',
    close: '<path d="m6 6 12 12M6 18 18 6"/>',
    minus: '<path d="M5 12h14"/>',
    maximize: '<rect x="5" y="5" width="14" height="14" rx="1"/>',
    restore: '<path d="M8 5h11v11M5 8h11v11H5z"/>',
    plug: '<path d="M8 3v5m8-5v5M6 8h12v3a6 6 0 0 1-12 0zm6 9v4"/>',
    folder: '<path d="M3 7V5h7l2 2h9v12H3z"/>',
    arrow: '<path d="M5 12h14m-5-5 5 5-5 5"/>',
    log: '<path d="M7 3h10l3 3v15H4V3zM8 10h8M8 14h8M8 18h5"/>',
    sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1"/>',
    info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v6m0-11v1"/>',
    copy: '<rect x="8" y="8" width="12" height="13" rx="2"/><path d="M16 8V3H3v13h5"/>',
    check: '<path d="m5 12 4 4L19 6"/>',
    download: '<path d="M12 3v12m-4-4 4 4 4-4M4 16v5h16v-5"/>',
    restart: '<path d="M20 7v5h-5M20 12a8 8 0 1 0-2 5M20 7v5"/>',
  };
  if (name && typeof name === 'object') {
    const id = `plugin-icon-${++iconSequence}`;
    return `<svg class="plugin-icon" ${loadedIcons.has(name.url)?'data-ready="true"':''} aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><g class="plugin-icon-fallback">${paths.plug}</g><defs><mask id="${id}" x="0" y="0" width="24" height="24" maskUnits="userSpaceOnUse" style="mask-type:alpha"><image href="${escape(name.url)}" width="24" height="24" preserveAspectRatio="xMidYMid meet"/></mask></defs><rect class="plugin-icon-image" width="24" height="24" fill="currentColor" stroke="none" mask="url(#${id})"/></svg>`;
  }
  return `<svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round">${paths[name] ?? paths.plug}</svg>`;
}
export const button = (
  action: string,
  label: string,
  name?: Icon,
  cls = "",
  attrs = "",
) =>
  `<button type="button" data-action="${action}" class="${cls}" ${attrs}>${name ? icon(name) : ""}${label}</button>`;
export const empty = (title: string, body: string, name = "plug") =>
  `<div class="empty"><div class="empty-icon">${icon(name)}</div><h3>${title}</h3><p>${body}</p></div>`;
