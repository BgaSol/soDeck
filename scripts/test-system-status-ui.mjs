import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import {packageMenuAssets} from './plugin-menu-assets.mjs';
import {packageStyles} from '../packages/ui/package.mjs';
import {packageSdkAssets} from './plugin-sdk-assets.mjs';
import {packageLocalizationAssets} from './plugin-localization-assets.mjs';
import { createServer } from 'node:http';
import { chromium } from 'playwright';
import { path as chartPath, timeline } from '../plugins/system-status/ui/charts.js';
import { readTestThemeTokens } from './test-theme-tokens.mjs';

const root = path.resolve(process.env.SODECK_TEST_SYSTEM_STATUS_PLUGIN || 'plugins/system-status');
const assets=fs.mkdtempSync(path.join(os.tmpdir(),'sodeck-status-ui-'));
await packageMenuAssets(assets);packageStyles(assets);packageSdkAssets(assets);
packageLocalizationAssets('plugins/system-status',assets);
const observed = Date.now();
const revision = value => (9007199254740992n + BigInt(value)).toString();
const normalInterfaces = [
  { id: 'eth0', name: 'eth0', addresses: ['192.168.10.12/24', 'fe80::d019:2cff:fec8:137/64'] },
  { id: 'eth1', name: 'enp0s31f6', addresses: ['10.0.0.8/16', '10.0.1.8/16', '2001:db8:1234:5678:abcd:ef01:2345:6789/64'] },
  { id: 'docker0', name: 'docker0', addresses: [] },
  { id: 'counter', name: 'Windows 网络计数器实例', counterInstance: true }
];
const base = {
  context: { workspaceId: 'status-workspace', serverId: 'server-1', connectionId: 'connection-1', generation: 1 },
  revision: 1, connected: true, paused: false, family: 'Linux', intervalSeconds: 5, collecting: false, navigation: {},
  data: { identity: { hostname: 'prod-web-01', system: 'Ubuntu 24.04 LTS', cpuModel: 'Intel Xeon Platinum', cores: 8, architecture: 'x86_64' }, cpu: { value: 23.4 }, memory: { value: 62.1, total: '17179869184', available: '6519760810' }, uptime: { seconds: 1578240 }, load: ['0.42', '0.38', '0.31'] },
  network: { device: normalInterfaces[0], rates: { first: 131481.6, second: 43827.2 } },
  disk: { device: { id: '8:0', name: 'nvme0n1' }, rates: { first: 1258291, second: 393216 } },
  groups: ['identity', 'dynamic', 'topology', 'capacity', 'uptime'].map(name => ({ name, observedAt: observed - (name === 'capacity' ? 32000 : 0), staleAfterMs: name === 'dynamic' ? 10000 : 120000 }))
};
const normalFiles = [
  { id: 'root', path: '/', total: '85899345920', used: '36721970380', available: '49177375540', percent: 42.8, observedAt: observed - 32000 },
  { id: 'data', path: '/data', total: '536870912000', used: '307090161664', available: '229780750336', percent: 57.2, observedAt: observed - 32000 }
];
const projected = f => ({ mountKey: f.id, displayGroup: 'primary', capacityState: 'known', spaceWarning: f.percent >= 85, filesystemType: null, readOnly: null, ...f });
const screenshotFiles = [
  ...normalFiles,
  ...['core20/2318', 'core20/2434', 'core22/100', 'core22/101', 'lxd/1', 'snapd/1', 'snapd/2'].map((name, i) => ({ id: 'snap-' + i, path: '/snap/' + name, total: '104857600', used: '104857600', available: '0', percent: 100, displayGroup: 'system', capacityState: 'fixedImage', spaceWarning: false, filesystemType: 'squashfs', readOnly: true, observedAt: observed })),
  ...['/run', '/dev/shm'].map((path, i) => ({ id: 'runtime-' + i, path, total: '104857600', used: '1048576', available: '103809024', percent: 1, displayGroup: 'system', filesystemType: 'tmpfs', readOnly: false, observedAt: observed })),
  { id: 'credentials', path: '/run/credentials/systemd-sysusers.service', total: '0', used: '0', available: '0', displayGroup: 'system', capacityState: 'notApplicable', filesystemType: 'ramfs', readOnly: true, observedAt: observed },
  ...['/boot', '/boot/efi'].map((path, i) => ({ id: 'boot-' + i, path, total: '104857600', used: '1048576', available: '103809024', percent: 1, displayGroup: 'auxiliary', filesystemType: i ? 'vfat' : 'ext4', readOnly: false, observedAt: observed }))
];
let snapshot = structuredClone(base), files = structuredClone(normalFiles), interfaces = structuredClone(normalInterfaces), requests = 0, actions = [], seriesKeys = [], historyStep = 5000, historyAt = observed, staggered = false, allGaps = false, failRefresh = false, failSnapshots = false;
let heldRefresh, failHistory = false, failSelection = false;
const queries = [], bridgeViolations = [];
let activeReads = 0, peakReads = 0;
const windowEnd = 300000;
assert.equal(chartPath([{ at: windowEnd, value: 20 }], 100, 15000, windowEnd + 120000), 'M144.0 37.2');
assert.equal(chartPath([{ at: 1000, value: 20 }], 100, 15000, windowEnd + 120000), '');
assert.equal((chartPath([{ at: 280000, value: 20 }, { at: 285000, value: null }, { at: 290000, value: 30 }, { at: 300000, value: 40 }], 100, 15000, windowEnd).match(/M/g) || []).length, 2);
assert.deepEqual(timeline([{ points: [{ at: 290000, value: 20 }, { at: 300000, value: null }] }, { points: [{ at: 295000, value: 60 }, { at: 300000, value: 61 }, { at: -1, value: 60 }, { at: 300001, value: 60 }, { at: NaN, value: 60 }] }], windowEnd), [{ at: 290000 }, { at: 295000 }, { at: 300000 }]);

