import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import net from "node:net";
import { spawnSync } from "node:child_process";
import { validatePluginArchive } from "./prepare-native-packages.mjs";
import { pluginPeer } from "./plugin-peer.mjs";
import { sha256 } from "./core-artifacts.mjs";
import {compatiblePluginApi,currentPluginApi} from './plugin-api-version.mjs';

const [input, target, commit, plugin] = process.argv.slice(2);
assert(input && target && /^[a-f0-9]{40}$/.test(commit ?? ""), "Provide input, native target, source commit and plugin");
assert(["terminal", "files", "network-proxy", "system-status", "docker", "mcp"].includes(plugin));
assert.equal(target, `${process.arch === "arm64" ? "aarch64" : "x86_64"}-${{ win32: "pc-windows-msvc", linux: "unknown-linux-gnu", darwin: "apple-darwin" }[process.platform]}`);
const metadata = JSON.parse(fs.readFileSync(path.join(input, `plugin-${target}.json`), "utf8"));
assert.equal(metadata.id, `sodeck.${plugin}`); assert.equal(metadata.commit, commit);
assert.equal(path.basename(metadata.file), metadata.file);
assert.equal(metadata.size, fs.statSync(path.join(input, metadata.file)).size);
const directory = fs.mkdtempSync(path.join(os.tmpdir(), "sodeck-package-verify-"));
const report = { id: metadata.id, version: metadata.version, target, commit, sha256: metadata.sha256, runId: metadata.runId, toolCommit: process.env.GITHUB_SHA, passed: false };
let peer;
try {
  let mcpPort=19846;
  if(plugin==='mcp'){const socket=net.createServer();await new Promise(r=>socket.listen(0,'127.0.0.1',r));mcpPort=socket.address().port;await new Promise(r=>socket.close(r));}
  const mcpUrl=`http://127.0.0.1:${mcpPort}/mcp`;
  for (const file of [metadata.file, `plugin-${target}.json`]) fs.copyFileSync(path.join(input, file), path.join(directory, file));
  const checked = validatePluginArchive(directory, { ...metadata, binary: `sodeck-${plugin}` }, target);
  for (const file of ["LICENSE", "NOTICE"]) assert.deepEqual(fs.readFileSync(path.join(checked.root, file)), fs.readFileSync(file), `Plugin ${file}`);
  const manifest = JSON.parse(fs.readFileSync(path.join(checked.root, "plugin.json"), "utf8"));
  assert(compatiblePluginApi(currentPluginApi(),manifest.apiVersion)); assert.equal(manifest.ui.apiVersion, undefined);
  const localized=compatiblePluginApi(manifest.apiVersion,'2.3');
  if(localized){
    assert(fs.statSync(path.join(checked.root,'ui/locales.js')).size>0,'Independent translation resources');
    assert.equal(typeof manifest.localizations.en['plugin.name'],'string');
    assert.equal(typeof manifest.localizations['zh-CN']['plugin.name'],'string');
  }
  for(const [name,asset] of Object.entries(manifest.icons ?? {})) {
    assert(/^[a-zA-Z0-9-]{1,64}$/.test(name));
    const root=fs.realpathSync(checked.root), file=fs.realpathSync(path.join(root,asset));
    const relative=path.relative(root,file);assert(!relative.startsWith('..')&&!path.isAbsolute(relative));
    assert(asset.endsWith('.svg')&&fs.statSync(file).size<=32*1024);
    assert(fs.readFileSync(file,'utf8').includes('<svg'));
  }
  if(manifest.icons) report.pluginIcons=Object.keys(manifest.icons);
  for (const file of ["index.html", "shared.css", "text-menu.js", "sdk/index.js", "sdk/state.js", "sdk/clipboard.js"]) assert(fs.statSync(path.join(checked.root, "ui", file)).size > 0, file);
  for (const view of manifest.ui.views) assert(fs.statSync(path.join(checked.root, view.entry ?? manifest.ui.entry ?? "ui/index.html")).size > 0);
  if (["terminal", "files"].includes(plugin)) {
    const fonts = path.join(checked.root, "ui/fonts");
    const sources = JSON.parse(fs.readFileSync(path.join(fonts, "sources.json"), "utf8"));
    assert(sources.files.length > 0);
    for (const item of sources.files) {
      assert.equal(path.basename(item.file), item.file);
      assert.equal(fs.statSync(path.join(fonts, item.file)).size, item.bytes);
      assert.equal(sha256(path.join(fonts, item.file)), item.sha256);
    }
  }
  if (plugin === "terminal") for (const file of ["history-worker.js", "vendor/xterm.js", "vendor/xterm.js.LICENSE", "vendor/serialize.js", "vendor/serialize.js.LICENSE"]) assert(fs.statSync(path.join(checked.root, "ui", file)).size > 0);
  if (plugin === "network-proxy") for (const file of ["presentation.js", "view.js", "style.css", "dom-update.js", "licenses/morphdom.LICENSE"]) assert(fs.statSync(path.join(checked.root, "ui", file)).size > 0);
  if (plugin === "files") {
    const vendor = path.join(checked.root, "ui/file-editor");
    for (const file of ["editor.js", "index.js", "open.js", "editor.css", "monaco.LICENSE", "ThirdPartyNotices.txt", "dompurify.LICENSE", "marked.LICENSE.md"]) assert(fs.statSync(path.join(vendor, file)).size > 0);
    assert(fs.readdirSync(vendor, { recursive: true }).some(file => /worker.*\.js$/.test(file)), "Editor worker missing");
  }
  if (plugin === "docker") {
    for(const file of ['logs-range.js','licenses/date-fns.LICENSE.md'])assert(fs.statSync(path.join(checked.root,'ui',file)).size>0);
    for(const file of ["ports.js","sdk/state.js"])assert(fs.statSync(path.join(checked.root,"ui",file)).size>0);
    if(fs.readFileSync(path.join(checked.root,'ui','ports.js'),'utf8').includes('./port-presentation.js'))assert(fs.statSync(path.join(checked.root,'ui','port-presentation.js')).size>0);
    assert.equal(manifest.ui.views.length,2);
    const browser=manifest.ui.views.find(view=>view.id==='browser');assert.equal(browser.defaultSide,'right');assert.equal(browser.defaultPinned,true);assert.equal(browser.openOnWorkspace,'none');
    {assert.deepEqual(manifest.ui.views.map(v=>v.id),['browser','logs']);assert.equal(manifest.ui.views.find(v=>v.id==='logs').entry,'ui/logs.html');}
    for(const file of ['style.css','sdk/index.js','browser.js','connection.js','tree.js','tree-menu.js','dom-update.js',...['logs.html','logs.css','logs-page.js','logs-client.js','logs-controller.js','logs-export.js','logs-layout.js','logs-range.js','logs-renderer.js','logs-view.js','view-refresh.js','sdk/clipboard.js','text-menu.js','localization.js','locales.js','shared.css','resource-details.js','resource-details-data.js','resource-details.css','tree-layout.js']])assert(fs.statSync(path.join(checked.root,'ui',file)).size>0);
    assert(!fs.existsSync(path.join(checked.root,'ui','resource-inline.js')));

  }
  if (plugin === "system-status") {
    assert.equal(manifest.ui.views[0].backgroundOnWorkspace, true);
    for (const file of ["view.js", "render.js", "interface-picker.js", "charts.js", "style.css"]) assert(fs.statSync(path.join(checked.root, "ui", file)).size > 0);
  }
  const unexpected = [], calls = [], resources = new Set(), context = { workspaceId: "package", serverId: "server", connectionId: "connection", generation: 1 };
  const viewChanges = compatiblePluginApi(manifest.apiVersion, '2.5');
  peer = pluginPeer(path.join(checked.root, manifest.entry), async (method, params) => {
    calls.push(method);
    if (method === "settings.get") return { values: { dynamicIntervalSeconds: "5", refreshSeconds: "30", logTail: "200", directoryMode: "off", readingMode: "off", port:String(mcpPort) } };
    if (method === "session.target.describe") { assert.deepEqual(params.expectedContext,context);return {context,state:"disconnected",closing:false,capabilities:[],target:null,targetSource:"unknown"}; }
    if (["logging.write", "messages.publish", "ui.updateView"].includes(method)) return {};
    if (method === "terminal.open" || method === "files.open") { resources.add("fixture"); return { id: "fixture" }; }
    if (method === "terminal.close" || method === "files.close") { assert(resources.delete(params.id)); return {}; }
    if (plugin === "network-proxy" && method === "net.poll") return {items:[]};
    if (plugin === "network-proxy" && method === "state.put") return {revision:"1"};
    if (plugin === "network-proxy" && method === "state.get") return {record:{revision:"0",present:false}};
    if (plugin === "network-proxy" && method === "state.remove") return {};
    unexpected.push(method); throw new Error(`Unexpected package RPC: ${method}`);
  });
  const dataDirectory=path.toNamespacedPath(path.join(directory,'data 中文','segment'.repeat(13),'segment'.repeat(13),'segment'.repeat(13)));
  fs.mkdirSync(dataDirectory,{recursive:true});
  const initialized = await peer.initialize({dataDirectory,coreApiVersion:manifest.apiVersion});
  report.dataDirectory={unicode:true,extended:process.platform==='win32',length:dataDirectory.length};
  assert.equal(initialized.apiVersion, manifest.apiVersion);
  if (manifest.commands) {
    assert.deepEqual([...initialized.commandHandlers].sort(), [...manifest.commands.handlers].sort());
  }
  const viewType = { terminal: "terminal", files: "files", "network-proxy": "manager", "system-status": "overview", docker: "browser",mcp:"status" }[plugin];
  const view = { viewId: "package-view", viewType, context };
  await peer.request("ui.createView", view);
  const mounted = await peer.request("ui.getView", view);
  const verifyTitle = response => {
    const message=response.metadata?.titleMessage;
    if(message==null)return;
    assert(typeof message.key==='string'&&message.key.startsWith('titles.')&&message.key.length<=128,'Generated titles use the host title-message namespace');
    assert(message.args&&typeof message.args==='object'&&!Array.isArray(message.args),'Generated titles keep named arguments');
    assert(Buffer.byteLength(JSON.stringify(message))<=2048,'Generated title descriptions are bounded');
    for(const language of ['en','zh-CN'])assert.equal(typeof manifest.localizations?.[language]?.[message.key],'string',`The package owns ${language} generated title resources`);
  };
  verifyTitle(mounted);
  if (plugin === 'files' && Object.hasOwn(mounted.data,'directoryRevision')) {
    const count = calls.length;
    const read = (query, contextOverride=context) => peer.request('ui.getView',{...view,context:contextOverride,data:{read:query}});
    const snapshot = await read({action:'readTasks'});
    assert.deepEqual(Object.keys(snapshot),['data']);
    assert.deepEqual(snapshot.data.tasks,[]);
    assert.equal(snapshot.data.directoryRevision,mounted.data.directoryRevision);
    if (viewChanges) assert.equal(snapshot.data.changeRevision,snapshot.data.revision);
    assert.equal((await read({action:'readTasks',knownRevision:snapshot.data.revision})).data.unchanged,true);
    await assert.rejects(read({action:'cancelBatch'}));
    await assert.rejects(read({action:'readTasks'},{...context,generation:2}),{data:{code:'staleContext'}});
    assert.equal(calls.length,count);
    assert.deepEqual(await peer.request('ui.getView', view),mounted);
  }
  if(localized){
    const opens=calls.filter(method=>['terminal.open','files.open','session.process.start','net.listen'].includes(method)).length;
    for(const [language,revision]of [['en','2'],['zh-CN','3']]){
      await peer.request('locale.changed',{preference:language,language,revision});
      const current=await peer.request('ui.getView',view);
      verifyTitle(current);
      assert.deepEqual(current.data.context,mounted.data.context,'Language keeps the view context');
    }
    assert.equal(calls.filter(method=>['terminal.open','files.open','session.process.start','net.listen'].includes(method)).length,opens,'Language callbacks do not open business resources');
    report.localization={independentResources:true,orderedProcessCallbacks:true,viewContextPreserved:true};
  }
  if(plugin==='terminal'){
    assert.equal(mounted.data.startup.state,'waitingSize');
    assert.equal(resources.size,0,'Logical initialization must not start the PTY');
    const started=await peer.request('ui.event',{...view,data:{action:'startTerminal',cols:61,rows:27}});
    assert.equal(started.data.startup.state,'opened');
    assert.deepEqual(started.data.initialSize,{cols:61,rows:27});
    assert.equal(started.data.streamId,'fixture');
    const repeated=await peer.request('ui.event',{...view,data:{action:'startTerminal',cols:120,rows:40}});
    assert.deepEqual(repeated.data,started.data);
    assert.equal(calls.filter(method=>method==='terminal.open').length,1);
    report.terminalStartup={initialSize:started.data.initialSize,singleResource:true};
  }
  if(plugin==='mcp'){
    const token=fs.readFileSync(path.join(dataDirectory,'access-token'),'utf8');
    let response;for(let i=0;i<50;i++){try{response=await fetch(mcpUrl,{method:'POST',headers:{Authorization:'Bearer '+token,Accept:'application/json, text/event-stream','Content-Type':'application/json'},body:JSON.stringify({jsonrpc:'2.0',id:1,method:'initialize',params:{protocolVersion:'2025-11-25',capabilities:{},clientInfo:{name:'package-check',version:'1'}}})});break;}catch{await new Promise(r=>setTimeout(r,50));}}
    assert.equal(response?.status,200);const result=await response.json();assert(result.result.capabilities.tools);
    const listed=await fetch(mcpUrl,{method:'POST',headers:{Authorization:'Bearer '+token,Accept:'application/json, text/event-stream','Content-Type':'application/json'},body:JSON.stringify({jsonrpc:'2.0',id:2,method:'tools/list',params:{}})});assert.equal(listed.status,200);assert.equal((await listed.json()).result.tools.length,15);
    report.mcpHttp=true;
  }
  if (plugin === "system-status" && !Object.hasOwn(mounted.data, "dataRevision")) {
    // Legacy packages ship their own event-based UI. Do not accept a mixed pair.
    assert(!fs.existsSync(path.join(checked.root, "ui/projection.js")));
    await peer.request("ui.event", { ...view, data: { action: "pause" } });
    assert.equal((await peer.request("ui.event", { ...view, data: { action: "snapshot" } })).data.paused, true);
  } else if (plugin === "system-status") {
    assert(fs.statSync(path.join(checked.root, "ui/projection.js")).size > 0);
    const read = async (query, owner = view) => {
      const response = await peer.request("ui.getView", { ...owner, data: { read: query } });
      assert(!Object.hasOwn(response, "metadata"), "A read cannot update host metadata");
      assert(Buffer.byteLength(JSON.stringify(response.data)) <= 24 * 1024);
      return response.data;
    };
    await peer.request("ui.event", { ...view, data: { action: "pause" } });
    const paused = await read({ action: "snapshot" });
    assert.equal(paused.paused, true);
    if (viewChanges) {
      assert.match(paused.dataRevision,/^(0|[1-9][0-9]*)$/);
      assert.equal(paused.changeRevision,paused.revision);
    } else assert(Number.isSafeInteger(paused.dataRevision));
    const expectedRevision = paused.revision;
    for (const query of [{action:"list",kind:"interfaces"}, {action:"history",seriesKey:"cpu"}]) {
      const page = await read({...query, expectedRevision});
      assert.equal(page.revision, expectedRevision);
      assert.deepEqual(page.items ?? page.points, []);
      await assert.rejects(read({...query, expectedRevision:viewChanges?"0":0}), {data:{code:"revisionExpired"}});
    }
    await assert.rejects(read({action:"resume"}), {data:{code:"invalidParams"}});
    const stale = {...view, context:{...context, connectionId:"expired"}};
    await assert.rejects(read({action:"snapshot"}, stale), {data:{code:"staleContext"}});
    await assert.rejects(peer.request("ui.event", {...stale, data:{action:"resume"}}), {data:{code:"staleContext"}});
    await assert.rejects(peer.request("ui.getView", stale), {data:{code:"staleContext"}});
    await assert.rejects(peer.request("ui.createView", stale), {data:{code:"staleContext"}});
    await peer.request("ui.disposeView", stale);
    await peer.request("ui.endConnection", stale);
    await assert.rejects(peer.request("ui.event", { ...view, data: { action: "snapshot" } }));
    assert.equal((await read({ action:"snapshot", knownRevision:expectedRevision })).unchanged, true);
  }
  await peer.request("ui.disposeView", view);
  if (plugin === "system-status" && Object.hasOwn(mounted.data, "dataRevision")) {
    await assert.rejects(peer.request("ui.getView", {...view, data:{read:{action:"snapshot"}}}), {data:{code:"staleContext"}});
  }
  assert.deepEqual(unexpected, []);
  assert.equal(resources.size, 0, "View resources must be released");
  await peer.close(); peer = null;
  if(plugin==='mcp')await assert.rejects(fetch(mcpUrl));
  if(plugin==='mcp'){
    const queries=spawnSync(process.execPath,['scripts/test-mcp-process.mjs'],{env:{...process.env,SODECK_TEST_MCP_PLUGIN:checked.root},stdio:'inherit',windowsHide:true,timeout:120000});
    assert.equal(queries.status,0,String(queries.error??'Native task/query process verification failed'));
    report.mcpQueries=true;
    {
      const openings=spawnSync(process.execPath,['scripts/test-mcp-connections.mjs'],{env:{...process.env,SODECK_TEST_MCP_PLUGIN:checked.root},stdio:'inherit',windowsHide:true,timeout:120000});
      assert.equal(openings.status,0,String(openings.error??'Native opening process verification failed'));
      report.mcpConnections=true;
    }
  }
  if(plugin==='network-proxy'&&manifest.commands?.handlers.includes('network.tcpForward.ensure.v1')){const {verifyNetworkCommands}=await import('./test-network-commands.mjs');await verifyNetworkCommands(path.join(checked.root,manifest.entry),{requireGrouped:manifest.commands.handlers.includes('network.tcpForward.ensure.v2')});report.tunnelCommands=true;report.groupedTunnelCommands=manifest.commands.handlers.includes('network.tcpForward.ensure.v2');}
  if (plugin === 'system-status' && viewChanges) {
    const {verifyViewChanges}=await import('./view-changes-process.mjs');
    await verifyViewChanges(path.join(checked.root,manifest.entry));
  }
  assert.equal(sha256(path.join(input, metadata.file)), metadata.sha256);
  Object.assign(report, { passed: true, calls });
  console.log(`${plugin}: actual ${target} archive initialized, mounted, disposed and exited`);
} catch (error) { report.error = String(error.stack ?? error); throw error; }
finally {
  if (peer) await peer.kill();
  fs.mkdirSync("artifacts/verification", { recursive: true });
  fs.writeFileSync(`artifacts/verification/${plugin}-${target}.json`, JSON.stringify(report, null, 2) + "\n");
  assert.equal(path.dirname(directory), os.tmpdir()); fs.rmSync(directory, { recursive: true, force: true });
}
