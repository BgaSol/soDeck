import {fixtureBinary} from './cargo-fixture.mjs';
import net from 'node:net';
import {forwardCloseEvent,forwardConnectionEvent} from './fixtures/events.js';
// Use the actual bundled HTML/JS/CSS and an isolated catalog core; only native window/event APIs are replaced.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import readline from "node:readline";
import http from "node:http";
import { createHash } from "node:crypto";
import { preview } from "vite";
import { chromium } from "playwright";
import { assertMenuLayout } from "./menu-layout.mjs";
import { recordTrace } from './ui-trace.mjs';
import { parseProductionUiTestArgs } from './test-cli-arguments.mjs';
import { assertWorkbenchSelection } from './workbench-selection-fixture.mjs';

const { updatesOnly } = parseProductionUiTestArgs(process.argv.slice(2));
const build = spawnSync("cargo", ["build", "--manifest-path", "src-tauri/Cargo.toml", "--features", "test-fixtures", "--bin", "catalog-fixture", "--bin", "plugin-fixture", "--bin", "workspace-ui-fixture", "--locked"], { stdio: "inherit" });
if (build.status !== 0) throw new Error("Catalog test bridge build failed");
const directory = fs.mkdtempSync(path.join(os.tmpdir(), "sodeck-production-ui-"));
const suffix = process.platform === "win32" ? ".exe" : "";
const target = spawnSync("rustc", ["-vV"], { encoding: "utf8" }).stdout.match(/^host: (.+)$/m)[1];
// Run the title-bar driver injected by the locked Tauri crate, rather than copying it.
const metadata = spawnSync("cargo", ["metadata", "--manifest-path", "src-tauri/Cargo.toml", "--format-version", "1", "--locked", "--filter-platform", target], { encoding: "utf8", maxBuffer: 16 * 1024 * 1024 });
assert.equal(metadata.status, 0, metadata.error?.message || metadata.stderr);
const tauri = JSON.parse(metadata.stdout).packages.find(item => item.name === "tauri");
const nativeDragScript = fs.readFileSync(path.join(path.dirname(tauri.manifest_path), "src/window/scripts/drag.js"), "utf8")
  .replace("__TEMPLATE_os_name__", JSON.stringify(process.platform === "darwin" ? "macos" : process.platform === "win32" ? "windows" : "linux"));
const fixture = path.join(directory, "fixture"); fs.mkdirSync(fixture);
const uiFixture=path.join(directory,'workspace-ui');fs.mkdirSync(uiFixture);
fs.copyFileSync(fixtureBinary('workspace-ui-fixture'),path.join(uiFixture,`workspace-ui-fixture${suffix}`));
if(process.platform!=='win32')fs.chmodSync(path.join(uiFixture,`workspace-ui-fixture${suffix}`),0o755);
fs.cpSync('scripts/fixtures/workspace-ui/ui',path.join(uiFixture,'ui'),{recursive:true});
const uiMetadata=JSON.parse(fs.readFileSync('scripts/fixtures/workspace-ui/manifest.json','utf8'));
uiMetadata.icon='custom';uiMetadata.icons={custom:'assets/shape.svg'};
fs.mkdirSync(path.join(uiFixture,'assets'));fs.writeFileSync(path.join(uiFixture,'assets/shape.svg'),'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8"/></svg>');
for(const view of uiMetadata.ui.views)view.icon='custom';
uiMetadata.settings={schemaVersion:1,pages:[{id:'display',title:'显示偏好验收',viewTypes:['files'],groups:[{id:'text',title:'文字',fields:[{key:'caption',type:'string',title:'输入连续性',default:'',maxLength:128,apply:'live'},{key:'fontSize',type:'number',title:'名称字号',default:12,min:11,max:18,step:1,unit:'px',apply:'live'}]}]}]};
uiMetadata.settings.pages[0].icon='custom';
for(let index=0;index<20;index++)uiMetadata.ui.views.push({id:`extra${index}`,title:`扩展测试组件 ${index}`,icon:'plug',container:'sidebar',instancePolicy:'perWorkspace',defaultSide:'left'});
fs.writeFileSync(path.join(uiFixture,'plugin.json'),JSON.stringify({...uiMetadata,target,entry:`workspace-ui-fixture${suffix}`}));
fs.copyFileSync(fixtureBinary('plugin-fixture'), path.join(fixture, `plugin-fixture${suffix}`));
if (process.platform !== "win32") fs.chmodSync(path.join(fixture, `plugin-fixture${suffix}`), 0o755);
fs.writeFileSync(path.join(fixture, "plugin.json"), JSON.stringify({ id: "sodeck.terminal", name: "Loopback terminal fixture", version: "0.1.1", apiVersion:'2.2', target, entry: `plugin-fixture${suffix}` }));
const archive = path.join(directory, "fixture.tar.gz");
const tar = process.platform === "win32" ? path.join(process.env.SystemRoot, "System32", "tar.exe") : "tar";
if (spawnSync(tar, ["-czf", archive, "-C", directory, "fixture"], { windowsHide: true, stdio: "inherit" }).status !== 0) throw new Error("Failed to package test fixture");
const archiveBytes = fs.readFileSync(archive), requests = [];
let published = false, corrupt = false, corePublished = false;
let extraCorrupt = true;
const extraPackages = new Map(), extraManifests = new Map(), extraReleases = [];
const filesFixture = path.join(directory, 'files-fixture'); fs.mkdirSync(filesFixture);
fs.copyFileSync(path.join(fixture, `plugin-fixture${suffix}`), path.join(filesFixture, `plugin-fixture${suffix}`));
if (process.platform !== 'win32') fs.chmodSync(path.join(filesFixture, `plugin-fixture${suffix}`), 0o755);
fs.writeFileSync(path.join(filesFixture, 'plugin.json'), JSON.stringify({ id:'sodeck.files', name:'文件安装验收', version:'0.1.1', apiVersion:'2.2', target, entry:`plugin-fixture${suffix}` }));
const filesArchive = path.join(directory, 'files.tar.gz');
assert.equal(spawnSync(tar, ['-czf', filesArchive, '-C', directory, 'files-fixture'], { windowsHide:true }).status, 0);
const filesBytes = fs.readFileSync(filesArchive);
const catalogFiles = new Map(fs.readdirSync('plugins').filter(name=>fs.existsSync(`plugins/${name}/release.json`)).map(name=>[name, JSON.parse(fs.readFileSync(`plugins/${name}/release.json`,'utf8'))]));
const catalogIds = [...catalogFiles.values()].map(config=>config.id).sort();
let catalogUnavailable = true, holdCatalog = false, releaseCatalog;
let holdFiles = false, releaseFiles;
let holdDiagnostic = false, releaseDiagnostic, diagnosticReached;
const markdownNotes = '# 更新测试\n\n## 改进\n\n- **保留工作**并支持*重试*\n  - 使用 `npm run check` 验证\n- 下载后继续使用\n\n> 完成工作后再重启。\n\n[发行说明](https://github.com/BgaSol/soDeck/releases)\n\n```sh\nnpm run check\n' + 'a'.repeat(180) + '\n```\n\n| 项目 | 结果 |\n| --- | --- |\n| 核心 | 可更新 |\n| 插件 | 独立下载 |';
const downloads = http.createServer(async (request, response) => {
  requests.push(request.url);
  if (request.url === '/files.tar.gz' && holdFiles) await new Promise(resolve=>releaseFiles=resolve);
  if (request.url.startsWith('/diagnostic/') && holdDiagnostic) { diagnosticReached(); await new Promise(resolve=>releaseDiagnostic=resolve); }
  if (request.url.startsWith('/diagnostic-failed/')) { response.writeHead(503).end(); return; }
  if (request.url.startsWith('/diagnostic/')) { const original=new URL(request.url.slice('/diagnostic/'.length)); request.url=original.pathname+original.search; }
  const base = `http://127.0.0.1:${downloads.address().port}`;
  const blobs = [...catalogFiles].map(([name,config])=>({path:`plugins/${name}/release.json`,type:'blob',sha:createHash('sha256').update(JSON.stringify(config)).digest('hex').slice(0,40),config}));
  let data;
  if (request.url.startsWith('/repos/BgaSol/soDeck/git/trees/main')) {
    if (holdCatalog) await new Promise(resolve=>releaseCatalog=resolve);
    if (catalogUnavailable) { response.writeHead(503).end(); return; }
    data = JSON.stringify({truncated:false,tree:blobs.map(({config,...entry})=>entry)});
  }
  else if (request.url.startsWith('/repos/BgaSol/soDeck/git/blobs/')) {
    assert.equal(request.headers.accept,'application/vnd.github+json');
    const item=blobs.find(item=>request.url.endsWith(item.sha));
    if(!item){response.writeHead(404).end();return;}
    const content=Buffer.from(JSON.stringify(item.config));
    data=JSON.stringify({encoding:'base64',size:content.length,content:content.toString('base64')});
  }
  else if (request.url.startsWith('/repos/BgaSol/soDeck/git/matching-refs/tags/') || request.url.startsWith('/repos/BgaSol/soDeck/releases/tags/')) {
    const releases = published ? [{ tag_name: 'plugin-terminal-v0.1.1', draft: false, prerelease: false, assets: [{ name: 'plugin-update.json', browser_download_url: `${base}/manifest.json` }] }, { tag_name:'plugin-files-v0.1.1', draft:false, prerelease:false, assets:[{name:'plugin-update.json',browser_download_url:`${base}/files.json`}] }, ...extraReleases] : [];
    if(corePublished)releases.push({tag_name:'v3.0.0',draft:false,prerelease:false,assets:[{name:'core-update.json',browser_download_url:`${base}/core-update.json`}]});
    if (request.url.includes('/git/matching-refs/')) {
      const prefix=request.url.split('/tags/')[1];
      const refs=releases.filter(release=>release.tag_name.startsWith(prefix)).map(release=>({ref:`refs/tags/${release.tag_name}`}));
      if (published && prefix==='plugin-terminal-v') refs.push({ref:'refs/tags/plugin-terminal-v0.1.2'});
      data=JSON.stringify(refs);
    } else {
      const release=releases.find(release=>release.tag_name===request.url.split('/tags/')[1]);
      if(!release){response.writeHead(404).end();return;}
      data=JSON.stringify(release);
    }
  }
  else if (request.url === '/core-update.json') data = JSON.stringify({id:'sodeck.core',version:corePublished?'3.0.0':'0.1.1',apiVersion:'2.2',platforms:{[target]:{url:corePublished?'https://example.invalid/core-package':`${base}/fixture.tar.gz`,signature:'fixture-diagnostic-only'}}});
  else if (request.url === '/files.json') data = JSON.stringify({ id:'sodeck.files', version:'0.1.1', apiVersion:'2.2', platforms:{[target]:{url:`${base}/files.tar.gz`,sha256:createHash('sha256').update(filesBytes).digest('hex')}} });
  else if (request.url === '/files.tar.gz') data = filesBytes;
  else if (extraManifests.has(request.url)) data = JSON.stringify(extraManifests.get(request.url));
  else if (extraPackages.has(request.url)) data = extraCorrupt && request.url.includes('update-two') ? Buffer.from('broken archive') : extraPackages.get(request.url);
  else if (request.url === "/manifest.json") data = JSON.stringify({ id: "sodeck.terminal", version: "0.1.1", apiVersion:'2.2', platforms: { [target]: { url: `${base}/fixture.tar.gz`, sha256: createHash("sha256").update(archiveBytes).digest("hex") } } });
  else if (request.url === "/fixture.tar.gz") data = corrupt ? Buffer.from("interrupted download") : archiveBytes;
  else { response.writeHead(404).end(); return; }
  response.writeHead(200, { "Content-Length": Buffer.byteLength(data) }); response.end(data);
});
await new Promise(resolve => downloads.listen(0, "127.0.0.1", resolve));
const pending = [];
let page;
let deliveryProbe;
const matchingDelivery = ({ registration, sequence }) =>
  deliveryProbe?.registration === registration && deliveryProbe?.sequence === sequence;