const server = createServer((req, res) => {
  if (req.url.split('?')[0] === '/') {
    res.setHeader('Content-Type', 'text/html');
    res.end('<!doctype html><html><body style="margin:0"><iframe title="状态测试" style="border:0;width:100vw;height:100vh" src="/ui/index.html"></iframe></body></html>');
    return;
  }
  const url=req.url.split('?')[0];
  const base=(url.startsWith('/ui/sdk/')||['/ui/text-menu.js','/ui/shared.css','/ui/locales.js'].includes(url))?assets:root;
  const file = path.join(base, req.url.split('?')[0]);
  if (!file.startsWith(base + path.sep) || !fs.existsSync(file)) { res.statusCode = 404; res.end(); return; }
  res.setHeader('Content-Type', { '.js': 'text/javascript', '.html': 'text/html', '.css': 'text/css' }[path.extname(file)] || 'application/octet-stream');
  res.end(fs.readFileSync(file));
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const browser = await chromium.launch({ headless: true });
const themes = await readTestThemeTokens(browser);
const page = await browser.newPage({ viewport: { width: 320, height: 760 }, reducedMotion: 'reduce' });
const errors = [];
page.on('pageerror', e => errors.push(e.stack || e.message));
await page.exposeFunction('statusRequest', async (method, params, ready) => {
  const read = ['snapshot', 'list', 'history'].includes(params.action);
  if (!ready || method !== (read ? 'read' : 'event')) bridgeViolations.push({method, action: params.action, ready});
  if (!read) return respond(params);
  queries.push(params);
  peakReads = Math.max(++activeReads, peakReads);
  try {
    // Keep concurrent requests outstanding long enough to catch issuing all four series at once.
    await new Promise(resolve => setTimeout(resolve, 5));
    if (params.action !== 'snapshot') {
      if (params.expectedRevision == null) bridgeViolations.push({missingRevision: params.action});
      else if (params.expectedRevision !== revision(snapshot.revision)) return {errorCode: 'revisionExpired'};
    }
    const data = respond(params);
    return params.action === 'history' ? {...data, revision: revision(snapshot.revision)} : data;
  } finally { activeReads--; }
});
function respond(params) {
  requests++; actions.push(params.action);
  if (params.action === 'pause') { snapshot.paused = true; snapshot.revision++; }
  if (params.action === 'resume') { snapshot.paused = false; snapshot.revision++; }
  if (params.action === 'refresh') { if (failRefresh) throw new Error('刷新失败：远端查询超时'); snapshot.revision++; }
  if (params.action === 'refresh' && heldRefresh) {
    heldRefresh.started.resolve();
    return heldRefresh.reply.promise;
  }
  if (params.action === 'navigation') {
    if (failSelection && params.state.interfaceId) throw new Error('切换网卡失败');
    Object.assign(snapshot.navigation, params.state);
    if (params.state.interfaceId) { snapshot.network.device = structuredClone(interfaces.find(item => item.id === params.state.interfaceId)); snapshot.revision++; }
    if (params.state.diskId) { snapshot.disk.device = { id: params.state.diskId, name: params.state.diskId }; snapshot.revision++; }
    return { accepted: true };
  }
  if (params.action === 'list') {
    let rows = params.kind === 'interfaces' ? (snapshot.groups.some(g=>['dynamic','topology'].includes(g.name)&&g.observedAt)?interfaces:[]) : params.kind === 'disks' ? [{ id: '8:0', name: 'nvme0n1' }, { id: '8:16', name: 'sda' }] : files.map(projected);
    if (params.kind === 'filesystems' && !snapshot.groups.find(g=>g.name==='capacity').observedAt) rows=[];
    if (params.kind === 'filesystems' && params.group) {
      if (params.group === 'overview') {
        const primary = rows.filter(f => f.displayGroup === 'primary');
        const required = primary.filter(f => f.path === '/' || f.spaceWarning);
        rows = [...required, ...primary.filter(f => !required.includes(f)).slice(0, Math.max(0, 3 - required.length))];
      } else rows = rows.filter(f => f.displayGroup === params.group);
    }
    const offset = params.offset || 0, items = rows.slice(offset, offset + 32);
    if (offset > rows.length) return {errorCode: 'cursorExpired'};
    return { revision: revision(snapshot.revision), listRevision: rows.map(f => f.mountKey).join('|'), items, total: rows.length, offset, nextOffset: offset + items.length < rows.length ? offset + items.length : null };
  }
  if (params.action === 'history') {
    seriesKeys.push(params.seriesKey);
    if (failHistory && params.seriesKey.endsWith(':second')) throw new Error('历史分片读取失败');
    const at = (snapshot.connected ? historyAt : snapshot.groups.find(g => g.name === 'dynamic').observedAt) - (staggered && params.seriesKey === 'memory' ? 1000 : 0);
    if (allGaps) return { points: [{ at: at - 5000, value: null }, { at, value: null }] };
    if (historyStep !== 5000) return { points: [{ at: at - historyStep * 3, value: 20 }, { at: at - historyStep * 2, value: null }, { at: at - historyStep, value: 30 }, { at, value: 23.4 }] };
    if (params.seriesKey === 'cpu' && snapshot.data.cpu.state === 'warmingUp') return { points: [] };
    if (params.seriesKey === 'memory' && snapshot.data.memory.state === 'unsupported') return { points: [] };
    const network = params.seriesKey.startsWith('net:'), send = params.seriesKey.endsWith(':second');
    const n = params.seriesKey === 'memory' ? 62.1 : network ? send ? 43827.2 : 131481.6 : 23.4;
    return { points: Array.from({ length: 61 }, (_, i) => ({
      at: at - (60 - i) * 5000,
      value: i === 24 ? null : i === 60 ? n : Math.max(0, n + Math.sin(i * .72) * (network ? n * .2 : params.seriesKey === 'memory' ? 1 : 5) + (i > 35 && i < 43 ? Math.sin((i - 35) / 8 * Math.PI) * (network ? n * 1.5 : params.seriesKey === 'memory' ? 1 : 40) : 0))
    })) };
  }
  if (failSnapshots) throw new Error('首次读取失败：连接服务暂不可用');
  const projectedFiles = files.map(projected);
  snapshot.filesystemSummary = Object.fromEntries(['primary', 'auxiliary', 'system'].map(name => [name, projectedFiles.filter(f => f.displayGroup === name).length]));
  snapshot.filesystemSummary.warnings = projectedFiles.filter(f => f.spaceWarning).length;
  historyAt = Date.now();
  const result=structuredClone(snapshot);
  result.dataRevision = revision(result.dataRevision ?? result.revision);
  result.changeRevision = result.revision = revision(snapshot.revision);
  if(!result.groups.find(g=>g.name==='identity').observedAt) {result.data.identity={};delete result.data.memoryTotal;}
  if(!result.groups.find(g=>g.name==='dynamic').observedAt) {result.data.cpu={state:'pending'};result.data.memory={state:'pending'};result.network={device:null,rates:null};result.disk={device:null,rates:null};}
  if(!result.groups.some(g=>['dynamic','uptime'].includes(g.name)&&g.observedAt)) delete result.data.uptime;
  return params.knownRevision === result.revision ? {revision:result.revision,changeRevision:result.changeRevision,unchanged:true}:result;
}
await page.addInitScript(context => {
  if (window !== top) return;
  const candidate = location.search === '?candidate';
  const settings = {pageId: 'sampling', definitionToken: 'status', revision: '1'};
  let ready = false;
  addEventListener('message', async e => {
    const m = e.data;
    if (m?.channel !== 'sodeck-ui-v2') return;
    if (m.type === 'ready') {
      window.mountStatus = (context, data) => {
        ready = false;
        e.source.postMessage({ channel: m.channel, type:'mount',locale:{preference:'zh-CN',language:'zh-CN',revision:'1'}, surfaceId: 'test', viewId:'status', context, data, tokens: {}, settings, visible: true, readOnly: candidate, capabilities:{viewRead:true,viewChanged:location.search !== '?legacy'} }, '*');
      };
      window.mountStatus(window.statusInitial?.context ?? context, window.statusInitial);
    }
    if (m.type === 'prepared') {
      window.prepared = m.flush;
      window.activate = () => {
        ready = true;
        e.source.postMessage({channel: m.channel, type: 'surfaceReady', surfaceId: 'test'}, '*');
        e.source.postMessage({channel: m.channel, type: 'settingsChanged', surfaceId: 'test', settings}, '*');
      };
      if (!candidate) window.activate();
    }
    if (m.type === 'flushed') window.flushed = m.id;
    if (m.type === 'request') {
      try {
        const data = m.method === 'settings' ? {accepted:true} : await window.statusRequest(m.method, m.params, ready);
        if ((window.holdCPU && m.params.seriesKey === 'cpu') || (window.holdRoot && m.params.action === 'snapshot')) {
          window.holdCPU = window.holdRoot = false;
          await new Promise((resolve, reject) => {
            window.release = error => {
              delete window.release;
              if (error) reject(new Error(error)); else resolve();
            };
          });
        }
        if (window.invalidCursor && m.params.kind === 'interfaces') {
          data.items = [];
          data.nextOffset = 0;
        }
        if (window.rejectSnapshot && m.params.action === 'snapshot') data.errorCode = window.rejectSnapshot;
        const result = data.errorCode ? {error: {code:-32000,message:data.errorCode,data:{code:data.errorCode}}} : {data};
        e.source.postMessage({channel: m.channel, type: 'response', surfaceId: 'test', id: m.id, ...result}, '*');
      }
      catch (error) { e.source.postMessage({ channel: m.channel, type: 'response', surfaceId: 'test', id: m.id, error: {code:-32000,message:error.message,data:{code:'fixtureError'}} }, '*'); }
    }
  });
}, base.context);
async function signal(type, detail = {}) {
  await page.evaluate(message => document.querySelector('iframe').contentWindow.postMessage({channel: 'sodeck-ui-v2', surfaceId: 'test', ...message}, '*'), {type, ...detail});
}
const notify = () => signal('viewChanged', {viewId:'status',context:snapshot.context,revision:revision(snapshot.revision)});
async function replaceContext(context) {
  await signal('contextChanged', {context});
  await signal('unmount');
  await page.evaluate(context => window.mountStatus(context), context);
}
async function applyTheme(theme) {
  await page.evaluate(tokens => document.querySelector('iframe').contentWindow.postMessage({ channel: 'sodeck-ui-v2', type: 'themeChanged', surfaceId: 'test', tokens }, '*'), themes[theme]);
}
const frame = page.frameLocator('iframe');
async function refresh() { await frame.getByRole('button', { name: '刷新', exact: true }).click(); await page.waitForFunction(() => !document.querySelector('iframe').contentDocument.querySelector('#refresh').disabled); }
async function openInterfaces() {
  await frame.locator('#interface').click();
  await page.waitForFunction(() => {
    const doc = document.querySelector('iframe').contentDocument, menu = doc.querySelector('#interface-options'), trigger = doc.querySelector('#interface');
    return menu.matches(':popover-open') && menu.getBoundingClientRect().width === trigger.getBoundingClientRect().width;
  });
}
async function selectInterface(id) { await openInterfaces(); await frame.locator('[data-interface-id="' + id + '"]').click(); }
try {
  await page.goto('http://127.0.0.1:' + server.address().port);
  await frame.locator('#cpu').filter({ hasText: '23.4%' }).waitFor();
  assert.equal(queries.filter(q => q.action === 'snapshot').length, 1, 'The settings replay must not interrupt the initial projection');
  assert.deepEqual(bridgeViolations, [], 'Status queries must use the read-only bridge');
  assert(peakReads <= 2, 'One Surface allows two reads');
  const good = revision(snapshot.revision);
  failHistory = true;
  snapshot.revision++; snapshot.data.identity.hostname = 'awaiting-history';
  await notify();
  await frame.locator('#notice').filter({hasText:'历史分片读取失败'}).waitFor();
  assert.equal(await frame.locator('#host-name').innerText(), base.data.identity.hostname, 'Do not expose a partial revision');
  const retryAt = queries.length;
  failHistory = false;
  await frame.locator('#host-name').filter({hasText:'awaiting-history'}).waitFor();
  assert.equal(queries.slice(retryAt).find(q => q.action === 'snapshot')?.knownRevision, good, 'A failed history page must not advance the applied revision');
  snapshot.data.identity.hostname = base.data.identity.hostname; snapshot.revision++;
  await refresh();
  assert.equal(await frame.locator('#device').evaluate(e => e.open), true, 'Device card opens on first mount');
  assert.equal(await frame.locator('#disks').evaluate(e => e.open), true, 'Disk card opens on first mount');
  const readingNode = await frame.locator('#memory .reading-value').elementHandle();
  await refresh();
  assert(await readingNode.evaluate(e => e.isConnected), 'A refresh preserves the original readout node');
  const footerBefore = await frame.locator('#footer').boundingBox();
  await frame.locator('#scroll').evaluate(e => e.scrollTop = e.scrollHeight);
  const footerAfter = await frame.locator('#footer').boundingBox();
  assert(Math.abs(footerAfter.y - footerBefore.y) < 1 && Math.abs(footerAfter.y + footerAfter.height - 760) < 1, 'Footer stays at the Surface bottom while content scrolls');
  assert(await frame.locator('#collection').evaluate(e => e.getBoundingClientRect().bottom <= document.querySelector('#footer').getBoundingClientRect().top), 'Last disclosure remains reachable above the footer');
  await frame.locator('#scroll').evaluate(e => e.scrollTop = 0);
  await page.setViewportSize({width: 400, height: 760});
  for (const selector of ['.metric-heading', '.rates > div']) {
    const rows = await frame.locator(selector).evaluateAll(rows => rows.map(row => {
      const label = row.querySelector('h2, .receive-label, .send-label, :scope > span');
      const value = row.querySelector('strong');
      if (!label || !value) return true;
      return label.getBoundingClientRect().top < value.getBoundingClientRect().bottom && value.getBoundingClientRect().top < label.getBoundingClientRect().bottom;
    }));
    assert(rows.every(Boolean), 'Labels and live readings share a line at normal panel width: ' + selector);
  }
  await page.setViewportSize({width: 320, height: 760});
  assert.equal(await frame.locator('.resource-section').count(), 1, 'CPU and memory share one resource region');
  assert.equal(await frame.locator('#cpu-chart, #memory-chart').count(), 0, 'The resource chart has one time axis');
  assert.equal(await frame.locator('#host-architecture').innerText(), 'x86_64');
  assert.equal(await frame.locator('#architecture').textContent(), 'x86_64');
  assert.match(await frame.locator('#memory-caption').innerText(), /已用 9.9 GiB \/ 16 GiB/);
  await page.waitForFunction(() => [...document.querySelector('iframe').contentDocument.querySelectorAll('#network-chart .series, #resource-chart .series')].filter(p=>p.getAttribute('d')).length === 4);
  const receivePath = await frame.locator('#network-chart .series.first').getAttribute('d');
  const sendPath = await frame.locator('#network-chart .series.second').getAttribute('d');
  assert.notEqual(receivePath, sendPath);
  assert.equal(await frame.locator('#resource-chart .series').count(), 2);
  assert.notEqual(await frame.locator('#resource-chart .series.first').getAttribute('d'), await frame.locator('#resource-chart .series.second').getAttribute('d'));
  assert.notEqual(await frame.locator('#resource-chart .series.first').evaluate(e => getComputedStyle(e).strokeDasharray), await frame.locator('#resource-chart .series.second').evaluate(e => getComputedStyle(e).strokeDasharray));
  assert(seriesKeys.includes('net:eth0:second'));
  assert.equal(await frame.locator('h1').innerText(), 'prod-web-01', 'Plugin header should identify the server without repeating the host title');
  assert.equal(await frame.locator('#network-note').count(), 0, 'Addresses belong in the picker');
  assert.match(await frame.locator('#interface').innerText(), /192\.168\.10\.12\/24.*fe80::d019:2cff:fec8:137\/64/s);
  await openInterfaces();
  for (const item of normalInterfaces) {
    const option = frame.locator('[data-interface-id="' + item.id + '"]');
    for (const ip of item.addresses || []) assert((await option.innerText()).includes(ip));
  }
  assert.match(await frame.locator('[data-interface-id="docker0"]').innerText(), /未提供 IP/);
  assert.match(await frame.locator('[data-interface-id="counter"]').innerText(), /性能计数器实例/);
  await page.keyboard.press('ArrowDown');
  assert.equal(await frame.locator('[data-interface-id="eth1"]').evaluate(e => e === document.activeElement), true);
  await page.keyboard.press('Enter');
  await frame.locator('#interface').filter({ hasText: '10.0.1.8/16' }).waitFor();
  assert.equal(await frame.locator('#interface').evaluate(e => e === document.activeElement), true);
  await page.reload();
  await frame.locator('#interface').filter({ hasText: '10.0.1.8/16' }).waitFor();
  interfaces[1].addresses[0] = '10.0.0.9/16'; snapshot.revision++; await refresh();
  await frame.locator('#interface').filter({ hasText: '10.0.0.9/16' }).waitFor();
  await openInterfaces();
  await page.keyboard.press('Escape');
  assert.equal(await frame.locator('#interface').getAttribute('aria-expanded'), 'false');
  assert.equal(await frame.locator('#interface').evaluate(e => e === document.activeElement), true);
  await selectInterface('eth0');
  await frame.locator('#interface').filter({ hasText: '192.168.10.12/24' }).waitFor();
  await frame.locator('#interface').focus(); await page.keyboard.press('ArrowDown');
  await page.waitForFunction(() => document.querySelector('iframe').contentDocument.activeElement?.dataset.interfaceId === 'eth0');
  await page.keyboard.press('ArrowDown');
  interfaces[1].addresses.push('172.16.0.9/16'); snapshot.revision++;
  await notify();
  await frame.locator('[data-interface-id="eth1"]').filter({ hasText: '172.16.0.9/16' }).waitFor();
  assert.equal(await frame.locator('[data-interface-id="eth1"]').evaluate(e => e === document.activeElement), true, 'Background topology updates must preserve keyboard focus');
  await page.keyboard.press('Tab');
  assert.equal(await frame.locator('#interface').getAttribute('aria-expanded'), 'false');
  interfaces.push(...Array.from({ length: 40 }, (_, i) => ({ id: 'bridge-' + i, name: 'br-' + i, addresses: ['172.23.' + i + '.1/16'] })));
  snapshot.revision++; await refresh();
  await openInterfaces();
  await page.keyboard.press('End');
  assert.equal(await frame.locator('[data-interface-id="bridge-39"]').evaluate(e => e === document.activeElement), true);
  await page.keyboard.press('Enter');
  await frame.locator('#interface').filter({ hasText: '172.23.39.1/16' }).waitFor();
  interfaces = structuredClone(normalInterfaces); snapshot.network.device = { id: 'bridge-39', name: '已移除的设备', removed: true }; snapshot.revision++; await refresh();
  await frame.locator('#interface').filter({ hasText: '设备已移除' }).waitFor();
  await openInterfaces();
  assert.equal(await frame.locator('[data-interface-id="bridge-39"]').isDisabled(), true);
  await frame.locator('[data-interface-id="eth0"]').click();
  await frame.locator('#interface').filter({ hasText: '192.168.10.12/24' }).waitFor();
  interfaces = []; snapshot.network.device = null; snapshot.revision++; await refresh();
  assert.equal(await frame.locator('#interface').isDisabled(), true);
  interfaces = structuredClone(normalInterfaces); snapshot.network.device = structuredClone(normalInterfaces[0]); snapshot.revision++; await refresh();
  await frame.locator('#device summary').click();
  await frame.locator('#device summary').focus();
  const idleAt = queries.length;
  await new Promise(resolve => setTimeout(resolve, 1100));
  assert.equal(queries.length, idleAt, 'Visible freshness updates must not read the plugin');
  assert(await frame.locator('#device summary').evaluate(e => e === document.activeElement));
  await frame.locator('#device summary').click();
  await frame.locator('#resource-chart').focus();
  await page.keyboard.press('Home');
  const firstReadout = await frame.locator('#resource-chart').evaluate(e => e.parentElement.querySelector('.chart-tooltip').textContent);
  assert.match(firstReadout, /CPU .*% \/ 内存 .*%/);
  await page.keyboard.press('ArrowRight');
  const secondReadout = await frame.locator('#resource-chart').evaluate(e => e.parentElement.querySelector('.chart-tooltip').textContent);
  assert.notEqual(firstReadout, secondReadout);
  await page.keyboard.press('End');
  assert.match(await frame.locator('#resource-chart').evaluate(e => e.parentElement.querySelector('.chart-tooltip').textContent), /CPU 23\.4% \/ 内存 62\.1%/);
  const cursorXs = await frame.locator('#resource-chart .sample-point').evaluateAll(nodes => nodes.map(e => Number(e.getAttribute('cx'))));
  assert.equal(cursorXs.length, 2);
  assert.equal(cursorXs[0], cursorXs[1], 'Both measurements use the same cursor time');
  assert(cursorXs[0] >= 0 && cursorXs[0] <= 240);
  await page.keyboard.press('Escape');
  assert.equal(await frame.locator('#resource-chart').evaluate(e => e.parentElement.querySelector('.chart-tooltip').hidden), true);
  await frame.getByRole('button', { name: '暂停', exact: true }).click();
  await frame.getByRole('button', { name: '恢复', exact: true }).waitFor();
  assert.match(await frame.locator('#notice').innerText(), /暂停前数据/);
  snapshot.groups.find(g => g.name === 'dynamic').observedAt = Date.now() - 25000;
  await refresh();
  assert.equal(snapshot.paused, true, 'Refresh must retain pause');
  const pausedAt = queries.length, age = await frame.locator('#update-age').textContent();
  await page.waitForFunction(age => document.querySelector('iframe').contentDocument.querySelector('#update-age').textContent !== age, age, {timeout: 3000});
  assert.equal(queries.length, pausedAt, 'Paused status ages locally without requesting a snapshot');
  snapshot.groups.find(g => g.name === 'dynamic').observedAt = Date.now();
  await frame.getByRole('button', { name: '恢复', exact: true }).click();
  await frame.getByRole('button', { name: '暂停', exact: true }).waitFor();

  fs.mkdirSync('artifacts/system-status-ui', { recursive: true });
  for (const theme of ['light', 'dark', 'dopamine']) {
    await applyTheme(theme);
    for (const width of [160, 200, 240, 280, 320, 400, 480]) {
      await page.setViewportSize({ width, height: 760 });
      await frame.locator('#scroll').evaluate(e => e.scrollTop = 0);
      assert(await frame.locator('body').evaluate(e => e.scrollWidth <= e.clientWidth), theme + ' horizontal overflow at ' + width);
      await page.screenshot({ path: 'artifacts/system-status-ui/' + theme + '-' + width + '.png' });
      assert.equal(await frame.locator('.resource-section .chart-axis').isVisible(), true, 'The shared percent axis stays visible at ' + width);
      if (width === 320) await frame.locator('.resource-section').screenshot({ path: 'artifacts/system-status-ui/resources-' + theme + '-320.png' });
      await openInterfaces();
      const menu = await frame.locator('#interface-options').boundingBox();
      assert(menu.x >= 0 && menu.x + menu.width <= width && menu.y >= 0 && menu.y + menu.height <= 760, 'Interface menu must stay inside the viewport: ' + JSON.stringify({ theme, width, menu }));
      assert(await frame.locator('#interface-options').evaluate(e => e.scrollWidth <= e.clientWidth), 'Long IP addresses must wrap');
      await page.screenshot({ path: 'artifacts/system-status-ui/interfaces-' + theme + '-' + width + '.png' });
      await page.keyboard.press('Escape');
    }
  }
  await page.setViewportSize({ width: 320, height: 760 });
  snapshot.groups.forEach(g => g.observedAt = Date.now());
  snapshot.data.identity.cpuModel = 'ARM Neoverse N1';
  snapshot.data.identity.architecture = 'ARM64'; snapshot.revision++; await refresh();
  assert.equal(await frame.locator('#host-architecture').innerText(), 'ARM64');
  assert.equal(await frame.locator('#architecture').textContent(), 'ARM64');
  for (const theme of ['light', 'dark', 'dopamine']) {
    await applyTheme(theme);
    for (const width of [160, 320]) {
      await page.setViewportSize({ width, height: 760 });
      await frame.locator('#scroll').evaluate(e => e.scrollTop = 0);
      assert(await frame.locator('body').evaluate(e => e.scrollWidth <= e.clientWidth), 'ARM64 overflow at ' + width);
      await page.screenshot({ path: 'artifacts/system-status-ui/arm64-' + theme + '-' + width + '.png' });
    }
  }
  await page.setViewportSize({ width: 320, height: 760 });
  await applyTheme('light');
  if (!await frame.locator('#device').evaluate(e => e.open)) await frame.locator('#device > summary').click();
  await page.setViewportSize({ width: 320, height: 1100 });
  await frame.locator('#scroll').evaluate(e => e.scrollTop = 0);
  assert.equal(await frame.locator('#architecture').innerText(), 'ARM64');
  await page.screenshot({ path: 'artifacts/system-status-ui/architecture-details-light.png' });
  await frame.locator('#device > summary').click();
  await page.setViewportSize({ width: 320, height: 760 });
  snapshot.groups.forEach(g => g.observedAt = Date.now());
  snapshot.data.identity.architecture = null; snapshot.revision++; await refresh();
  assert.equal(await frame.locator('#host-architecture').innerText(), '架构未识别');
  assert.equal(await frame.locator('#architecture').textContent(), '未识别');
  await page.screenshot({ path: 'artifacts/system-status-ui/architecture-unknown-light.png' });
  delete snapshot.data.identity.architecture; snapshot.revision++; await refresh();
  assert.equal(await frame.locator('#host-architecture').innerText(), '架构未识别');
  snapshot.data.identity.architecture = 'riscv64-'.repeat(8); snapshot.revision++; await refresh();
  assert(await frame.locator('body').evaluate(e => e.scrollWidth <= e.clientWidth), 'Long architecture overflow');
  snapshot.data.identity.architecture = 'x86_64';
  snapshot.data.identity.cpuModel = base.data.identity.cpuModel;
  snapshot.data.identity.hostname = '生产服务器 / 很长的中文名称设备';
  files = [{ id: 'large', path: '/很长的挂载目录 / volume with spaces', total: '9007199254740993', used: '4000000000000000', available: '5007199254740993', percent: 44.4, observedAt: Date.now() }];
  snapshot.revision++; await refresh();
  assert.match(await frame.locator('.filesystem-stats').innerText(), /3.6 PiB \/ 8 PiB/);
  assert(await frame.locator('body').evaluate(e => e.scrollWidth <= e.clientWidth));

  snapshot = structuredClone(base); snapshot.revision += 100; files = structuredClone(normalFiles); Object.assign(files[1], { percent: 91.8, used: '492847497216', available: '44023414784' });
  snapshot.groups.find(g => g.name === 'dynamic').observedAt = Date.now();
  await refresh(); assert.equal(await frame.locator('.filesystem.warning').count(), 1);
  await frame.locator('#scroll').evaluate(e => e.scrollTop = 0);
  await page.screenshot({ path: 'artifacts/system-status-ui/capacity-light.png' });
  failRefresh = true;
  await refresh(); await frame.locator('#notice').filter({ hasText: '远端查询超时' }).waitFor();
  const beforeAge = snapshot.groups.find(g => g.name === 'dynamic').observedAt;
  await selectInterface('eth1');
  await frame.locator('#notice').filter({ hasText: '远端查询超时' }).waitFor();
  if (!await frame.locator('#disks').evaluate(e => e.open)) await frame.locator('#disks summary').click();
  await frame.locator('#disk').selectOption('8:16');
  await frame.locator('#notice').filter({ hasText: '远端查询超时' }).waitFor();
  assert.equal(snapshot.groups.find(g => g.name === 'dynamic').observedAt, beforeAge);
  await page.setViewportSize({ width: 320, height: 980 });
  await frame.locator('#scroll').evaluate(e => e.scrollTop = 0);
  await page.screenshot({ path: 'artifacts/system-status-ui/refresh-failed-light.png' });
  await page.setViewportSize({ width: 320, height: 760 });
  await frame.locator('#disks summary').click();
  failRefresh = false; await refresh(); assert.equal(await frame.locator('#notice').isVisible(), false, await frame.locator('#notice').innerText());

  files = Array.from({ length: 34 }, (_, i) => ({ ...normalFiles[0], id: 'fs-' + i, path: '/mnt/' + i }));
  snapshot.revision++; await refresh();
  assert.equal(await frame.locator('#filesystems > .filesystem').count(), 3);
  await frame.locator('#all-filesystems').click();
  await frame.locator('#page-label').filter({ hasText: '1–32 / 34' }).waitFor();
  await frame.locator('#next').click();
  await frame.locator('#page-label').filter({ hasText: '33–34 / 34' }).waitFor();
  await frame.locator('#previous').click(); await frame.locator('#page-label').filter({ hasText: '1–32 / 34' }).waitFor();
  await frame.locator('#next').click();
  await frame.locator('#page-label').filter({ hasText: '33–34 / 34' }).waitFor();
  files = structuredClone(normalFiles); snapshot.revision++; await refresh();
  assert.equal(await frame.locator('#page-label').textContent(), '1–2 / 2', 'A removed cursor returns to the first page');
  await frame.locator('#all-filesystems').click();

  files = structuredClone(screenshotFiles); snapshot.revision++; await refresh();
  assert.equal(await frame.locator('#filesystems > .filesystem').count(), 2);
  assert.equal(await frame.locator('.filesystem.warning').count(), 0);
  assert.equal(await frame.locator('#other-mounts-label').innerText(), '其他挂载（12）');
  assert.equal(await frame.locator('#system-filesystems > .filesystem').count(), 0, 'Hidden mounts load on demand');
  await frame.locator('#other-mounts > summary').click();
  await frame.locator('#system-filesystems > .filesystem').nth(9).waitFor();
  assert.equal(await frame.locator('#auxiliary-filesystems > .filesystem').count(), 2);
  assert.equal(await frame.locator('#system-filesystems .meter:not([hidden])').count(), 2);
  const snap = frame.locator('[data-mount-key="snap-0"]');
  await snap.locator('summary').click(); await snap.locator('summary').focus();
  await snap.evaluate(e => { window.retainedFilesystem = e; });
  await refresh(); await snap.locator('summary').focus();
  snapshot.revision++;
  await notify();
  await page.waitForTimeout(1500);
  assert(await snap.evaluate(e => e === window.retainedFilesystem && e.open && document.activeElement === e.querySelector('summary')));
  assert.match(await snap.locator('dl').innerText(), /squashfs.*只读/s);
  const credential = frame.locator('[data-mount-key="credentials"]');
  assert.match(await credential.innerText(), /容量不适用/);
  assert.equal(await credential.locator('.meter').isVisible(), false);
  await page.reload();
  await frame.locator('#other-mounts[open]').waitFor();
  await frame.locator('#system-filesystems > .filesystem').nth(9).waitFor();
  await snap.locator('summary').click();
  await frame.locator('#scroll').evaluate(e => e.scrollTop = e.querySelector('.filesystem-section').offsetTop);
  await page.screenshot({ path: 'artifacts/system-status-ui/filesystem-expanded-light.png' });
  const boot = frame.locator('[data-mount-key="boot-0"]');
  await boot.locator('summary').click(); await boot.locator('summary').focus();
  await boot.evaluate(e => { window.retainedBoot = e; });
  Object.assign(files.find(f => f.id === 'boot-0'), { percent: 90, displayGroup: 'primary', spaceWarning: true });
  snapshot.revision++;
  await notify();
  await frame.locator('#filesystems .filesystem.warning').waitFor();
  assert(await boot.evaluate(e => e === window.retainedBoot && e.open && document.activeElement === e.querySelector('summary')), 'Risk promotion preserves the focused details node');
  assert.equal(await frame.locator('#filesystems .filesystem.warning').count(), 1);
  assert.equal(await frame.locator('#other-mounts-label').innerText(), '其他挂载（11）');
  assert.equal(await frame.locator('#auxiliary-filesystems [data-mount-key="boot-0"]').count(), 0);
  Object.assign(files.find(f => f.id === 'boot-0'), { percent: 1, displayGroup: 'auxiliary', spaceWarning: false });
  snapshot.revision++; await refresh();
  assert.equal(await frame.locator('#filesystems > .filesystem').count(), 2);
  assert.equal(await frame.locator('#other-mounts-label').innerText(), '其他挂载（12）');
  await frame.locator('#other-mounts > summary').click();
  for (const theme of Object.keys(themes)) for (const width of [160, 200, 240, 280, 320, 400, 480]) {
    await applyTheme(theme); await page.setViewportSize({ width, height: 760 });
    assert(await frame.locator('body').evaluate(e => e.scrollWidth <= e.clientWidth), 'Filesystem layout overflow: ' + theme + '/' + width);
  }
  await applyTheme('light'); await page.setViewportSize({ width: 320, height: 760 });
  await page.screenshot({ path: 'artifacts/system-status-ui/filesystem-overview-light.png' });
  files = structuredClone(normalFiles); snapshot.revision++; await refresh();

  snapshot.intervalSeconds = 30; historyStep = 30050; snapshot.revision++; await refresh();
  await frame.locator('#collection-summary').filter({ hasText: '30 秒 / 次' }).waitFor();
  await page.waitForFunction(() => { const d = document.querySelector('iframe').contentDocument.querySelector('#resource-chart .series.first')?.getAttribute('d') || ''; return (d.match(/M/g) || []).length >= 2 && d.includes('L'); });
  const before = requests;
  await page.evaluate(() => document.querySelector('iframe').contentWindow.postMessage({ channel: 'sodeck-ui-v2', type: 'visibilityChanged', surfaceId: 'test', visible: false }, '*'));
  await new Promise(resolve => setTimeout(resolve, 1200));
  assert(requests <= before + 1, 'Hidden UI kept polling');
  snapshot.connected = false; snapshot.groups.forEach(g => g.observedAt = Date.now() - 120000 - (g.name === 'capacity' ? 32000 : 0)); snapshot.revision++;
  files.forEach(f => f.observedAt = snapshot.groups.find(g => g.name === 'capacity').observedAt);
  await page.evaluate(() => document.querySelector('iframe').contentWindow.postMessage({ channel: 'sodeck-ui-v2', type: 'visibilityChanged', surfaceId: 'test', visible: true }, '*'));
  await frame.locator('#notice').filter({ hasText: '连接已断开' }).waitFor();
  assert.equal(await frame.locator('#refresh').isDisabled(), true);
  await frame.locator('#collection > summary').click();
  assert.match(await frame.locator('#group-details').innerText(), /容量 · 2 分/);
  await page.setViewportSize({ width: 320, height: 1100 });
  await frame.locator('#scroll').evaluate(e => e.scrollTop = 0);
  await page.screenshot({ path: 'artifacts/system-status-ui/disconnected-light.png' });
  await page.setViewportSize({ width: 320, height: 760 });
  await frame.locator('#collection > summary').click();

  historyStep = 5000; snapshot.groups.forEach(g => g.observedAt = Date.now() - 360000); snapshot.revision++;
  await notify();
  await frame.locator('#network-peak').filter({ hasText: '等待有效采样' }).waitFor();
  assert.equal(await frame.locator('#network-chart .series.first').getAttribute('d'), '');
  await frame.locator('#scroll').evaluate(e => e.scrollTop = 0);
  await page.screenshot({ path: 'artifacts/system-status-ui/expired-history-light.png' });
  snapshot.connected = true; snapshot.groups.forEach(g => g.observedAt = Date.now()); snapshot.revision++; allGaps = true;
  await notify();
  await frame.locator('#refresh:enabled').waitFor();
  await refresh();
  assert.equal(await frame.locator('#network-peak').innerText(), '等待有效采样');
  assert.equal(await frame.locator('#network-chart .series.first').getAttribute('d'), '');
  assert.equal(await frame.locator('#resource-chart .series.first').getAttribute('d'), '');
  assert.equal(await frame.locator('#resource-chart .series.second').getAttribute('d'), '');
  assert.equal(await frame.locator('.resource-section .chart-axis').isVisible(), false);
  allGaps = false;

  const newContext = { ...base.context, connectionId: 'connection-2', generation: 2 };
  failSnapshots = true;
  await replaceContext(newContext);
  await frame.locator('#notice').filter({ hasText: '首次读取失败' }).waitFor();
  assert.equal(await frame.locator('#cpu').innerText(), '采样中');
  assert.equal(await frame.locator('#host-name').innerText(), '服务器');
  assert.equal(await frame.locator('#host-architecture').innerText(), '架构待读取');
  assert.equal(await frame.locator('.filesystem').count(), 0);
  assert.equal(await frame.locator('#pause').isDisabled(), true);
  await frame.locator('#scroll').evaluate(e => e.scrollTop = 0);
  await page.screenshot({ path: 'artifacts/system-status-ui/context-failed-light.png' });
  failSnapshots = false;
  await new Promise(resolve => setTimeout(resolve, 1200));
  assert.equal(await frame.locator('#host-name').innerText(), '服务器', 'Old-context response restored the previous host');
  snapshot.context = newContext; snapshot.groups.forEach(g => g.observedAt = null); snapshot.revision++;
  await notify();
  await frame.locator('#connection').filter({ hasText: '已连接' }).waitFor();
  assert.equal(await frame.locator('#cpu').innerText(), '正在读取');
  assert.equal(await frame.locator('#memory').innerText(), '正在读取');
  assert.equal(await frame.locator('#receive').innerText(), '采样中');
  assert.equal(await frame.locator('#interface').isDisabled(), true);
  assert.doesNotMatch(await frame.locator('#interface').innerText(), /enp0s31f6|10\.0\.0\.8|192\.168\.10\.12/);
  assert.equal(await frame.locator('#host-name').innerText(), '服务器');
  assert.equal(await frame.locator('#uptime').textContent(), '正在读取');
  assert.equal(await frame.locator('#architecture').textContent(), '正在读取');
  assert.equal(await frame.locator('.filesystem').count(), 0);
  await page.screenshot({ path: 'artifacts/system-status-ui/context-warming-light.png' });
  snapshot.data.identity.hostname = 'new-connection-host'; snapshot.groups.find(g => g.name === 'identity').observedAt = Date.now(); snapshot.revision++;
  await notify();
  await frame.locator('#host-name').filter({ hasText: 'new-connection-host' }).waitFor();
  assert.equal(await frame.locator('#host-architecture').innerText(), 'x86_64');
  assert.equal(await frame.locator('#cpu').innerText(), '正在读取');
  snapshot.groups.forEach(g => g.observedAt = Date.now()); snapshot.revision++;
  await notify();
  await frame.locator('#cpu').filter({ hasText: '23.4%' }).waitFor();
  await frame.locator('.filesystem').first().waitFor();

  snapshot = structuredClone(base); snapshot.revision += 200; snapshot.data.memory = { value: null, state: 'unsupported' }; snapshot.network = { device: null, rates: null };
  await replaceContext(base.context);
  await frame.locator('#memory').filter({ hasText: '暂不可用' }).waitFor();
  await frame.locator('#receive').filter({ hasText: '暂不可用' }).waitFor();
  await page.waitForFunction(() => document.querySelector('iframe').contentDocument.querySelector('#resource-chart .series.first')?.getAttribute('d'));
  assert.equal(await frame.locator('#resource-chart .series.second').getAttribute('d'), '');
  assert.equal(await frame.locator('.resource-section .chart-axis').isVisible(), true);
  await frame.locator('#scroll').evaluate(e => e.scrollTop = 0);
  await page.screenshot({ path: 'artifacts/system-status-ui/partial-light.png' });
  snapshot.data.cpu = { value: null, state: 'warmingUp' }; snapshot.revision++; await refresh();
  await frame.locator('#cpu').filter({ hasText: '采样中' }).waitFor();
  assert.equal(await frame.locator('#resource-chart .series.first').getAttribute('d'), '');
  assert.equal(await frame.locator('#resource-chart .series.second').getAttribute('d'), '');
  assert.equal(await frame.locator('.resource-section .chart-axis').isVisible(), false);
  await frame.locator('#scroll').evaluate(e => e.scrollTop = 0);
  await page.screenshot({ path: 'artifacts/system-status-ui/warming-light.png' });
  snapshot.data.memory = structuredClone(base.data.memory); snapshot.revision++; await refresh();
  assert.equal(await frame.locator('#resource-chart .series.first').getAttribute('d'), '');
  assert(await frame.locator('#resource-chart .series.second').getAttribute('d'));
  assert.equal(await frame.locator('.resource-section .chart-axis').isVisible(), true, 'Memory alone still has an inspectable time axis');
  await frame.locator('#resource-chart').focus(); await page.keyboard.press('End');
  assert.match(await frame.locator('#resource-chart').evaluate(e => e.parentElement.querySelector('.chart-tooltip').textContent), /CPU 采样缺口 \/ 内存 62\.1%/);
  await page.screenshot({ path: 'artifacts/system-status-ui/resources-memory-only-light.png' });
  snapshot.data.cpu = structuredClone(base.data.cpu); snapshot.revision++; staggered = true; await refresh();
  await frame.locator('#resource-chart').focus(); await page.keyboard.press('End');
  assert.match(await frame.locator('#resource-chart').evaluate(e => e.parentElement.querySelector('.chart-tooltip').textContent), /CPU 23\.4% \/ 内存 采样缺口/);
  await page.keyboard.press('ArrowLeft');
  assert.match(await frame.locator('#resource-chart').evaluate(e => e.parentElement.querySelector('.chart-tooltip').textContent), /CPU 采样缺口 \/ 内存 62\.1%/);
  await frame.locator('#collection > summary').click(); await frame.locator('#history-details > summary').click();
  assert.match(await frame.locator('#history-values li').last().innerText(), /CPU 23\.4% \/ 内存 采样缺口/);
  await frame.locator('#collection > summary').click();
  staggered = false; snapshot.data.cpu.value = 100; snapshot.data.memory.value = 100; snapshot.data.memory.available = '0'; snapshot.revision++; await refresh();
  for (const font of ['', 'Verdana, sans-serif']) for (const width of [160, 200, 240, 280, 320, 400, 480]) {
    await frame.locator('body').evaluate((e, font) => e.style.fontFamily = font, font);
    await page.setViewportSize({ width, height: 760 });
    const readings = await frame.locator('.resource-reading').evaluateAll(rows => rows.map(row => { const value = row.querySelector('.metric-value'), style = getComputedStyle(value); return { column: row.clientWidth, content: value.scrollWidth, right: value.getBoundingClientRect().right - row.getBoundingClientRect().right, family: style.fontFamily, size: style.fontSize }; }));
    if (width === 160) await frame.locator('.resource-section').screenshot({ path: 'artifacts/system-status-ui/resources-100-' + (font ? 'fallback' : 'system') + '-160.png' });
    assert(readings.every(r => r.right <= 1 && r.content <= r.column + 1), '100% readouts fit at ' + width + ': ' + JSON.stringify(readings));
  }
  await frame.locator('body').evaluate(e => e.style.fontFamily = '');
  await page.setViewportSize({ width: 320, height: 760 });
  await page.emulateMedia({ forcedColors: 'active' });
  assert.notEqual(await frame.locator('#resource-chart .series.first').evaluate(e => getComputedStyle(e).strokeDasharray), await frame.locator('#resource-chart .series.second').evaluate(e => getComputedStyle(e).strokeDasharray), 'Both series remain distinct without color');
  await page.emulateMedia({ forcedColors: 'none' });
  snapshot = structuredClone(base); snapshot.revision += 350; snapshot.family = 'macOS';
  snapshot.data.memory = { ...base.data.memory, state: 'unavailable', observedAt: Date.now() - 25000, attemptedAt: Date.now(), reason: 'vm_stat 退出码 1', estimated: true };
  snapshot.data.sourceErrors = { dynamic: { memory: 'vm_stat 退出码 1' } };
  await refresh();
  await frame.locator('#freshness').filter({hasText:'部分指标读取失败'}).waitFor();
  assert.equal(await frame.locator('#memory').innerText(), '62.1%');
  assert.match(await frame.locator('#memory-note').innerText(), /保留读数/);
  assert(await frame.locator('#memory-note').evaluate(e => e.getBoundingClientRect().top >= document.querySelector('#memory').getBoundingClientRect().bottom), 'Retained reading note sits below the horizontal readout');
  assert(await frame.locator('#resource-chart .series.second.reading-old').count());
  assert.match(await frame.locator('#notice').innerText(), /部分指标读取失败/);
  await page.screenshot({path:'artifacts/system-status-ui/macos-memory-failed-light.png'});
  snapshot.data.memory = { ...base.data.memory, state: 'ok', observedAt: Date.now() }; snapshot.data.sourceErrors = {}; snapshot.revision++; await refresh();
  assert.equal(await frame.locator('#memory-note').isVisible(), false);
  snapshot = structuredClone(base); snapshot.groups.forEach(g => g.observedAt = Date.now()); snapshot.revision += 400; failSnapshots = true;
  await page.reload();
  await frame.locator('#notice').filter({ hasText: '首次读取失败' }).waitFor();
  failSnapshots = false;
  await frame.locator('#cpu').filter({ hasText: '23.4%' }).waitFor();
  assert.equal(await frame.locator('#notice').isVisible(), false);
  snapshot.navigation = {expandedGroups: [], scrollTop: 0};
  await page.reload(); await frame.locator('#cpu').filter({hasText: '23.4%'}).waitFor();
  assert.equal(await frame.locator('#device').evaluate(e => e.open), false, 'Saved empty expansion list is respected');
  assert.equal(await frame.locator('#disks').evaluate(e => e.open), false);
  snapshot.navigation = {expandedGroups: ['device', 'disks'], scrollTop: 180};
  const restoredAt = actions.length;
  await page.reload(); await frame.locator('.filesystem').first().waitFor();
  await page.waitForFunction(() => document.querySelector('iframe').contentDocument.querySelector('#scroll').scrollTop >= 179);
  await page.waitForTimeout(350);
  assert(!actions.slice(restoredAt).includes('navigation'), 'Restoring a saved position must not write it back to the workspace');
  await frame.locator('#scroll').evaluate(e => e.scrollTop = 50);
  await new Promise(resolve => setTimeout(resolve, 1100));
  assert.equal(Math.round(await frame.locator('#scroll').evaluate(e => e.scrollTop)), 50, 'Periodic updates do not restore scroll again');
  heldRefresh = {started:Promise.withResolvers(),reply:Promise.withResolvers()};
  await frame.locator('#refresh').click();
  await heldRefresh.started.promise;
  await page.waitForFunction(() => document.querySelector('iframe').contentDocument.querySelector('#refresh').disabled);
  const nextContext = {...base.context, connectionId: 'connection-after-control', generation: 9};
  snapshot.context = nextContext; snapshot.revision++;
  await replaceContext(nextContext);
  await frame.locator('#refresh:enabled').waitFor();
  heldRefresh.reply.reject(new Error('旧连接的迟到刷新错误')); heldRefresh = null;
  await new Promise(resolve => setTimeout(resolve, 150));
  assert.equal(await frame.locator('#notice').isVisible(), false, 'Late control failure cannot replace the new connection status');
  assert(actions.includes('refresh') && actions.includes('pause') && actions.includes('resume'));

  const stateOnly = queries.length;
  snapshot.dataRevision = snapshot.revision;
  snapshot.collecting = true; snapshot.revision++;
  snapshot.groups.find(g => g.name === 'dynamic').observedAt = Date.now();
  await notify();
  await frame.locator('#freshness').filter({hasText: '正在采集'}).waitFor();
  assert(queries.slice(stateOnly).every(q => q.action === 'snapshot'), 'Changing only the collection state reuses lists and histories');
  failSelection = true;
  await selectInterface('eth1');
  await frame.locator('#notice').filter({hasText:'切换网卡失败'}).waitFor();
  assert.match(await frame.locator('#interface').innerText(), /192\.168\.10\.12/);
  failSelection = false;
  await selectInterface('eth1');
  await frame.locator('#interface').filter({hasText: '10.0.1.8/16'}).waitFor();
  assert.doesNotMatch(await frame.locator('#notice').textContent(), /切换网卡失败/);
  assert.deepEqual(queries.slice(stateOnly).filter(q => q.action !== 'snapshot').map(q => q.seriesKey),
    ['net:eth1:first', 'net:eth1:second'], 'Device selection only refreshes its own series');
  delete snapshot.dataRevision;

  const burstAt = queries.length;
  await page.evaluate(() => { window.holdRoot = true; });
  await signal('resumed');
  await page.waitForFunction(() => !!window.release);
  for (let i = 0; i < 20; i++) {
    snapshot.revision++; snapshot.data.identity.hostname = 'burst-' + i;
    await notify();
  }
  await page.evaluate(() => window.release());
  await frame.locator('#host-name').filter({hasText:'burst-19'}).waitFor();
  await notify();
  await page.waitForTimeout(100);
  assert.equal(queries.slice(burstAt).filter(q=>q.action === 'snapshot').length, 2, 'Twenty changes during a read coalesce to one additional root');
  const resumeAt = queries.length;
  await page.evaluate(() => { window.holdRoot = true; });
  await signal('resumed');
  await page.waitForFunction(() => !!window.release);
  snapshot.revision++; snapshot.data.identity.hostname = 'after-lost-event';
  await signal('resumed');
  await signal('resumed');
  await page.evaluate(() => window.release());
  await frame.locator('#host-name').filter({hasText:'after-lost-event'}).waitFor();
  assert.equal(queries.slice(resumeAt).filter(q=>q.action === 'snapshot').length, 2, 'A reactivation during a read still verifies current data');
  const committed = revision(snapshot.revision);
  await page.evaluate(() => { window.holdCPU = true; });
  snapshot.revision++; snapshot.data.identity.hostname = 'interrupted';
  await notify();
  await page.waitForFunction(() => !!window.release);
  snapshot.revision++; snapshot.data.identity.hostname = 'after-expiry';
  const expiredAt = queries.length;
  await page.evaluate(() => window.release());
  await frame.locator('#host-name').filter({hasText: 'after-expiry'}).waitFor();
  assert.equal(queries.slice(expiredAt).find(q => q.action === 'snapshot').knownRevision, committed, 'An expired page cannot advance the applied revision');

  await page.evaluate(() => { window.invalidCursor = true; });
  snapshot.revision++; snapshot.data.identity.hostname = 'after-cursor';
  await notify();
  await frame.locator('#notice').filter({hasText: '分页数据不完整'}).waitFor();
  assert.equal(await frame.locator('#host-name').innerText(), 'after-expiry');
  await page.evaluate(() => { window.invalidCursor = false; });
  await frame.locator('#host-name').filter({hasText: 'after-cursor'}).waitFor();

  await page.evaluate(() => { window.holdCPU = true; });
  snapshot.revision++; snapshot.data.identity.hostname = 'after-rollback';
  await notify();
  await page.waitForFunction(() => !!window.release);
  await signal('flush', {freeze: true, id: 'move'});
  await page.waitForFunction(() => window.flushed === 'move');
  const frozenAt = queries.length;
  const frozenAge = await frame.locator('#update-age').textContent();
  snapshot.revision++;
  await notify();
  await signal('resumed');
  await page.evaluate(() => window.release('冻结后的迟到读取错误'));
  await page.waitForTimeout(1100);
  assert.equal(queries.length, frozenAt, 'Frozen surfaces must not poll or retry');
  assert.equal(await frame.locator('#update-age').textContent(), frozenAge, 'The local age clock stops on freeze');
  assert.doesNotMatch(await frame.locator('#notice').textContent(), /迟到读取错误/);
  assert.equal(await frame.locator('#host-name').innerText(), 'after-cursor');
  await signal('transferCancelled');
  await frame.locator('#host-name').filter({hasText: 'after-rollback'}).waitFor();
  assert.equal(queries.slice(frozenAt).filter(q => q.action === 'snapshot').length, 1);

  await signal('unmount');
  const stoppedAt = queries.length;
  await signal('surfaceReady');
  await signal('visibilityChanged', {visible: true});
  await page.waitForTimeout(1100);
  assert.equal(queries.length, stoppedAt);

  await page.addInitScript(initial => { window.statusInitial = initial; }, {
    ...snapshot,revision:revision(snapshot.revision),dataRevision:revision(snapshot.dataRevision ?? snapshot.revision)
  });
  const url = page.url();
  await page.goto(url + '?candidate');
  await page.waitForFunction(() => window.prepared);
  await frame.locator('#host-name').filter({hasText: 'after-rollback'}).waitFor();
  assert.equal(queries.length, stoppedAt, 'A candidate only displays the supplied mount data');
  await page.evaluate(() => window.activate());
  await frame.locator('.filesystem').first().waitFor();
  assert.equal(queries[stoppedAt].knownRevision, undefined, 'Mount data is not a completed projection');

  for (const code of ['staleContext', 'invalidParams']) {
    await page.evaluate(value => { window.rejectSnapshot = value; }, code);
    await signal('resumed');
    await frame.locator('#notice').filter({hasText: code}).waitFor();
    const invalidAt = queries.length;
    await page.waitForTimeout(1100);
    assert.equal(queries.length, invalidAt, code + ' must not retry automatically');
  }
  const controlsAt = actions.filter(action => action === 'refresh').length;
  await page.evaluate(() => { delete window.rejectSnapshot; });
  await frame.locator('#refresh').click();
  await frame.locator('.filesystem').first().waitFor();
  assert.equal(actions.filter(action => action === 'refresh').length, controlsAt, 'A read retry must not start a remote collection');

  await page.goto(url + '?legacy');
  await frame.locator('#notice').filter({hasText:'请升级 SoDeck'}).waitFor();
  assert.equal(await frame.locator('#refresh').isDisabled(), true);
  const legacyAt = queries.length;
  await page.waitForTimeout(1100);
  assert.equal(queries.length, legacyAt, 'No fallback to event on old hosts');
  assert.deepEqual(bridgeViolations, []);
  assert.equal(peakReads, 2);
  assert.deepEqual(errors, []);
  console.log('Status UI: read-only projection, two concurrent requests, revision/cursor recovery, handoff and retry, charts, keyboard, three themes/seven widths and filesystem/network regressions passed.');
} catch(error) {
  console.error({errors,actions,seriesKeys,body:await frame.locator('body').innerText(),paths:await frame.locator('.series').evaluateAll(rows=>rows.map(p=>p.outerHTML))});
  throw error;
} finally {
  await browser.close();
  await new Promise(resolve => server.close(resolve));
  fs.rmSync(assets,{recursive:true,force:true});
}