function launchCore(dataDirectory, automatic = false, connectionEvents = false) {
const child = spawn(fixtureBinary('catalog-fixture'), [dataDirectory], { windowsHide: true, stdio: ["pipe", "pipe", "inherit"], env: { ...process.env, SODECK_TEST_CLOSE_EVENTS:'1', ...(connectionEvents?{SODECK_TEST_CONNECTION_EVENTS:'1'}:{}), SODECK_TEST_PLUGIN_API: `http://127.0.0.1:${downloads.address().port}`, ...(automatic ? {SODECK_TEST_PREPARE_OFFICIAL:'1'} : {}) } });
readline.createInterface({ input: child.stdout }).on("line", line => {
  const item = JSON.parse(line);
  if (forwardCloseEvent(item, page ? [page] : [])||forwardConnectionEvent(item,page)) return;
  if (item.event === 'console-changed') {
    if (deliveryProbe && item.payload.domains.includes('application')) {
      const {registration,sequence} = item.payload;
      deliveryProbe.sent++;
      if (deliveryProbe.sent===1) {
        Object.assign(deliveryProbe,{registration,sequence});
        return; // Drop the first notification before it reaches the webview.
      }
      assert(matchingDelivery(item.payload),'Retries must target the same registration and sequence');
    }
    if (page && !page.isClosed()) void page.evaluate(payload => {
      if (window.__TAURI_INTERNALS__?.metadata.currentWindow.label === payload.windowId)
        window.emitTestEvent('console-changed', payload);
    }, item.payload).catch(error => {
      if (!page.isClosed() && !/Execution context was destroyed/.test(error.message)) throw error;
    });
    return;
  }
  const request = pending.shift();
  if (item.error) request.reject(new Error(item.error)); else request.resolve(item.value);
});
child.on("exit", () => { for (const request of pending.splice(0)) request.reject(new Error("Test core exited")); });
return child;
}
let child = launchCore(directory);
const call = (command, args = {}) => new Promise((resolve, reject) => {
  pending.push({ resolve, reject }); child.stdin.write(JSON.stringify({ command, args }) + "\n");
});
const server = await preview({ preview: { host: "127.0.0.1", port: 0 } });
const browser = await chromium.launch({ headless: true, ...(process.env.SODECK_BROWSER_CHANNEL ? { channel: process.env.SODECK_BROWSER_CHANNEL } : {}) });
page = await browser.newPage({ viewport: { width: 1100, height: 720 }, timezoneId: 'Asia/Shanghai' });
const finishTrace = await recordTrace(page.context(), 'production');
await page.route('**/__plugin__/**',route=>{
  const relative=decodeURIComponent(new URL(route.request().url()).pathname).split('/').slice(3).join('/');
  const file=path.join(uiFixture,relative.startsWith('icons/')?'assets/shape.svg':relative),types={'.html':'text/html','.js':'text/javascript','.css':'text/css','.svg':'image/svg+xml'};
  return route.fulfill({contentType:types[path.extname(file)]||'application/octet-stream',body:fs.readFileSync(file)});
});
const errors = [], checks = [];
const observeMenuMotion=async mode=>page.evaluate(mode=>{
  window.bundledMenuMotion=new Promise(resolve=>{
    const original=Element.prototype.animate;let done=false;
    const finish=result=>{if(done)return;done=true;clearTimeout(timeout);Element.prototype.animate=original;resolve(result);};
    const timeout=setTimeout(()=>finish({error:'Menu animation did not finish'}),5000);
    Element.prototype.animate=function(frames,options){
      const animation=original.call(this,frames,options);
      if(!this.matches(mode==='enter'?'.catalog-action-menu':'[inert][aria-hidden="true"]'))return animation;
      Element.prototype.animate=original;
      const started=performance.now(),samples=[],duration=animation.effect.getTiming().duration;
      const sample=()=>{if(done)return;samples.push({ms:performance.now()-started,opacity:Number(getComputedStyle(this).opacity)});requestAnimationFrame(sample);};
      requestAnimationFrame(sample);
      animation.finished.then(()=>finish({duration,elapsed:performance.now()-started,samples}),()=>finish({error:'Menu animation was cancelled'}));
      return animation;
    };
  });
},mode);
const logFilters = [];
let failReadCommand = "";
let persistReadFailure = false;
const failedReads = new Map();
const reads = { snapshot: 0, update_snapshot: 0, unread_count: 0, settings_catalog: 0, read_logs: 0, read_messages: 0, network_snapshot: 0, network_sample: 0, close_operations: 0, close_status: 0 };
const networkReads = () => reads.network_snapshot + reads.network_sample;
let failCatalog = false, testWindow = "main", heldLogReply, releaseLogReply, chosenPluginDirectory = null;
let holdLocalSnapshot = false, releaseLocalSnapshot;
let holdPickerCatalog = false, releasePickerCatalog, pickerConnects = 0;
let statusSnapshot, statusNetwork;
let desktopState, startupReads=0;
page.on("pageerror", error => errors.push(String(error)));
await page.exposeBinding("desktopInvoke", async (_, command, args) => {
  if (Object.hasOwn(reads, command)) reads[command]++;
  if (command==='console_ack' && deliveryProbe && matchingDelivery(args)) {
    deliveryProbe.acked++;
    if (deliveryProbe.acked===1) return; // The webview replied but the core missed it.
  }
  if(command==='login_startup_state')startupReads++;
  if(command==='desktop_state'&&desktopState)return structuredClone(desktopState);
  if(command==='desktop_navigation_done'&&desktopState){assert.equal(args.id,desktopState.navigation.id);desktopState.navigation=null;return;}
  if (command === 'read_logs') logFilters.push(args.filter);
  if (command === 'choose_local_path') return chosenPluginDirectory;
  if (command === 'server_catalog' && failCatalog) throw new Error('隔离测试：目录暂时不可读');
  if (command === failReadCommand) {
    failedReads.set(command,(failedReads.get(command)??0)+1);
    if (!persistReadFailure) failReadCommand = "";
    throw new Error("受控读取失败：" + command);
  }
  const result=await call(command, { ...args, window: testWindow });
  if(command==='snapshot' && holdLocalSnapshot) {
    holdLocalSnapshot=false;
    await new Promise(resolve=>releaseLocalSnapshot=resolve);
  }
  if(command==='snapshot' && statusSnapshot) return {...result,...statusSnapshot};
  if(command==='network_snapshot' && statusNetwork) return statusNetwork;
  if(command==='network_sample' && statusNetwork) return {
    servers:statusNetwork.servers.map(({name,...total})=>total), plugins:statusNetwork.plugins,
  };
  if(command==='connection'&&args.command?.op==='snapshot'&&statusNetwork) return statusNetwork.connections;
  if(command==='connection'&&args.command?.op==='start')pickerConnects++;
  if(command==='server_catalog'&&holdPickerCatalog){holdPickerCatalog=false;await new Promise(resolve=>releasePickerCatalog=resolve);}
  if(command==='read_logs'&&args.filter?.query==='held-old-filter'){heldLogReply=true;await new Promise(resolve=>releaseLogReply=resolve);}
  return result;
});
await page.addInitScript(() => {
  let id = 0;
  const callbacks = new Map(), listeners = new Map();
  window.nativeWindowCalls = [];
  window.nativeMaximized = false;
  window.emitTestEvent = (event, payload = null) => { for (const [eventId, item] of listeners) if (item.event === event) callbacks.get(item.handler)?.({event, id:eventId, payload}); };
  let testLabel = "main";
  try { testLabel = sessionStorage.getItem("test-window") || "main"; } catch {}
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: testLabel } },
    convertFileSrc: path => new URL('/__plugin__/'+path,location.href).href,
    transformCallback: callback => { const token = ++id; callbacks.set(token, callback); return token; },
    invoke: (command, args) => {
      if (command === 'open_update_link') { (window.openedUpdateLinks ??= []).push(args.url); return Promise.resolve(); }
      if (command === 'open_usage_help') { window.openedUsageHelp = true; return Promise.resolve(); }
      if (command === "plugin:event|listen") { const eventId = ++id; listeners.set(eventId, args); return Promise.resolve(eventId); }
      if (command === "plugin:event|unlisten" || command === "workspace_surface") return Promise.resolve();
      if (command.startsWith("plugin:window|")) {
        const action = command.split("|")[1];
        if (action === "is_maximized") return Promise.resolve(window.nativeMaximized);
        window.nativeWindowCalls.push(action);
        if (action === "toggle_maximize" || action === "internal_toggle_maximize") window.nativeMaximized = !window.nativeMaximized;
        return Promise.resolve();
      }
      return window.desktopInvoke(command, args).then(result=>{
        if(command==='set_language')window.emitTestEvent('core-locale-changed',result);
        if(command==='add_plugin')window.localPluginAdded=true;
        if(command==='snapshot')window.snapshotReplies=(window.snapshotReplies||0)+1;
        if(command==='server_catalog')(window.receivedCatalogRevisions??=[]).push(result.revision);
        return result;
      });
    },
  };
});
await page.addInitScript({ content: nativeDragScript });
// Reapply the current preference to exercise a real application invalidation,
// including registration, batching, delivery and acknowledgement.
const invalidateApplication = async () => call('set_theme',{theme:(await call('snapshot')).preferences.theme});
async function refreshApplication() {
  const before = await page.evaluate(()=>window.snapshotReplies??0);
  await invalidateApplication();
  await page.waitForFunction(n=>window.snapshotReplies>n,before);
}
async function checkTitlebar() {
  const result = await page.evaluate(() => {
    // Native dragging can consume click/dblclick. The mouse-down sequence must suffice.
    const press = (node, detail, button = 0) => {
      for (const type of ["mousedown", "mouseup"]) node.dispatchEvent(new MouseEvent(type, { bubbles: true, composed: true, button, detail, clientX: 20, clientY: 20 }));
    };
    const check = selector => {
      const node = document.querySelector(selector);
      if (!node) throw new Error(`Missing title-bar target: ${selector}`);
      window.nativeWindowCalls.length = 0;
      press(node, 1); press(node, 2);
      const maximized = window.nativeMaximized;
      press(node, 1); press(node, 2);
      return { selector, maximized, restored: !window.nativeMaximized, calls: [...window.nativeWindowCalls] };
    };
    const blank = ["#drag-region", ".topbar", "#server-tabs", ".global-tools"].map(check);
    const interactive = ["#catalog-tab span", "#new-workspace svg", "#messages-button svg", "#settings-button svg", "#window-controls button svg", "#server-workspace"];
    if (document.querySelector(".server-tab")) interactive.push(".server-tab", ".server-tab .tab-name", ".tab-close-button svg");
    const excluded = interactive.map(check);
    window.nativeWindowCalls.length = 0;
    press(document.querySelector("#drag-region"), 1, 2);
    press(document.querySelector("#drag-region"), 2, 2);
    return { blank, excluded, rightClick: [...window.nativeWindowCalls] };
  });
  for (const item of result.blank) {
    assert.equal(item.maximized, true, `${testWindow} ${item.selector} must maximize without a DOM dblclick`);
    assert.equal(item.restored, true, `${testWindow} ${item.selector} must restore`);
    assert.deepEqual(item.calls, ["start_dragging", "internal_toggle_maximize", "start_dragging", "internal_toggle_maximize"], `${testWindow} ${item.selector}: exactly one toggle per double click`);
  }
  for (const item of result.excluded) assert.deepEqual(item.calls, [], `${testWindow} ${item.selector} must keep its own interaction`);
  assert.deepEqual(result.rightClick, []);
  await page.locator("#drag-region").dblclick();
  assert.equal(await page.evaluate(() => window.nativeMaximized), true, "A real DOM double click must toggle only once");
  await page.locator("#drag-region").dblclick();
  assert.equal(await page.evaluate(() => window.nativeMaximized), false);
}
async function checkTitlebarPosition(state) {
  const viewport = page.viewportSize();
  const original = await page.evaluate(() => ({ theme: document.documentElement.dataset.theme, macos: document.documentElement.classList.contains('macos') }));
  for (const theme of ['light', 'dark', 'dopamine']) for (const width of [1100, 720]) for (const macos of [false, true]) {
    await page.setViewportSize({ width, height: 720 });
    const layout = await page.evaluate(async ({ theme, macos }) => {
      document.documentElement.dataset.theme = theme;
      document.documentElement.classList.toggle('macos', macos);
      await Promise.all(document.querySelector('.topbar').getAnimations({subtree:true}).map(animation=>animation.finished.catch(()=>{})));
      const strip = document.querySelector('#server-tabs').getBoundingClientRect();
      const last = (document.querySelector('.server-tab:last-child') || document.querySelector('#catalog-tab')).getBoundingClientRect();
      const plus = document.querySelector('#new-workspace').getBoundingClientRect();
      const controlsNode = document.querySelector('.topbar .tab-controls');
      const controls = controlsNode.getClientRects().length ? controlsNode.getBoundingClientRect() : null;
      const toolsNode = document.querySelector('.global-tools');
      const tools = (toolsNode.getClientRects().length ? toolsNode : document.querySelector('#window-controls')).getBoundingClientRect();
      return { gap: plus.left - (controls?.right ?? Math.min(last.right, strip.right)), offset: plus.y + plus.height / 2 - last.y - last.height / 2, width: plus.width, visible: plus.left >= (controls?.right ?? strip.right) && plus.right <= tools.left };
    }, { theme, macos });
    fs.mkdirSync('artifacts/titlebar-position', { recursive: true });
    if (width === 1100 && !macos) await page.screenshot({ path: `artifacts/titlebar-position/${state}-${theme}.png`, clip: { x: 0, y: 0, width, height: 80 } });
    const label = `${state}/${theme}/${width}/${macos ? 'macos' : 'windows-linux'}: ${JSON.stringify(layout)}`;
    assert(layout.gap >= 0 && layout.gap <= 8, `Plus follows the fixed tag controls or empty catalog tab: ${label}`);
    assert(Math.abs(layout.offset) <= 1, `Plus aligns with the tab center: ${label}`);
    assert.equal(layout.width, 28, label);
    assert(layout.visible, `Plus remains outside the scrolling tabs: ${label}`);
  }
  await page.setViewportSize(viewport);
  await page.evaluate(({ theme, macos }) => { document.documentElement.dataset.theme = theme; document.documentElement.classList.toggle('macos', macos); }, original);
}
const dialog = () => page.locator("dialog[open]").last();
const field = name => dialog().locator(`[data-field="${name}"]`);
const close = async () => {
  await dialog().locator('[data-server-action="cancel"]').first().click();
  await page.waitForFunction(() => !document.querySelector("dialog[open]") || document.querySelector("dialog[open] [data-server-action='confirm-yes']"));
  if (await dialog().locator('[data-server-action="confirm-yes"]').count()) await dialog().locator('[data-server-action="confirm-yes"]').click();
  await page.locator("dialog[open]").waitFor({ state: "hidden" });
};
try {
  await call('set_language',{language:'zh-CN'});
  await call("set_theme", { theme: "dopamine" });
  await page.goto(server.resolvedUrls.local[0]);
  await page.waitForFunction(() => document.documentElement.dataset.theme === "dopamine");
  await page.getByRole('heading',{name:'插件管理',exact:true}).waitFor();
  // Let startup event fan-out settle before taking the idle baseline.
  await page.waitForTimeout(500);
  const idleReads = {...reads};
  await page.waitForTimeout(1300);
  assert.deepEqual(reads, idleReads, 'No console or close polling while the plugin page is idle');
  deliveryProbe={sent:0,acked:0};
  await call('set_theme',{theme:'dark'});
  await page.waitForFunction(()=>document.documentElement.dataset.theme==='dark');
  for(let i=0;deliveryProbe.acked<2&&i<250;i++)await page.waitForTimeout(20);
  assert(deliveryProbe.sent>=3&&deliveryProbe.acked>=2,'A lost event and a lost acknowledgement both trigger redelivery');
  assert.deepEqual(reads,{...idleReads,snapshot:idleReads.snapshot+1},'Repeated application invalidations read exactly once and leave unrelated projections alone');
  deliveryProbe=undefined;
  await call('set_theme',{theme:'dopamine'});
  await page.waitForFunction(()=>document.documentElement.dataset.theme==='dopamine');
  checks.push('Idle console and close queries stop. Lost notification and acknowledgement recover through the actual core without duplicate reads.');
  assert.equal(await page.locator('#plugins-official').getAttribute('aria-pressed'),'true','An empty startup defaults to official plugins');
  await page.locator('[data-console-page="connections"]').click();
  await checkTitlebarPosition('empty');
  await checkTitlebar();
  assert.equal(await page.locator('.catalog-empty').count(),1,'First use has one empty state');
  assert.equal(await page.locator('.catalog-detail').count(),0);
  checks.push("Main title bar: blank areas maximize/restore without DOM dblclick; buttons, nested icons, content and right clicks stay independent");
  await page.locator('[data-server-action="new-server"]').first().click();
  const before = await page.evaluate(() => {
    const root = getComputedStyle(document.documentElement), field = getComputedStyle(document.querySelector(".catalog-field"));
    const body = document.querySelector(".catalog-form-body");
    return { canvas: root.getPropertyValue("--canvas").trim(), panel: root.getPropertyValue("--panel").trim(), alignItems: field.alignItems, overflow: getComputedStyle(body).overflowY, clientHeight: body.clientHeight, scrollHeight: body.scrollHeight };
  });
  fs.mkdirSync("artifacts/production-ui", { recursive: true });
  await page.screenshot({ path: "artifacts/production-ui/dopamine-form.png" });
  console.log(JSON.stringify({ bundledForm: before }));
  assert.equal(before.canvas, "#fbf1e8", "Bundled CSS must retain the saved dopamine palette");
  assert.equal(before.alignItems, "stretch", "Form labels must use component layout");
  await close();

  const plus=page.locator('#new-workspace');
  await plus.click();assert.equal(await page.locator('#server-catalog').isVisible(),true);
  assert.equal(await page.locator('#server-picker').count(),0,'Main + opens the complete connection page');
  let saved=await call('change_catalog',{revision:(await call('server_catalog')).revision,change:{op:'saveTag',id:null,name:'生产组'}});
  const groupId=saved.catalog.tags[0].id;const serverIds=[];
  for(const [name,host,username] of [['生产入口','192.0.2.10','root'],['测试环境','192.0.2.20','ops']]){saved=await call('change_catalog',{revision:(await call('server_catalog')).revision,change:{op:'saveServer',draft:{name,host,port:22,username,tagIds:[groupId],authentication:{type:'password',secret:{action:'clear'}},route:[]}}});serverIds.push(saved.selectedId);}
  const proxyIds=[];
  for(const name of ['机房 SOCKS5 入口','备用代理']) {
    saved=await call('change_catalog',{revision:(await call('server_catalog')).revision,change:{op:'saveProxy',draft:{name,host:'127.0.0.1',port:1080,authentication:{type:'none',secret:{action:'clear'}}}}});proxyIds.push(saved.selectedId);
  }
  saved=await call('change_catalog',{revision:(await call('server_catalog')).revision,change:{op:'saveServer',draft:{id:serverIds[1],name:'测试环境 · 通过机房入口访问的服务器',host:'192.0.2.20',port:22,username:'ops',tagIds:[groupId],newTagNames:['数据库','上海机房','长标签名称用于验证自然换行和完整显示'],authentication:{type:'password',secret:{action:'keep',remember:true}},route:[{id:'',kind:'ssh',serverId:serverIds[0]},...Array.from({length:4},()=>({id:'',kind:'socks5',proxyId:proxyIds[0]}))]}}});
  await page.evaluate(()=>window.emitTestEvent('server-catalog-changed'));
  await page.locator('.connection-node').first().waitFor();
  checks.push('Main + enters the complete management connection page without a second picker');

  const palettes = { light: "rgb(255, 255, 255)", dark: "rgb(30, 31, 34)", dopamine: "rgb(251, 241, 232)" };
  for (const [theme, canvas] of Object.entries(palettes)) {
    await call("set_theme", { theme }); await page.reload();
    await page.waitForFunction(theme => document.documentElement.dataset.theme === theme, theme);
    await page.locator('[data-console-page="connections"]').click();
    assert.equal(await page.evaluate(() => getComputedStyle(document.documentElement).backgroundColor), canvas);
    for (const [width, height] of [[1100, 720], [880, 720], [720, 480]]) {
      await page.setViewportSize({ width, height });
      if(await page.locator('[data-server-action="back"]').isVisible())await page.locator('[data-server-action="back"]').click();
      const navigation=page.locator('.console-nav'),current=navigation.locator('[aria-current="page"]');
      await navigation.evaluate(async nav=>{await Promise.allSettled(nav.getAnimations({subtree:true}).map(animation=>animation.finished));});
      const navigationLayout=await navigation.evaluate(nav=>{
        const style=getComputedStyle(nav),current=nav.querySelector('[aria-current="page"]'),normal=nav.querySelector('[data-console-page="plugins"]');
        const status=nav.querySelector('[data-console-page="status"]').getBoundingClientRect(),settings=nav.querySelector('[data-console-page="settings"]').getBoundingClientRect();
        const luminance=color=>{const c=color.match(/[\d.]+/g).slice(0,3).map(Number).map(v=>v/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4);return c[0]*.2126+c[1]*.7152+c[2]*.0722;};
        const contrast=(a,b)=>(Math.max(a,b)+.05)/(Math.min(a,b)+.05);
        return {background:style.backgroundColor,panel:getComputedStyle(document.querySelector('.topbar')).backgroundColor,border:style.borderRightWidth,currentBackground:getComputedStyle(current).backgroundColor,currentShadow:getComputedStyle(current).boxShadow,currentWeight:getComputedStyle(current).fontWeight,normalWeight:getComputedStyle(normal).fontWeight,normalContrast:contrast(luminance(getComputedStyle(normal).color),luminance(style.backgroundColor)),currentContrast:contrast(luminance(getComputedStyle(current).color),luminance(getComputedStyle(current).backgroundColor)),maintenanceGap:settings.top-status.bottom,settingsBottom:settings.bottom,navBottom:nav.getBoundingClientRect().bottom};
      });
      assert.equal(navigationLayout.background,navigationLayout.panel,'Sidebar uses the neutral core panel surface');
      assert.equal(navigationLayout.border,'1px');assert.equal(navigationLayout.currentShadow,'none');
      assert.equal(navigationLayout.normalWeight,'500');assert.equal(navigationLayout.currentWeight,'600');
      assert(navigationLayout.normalContrast>=4.5&&navigationLayout.currentContrast>=4.5,`${theme}/${width} navigation text contrast`);
      assert(navigationLayout.maintenanceGap>=12&&navigationLayout.maintenanceGap<=24,`${theme}/${width} settings follows status in the navigation`);
      await current.hover();await current.evaluate(async node=>{await Promise.allSettled(node.getAnimations({subtree:true}).map(animation=>animation.finished));});
      assert.equal(await current.evaluate(el=>getComputedStyle(el).backgroundColor),navigationLayout.currentBackground,'Hover retains the current page selection');
      await page.mouse.move(width-5,45);
      assert.equal(await page.locator('.catalog-tabs,.tag-filter,[data-server-action="density"],[data-server-action="tags"]').count(),0);
      assert(await page.locator('[data-server-action="reload"]').isVisible());
      assert(await page.locator('[data-filter-tag]').count()>=4);
      assert.equal(await page.locator('.catalog-page').evaluate(el=>el.scrollWidth<=el.clientWidth+1),true,`${theme}/${width} directory has no horizontal overflow`);
      const newMenu=page.locator('[data-server-action="new-menu"]'),measureMotion=theme==='light'&&width===1100;
      if(measureMotion)await observeMenuMotion('enter');
      await newMenu.click();
      const menu=page.locator('.catalog-action-menu');await menu.waitFor({state:'visible'});
      let enterTiming;
      if(measureMotion){
        enterTiming=await page.evaluate(()=>bundledMenuMotion);
        assert.equal(enterTiming.duration,160,'Minified production CSS must retain a 160ms Web Animation');
        assert(enterTiming.elapsed>=100&&enterTiming.samples.some(s=>s.opacity>0&&s.opacity<1),'The unpaused menu must visibly progress over multiple frames');
      }
      assert(await menu.evaluate(el=>{const r=el.getBoundingClientRect();return r.left>=0&&r.right<=innerWidth&&r.top>=0&&r.bottom<=innerHeight;}));
      await page.keyboard.press('End');assert.equal(await page.locator('.catalog-action-menu [data-menu-action="new-proxy"]').evaluate(el=>el===document.activeElement),true);
      if(measureMotion)await observeMenuMotion('exit');
      await page.keyboard.press('Escape');assert.equal(await newMenu.evaluate(el=>el===document.activeElement),true);
      if(measureMotion){
        const exitTiming=await page.evaluate(()=>bundledMenuMotion);
        assert.equal(exitTiming.duration,100);assert(exitTiming.elapsed>=60&&exitTiming.samples.some(s=>s.opacity>0&&s.opacity<1),'The unpaused exit must fade over time');
        fs.writeFileSync('artifacts/production-ui/menu-motion-timing.json',JSON.stringify({enter:enterTiming,exit:exitTiming},null,2)+'\n');
        checks.push('Minified production CSS: actual menu entry/exit duration, wall time and unpaused intermediate frames');
      }
      await newMenu.click();await menu.waitFor({state:'visible'});await newMenu.click();await menu.waitFor({state:'detached'});
      const contextRow=page.locator('.connection-node').first();await contextRow.click({button:'right'});await menu.waitFor({state:'visible'});
      await contextRow.locator('strong').click();await menu.waitFor({state:'detached'});
      await contextRow.click({button:'right'});await menu.locator('.catalog-menu-title').click();await page.keyboard.press('Escape');await menu.waitFor({state:'detached'});
      assert(await contextRow.evaluate(node=>node===document.activeElement),'Bundled menu title cancellation returns to its source');
      await contextRow.click({button:'right'});await page.locator('[data-console-page="status"]').click();await menu.waitFor({state:'detached'});
      assert.equal(await page.locator('body > [inert][aria-hidden="true"]').filter({hasText:'经此节点新增服务器'}).count(),0,'Page navigation clears the directory closing picture as well as its session');
      await page.locator('[data-console-page="connections"]').click();
      if(await page.locator('[data-server-action="back"]').isVisible())await page.locator('[data-server-action="back"]').click();
      assert.equal(await newMenu.getAttribute('aria-expanded'),'false');
      const catalogList=page.locator('.catalog-list');
      await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
      const treeGeometry=await page.locator('.connection-tree').evaluate(tree=>{
        const bounds=tree.getBoundingClientRect(),rows=[...tree.querySelectorAll('.connection-node')],paths=[...tree.querySelectorAll('.tree-lines path:not(.on-route)')],origin=tree.querySelector('.tree-origin-symbol').getBoundingClientRect(),style=getComputedStyle(tree),gutter=parseFloat(style.getPropertyValue('--sd-tree-gutter')),indent=parseFloat(style.getPropertyValue('--sd-connection-indent'));
        return {count:paths.length,rows:rows.length,edges:rows.map((row,i)=>{
          const parent=rows.find(parent=>parent.dataset.path===row.dataset.parent),anchor=(parent?.querySelector('.node-card')??tree.querySelector('.tree-origin-symbol')).getBoundingClientRect(),card=row.querySelector('.node-card').getBoundingClientRect();
          const first=paths[i].getPointAtLength(0),last=paths[i].getPointAtLength(paths[i].getTotalLength()),slot=row.querySelector('.tree-toggle,.tree-toggle-placeholder').getBoundingClientRect();
          return {belowParent:Math.abs(first.y-(anchor.bottom-bounds.top))<=1,parentAttached:parent?first.x>=anchor.left-bounds.left&&first.x<card.left-bounds.left:Math.abs(first.x-(origin.left-bounds.left+origin.width/2))<=1,cardIndent:Math.abs(card.left-(origin.left+gutter+Number(row.style.getPropertyValue('--node-depth'))*indent)),inside:row.querySelector('.node-card').contains(row.querySelector('.tree-toggle,.tree-toggle-placeholder'))&&slot.left>card.left&&slot.right<card.right,cardOffset:Math.abs(last.x-(card.left-bounds.left)),centerOffset:Math.abs(last.y-(card.top-bounds.top+card.height/2)),outside:paths[i].getBBox().x<card.left-bounds.left,rounded:paths[i].getAttribute('d').includes(' Q ')};
        }),highlightLast:[...tree.querySelectorAll('.tree-lines path')].slice(paths.length).every(path=>path.classList.contains('on-route'))};
      });
      assert.equal(treeGeometry.count,treeGeometry.rows);
      assert(treeGeometry.edges.every(edge=>edge.belowParent&&edge.parentAttached&&edge.cardIndent<1&&edge.inside&&edge.cardOffset<1&&edge.centerOffset<=1&&edge.outside&&edge.rounded),`${theme}/${width} arrows stay inside cards and guides connect parent bottoms to child edges`);
      assert(treeGeometry.highlightLast,'Selected route is drawn above sibling guides');
      await catalogList.evaluate(el=>el.scrollTo(0,80));const directoryScroll=await catalogList.evaluate(el=>el.scrollTop);
      await page.locator('[data-server-action="reload"]').click();
      assert.equal(await catalogList.evaluate(el=>el.scrollTop),directoryScroll,`${theme}/${width} refresh preserves directory scroll`);
      await catalogList.evaluate(el=>el.scrollTo(0,0));
      await page.screenshot({path:`artifacts/production-ui/server-directory-${theme}-${width}.png`});
      await page.locator(`.connection-node[data-id="${serverIds[1]}"]`).click();
      const connectButton=page.locator('.connection-card [data-connect-server]');await connectButton.waitFor();
      assert(await connectButton.evaluate(el=>{const r=el.getBoundingClientRect();return r.top>=0&&r.bottom<=innerHeight;}),`${theme}/${width} connection action is visible`);
      assert(await page.locator('.connection-card').evaluate(el=>Boolean(el.compareDocumentPosition(el.parentElement.querySelector('.endpoint-fields'))&Node.DOCUMENT_POSITION_FOLLOWING)));
      await page.screenshot({path:`artifacts/production-ui/server-detail-${theme}-${width}.png`});
      if(await page.locator('[data-server-action="back"]').isVisible())await page.locator('[data-server-action="back"]').click();
      for (const kind of ["servers", "proxies"]) {
        if(kind==='proxies'){await page.locator('[data-server-action="new-menu"]').click();await page.locator('.catalog-action-menu [data-menu-action="new-proxy"]').click();}
        else await page.locator('[data-server-action="new-server"]').first().click();
        if (kind === "servers") {
          await field("authType").selectOption("privateKey");
          await field("routed").selectOption("true");
          for (let i = 0; i < 5; i++) await dialog().locator('[data-server-action="add-socks"]').click();
        } else await field("authType").selectOption("usernamePassword");
        await dialog().evaluate(node=>Promise.all(node.getAnimations().map(animation=>animation.finished.catch(()=>{}))));
        const body = dialog().locator(".catalog-form-body"), footer = dialog().locator(".catalog-dialog-footer"), heading = dialog().locator(".catalog-dialog-heading");
        const top = await heading.boundingBox(), bottom = await footer.boundingBox();
        assert(top.y >= 0 && bottom.y + bottom.height <= height, `Heading and footer stay inside the window: ${JSON.stringify({ theme, kind, width, height, top, bottom })}`);
        assert.equal(await body.evaluate(el => getComputedStyle(el).overflowY), "auto");
        const canScroll = await body.evaluate(el => el.scrollHeight > el.clientHeight);
        await body.evaluate(el => el.scrollTo(0, 0));
        const bounds = await body.boundingBox();
        await page.mouse.move(bounds.x + bounds.width / 2, bounds.y + Math.min(60, bounds.height / 2));
        if (canScroll) {
          await page.mouse.wheel(0, 500);
          await page.waitForFunction(() => document.querySelector(".catalog-form-body").scrollTop > 0);
          await page.mouse.wheel(0, 10000);
        }
        await page.waitForFunction(() => { const el = document.querySelector(".catalog-form-body"); return el.scrollTop + el.clientHeight >= el.scrollHeight - 1; });
        await field("name").fill(`${theme}-${kind}`);
        const name = await field("name").boundingBox();
        assert(name.y + name.height <= bottom.y + 1, "The last fields can scroll above the fixed footer");
        await page.keyboard.press("Tab");
        assert(await page.evaluate(() => !!document.activeElement.closest("dialog")));
        assert(await dialog().evaluate(el => el.scrollWidth <= el.clientWidth + 1));
        assert(Math.abs((await heading.boundingBox()).y - top.y) < 1);
        assert(Math.abs((await footer.boundingBox()).y - bottom.y) < 1);
        if (theme === "dopamine" && kind === "servers" && width === 720) await page.screenshot({ path: "artifacts/production-ui/dopamine-small-scrolled.png" });
        await close();
      }
    }
    checks.push(`${theme}: unified deep tree, inline labels, visible refresh, menu keyboard/bounds, bundled palette, server/proxy forms and fixed footer at 1100/880/720 widths`);
  }

  await page.setViewportSize({ width: 1100, height: 720 });
  await page.evaluate(()=>{
    window.navigationAnimate=Element.prototype.animate;window.navigationMotion=[];
    Element.prototype.animate=function(...args){if(this.matches('#console-page,#layer-content'))navigationMotion.push(this.id||this.className);return navigationAnimate.apply(this,args);};
  });
  try{
    await page.locator('#settings-button').click();
    await page.locator('#settings-nav-general').waitFor({state:'visible'});
    assert.deepEqual(await page.evaluate(()=>navigationMotion),['console-page'],'One management navigation animates exactly one owned container');
  }finally{await page.evaluate(()=>{Element.prototype.animate=navigationAnimate;delete window.navigationAnimate;delete window.navigationMotion;});}
  assert.equal(await page.locator('#settings-nav-general').getAttribute('aria-current'), 'page', 'Settings initially opens preferences');
  assert.equal(await page.locator('[data-console-page=settings]').getAttribute('aria-expanded'),'true');
  await page.evaluate(()=>{window.languageNodes={app:document.querySelector('#app'),catalog:document.querySelector('#catalog-tab'),select:document.querySelector('#language-preference')};});
  await page.locator('#language-preference').selectOption('en');
  await page.waitForFunction(()=>document.documentElement.lang==='en'&&!document.querySelector('#language-preference').disabled);
  await page.getByRole('heading',{name:'General',exact:true}).waitFor();
  assert.equal((await call('get_locale')).preference,'en');
  assert.equal(await page.locator('#settings-nav-general').textContent(),'General');
  await page.reload();
  await page.locator('#settings-button').click();
  await page.locator('#settings-nav-general').click();
  await page.locator('#language-preference').waitFor();
  assert.equal(await page.locator('html').getAttribute('lang'),'en','Production reload reads the persisted preference before rendering');
  await page.evaluate(()=>{window.languageNodes={app:document.querySelector('#app'),catalog:document.querySelector('#catalog-tab'),select:document.querySelector('#language-preference')};});
  await page.locator('#language-preference').selectOption('zh-CN');
  await page.waitForFunction(()=>document.documentElement.lang==='zh-CN'&&!document.querySelector('#language-preference').disabled);
  assert.equal(await page.evaluate(()=>Object.entries(languageNodes).every(([key,node])=>node===document.querySelector(key==='app'?'#app':key==='catalog'?'#catalog-tab':'#language-preference'))),true,'Language changes retain the actual bundled application and control nodes');
  checks.push('Bundled language preference: English and Chinese apply immediately, retain application/control nodes and survive reload');
  const weatherSwitch=page.getByRole('switch',{name:'天气氛围'});
  assert.equal(await weatherSwitch.isChecked(),false,'Weather is opt-in for new and upgraded installations');
  await weatherSwitch.check();await page.waitForFunction(()=>!document.querySelector('#weather-ambience').disabled);
  assert.equal((await call('snapshot')).preferences.weatherAmbienceEnabled,true);
  await call('fixture_weather',{kind:'snow',intensity:3});
  await page.locator('.weather-ambience').waitFor({state:'visible'});
  const flake=page.locator('.weather-flake:visible').nth(3),weatherFrameBefore=await flake.evaluate(n=>getComputedStyle(n).transform);
  await page.waitForTimeout(180);assert.notEqual(await flake.evaluate(n=>getComputedStyle(n).transform),weatherFrameBefore,'Production CSS animates the real weather projection');
  await page.emulateMedia({reducedMotion:'reduce'});await page.waitForFunction(()=>document.querySelectorAll('.weather-flake').length===0);
  assert.equal(await page.locator('.weather-snow-edge').isVisible(),true);await page.emulateMedia({reducedMotion:'no-preference'});
  await weatherSwitch.uncheck();await page.locator('.weather-ambience').waitFor({state:'hidden'});
  await page.reload();await page.locator('#settings-button').click();await page.locator('#settings-nav-general').click();
  assert.equal(await weatherSwitch.isChecked(),false,'Disabled weather survives frontend reload');
  assert.equal(await page.locator('.weather-ambience span').count(),0);
  checks.push('Bundled weather ambience: opt-in, real core save/reload, deterministic fixture, actual animation and reduced motion');
  const appearanceNav = page.locator('[data-action="section"][data-id="general"]');
  await appearanceNav.focus(); await page.keyboard.press('Enter');
  assert.equal(await appearanceNav.evaluate(el => el === document.activeElement), true, 'Changed settings pages retain navigation focus');
  await page.locator('[data-action="theme"][data-id="light"]').click();
  await page.waitForFunction(() => document.documentElement.dataset.theme === 'light');
  await page.waitForFunction(() => !document.querySelector('[data-action="theme"][data-id="light"]').disabled);
  assert.equal(await page.locator('[data-action="theme"][data-id="light"]').evaluate(el => el === document.activeElement), true, 'Completed theme changes retain focus');
  const contrasts = await page.locator('.nav-item.active,.theme-option.selected').evaluateAll(nodes => {
    const luminance = color => { const c = color.match(/[\d.]+/g).slice(0,3).map(Number).map(v => v / 255).map(v => v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4); return c[0] * .2126 + c[1] * .7152 + c[2] * .0722; };
    return nodes.map(node => { const s = getComputedStyle(node), a = luminance(s.color), b = luminance(s.backgroundColor); return (Math.max(a,b) + .05) / (Math.min(a,b) + .05); });
  });
  assert(contrasts.every(ratio => ratio >= 4.5), `Selected small text contrast: ${contrasts}`);
  await page.locator('[data-console-page="plugins"]').click();
  await page.getByRole('alert').filter({hasText:'无法获取官方插件列表'}).waitFor();
  assert.equal(await page.locator('[data-official-plugin]').count(),0,'An unavailable catalog is not presented as an empty successful list');
  assert(await page.locator('#choose-plugin').isEnabled(),'Local plugins remain available when the repository cannot be reached');
  catalogUnavailable = false; holdCatalog = true;
  await page.locator('#refresh-official-plugins').click();
  await page.getByRole('status').filter({hasText:'正在从官方仓库获取插件'}).waitFor();
  await page.locator('#settings-button').click();await page.locator('[data-action="section"][data-id="about"]').click();
  assert.equal(await page.getByRole('heading',{name:'应用与数据',exact:true}).count(),1,'A pending catalog request does not block settings navigation');
  const appLogo=page.locator('.about-brand img');await appLogo.evaluate(node=>node.decode());
  const appLogoResponse=await page.request.get(await appLogo.evaluate(node=>node.currentSrc));
  assert.equal(appLogoResponse.status(),200);assert.deepEqual(await appLogoResponse.body(),fs.readFileSync('src-tauri/icons/icon.png'),'Production application information loads the packaged SoDeck logo');
  assert.equal(await page.locator('#login-startup,#close-behavior,[data-action="theme"]').count(),0,'Application information contains no general preferences');
  const readsOutsideGeneral=startupReads;
  await page.evaluate(()=>{window.dispatchEvent(new Event('focus'));emitTestEvent('login-startup-changed');});
  assert.equal(startupReads,readsOutsideGeneral,'Application information does not read OS login registration');
  for(let i=0;!releaseCatalog&&i<50;i++)await page.waitForTimeout(20);
  assert(releaseCatalog);holdCatalog=false;releaseCatalog();
  await page.getByRole('button',{name:'使用帮助',exact:true}).focus();await page.keyboard.press('Enter');
  assert.equal(await page.evaluate(()=>window.openedUsageHelp),true);
  await page.getByRole('button',{name:'复制日志路径',exact:true}).focus();await page.keyboard.press('Tab');
  assert.equal(await page.evaluate(()=>!!document.activeElement.closest('[role="dialog"]')),false,'Full management pages do not trap Tab');
  await page.locator('#catalog-tab').click();
  assert.equal(await page.locator('#settings-nav-about').getAttribute('aria-current'),'page','SoDeck keeps the current management page');
  desktopState={generation:1,visible:true,blocked:false,navigation:{id:100,target:'settings'},background:null};
  await page.evaluate(()=>emitTestEvent('desktop-state-changed'));
  await page.getByRole('heading',{name:'通用',exact:true}).waitFor();
  await page.waitForFunction(()=>document.querySelector('#settings-nav-general').getAttribute('aria-current')==='page');
  assert.equal(desktopState.navigation,null,'Tray settings is acknowledged after opening General');
  assert(startupReads>readsOutsideGeneral,'General reads the OS registration after the tray navigation');
  desktopState=undefined;
  await page.locator('#settings-nav-about').click();
  await page.locator('#settings-button').click();await page.locator('[data-console-page="plugins"]').click();
  assert.equal(await page.locator('#plugins-official').getAttribute('aria-pressed'),'true','An empty installation opens official plugins directly');
  await page.locator('#plugins-installed').focus();await page.keyboard.press('Enter');
  await page.getByRole('heading',{name:'还没有安装插件'}).waitFor();
  await page.locator('#plugins-official').focus();await page.keyboard.press('Enter');
  assert.equal(await page.locator('#plugins-official').evaluate(el=>el===document.activeElement),true,'Switching lists retains keyboard focus');
  const terminal = page.locator('[data-official-plugin="sodeck.terminal"]');
  const install = () => terminal.locator('[data-action="install-official-plugin"]');
  await install().waitFor();
  assert.deepEqual(await page.locator('[data-official-plugin]').evaluateAll(nodes => nodes.map(node => node.dataset.officialPlugin).sort()), catalogIds);
  assert.match(await page.locator('[data-official-plugin="sodeck.docker"]').textContent(), /远端 Docker 资源树/);
  assert.match(await page.locator('[data-official-plugin="sodeck.terminal"]').textContent(), /真实终端/);
  assert.match(await page.locator('[data-official-plugin="sodeck.files"]').textContent(), /上传下载、管理文件/);
  assert(requests.every(url=>url.startsWith('/repos/BgaSol/soDeck/git/')), "Opening settings reads catalog metadata without checking releases or downloading packages");
  await page.locator('#choose-plugin').click();
  assert.equal(await page.locator('#plugins-official').getAttribute('aria-pressed'),'true','Cancelling the directory picker leaves the official list in place');
  assert.equal((await call('snapshot')).plugins.length,0);
  await page.screenshot({path:'artifacts/production-ui/plugins-discover.png'});
  catalogFiles.set('new-tool',{id:'example.catalog-new',name:'仓库新增插件',description:'无需升级核心即可发现',tagPrefix:'new-tool-v',icon:'plug',order:50});
  await page.locator('#refresh-official-plugins').click();
  await page.locator('[data-official-plugin="example.catalog-new"]').waitFor();
  assert.equal(await page.locator('[data-official-plugin]').count(),catalogIds.length+1,'A repository addition appears in the running core');
  catalogUnavailable=true;
  await page.locator('#refresh-official-plugins').click();
  await page.getByRole('alert').filter({hasText:'上次成功获取'}).waitFor();
  assert.equal(await page.locator('[data-official-plugin]').count(),catalogIds.length+1,'Refresh failure preserves the last complete catalog');
  catalogUnavailable=false;catalogFiles.delete('new-tool');
  await page.locator('#refresh-official-plugins').click();
  await page.locator('[data-official-plugin="example.catalog-new"]').waitFor({state:'detached'});
  assert.equal(await page.locator('.official-catalog-status + [role="alert"]').count(),0,'A successful refresh clears the cache warning');
  await install().click(); await terminal.getByRole("alert").waitFor();
  assert.match(await terminal.getByRole("alert").textContent(), /尚未发布/);
  assert.equal((await call("snapshot")).plugins.length, 0);
  published = true; corrupt = true;
  await install().click(); await page.waitForFunction(() => document.querySelector('[data-official-plugin="sodeck.terminal"] [role="alert"]')?.textContent.includes("SHA-256"));
  assert.equal((await call("snapshot")).plugins.length, 0);
  corrupt = false; await install().click();
  await page.locator('.maintenance-pending').waitFor();
  assert.match(await page.locator('.maintenance-pending').textContent(), /等待重启/);
  assert.equal(await page.locator('[data-official-plugin]').count(), catalogIds.length, 'Installation stays in the official list for the next plugin');
  assert.equal(await terminal.locator('[data-action="install-official-plugin"]').count(), 0, 'An installed plugin cannot be installed twice');
  assert.match(await terminal.locator('[role="status"]').textContent(), /已安装 · 重启后启用/);
  const installed = (await call("snapshot")).plugins[0];
  assert(installed.enabled && installed.pendingRestart);
  assert.equal(installed.status, "unloaded");
  assert.equal(installed.manifest.updateSource.repository, "BgaSol/soDeck");
  const files = page.locator('[data-official-plugin="sodeck.files"]');
  await files.locator('[data-action="install-official-plugin"]').click();
  await files.locator('[data-action="select-plugin"]').waitFor();
  assert.equal((await call('snapshot')).plugins.length, 2, 'A second official plugin installs without leaving the list');
  await terminal.locator('[data-action="select-plugin"]').click();
  assert.equal(await page.locator('[data-action="download-update"],[data-action="check-update"]').count(),0,'Plugin details route upgrades to software updates');
  await page.locator('#settings-button').click();
  assert.equal(await page.locator('#settings-nav-about').getAttribute('aria-current'),'page','Plugin management preserves the last preference section');
  await page.locator('[data-console-page="plugins"]').click();
  assert.equal(await page.locator('#layer-content').getAttribute('data-page'),'plugins:sodeck.terminal','Returning to plugins retains the selected details');
  await page.locator('[data-action="back-plugins"]').click();
  assert.equal(await page.locator('#plugins-official').getAttribute('aria-pressed'),'true','Back returns to the same plugin list');
  assert.equal(await terminal.locator('[data-action="select-plugin"]').evaluate(el=>el===document.activeElement),true,'Back restores focus to the plugin');
  await page.locator('.toast-error').last().waitFor({state:'hidden'});
  for (const theme of ['light','dark','dopamine']) {
    await page.locator('#settings-button').click();await page.locator('#settings-nav-general').click();
    await page.locator(`#theme-${theme}`).click();
    await page.waitForFunction(theme=>document.documentElement.dataset.theme===theme,theme);
    await page.locator('[data-console-page="plugins"]').click();
    for (const [width,height] of [[1100,720],[720,480]]) {
      await page.setViewportSize({width,height});
      assert.equal(await page.locator('.maintenance-page').evaluate(el=>el.scrollWidth>el.clientWidth+1),false,`${theme}/${width} official plugins fit`);
      await page.locator('[data-official-plugin="sodeck.system-status"] button').scrollIntoViewIfNeeded();
      assert(await page.locator('[data-official-plugin="sodeck.system-status"] button').isEnabled());
      await page.locator('.maintenance-page').evaluate(el=>el.scrollTo(0,0));
      const firstAction = await terminal.locator('button').boundingBox(), pendingBar = await page.locator('.maintenance-pending').boundingBox();
      assert(firstAction.y + firstAction.height <= pendingBar.y, `${theme}/${width} first plugin action is visible without scrolling`);
      await page.screenshot({path:`artifacts/production-ui/plugins-official-${theme}-${width}.png`});
    }
  }
  await page.setViewportSize({width:1100,height:720});
  await page.reload(); await page.locator("#settings-button").click();
  await page.locator('[data-console-page="plugins"]').click();
  await page.locator('#plugins-installed').click();
  await page.locator('[data-plugin-id="sodeck.terminal"]').waitFor();
  assert.equal(await page.locator('[data-plugin-id="sodeck.terminal"]').count(),1);
  assert.equal((await call("snapshot")).plugins.length, 2);
  await page.screenshot({ path: "artifacts/production-ui/official-plugins.png", animations: "disabled" });
  checks.push("Plugin management: empty install opens official list, keyboard list switching, no background downloads, unpublished/corrupt retries, two consecutive native package installs without leaving the list, no duplicate install, back restores list/focus, persisted installed default, three themes at 1100x720 and 720x480");
  const base=`http://127.0.0.1:${downloads.address().port}`;
  for (const name of ['update-one','update-two']) {
    const pluginDirectory=path.join(directory,name);fs.mkdirSync(pluginDirectory);
    fs.copyFileSync(fixtureBinary('plugin-fixture'),path.join(pluginDirectory,`plugin-fixture${suffix}`));
    if(process.platform!=='win32')fs.chmodSync(path.join(pluginDirectory,`plugin-fixture${suffix}`),0o755);
    const metadata={id:`test.${name}`,name:`更新测试 ${name}`,version:'0.1.1',apiVersion:'2.2',target,entry:`plugin-fixture${suffix}`,updateSource:{repository:'BgaSol/soDeck',tagPrefix:`plugin-${name}-v`}};
    fs.writeFileSync(path.join(pluginDirectory,'plugin.json'),JSON.stringify(metadata));
    const packed=path.join(directory,`${name}.tar.gz`);
    assert.equal(spawnSync(tar,['-czf',packed,'-C',directory,name],{windowsHide:true}).status,0);
    const bytes=fs.readFileSync(packed);extraPackages.set(`/${name}.tar.gz`,bytes);
    extraManifests.set(`/${name}.json`,{id:metadata.id,version:'0.1.1',apiVersion:'2.2',notes:markdownNotes,platforms:{[target]:{url:`${base}/${name}.tar.gz`,sha256:createHash('sha256').update(bytes).digest('hex')}}});
    extraReleases.push({tag_name:`plugin-${name}-v0.1.1`,draft:false,prerelease:false,assets:[{name:'plugin-update.json',browser_download_url:`${base}/${name}.json`}]});
    fs.writeFileSync(path.join(pluginDirectory,'plugin.json'),JSON.stringify({...metadata,version:'0.1.0'}));
    if (name === 'update-one') {
      // Hold a genuine pre-registration application snapshot across the local
      // picker result. A superseded response must not hide the new plugin.
      await page.locator('#plugins-official').click();
      holdLocalSnapshot=true;
      await invalidateApplication();
      for(let i=0;!releaseLocalSnapshot&&i<250;i++)await page.waitForTimeout(20);
      assert(releaseLocalSnapshot,'Application invalidation reached the real snapshot reader');
      chosenPluginDirectory = pluginDirectory;
      await page.locator('#choose-plugin').click();
      await page.waitForFunction(() => window.localPluginAdded);
      releaseLocalSnapshot();
      await page.locator('#back-plugins').waitFor();
      await page.waitForFunction(() => document.activeElement?.id === 'back-plugins');
      assert.equal(await page.locator('#back-plugins').evaluate(el=>el===document.activeElement),true,'Local registration focuses plugin details');
      await page.locator('#back-plugins').click();
      assert.equal(await page.locator('#plugins-installed').getAttribute('aria-pressed'),'true','A local plugin returns to the installed list');
      await page.locator('[data-plugin-id="test.update-one"]').waitFor();
      chosenPluginDirectory = null;
    } else await call('add_plugin',{directory:pluginDirectory});
  }

async function waitUpdate(id,phase) {
  const deadline=Date.now()+20000;
  while(Date.now()<deadline) { const state=await call('update_snapshot'); if(state.items[id]?.phase===phase&&!state.overview.busy&&!state.overview.checking)return; await new Promise(resolve=>setTimeout(resolve,20)); }
  throw new Error(`Update ${id} did not reach ${phase}`);
}

  failCatalog = true; failReadCommand = 'snapshot';
  await page.reload();
  await page.locator('[data-console-page="connections"]').click();
  await call('pause_update_downloads',{paused:true});
  await call('start_automatic_updates');
  await waitUpdate('test.update-one','waiting');
  await page.locator('#updates-button').waitFor({timeout:20000});
  assert.equal(await page.locator('.console-nav [aria-current="page"]').getAttribute('data-console-page'),'connections','Background discovery continues while the user stays on connections');
  assert.equal((await call('update_snapshot')).items['test.update-one'].phase,'waiting');
  const autoRequests = requests.length;
  await page.locator('#updates-button').focus(); await page.keyboard.press('Enter');
  await page.getByRole('heading',{name:'软件更新',exact:true}).waitFor();
  await page.waitForTimeout(250);
  assert.equal(requests.length,autoRequests,'Opening updates only reads the existing result');
  failCatalog = false;
  checks.push('Application update service discovers versions with initial snapshot/catalog failures and no update page; top entry opens existing results without another check');
  await page.locator('#update-network-summary').click();
  await page.locator('#update-network-summary').focus();await page.keyboard.press('Tab');
  assert.equal(await page.evaluate(()=>document.activeElement.id),'network-fallback','Keyboard enters expanded network settings');
  await page.locator('#network-fallback').uncheck();
  await page.locator('#network-add').click();
  await page.locator('#mirror-name-0').fill('公司节点');
  await page.locator('#mirror-prefix-0').fill('http://example.com');
  await page.locator('#network-save').click();
  await page.locator('.update-network [role="alert"]').filter({hasText:'HTTPS'}).waitFor();
  assert.equal(await page.locator('#mirror-name-0').inputValue(),'公司节点');
  await page.locator('#mirror-prefix-0').fill('https://Example.com/proxy');
  await refreshApplication();
  assert.equal(await page.locator('#mirror-prefix-0').inputValue(),'https://Example.com/proxy');
  assert.equal(await page.locator('#mirror-prefix-0').evaluate(el=>el===document.activeElement),true);
  await page.locator('#network-save').click();
  await page.locator('.network-notice').waitFor();
  assert.equal((await call('snapshot')).preferences.updateNetwork.customMirrors[0].prefix,'https://example.com/proxy/');
  const mirrorName=page.locator('#mirror-name-0'),savedMirrorName=await mirrorName.inputValue();
  await mirrorName.focus();await mirrorName.evaluate(input=>{input.select();window.originalMirror=input;window.mirrorDisconnects=0;const ancestors=new Set();for(let n=input;n&&n!==document.querySelector('#layer-content');n=n.parentNode)ancestors.add(n);new MutationObserver(records=>{for(const r of records)for(const n of r.removedNodes)if(ancestors.has(n))mirrorDisconnects++;}).observe(document.body,{subtree:true,childList:true});});
  const networkIme=await page.context().newCDPSession(page);
  await networkIme.send('Input.imeSetComposition',{text:'zhong',selectionStart:5,selectionEnd:5});
  await refreshApplication();
  await networkIme.send('Input.imeSetComposition',{text:'zhongwen',selectionStart:8,selectionEnd:8});
  assert.equal(await mirrorName.inputValue(),'zhongwen');assert.equal(await mirrorName.evaluate(input=>input===originalMirror&&mirrorDisconnects===0),true,'Saved mirror to draft transition retains the active row');
  await networkIme.send('Input.insertText',{text:'中文'});assert.equal(await mirrorName.inputValue(),'中文');await networkIme.detach();await mirrorName.fill(savedMirrorName);
  await page.locator('#network-add').click();
  await page.locator('#mirror-name-1').fill('备用节点');
  await page.locator('#mirror-prefix-1').fill('https://backup.example.com/');
  await page.locator('[data-action="network-up"][data-id="1"]').click();
  await page.waitForFunction(()=>document.querySelector('#mirror-name-0')?.value==='备用节点');
  assert.equal(await page.locator('#mirror-name-0').inputValue(),'备用节点');
  await page.locator('#mirror-enabled-1').uncheck();
  await page.locator('#mirror-builtin-ghfast').uncheck();
  const concurrent=(await call('snapshot')).preferences.updateNetwork;
  await call('set_update_network',{expectedRevision:concurrent.revision,preferences:concurrent});
  await page.locator('#network-save').click();
  await page.locator('.update-network [role="alert"]').filter({hasText:'另一窗口'}).waitFor();
  assert.equal(await page.locator('#mirror-name-0').inputValue(),'备用节点');
  await page.locator('[data-action="network-reload"]').click();
  await page.locator('#network-fallback').check();
  await page.locator('#mirror-builtin-ghfast').uncheck();
  await page.locator('#network-save').click();await page.locator('.network-notice').waitFor();
  await page.waitForTimeout(300);
  assert((await call('snapshot')).preferences.updateNetwork.disabledBuiltins.includes('ghfast'));
  await page.locator('#network-test-custom-0').click();
  await page.locator('.network-diagnostic li').filter({hasText:'安装包首段'}).waitFor();
  assert.equal(await page.locator('.network-diagnostic .update-error').count(),0);
  assert(requests.some(p=>p.startsWith('/diagnostic/http://127.0.0.1:')));
  holdDiagnostic=true;
  const diagnosticStarted=new Promise(resolve=>diagnosticReached=resolve);
  await page.locator('#network-test-custom-0').click();await diagnosticStarted;
  await page.locator('#mirror-prefix-0').fill('https://edited.example.com/');
  holdDiagnostic=false;releaseDiagnostic();
  await page.waitForFunction(()=>document.querySelector('#network-test-custom-0').textContent==='测试');
  assert.equal(await page.locator('.network-diagnostic').count(),0,'Late diagnostic results must not overwrite edited address state');
  await page.locator('#mirror-prefix-0').fill('https://failed.example.com/');
  const diagnosticStart=requests.length;
  await page.locator('#network-test-custom-0').click();
  await page.locator('.network-diagnostic .update-error').first().waitFor();
  assert(requests.slice(diagnosticStart).every(p=>p.startsWith('/diagnostic-failed/')),'A selected failing endpoint must never report another endpoint success');
  await page.locator('[data-action="network-reload"]').click();
  await page.locator('#network-fallback').uncheck();
  for (const theme of ['light','dark','dopamine']) for (const [width,height] of [[1100,720],[720,480]]) {
    await page.setViewportSize({width,height});
    await call('set_theme',{theme});
    await page.waitForFunction(theme=>document.documentElement.dataset.theme===theme,theme);
    await page.waitForTimeout(160); // Let the existing 100 ms control background transition finish.
    await page.evaluate(()=>document.querySelector('#network-add').scrollIntoView({block:'center'}));
    assert.equal(await page.locator('.maintenance-page').evaluate(el=>el.scrollWidth>el.clientWidth+1),false,`${theme}/${width} network settings fit`);
    const networkContrasts=await page.locator('.network-intro,.network-custom > label:not(.network-toggle),.network-builtin small,.update-network .primary:not(:disabled),.update-network .text-button:not(:disabled)').evaluateAll(nodes=>{
      const luminance=color=>{const c=color.match(/[\d.]+/g).slice(0,3).map(Number).map(v=>v/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4);return c[0]*.2126+c[1]*.7152+c[2]*.0722;};
      return nodes.map(node=>{let surface=node;while(surface.parentElement&&Number(getComputedStyle(surface).backgroundColor.match(/[\d.]+/g)?.[3]??1)===0)surface=surface.parentElement;const a=luminance(getComputedStyle(node).color),b=luminance(getComputedStyle(surface).backgroundColor);return (Math.max(a,b)+.05)/(Math.min(a,b)+.05);});
    });
    assert(networkContrasts.length&&networkContrasts.every(ratio=>ratio>=4.5),`${theme}/${width} network text contrast: ${networkContrasts}`);
    await page.screenshot({path:`artifacts/production-ui/update-network-${theme}-${width}.png`});
  }
  await page.setViewportSize({width:1100,height:720});
  await page.locator('#update-network-summary').click();
  await page.locator('.maintenance-page').evaluate(el=>el.scrollTo(0,0));
  checks.push('Update network: editable drafts survive refresh and retain focus, invalid URL and revision conflict preserve input, custom ordering/toggles, normalized save, single-endpoint API/blob/manifest/package diagnostics, three themes and small window');
  // Real core close coordinator, two hidden host draft types and a partial save failure.
  await page.locator('#update-network-summary').click();
  const networkBefore=(await call('snapshot')).preferences.updateNetwork;
  await page.locator('#network-fallback').setChecked(!networkBefore.fallbackEnabled);
  await page.locator('[data-console-page="plugins"]').click();
  await page.locator('[data-action="select-plugin"][data-id="test.update-one"]').click();
  await page.locator('details[data-persist="source-test.update-one"] summary').click();
  const sourceBefore=(await call('snapshot')).plugins.find(p=>p.manifest.id==='test.update-one').manifest.updateSource;
  await page.locator('#update-repository').fill('test/close-draft');
  await page.locator('[data-console-page="settings"]').click();await page.locator('#settings-nav-general').click();
  const requestClose=async()=>{
    const op=await call('close_prepare',{requestId:crypto.randomUUID(),target:{kind:'application',action:'restart'}});
    await page.locator('.component-close-dialog [data-decision="save"]').waitFor();return op;
  };
  await requestClose();
  assert.match(await page.locator('.component-close-dialog').textContent(),/下载与网络设置/);
  assert.match(await page.locator('.component-close-dialog').textContent(),/更新来源/);
  await page.locator('[data-decision="cancel"]').click();await page.locator('.component-close-dialog').waitFor({state:'detached'});
  await requestClose();failReadCommand='set_plugin_update_source';
  await page.locator('[data-decision="save"]').click();
  await page.locator('.component-close-dialog').getByText('受控读取失败',{exact:false}).waitFor();
  assert.equal((await call('snapshot')).preferences.updateNetwork.fallbackEnabled,!networkBefore.fallbackEnabled);
  assert.deepEqual((await call('snapshot')).plugins.find(p=>p.manifest.id==='test.update-one').manifest.updateSource,sourceBefore);
  await page.locator('[data-decision="cancel"]').click();await page.locator('.component-close-dialog').waitFor({state:'detached'});
  await page.locator('[data-console-page="plugins"]').click();
  assert.equal(await page.locator('#layer-content').getAttribute('data-page'),'plugins:test.update-one','Returning after close cancellation retains the plugin target');
  await page.locator('details[data-persist="source-test.update-one"] summary').click();
  assert.equal(await page.locator('#update-repository').inputValue(),'test/close-draft');
  await page.locator('[data-action="save-update-source"]').click();
  await page.waitForFunction(()=>!document.querySelector('[data-action="reload-update-source"]'));
  assert.equal((await call('snapshot')).plugins.find(p=>p.manifest.id==='test.update-one').manifest.updateSource.repository,'test/close-draft');
  await page.locator('#update-repository').fill(sourceBefore.repository);await page.locator('[data-action="save-update-source"]').click();
  await page.waitForFunction(()=>!document.querySelector('[data-action="reload-update-source"]'));
  await page.locator('[data-console-page="updates"]').click();
  checks.push('Actual close coordinator: hidden network/source drafts collected, cancel retains input, partial save failure prevents exit, successful source save advances baseline');
  await page.locator('[data-action="check-all-updates"]').click();
  const firstUpdate=page.locator('[data-update-id="test.update-one"]'),secondUpdate=page.locator('[data-update-id="test.update-two"]');
  await firstUpdate.locator('.update-state').filter({hasText:'下载已暂停'}).waitFor();
  assert.equal(await page.locator('[data-update-select],[data-action="download-update"],[data-action="download-all-updates"]').count(),0);
  assert.equal(await page.locator('#settings-button [class*=update]').count(),0,'Update notices belong to the update entry');
  await page.locator('[data-console-page="plugins"]').click();
  await page.locator('#back-plugins').click();
  const updateShortcut = page.locator('[data-plugin-id="test.update-one"] [data-action="plugin-updates"]');
  await updateShortcut.click();
  assert.equal(await firstUpdate.evaluate(el=>el===document.activeElement),true,'A plugin update shortcut locates and focuses its software update row');
  assert.equal(await page.locator('.update-group').first().getAttribute('aria-label'),'SoDeck 应用');
  assert.equal(await firstUpdate.evaluate(el=>el.closest('.update-group').getAttribute('aria-label')),'插件更新');
  const stableUpdateOrder = await page.locator('[aria-label="插件更新"] .update-row').evaluateAll(rows=>rows.map(row=>row.dataset.updateId));
  await firstUpdate.locator('.update-release-notes summary').click();
  const notes=firstUpdate.locator('.release-notes-markdown');
  await notes.getByRole('heading',{name:'更新测试',level:1}).waitFor();
  assert.equal(await notes.getByRole('heading',{name:'更新测试',level:1}).count(),1);
  assert.equal(await notes.getByRole('heading',{name:'改进',level:2}).count(),1);
  assert.equal((await notes.locator('ul ul li').textContent()).trim(),'使用 npm run check 验证');
  assert.equal(await notes.locator('strong').textContent(),'保留工作');
  assert.equal((await notes.locator('blockquote').textContent()).trim(),'完成工作后再重启。');
  assert.equal(await notes.locator('table tbody tr').count(),2);
  // Async refresh can replace the notes node during capture; record the visible page.
  await notes.evaluate(node=>node.scrollIntoView({block:'start'}));
  await page.screenshot({path:'artifacts/production-ui/update-notes-markdown.png'});
  const updatePageUrl=page.url();
  await notes.getByRole('link',{name:'发行说明'}).focus();await page.keyboard.press('Enter');
  await page.waitForFunction(()=>window.openedUpdateLinks?.length===1);
  assert.deepEqual(await page.evaluate(()=>window.openedUpdateLinks),['https://github.com/BgaSol/soDeck/releases']);
  assert.equal(page.url(),updatePageUrl,'Release-note links leave the workbench in place');
  await page.locator('.maintenance-page').evaluate(el=>el.scrollTo(0,0));
  await page.screenshot({path:'artifacts/production-ui/updates-available.png'});
  await page.locator('#automatic-updates').uncheck();
  await page.waitForFunction(()=>!document.querySelector('#automatic-updates').checked);
  assert.equal(await firstUpdate.locator('details.update-release-notes').getAttribute('open'),'');
  await page.locator('[data-action="continue-updates"]').click();
  await firstUpdate.locator('.update-state').filter({hasText:'重启后应用'}).waitFor();
  await secondUpdate.locator('[data-action="retry-update"]:enabled').filter({hasText:'重试'}).waitFor();
  await page.screenshot({path:'artifacts/production-ui/updates-partial-failure.png'});
  assert.equal((await call('snapshot')).plugins.find(p=>p.manifest.id==='test.update-one').manifest.version,'0.1.0');
  extraCorrupt=false;
  await secondUpdate.locator('[data-action="retry-update"]').click();
  await secondUpdate.locator('.update-state').filter({hasText:'重启后应用'}).waitFor();
  await page.locator('[data-action="check-all-updates"]').click();
  await firstUpdate.locator('.update-state').filter({hasText:'重启后应用'}).waitFor();
  assert.equal(await page.locator('[data-action="download-all-updates"]').count(),0);
  assert.deepEqual(await page.locator('[aria-label="插件更新"] .update-row').evaluateAll(rows=>rows.map(row=>row.dataset.updateId)),stableUpdateOrder,'Update status changes preserve row order');
  await waitUpdate('test.update-one','ready');
  await page.screenshot({path:'artifacts/production-ui/updates-ready.png'});
  await page.locator('[data-console-page="plugins"]').click();
  assert.equal(await page.locator('[data-plugin-id]').count(),4);
  assert.equal(await page.locator('#update-repository').count(),0,'Technical source fields are not in the overview');
  await page.locator('[data-plugin-id="test.update-one"] [data-action="select-plugin"]').focus();await page.keyboard.press('Enter');
  assert.equal(await page.locator('[data-action="back-plugins"]').evaluate(el=>el===document.activeElement),true,'Plugin details move keyboard focus into the new page');
  await page.locator('details[data-persist="source-test.update-one"] summary').click();
  const sourceSummary = page.locator('details[data-persist="source-test.update-one"] summary');
  await sourceSummary.focus(); await page.keyboard.press('Tab');
  assert.equal(await page.locator('#update-repository').evaluate(el => el === document.activeElement), true, 'Summary Tab enters expanded fields');
  await page.keyboard.press('Shift+Tab'); assert.equal(await sourceSummary.evaluate(el => el === document.activeElement), true);
  await sourceSummary.click();await sourceSummary.focus();await page.keyboard.press('Tab');
  assert.equal(await page.locator('details[data-persist="technical-test.update-one"] summary').evaluate(el=>el===document.activeElement),true,'Closed details skip hidden fields');
  await sourceSummary.click();
  await page.locator('#update-repository').fill('draft/source');
  await refreshApplication();
  assert.equal(await page.locator('#update-repository').inputValue(),'draft/source');
  assert.equal(await page.locator('#update-repository').evaluate(el=>el===document.activeElement),true);
  assert.equal(await page.locator('details[data-persist="source-test.update-one"]').getAttribute('open'),'');
  await page.locator('[data-action="back-plugins"]').click();
  for (const theme of ['light','dark','dopamine']) {
    await page.locator('#settings-button').click();await page.locator('[data-action="section"][data-id="general"]').click();
    await page.locator(`[data-action="theme"][data-id="${theme}"]`).click();
    await page.waitForFunction(theme=>document.documentElement.dataset.theme===theme,theme);
    await page.locator('.console-nav').evaluate(async nav=>{await Promise.allSettled(nav.getAnimations({subtree:true}).map(animation=>animation.finished));});
    const navigationContrasts=await page.locator('.console-settings-nav').evaluate(nav=>{
      const luminance=color=>{const c=color.match(/[\d.]+/g).slice(0,3).map(Number).map(v=>v/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4);return c[0]*.2126+c[1]*.7152+c[2]*.0722;};
      const background=luminance(getComputedStyle(nav.closest('.console-nav')).backgroundColor);
      return [...nav.querySelectorAll('button')].map(node=>{const style=getComputedStyle(node),foreground=luminance(style.color),surface=style.backgroundColor==='rgba(0, 0, 0, 0)'?background:luminance(style.backgroundColor);return {text:node.textContent,ratio:(Math.max(foreground,surface)+.05)/(Math.min(foreground,surface)+.05)};});
    });
    assert(navigationContrasts.length>=1&&navigationContrasts.every(item=>item.ratio>=4.5),`${theme} navigation small text contrast: ${JSON.stringify(navigationContrasts)}`);
    await page.locator('[data-console-page="updates"]').click();
    if (await firstUpdate.locator('.update-release-notes').getAttribute('open') === null)
      await firstUpdate.locator('.update-release-notes summary').click();
    for(const [width,height] of [[1100,720],[880,576],[734,480],[720,480]]) {
      await page.setViewportSize({width,height});
      await page.locator('.maintenance-page').evaluate(el=>el.scrollTo(0,0));
      assert.equal(await page.locator('.maintenance-page').evaluate(el=>el.scrollWidth>el.clientWidth+1),false,`${theme}/${width} settings overflow`);
      assert.equal(await notes.getByRole('heading',{name:'更新测试',level:1}).count(),1);
      assert(await notes.locator('pre').evaluate(el=>el.scrollWidth>el.clientWidth),'Long code scrolls within the notes');
      assert(await notes.locator('h1').evaluate(el=>parseFloat(getComputedStyle(el).fontSize)>parseFloat(getComputedStyle(el.parentElement).fontSize)),'Markdown titles retain hierarchy');
      assert(await page.locator('[data-action="restart-app"]').evaluate(el=>{const r=el.getBoundingClientRect();return r.top>=0&&r.bottom<=innerHeight&&r.left>=0&&r.right<=innerWidth;}),`${theme}/${width} restart action remains visible`);
      await page.screenshot({path:`artifacts/production-ui/updates-${theme}-${width}.png`});
      await page.locator('.maintenance-pending summary').focus();
      await page.keyboard.press('Enter');
      await refreshApplication();
      assert.equal(await page.locator('.maintenance-pending summary').evaluate(el=>el===document.activeElement),true);
      assert(await page.locator('[data-action="restart-app"]').isEnabled());
      await page.keyboard.press('Enter');
    }
  }
  await page.locator('#catalog-tab').click();
  checks.push('Unified updates: Markdown headings/lists/code/tables and external-link dispatch, real plugin batch checks/downloads and independent failure/retry, automatic preparation after one check, persistent pause/continue, stable row order, preserved prepared versions, source drafts/disclosures/focus, deduplicated plugin overview and three themes at 1100x720, 880x576, 734x480 and 720x480');
  await call('pause_update_downloads',{paused:true});corePublished=true;
  await page.locator('[data-console-page="updates"]').click();
  await page.locator('#check-all-updates').click();
  await page.waitForFunction(()=>{
    const core=document.querySelector('[data-update-id="sodeck.core"]');
    return core?.textContent.includes('3.0.0')&&core.textContent.includes('下载已暂停')&&!document.querySelector('#check-all-updates').disabled;
  });
  await page.locator('[data-console-page="settings"]').click();
  await page.locator('[data-action="section"][data-id="about"]').click();
  await page.getByRole('heading',{name:'应用与数据',exact:true}).waitFor();
  checks.push('Applicable core 3.0.0 through the real service and bundled update button: discovery completes, queued candidate is readable, and navigation remains responsive');
  corePublished=false;
  await page.locator('[data-console-page="updates"]').click();
  await call('check_update',{id:'sodeck.core'});
  await page.waitForFunction(()=>!document.querySelector('[data-update-id="sodeck.core"]').textContent.includes('3.0.0')&&!document.querySelector('#check-all-updates').disabled);
  await call('pause_update_downloads',{paused:false});
  if (!updatesOnly) {
  await call('fixture_load_plugin',{directory:uiFixture});
  const workspace=await call('workspace_fixture_open',{serverId:serverIds[0],connectionId:'bundled-menu-test',endpoint:'root@192.0.2.10:22'});
  await page.reload();
  const board=page.locator(`.server-workbench[data-id="${workspace.context.workspaceId}"]`);
  await page.locator(`.server-tab-select[data-id="${workspace.context.workspaceId}"]`).click();
  await board.waitFor();
  await board.locator('.tool-entry .plugin-icon[data-ready="true"]').first().waitFor();
  await board.locator('.component-tab .plugin-icon[data-ready="true"]').first().waitFor();
  await checkTitlebarPosition('single');
  await checkTitlebar();
  const originalTab=await board.locator('.component-tab').first().getAttribute('data-view');
  await board.locator('[data-component-action="create"]').click();
  await page.waitForFunction(()=>document.querySelectorAll('.server-workbench:not([hidden]) .component-tab').length===2);
  const disposableTab=board.locator(`.component-tab:not([data-view="${originalTab}"])`);
  await board.locator(`[data-component-action="select"][data-key="${originalTab}"]`).click();
  const originalInput=page.frameLocator(`.component-surface[data-view-id="${originalTab}"] iframe`).getByRole('textbox');
  await originalInput.focus();
  await disposableTab.click({button:'middle'});await disposableTab.waitFor({state:'detached'});
  assert(await originalInput.evaluate(el=>el===document.activeElement),'Bundled middle-click keeps background input focus');
  checks.push('正式构建中键关闭后台页面，保留原页面及正文焦点');
  for(const theme of ['light','dark','dopamine'])for(const [width,height]of [[1100,720],[720,480]]){
    await page.setViewportSize({width,height});
    await call('set_theme',{theme});
    await page.waitForFunction(theme=>document.documentElement.dataset.theme===theme,theme);
    await assertWorkbenchSelection(page,board,page.locator('.component-surface:not([hidden]) iframe').first());
    const tabMenu=page.locator(`.server-tab-select[data-id="${workspace.context.workspaceId}"]`);
    const tabBounds=await tabMenu.boundingBox();
    const point={x:Math.round(tabBounds.x+tabBounds.width/2),y:Math.round(tabBounds.y+tabBounds.height/2),width:0,height:0};await page.mouse.click(point.x,point.y,{button:"right"});await assertMenuLayout(page,point,{point:true});await page.keyboard.press("Escape");
    assert.equal(await board.locator('[data-component-action="panel-menu"]').count(),0);
    assert.equal(await board.getByRole('button',{name:'收起文件',exact:true}).count(),1);
    if(theme==='dopamine'&&width===1100)await page.screenshot({path:'artifacts/production-ui/panel-header.png'});
    const more=board.locator('.left-rail .component-more');
    const moreBounds=await more.boundingBox();
    await more.click();const popup=await assertMenuLayout(page,moreBounds,{long:true});
    if(theme==='dopamine'&&width===1100)await page.screenshot({path:'artifacts/production-ui/long-component-menu.png'});
    const search=popup.getByRole('textbox'),searchTop=await search.evaluate(el=>el.getBoundingClientRect().top);
    await popup.locator('.component-menu-list').hover();await page.mouse.wheel(0,10000);
    await page.waitForFunction(()=>{const list=document.querySelector('.component-menu-list');return list.scrollTop>0&&list.scrollTop+list.clientHeight>=list.scrollHeight-1;});
    assert.equal(await search.evaluate(el=>el.getBoundingClientRect().top),searchTop);
    await popup.getByRole('textbox').fill('扩展测试组件 19');
    await assertMenuLayout(page,moreBounds);
    assert.equal(await popup.locator('.component-menu-row:visible').count(),1);
    await page.keyboard.press('Escape');assert(await more.evaluate(el=>el===document.activeElement));
  }
  checks.push('Bundled workspace menus: fixed placement, no short-menu scrollbars, vertical-only long lists, search and Escape across all three themes at 1100×720 and 720×480');
  await page.setViewportSize({width:1100,height:720});await page.locator('#settings-button').click();
  await page.locator('#settings-button').click();await page.locator('.console-settings-nav').getByRole('button',{name:'显示偏好验收',exact:true}).click();const preference=page.locator('#component-settings-page').getByLabel('名称字号');await preference.fill('17');
  await page.locator('.console-settings-nav .plugin-icon[data-ready="true"]').first().waitFor();
  const caption=page.getByLabel('输入连续性',{exact:true});
  await caption.focus();
  await page.evaluate(()=>{
    window.detachedInputs=0;window.compositionEvents=[];
    if(!customElements.get('input-lifetime-probe'))customElements.define('input-lifetime-probe',class extends HTMLElement{disconnectedCallback(){window.detachedInputs++;}});
    document.querySelector('#component-settings-page').append(document.createElement('input-lifetime-probe'));
    window.composingInput=document.querySelector('#setting-caption');
    for(const name of ['compositionstart','compositionend'])composingInput.addEventListener(name,event=>compositionEvents.push(event.type));
  });
  const ime=await page.context().newCDPSession(page);
  const settingsNetworkReads=networkReads();
  await ime.send('Input.imeSetComposition',{text:'zhong',selectionStart:5,selectionEnd:5});
  await refreshApplication();
  await ime.send('Input.imeSetComposition',{text:'zhongwen',selectionStart:8,selectionEnd:8});
  assert.equal(await caption.inputValue(),'zhongwen');
  assert.equal(await page.evaluate(()=>detachedInputs),0,'Active component subtree must never detach');
  await ime.send('Input.insertText',{text:'中文'});
  assert.equal(await caption.inputValue(),'中文');
  assert.deepEqual(await page.evaluate(()=>compositionEvents),['compositionstart','compositionend']);
  for(const command of ['snapshot','settings_page']){
    const failures=failedReads.get(command)??0;
    failReadCommand=command;persistReadFailure=true;
    if(command==='settings_page')await page.evaluate(snapshot=>emitTestEvent('core-settings-changed',{...snapshot,revision:'99999'}),await call('settings_page',{pluginId:uiMetadata.id,pageId:'display'}));
    else await invalidateApplication();
    await page.getByText(`受控读取失败：${command}`,{exact:false}).first().waitFor();
    assert((failedReads.get(command)??0)>failures,'The requested read failure must reach the actual page');
    failReadCommand='';persistReadFailure=false;
    assert.equal(await caption.inputValue(),'中文');
    assert.equal(await page.evaluate(()=>composingInput===document.querySelector('#setting-caption')&&detachedInputs===0),true);
  }
  await ime.detach();await preference.focus();
  checks.push('Actual bundled main: continuous CDP composition, zero subtree disconnects, one commit, isolated snapshot/settings read failures');
  await preference.evaluate(el=>window.componentPreferenceInput=el);await refreshApplication();
  assert(await preference.evaluate(el=>el===window.componentPreferenceInput));assert.equal(await preference.inputValue(),'17');
  await page.waitForTimeout(200);assert(await preference.evaluate(el=>el===document.activeElement),'Retained form focus survives global refresh');
  assert.equal(networkReads(),settingsNetworkReads,'Component settings and application retries do not sample network traffic');
  await page.locator('#return-workbench').click();await page.locator('#catalog-tab').click();assert.equal(await preference.inputValue(),'17');
  await page.locator('#component-settings-page').getByRole('button',{name:'保存',exact:true}).click();await page.waitForFunction(()=>document.querySelector('.settings-feedback')?.textContent.includes('设置已保存'));
  const preferenceValue=await call('settings_page',{pluginId:uiMetadata.id,pageId:'display'});assert.equal(preferenceValue.values.fontSize,17);
  for (const destination of ['general','plugins','updates']) {
    await page.locator(destination==='general'?'#settings-nav-general':`[data-console-page="${destination}"]`).click();
    assert.equal(await page.locator('.console-nav [aria-current="page"]').count(),1,'Only the current management page is selected');

    await page.locator('#settings-button').click();await page.locator('.console-settings-nav').getByRole('button',{name:'显示偏好验收',exact:true}).click();
    assert.equal(await preference.inputValue(),'17','Returning to component preferences preserves their values');
    assert.equal(await page.locator('.console-settings-nav [aria-current="page"]').count(),1);
  }
  await page.locator('#return-workbench').click();await page.locator('#catalog-tab').click();checks.push('Bundled component settings: existing navigation, core save, global refresh preserves input DOM, returning from the workbench keeps drafts');
  const pluginState=(id,name,status='running')=>({directory:'fixture',manifest:{id,name,version:'1.0.0',apiVersion:'2.2',target,entry:'fixture'},status,instanceId:'fixture',pid:1,startedAt:Date.now(),error:status==='failed'?'进程异常退出':null,cleanupComplete:true,enabled:true,pendingRestart:false,pendingVersion:null,updateError:null});
  statusSnapshot={connectedServers:1,connectingServers:0,plugins:[pluginState('test.status','系统状态'),pluginState('test.terminal','终端'),pluginState('test.docker','Docker')],storageErrors:[]};
  statusNetwork={servers:[{serverId:'status-live',name:'生产服务器',received:'10485760',sent:'307200',receivedPerSecond:2048,sentPerSecond:0,quality:'socket'},{serverId:'status-old',name:'历史断线服务器',received:'1024',sent:'2048',receivedPerSecond:0,sentPerSecond:0,quality:'socket'}],plugins:[{serverId:'status-live',pluginId:'test.status',received:'9437184',sent:'204800',receivedPerSecond:1024,sentPerSecond:0,quality:'payload'},{serverId:'status-old',pluginId:'test.docker',received:'100',sent:'100',receivedPerSecond:0,sentPerSecond:0,quality:'payload'}],connections:[{serverId:'status-live',state:'connected',endpoint:'root@192.168.1.186:22',error:null},{serverId:'status-old',state:'disconnected',endpoint:'root@127.0.0.1:22',error:null}],note:'连接传输包含 SSH/SOCKS 封装。'};
  const notifyConnections=()=>page.evaluate(()=>emitTestEvent('connections-changed'));
  await notifyConnections();
  await refreshApplication();
  await page.locator('#shell-status [data-action="status"]').click();
  await page.locator('[data-dom-key="status-server:status-live"]').waitFor();
  await page.getByText('一切运行正常',{exact:true}).waitFor();
  assert.equal(await page.locator('.status-server').count(),2);
  assert.match(await page.locator('[data-dom-key="status-server:status-old"] .status-connection').textContent(),/已断开/);
  const detail=page.locator('details[data-network-server="status-live"]');
  await detail.locator('summary').click();await detail.locator('summary').focus();
  await refreshApplication();
  const beforeSample={...reads};
  statusNetwork.servers[0].receivedPerSecond=3072;
  await page.waitForFunction(()=>document.querySelector('.status-transfer strong')?.textContent==='3.0 KiB/s');
  assert(reads.network_sample>beforeSample.network_sample,'Live status reads the lightweight counter projection');
  assert.equal(reads.network_snapshot,beforeSample.network_snapshot,'Sampling reuses connection details and names');
  assert.equal(reads.snapshot,beforeSample.snapshot,'Sampling does not refresh application state');
  assert.equal(await page.locator('[data-dom-key="status-server:status-live"] h3').textContent(),'生产服务器');
  assert(await detail.evaluate(el=>el.open),'Refresh keeps traffic details expanded');
  assert(await detail.locator('summary').evaluate(el=>el===document.activeElement),'Refresh keeps summary keyboard focus');
  for(const width of [390,1180]){
    statusSnapshot.preferences={...(await call('snapshot')).preferences,theme:'light'};
    await page.setViewportSize({width,height:800});await refreshApplication();
    await page.waitForFunction(()=>document.documentElement.dataset.theme==='light');
    await page.screenshot({path:`artifacts/production-ui/status-healthy-${width}.png`,fullPage:true});
  }
  await page.locator('#pause-status').click();
  const pausedNetworkReads=networkReads();
  const frozen=await page.locator('.status-network').textContent();
  statusNetwork.servers[0].receivedPerSecond=4096;
  await refreshApplication();
  assert.equal(await page.locator('.status-network').textContent(),frozen,'Pause freezes the status view while core reads continue');
  persistReadFailure=true;failReadCommand='snapshot';
  await invalidateApplication();
  await page.waitForFunction(()=>document.querySelector('#shell-status').textContent.includes('读取需关注'));
  assert.equal(await page.locator('.status-network').textContent(),frozen,'Pause keeps an independent snapshot when application reads fail');
  persistReadFailure=false;failReadCommand='';await refreshApplication();
  await page.locator('[data-console-page="plugins"]').click();await page.locator('[data-console-page="status"]').click();
  await page.waitForTimeout(1100);
  assert.equal(networkReads(),pausedNetworkReads,'Pausing stops live network sampling and navigation cannot restart it');
  assert.equal(await page.locator('.status-network').textContent(),frozen,'Status pause survives management page navigation');
  await page.locator('#pause-status').click();
  await page.waitForFunction(()=>document.querySelector('.status-transfer strong').textContent==='4.0 KiB/s');
  await page.locator('#status-errors').check();await page.getByText('没有匹配的异常服务器',{exact:true}).waitFor();
  await page.getByRole('button',{name:'查看全部服务器',exact:true}).click();
  assert(await page.locator('#status-errors').evaluate(el=>el===document.activeElement));
  statusSnapshot.plugins[2].status='failed';statusSnapshot.plugins[2].error='进程异常退出';
  await refreshApplication();await page.getByText('有事项需要关注',{exact:true}).waitFor();
  await page.locator('#status-errors').check();assert.equal(await page.locator('.status-server').count(),1);
  assert.match(await page.locator('.status-server h3').textContent(),/历史断线服务器/);
  await page.locator('#status-errors').uncheck();
  for(const theme of ['light','dark','dopamine']) for(const width of [390,736,1180]){
    statusSnapshot.preferences={...(await call('snapshot')).preferences,theme};
    await page.setViewportSize({width,height:800});await refreshApplication();
    await page.waitForFunction(theme=>document.documentElement.dataset.theme===theme,theme);
    const fit=await page.locator('.status-overview').evaluate(el=>({width:el.clientWidth,scroll:el.scrollWidth}));assert(fit.scroll<=fit.width+1,`Status fits ${theme}/${width}`);
    const warningContrasts=await page.locator('.status-health.has-warning p,.status-issue p').evaluateAll(nodes=>{
      const canvas=document.createElement('canvas');canvas.width=canvas.height=1;const context=canvas.getContext('2d');
      const luminance=color=>{context.fillStyle=color;context.fillRect(0,0,1,1);const c=Array.from(context.getImageData(0,0,1,1).data).slice(0,3).map(v=>v/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4);return c[0]*.2126+c[1]*.7152+c[2]*.0722;};
      return nodes.map(node=>{const a=luminance(getComputedStyle(node).color),b=luminance(getComputedStyle(node.closest('.status-health,.status-issue')).backgroundColor);return(Math.max(a,b)+.05)/(Math.min(a,b)+.05);});
    });
    assert(warningContrasts.length&&warningContrasts.every(r=>r>=4.5),`${theme}/${width} warning paragraph contrast: ${warningContrasts}`);
    await page.screenshot({path:`artifacts/production-ui/status-${theme}-${width}.png`,fullPage:true});
  }
  await page.setViewportSize({width:1180,height:760});
  await page.locator('.status-side [data-action="status-about"]').click();await page.getByText('应用与数据',{exact:true}).first().waitFor();
  persistReadFailure=true;failReadCommand='network_snapshot';
  await page.locator('[data-console-page="status"]').click();
  await page.getByText('网络计量读取失败',{exact:false}).first().waitFor();
  await page.waitForTimeout(1100);
  assert.equal(await page.locator('.status-transfer strong').first().textContent(),'待更新','A counter-only reply cannot recover stale connection details');
  persistReadFailure=false;failReadCommand='';
  statusNetwork={servers:[],plugins:[],connections:[],note:''};statusSnapshot={...statusSnapshot,connectedServers:0,plugins:[],storageErrors:[]};
  await notifyConnections();
  await refreshApplication();await page.getByText('尚无服务器传输记录',{exact:true}).waitFor();await page.getByText('尚未安装插件。',{exact:true}).waitFor();
  assert.deepEqual(await page.locator('.status-work-grid').evaluate(el=>Array.from(el.children,c=>c.className)),['status-network','status-side'],'Removing issues preserves the overview columns');
  assert.equal(await page.getByRole('button',{name:'查看插件',exact:true}).count(),0,'Recovered plugin failures remove their actions');
  await page.screenshot({path:'artifacts/production-ui/status-empty.png',fullPage:true});
  statusSnapshot=undefined;statusNetwork=undefined;await notifyConnections();await refreshApplication();
  await page.locator('#settings-button').click();await page.locator('#settings-nav-general').click();
  await page.locator('#close-behavior').selectOption('exit');
  for(let i=0;(await call('snapshot')).preferences.closeBehavior!=='exit';i++){assert(i<50,'Desktop close preference did not persist');await page.waitForTimeout(50);}
  await page.locator('#close-behavior').selectOption('background');
  for(let i=0;(await call('snapshot')).preferences.closeBehavior!=='background';i++){assert(i<50);await page.waitForTimeout(50);}
  failReadCommand='set_close_behavior';await page.locator('#close-behavior').selectOption('exit');
  await page.getByText('受控读取失败：set_close_behavior',{exact:false}).waitFor();
  assert.equal((await call('snapshot')).preferences.closeBehavior,'background','Failed desktop preference write retains the effective value');
  await page.locator('[data-console-page="status"]').click();
  checks.push('Desktop close preference saves immediately and failed saves retain the effective preference');
  checks.push('Status overview: real bundled actions, current/disconnected records, expanded and focused details across refresh, pause across page navigation, error filtering, missing readings, empty states, three themes and narrow layouts');
  await page.getByRole('button',{name:'查看日志',exact:true}).click();
  await page.locator('.log-row').first().waitFor();const currentLogs=await page.locator('#log-results').textContent();assert(currentLogs.length>0);
  await page.locator('#log-query').fill('held-old-filter');await page.waitForFunction(()=>true);
  for(let i=0;!heldLogReply&&i<50;i++)await page.waitForTimeout(20);assert(heldLogReply);
  await page.locator('[data-action="pause-logs"]').click();
  await page.locator('#log-source').selectOption('core');await page.locator('#log-level').selectOption('error');
  await page.locator('.log-period summary').click();await page.locator('#log-since').fill('2020-01-01T00:00');await page.locator('#log-until').fill('2020-01-02T00:00');
  await page.getByRole('button',{name:'清除筛选',exact:true}).click();
  assert.deepEqual(await page.locator('#log-source,#log-level,#log-query,#log-since,#log-until').evaluateAll(nodes=>nodes.map(n=>n.value)),['','','','','']);
  releaseLogReply();await page.waitForTimeout(100);assert.equal(await page.locator('#log-results').textContent(),currentLogs,'Paused clear keeps records and rejects stale response');
  assert.equal(await page.getByRole('button',{name:'继续显示',exact:true}).count(),1);
  assert.equal(await page.locator('#clear-log-filters').evaluate(el=>el===document.activeElement),true);
  await page.locator('#settings-button').click();await page.locator('[data-console-page="logs"]').click();
  assert.equal(await page.getByRole('button',{name:'继续显示',exact:true}).count(),1,'Page navigation preserves log pause');
  assert.equal(await page.locator('#log-results').textContent(),currentLogs,'Returning to paused logs retains the displayed records');
  await page.getByRole('button',{name:'继续显示',exact:true}).click();await page.locator('.log-row').first().waitFor();
  assert.equal(await page.locator('.log-source').first().evaluate(el=>getComputedStyle(el).fontSize),'12px');
  const localDates = {zero:'1970-01-01T08:00',until:1709181240000};
  await page.locator('.log-period summary').click();await page.locator('#log-since').fill(localDates.zero);await page.locator('#log-since').blur();
  for(let i=0;!logFilters.some(filter=>filter.since===0)&&i<50;i++)await page.waitForTimeout(20);
  assert(logFilters.some(filter=>filter.since===0),'The local epoch filter is submitted as zero milliseconds');
  await page.locator('#log-until').fill('2024-02-29T12:34');await page.locator('#log-until').blur();
  for(let i=0;!logFilters.some(filter=>filter.since===0&&filter.until===localDates.until)&&i<50;i++)await page.waitForTimeout(20);
  assert(logFilters.some(filter=>filter.since===0&&filter.until===localDates.until),'Both log boundaries use local time');
  await refreshApplication();
  assert.equal(await page.locator('#log-since').inputValue(),localDates.zero,'Refreshing preserves the epoch input');
  assert.equal(await page.locator('#log-until').inputValue(),'2024-02-29T12:34');
  const cleared = logFilters.length;await page.getByRole('button',{name:'清除筛选',exact:true}).click();
  for(let i=0;logFilters.length===cleared&&i<50;i++)await page.waitForTimeout(20);
  assert(!('since' in logFilters.at(-1))&&!('until' in logFilters.at(-1)),'Clearing removes both timestamp boundaries');
  checks.push('Bundled local dates: epoch and leap-day filters, millisecond boundaries, refresh and clearing');
  await page.keyboard.press('Escape');
  const messageFixture=path.join(directory,'messages');fs.cpSync(fixture,messageFixture,{recursive:true});
  const messageManifest=JSON.parse(fs.readFileSync(path.join(messageFixture,'plugin.json'),'utf8'));messageManifest.id='test.messages';
  fs.writeFileSync(path.join(messageFixture,'plugin.json'),JSON.stringify(messageManifest));
  await call('fixture_load_plugin',{directory:messageFixture});
  await page.locator('#messages-button').click();
  const allMessages=page.locator('[data-action="all-messages"]'),unreadMessages=page.locator('[data-action="unread-messages"]');
  assert.equal(await allMessages.getAttribute('aria-pressed'),'true','Message filters expose their selected state');
  await unreadMessages.focus();await page.keyboard.press('Enter');
  assert.equal(await unreadMessages.getAttribute('aria-pressed'),'true');assert.equal(await allMessages.getAttribute('aria-pressed'),'false');
  assert.equal(await unreadMessages.evaluate(el=>el===document.activeElement),true);
  await allMessages.focus();await page.keyboard.press('Enter');
  await page.locator('.message-row').first().focus();await page.keyboard.press('Enter');
  await page.locator('.message-row.selected').waitFor();
  await page.locator('.message-row.selected').evaluate(async node=>{await Promise.allSettled(node.getAnimations({subtree:true}).map(animation=>animation.finished));});
  const messageContrasts=await page.locator('.message-row.selected').evaluate(row=>{
    const canvas=document.createElement('canvas');canvas.width=canvas.height=1;const paint=canvas.getContext('2d',{willReadFrequently:true});
    const luminance=color=>{paint.fillStyle=color;paint.fillRect(0,0,1,1);const c=[...paint.getImageData(0,0,1,1).data].slice(0,3).map(v=>v/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4);return c[0]*.2126+c[1]*.7152+c[2]*.0722;};
    const background=luminance(getComputedStyle(row).backgroundColor);
    return [...row.querySelectorAll('time,p,small')].map(node=>{const foreground=luminance(getComputedStyle(node).color);return (Math.max(foreground,background)+.05)/(Math.min(foreground,background)+.05);});
  });
  assert(messageContrasts.length&&messageContrasts.every(ratio=>ratio>=4.5),`Selected message small text contrast: ${messageContrasts}`);
  assert.equal(await page.locator('.message-row.selected').evaluate(el=>el===document.activeElement),true,'Reading a message retains row focus');
  const publishedMessage=(await call('read_messages')).find(message=>message.pluginId==='test.messages');await page.locator('[data-action="select-message"][data-id="'+publishedMessage.id+'"]').click();
  await page.locator('.message-detail [data-action="locate-plugin"]').click();
  assert.equal(await page.locator('.console-nav [aria-current="page"]').getAttribute('data-console-page'),'plugins','View plugin opens plugin management');
  assert.equal(await page.locator('#layer-content').getAttribute('data-page'),'plugins:test.messages','View plugin locates the exact source plugin');
  await page.locator('#messages-button').click();
  assert.equal(await page.locator('.message-row.selected').getAttribute('data-id'),publishedMessage.id,'Returning to messages preserves selection');
  await page.keyboard.press('Escape');
  checks.push('Messages: real fixture publication, accessible filter selection and keyboard focus, selected-row contrast and focus after marking read');
  for (let index = 0; index < 7; index++) {
    const saved = await call('change_catalog', { revision: (await call('server_catalog')).revision, change: { op: 'saveServer', draft: { name: '标题栏溢出验收-' + '长标题'.repeat(8) + index, host: `overflow-${index}.invalid`, port: 22, username: 'ops', authentication: { type: 'password', secret: { action: 'clear' } }, route: [] } } });
    await call('workspace_fixture_open', { serverId: saved.selectedId, connectionId: `titlebar-${index}`, endpoint: `ops@overflow-${index}.invalid:22` });
  }
  await page.reload();
  await page.waitForFunction(() => document.querySelectorAll('.server-tab').length === 8);
  assert(await page.locator('#server-tabs').evaluate(el => el.scrollWidth > el.clientWidth), 'Long server tabs overflow');
  await checkTitlebarPosition('overflow');
  await plus.click();assert.equal(await page.locator('#server-catalog').isVisible(),true);
  assert.equal(await plus.evaluate(el => el === document.activeElement), true);
  checks.push('Title-bar plus: adjacent and vertically aligned in empty, single and overflowing long-tab states, three themes, 1100/720 widths and macOS inset; overflow picker remains clickable');
  const disposableServer=page.locator('#server-tabs .server-tab').last();
  const disposableServerId=await disposableServer.getAttribute('data-id');
  await page.waitForFunction(id=>[...document.querySelectorAll(`.server-workbench[data-id="${id}"]`)].length>0&&[...document.querySelectorAll('.component-surface iframe')].every(frame=>!frame.closest('.component-surface').hasAttribute('aria-busy')),disposableServerId);
  await disposableServer.locator('.tab-name').click({button:'middle'});
  try {await page.locator(`.server-tab[data-id="${disposableServerId}"]`).waitFor({state:'detached',timeout:60000});}
  catch(error){console.error('Middle-click close state',JSON.stringify(await call('close_operations',{window:'main'})),await page.locator('.component-close-dialog').allTextContents());throw error;}
  assert(await page.locator('#server-catalog').isVisible(),'Bundled server middle-click keeps the current management page');
  checks.push('正式构建中键关闭后台服务器标签，保留当前管理页');
  await call("workspace_move", { window: "main", id: workspace.context.workspaceId, target: "workspace-titlebar", index: 0 });
  testWindow = "workspace-titlebar";
  await page.evaluate(() => sessionStorage.setItem("test-window", "workspace-titlebar"));
  await page.reload();
  await board.waitFor();
  assert.equal(await page.locator('.global-tools').isVisible(), false, 'Pop-out hides global status, messages and settings');
  assert.equal(await page.locator('#new-workspace').isVisible(), true, 'Pop-out keeps the existing server picker');
  assert.equal(await page.locator('.server-tab-select').isVisible(), true, 'Pop-out keeps server tabs');
  assert.equal(await page.locator('#shell-status').isVisible(), true, 'Pop-out keeps its core connection status');
  const popoutHost = (await call('component_ui', {window:testWindow, operation:'snapshot', args:{}})).workspaces[workspace.context.workspaceId].host;
  for (const side of ['left', 'right']) {
    const rail = board.locator(`.${side}-rail`);
    const hasTools = popoutHost.sidebars[side].top.entries.length + popoutHost.sidebars[side].bottom.entries.length > 0;
    assert.equal(await rail.isVisible(), hasTools, `Pop-out retains the ${side} rail only when it owns tools`);
    assert.equal(await rail.evaluate(node => node.getBoundingClientRect().width), hasTools ? 42 : 0, `The ${side} rail reserves only its required width`);
  }
  const contentWidths = await board.evaluate(node => ({
    board: node.getBoundingClientRect().width,
    content: ['.left-rail', '.left-panel', '.workbench-center', '.right-panel', '.right-rail'].reduce((sum, selector) => sum + node.querySelector(selector).getBoundingClientRect().width, 0),
  }));
  assert(Math.abs(contentWidths.board - contentWidths.content) < 1, 'Pop-out content and required rails use the full available width');
  await checkTitlebarPosition('popout');
  await checkTitlebar();
  checks.push("Pop-out hides global tools, retains owned tool entrances and reclaims unused rail columns; server tabs, picker, status and maximize/restore keep their existing behavior");
  }
  assert.deepEqual(errors, []);
  await page.evaluate(()=>sessionStorage.clear());
  await page.goto('about:blank');
  await new Promise(resolve=>{child.once('exit',resolve);child.stdin.end();});
  const automaticDirectory=path.join(directory,'automatic-data');
  catalogUnavailable=false; published=true; corrupt=false; holdCatalog=true; releaseCatalog=undefined; holdFiles=true;
  testWindow='main'; statusSnapshot=undefined; statusNetwork=undefined; failCatalog=false; failReadCommand='';
  const automaticStart=requests.length;
  child=launchCore(automaticDirectory,true);
  await call('set_language',{language:'zh-CN'});
  await page.goto(server.resolvedUrls.local[0]);
  await page.getByRole('heading',{name:'插件管理',exact:true}).waitFor();
  await page.getByRole('status').filter({hasText:'正在获取官方插件，随后自动安装'}).waitFor();
  assert(await page.locator('#choose-plugin').isDisabled());
  await page.locator('[data-console-page="connections"]').click();
  for(let i=0;!releaseCatalog&&i<200;i++)await page.waitForTimeout(10);
  assert(releaseCatalog); holdCatalog=false; releaseCatalog();
  for(let i=0;!releaseFiles&&i<300;i++)await page.waitForTimeout(10);
  assert(releaseFiles,'Second plugin reaches download after the first was registered');
  assert.equal((await call('snapshot')).plugins.length,1);
  await page.reload();
  await page.getByRole('heading',{name:'插件管理',exact:true}).waitFor();
  await page.getByRole('button',{name:'等待处理完成',exact:true}).waitFor();
  assert(await page.getByRole('button',{name:'等待处理完成',exact:true}).isDisabled());
  assert.equal(await page.locator('[data-official-plugin="sodeck.terminal"] .plugin-install-state').count(),1,'Reload retains successful first item and still opens official plugins');
  holdFiles=false; releaseFiles();
  await page.getByRole('button',{name:'重启并开始使用',exact:true}).waitFor();
  assert.match(await page.locator('.official-catalog-status').textContent(),new RegExp('已安装 2/'+catalogIds.length));
  const prepared=await call('snapshot');assert.equal(prepared.plugins.length,2);assert(prepared.plugins.every(p=>p.enabled&&!p.pid&&p.pendingRestart));
  const installRequests=requests.slice(automaticStart).filter(url=>url==='/fixture.tar.gz'||url==='/files.tar.gz');
  assert.deepEqual(installRequests.sort(),['/files.tar.gz','/fixture.tar.gz']);
  for(const theme of ['light','dark','dopamine'])for(const width of [1100,720]){
    await call('set_theme',{theme});await page.setViewportSize({width,height:720});
    await page.waitForFunction(theme=>document.documentElement.dataset.theme===theme,theme);
    assert(await page.locator('#layer-content').evaluate(el=>el.scrollWidth<=el.clientWidth+1));
    await page.screenshot({path:`artifacts/production-ui/automatic-plugins-${theme}-${width}.png`});
  }
  await page.goto('about:blank');
  await new Promise(resolve=>{child.once('exit',resolve);child.stdin.end();});
  child=launchCore(automaticDirectory,true,true);
  await page.goto(server.resolvedUrls.local[0]);
  await page.locator('.catalog-empty').waitFor();
  const reopened=await call('snapshot');assert(!reopened.startedWithoutPlugins);assert(reopened.plugins.every(p=>p.status==='running'));
  assert.equal((await call('update_snapshot')).officialPreparation,null,'A partial successful batch is not automatically resumed after restart');
  checks.push('Empty startup: automatic fixed catalog, sequential two-package install with independent failures, navigation/reload retention, no premature restart, three themes/two widths, and actual plugin startup after reopening without auto-refill');
  if(!updatesOnly){
    // Keep two local SSH handshakes open. No external host or real credentials.
    const sockets=new Set(),listeners=[];
    async function loopback(){
      const listener=net.createServer(socket=>{
        sockets.add(socket);
        socket.on('error',()=>{}).on('close',()=>sockets.delete(socket)).resume();
      });
      await new Promise(resolve=>listener.listen(0,'127.0.0.1',resolve));
      listeners.push(listener);
      return listener.address().port;
    }
    try {
      const original=await loopback(),replacement=await loopback();
      const {selectedId}=await call('change_catalog',{revision:(await call('server_catalog')).revision,
        change:{op:'saveServer',draft:{name:'本地切换验证',host:'127.0.0.1',port:original,username:'ops',
          authentication:{type:'password',secret:{action:'replace',value:'loopback-only',remember:false}},route:[]}}});
      const target=page.locator('.connection-node[data-id="'+selectedId+'"]');
      await target.waitFor();
      await page.locator('[data-console-page="status"]').click();
      await target.waitFor({state:'hidden'});
      await target.evaluate(row=>{
        window.catalogWrites=0;
        window.catalogProbe=new MutationObserver(records=>window.catalogWrites+=records.length);
        catalogProbe.observe(row.closest('.catalog-page'),{childList:true,subtree:true,attributes:true,characterData:true});
      });
      await call('connection',{command:{op:'start',serverId:selectedId}});
      await page.locator('.connection-progress').waitFor();
      assert.equal(await page.evaluate(()=>{catalogProbe.disconnect();return catalogWrites;}),0);
      assert.equal(await target.locator('.node-state').textContent(),'未连接');
      await page.locator('[data-console-page="connections"]').click();
      assert.equal(await target.locator('.node-state').textContent(),'连接中');
      checks.push('Bundled connection progress stays live while the hidden catalog defers updates until navigation');
      await target.click();
      await page.locator('.catalog-detail [data-server-action="edit"]').click();
      const form=page.locator('.endpoint-dialog form');
      await form.getByRole('button',{name:'保存服务器',exact:true}).waitFor();
      await form.locator('[data-field="port"]').fill(String(replacement));
      await form.getByRole('button',{name:'保存并重新连接',exact:true}).click();
      await form.waitFor({state:'hidden'});
      const progress=page.getByLabel('连接配置生效进度',{exact:true});
      await progress.getByRole('button',{name:'取消未完成重连',exact:true}).click();
      await progress.waitFor({state:'hidden'});
      assert.equal((await call('server_catalog')).servers.find(s=>s.id===selectedId).port,replacement);
      checks.push('Bundled main window previews a changed port and releases the editor before cancelling reconnection');
    } finally {
      for(const socket of sockets)socket.destroy();
      await Promise.all(listeners.map(listener=>new Promise(resolve=>listener.close(resolve))));
    }
  }
  assert.deepEqual(errors, []);
  console.log(JSON.stringify({ passed: checks.length, checks, pageErrors: errors }, null, 2));
} catch (error) {
  await finishTrace(true);
  await page.screenshot({ path: "artifacts/production-ui/failure.png" });
  if (await dialog().count()) console.error(await dialog().evaluate(el => [...el.querySelectorAll("form,fieldset,header,footer")].map(node => ({ tag: node.tagName, css: node.className, height: node.getBoundingClientRect().height, scroll: node.scrollHeight, client: node.clientHeight, min: getComputedStyle(node).minHeight, flex: getComputedStyle(node).flex }))));
  throw error;
} finally {
  await finishTrace(false);
  releaseLocalSnapshot?.();
  holdCatalog = false; releaseCatalog?.();
  holdFiles = false; releaseFiles?.();
  await browser.close(); await new Promise(resolve => server.httpServer.close(resolve));
  if (child.exitCode === null) { const exited = new Promise(resolve => child.once("exit", resolve)); child.stdin.end(); await exited; }
  await new Promise(resolve => downloads.close(resolve));
  fs.rmSync(directory, { recursive: true, force: true });
}
