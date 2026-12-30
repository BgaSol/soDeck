import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { changedFiles, selectChecks, checkResults, targets, selectionOutputs, selectionSummary } from './select-checks.mjs';
import { parseTestPrepareArgs } from './prepare-test-plugins.mjs';

test('Check isolates each main push, supersedes the same PR and scopes manual runs by ref and suite', () => {
  const workflow = fs.readFileSync('.github/workflows/check.yml', 'utf8');
  const concurrency = workflow.split('concurrency:')[1].split('jobs:')[0];
  // Pending runs can replace one another even with cancel-in-progress disabled.
  assert.match(concurrency, /group: check-\$\{\{ github.workflow \}\}-\$\{\{ github.event_name \}\}-/);
  assert(concurrency.includes("${{ github.event_name == 'push' && github.run_id || github.event.pull_request.number || github.ref }}-${{ inputs.suite || 'automatic' }}"));
  assert(concurrency.includes("cancel-in-progress: ${{ github.event_name != 'push' }}"));
});

test('WinGet distribution selects script checks and workflow lint without unrelated product builds', () => {
  for (const file of ['scripts/winget-release.mjs', 'scripts/winget-release.test.mjs', 'scripts/winget-tools.ps1', 'scripts/winget-local-installer.ps1', 'scripts/test-winget-package.mjs', '.github/workflows/winget.yml']) {
    const p = selectChecks([file]);
    assert(p.scripts && !p.web && !p.browser && !p.desktop);
    assert.deepEqual(p.native, []); assert.deepEqual(p.integration, []);
    assert.equal(p.workflow, file.endsWith('.yml'));
  }
  assert.equal(selectChecks(['scripts/winget-release.mjs', 'src-tauri/tauri.conf.json']).native.length, 5);
  const installer = selectChecks(['src-tauri/installer-hooks.nsh']);
  assert.equal(installer.native.length, 5); assert(installer.web && installer.browser && installer.scripts);
  assert.deepEqual(installer.plugins, []);
});

test('core package tooling selects scripts and workflow lint; product changes retain native coverage', () => {
  const files = ['.github/workflows/build.yml', ...['smoke','smoke.test','core-artifacts','core-release','release-metadata','collect-core','resolve-native-inputs','prepare-native-packages','verification-report','test-core-package','test-rpm-package','test-macos-login-package'].map(name => `scripts/${name}.mjs`)];
  for (const file of files) {
    const plan = selectChecks([file]);
    assert(plan.scripts); assert.equal(plan.workflow, file.startsWith('.github/'));
    assert.deepEqual(plan.native, []); assert.deepEqual(plan.integration, []); assert(!plan.browser);
  }
  const mixed = selectChecks([...files, 'src-tauri/tauri.conf.json']);
  assert.equal(mixed.native.length, 5); assert(mixed.browser && mixed.workflow && mixed.scripts);
});
test('network presentation stays with network business checks',()=>{
  const p=selectChecks(['scripts/network-presentation.test.mjs']);
  assert(p.scripts);assert(!p.core);assert.deepEqual(p.plugins,[]);
  assert(p.integration.length===2&&p.integration.every(row=>row.network));
});

test('weather service selects five native core targets and UI without unrelated plugin releases',()=>{
  for(const file of ['src-tauri/src/weather.rs','src-tauri/src/weather/provider.rs','src-tauri/src/weather/tests.rs']){
    const p=selectChecks([file]);assert.equal(p.native.filter(row=>row.core).length,5);
    assert(p.web&&p.browser);assert.deepEqual(p.plugins,[]);assert.deepEqual(p.integration,[]);
  }
});

test('logs and messages browser regression stays in the browser scope',()=>{
  const result=selectChecks(['scripts/test-logs-messages-ui.mjs']);
  assert(result.browser&&result.scripts);assert(!result.core&&!result.ssh);assert.deepEqual(result.plugins,[]);
});
test('target facts select the existing connection and RPC consumers',()=>{
  const p=selectChecks(['src-tauri/src/session_target.rs']);assert(p.core&&p.ssh&&p.sharedClient);assert.equal(p.native.length,5);assert(p.integration.some(row=>row.mcp));assert(p.browser);assert(!p.netem);
});

test('shared DOM runtime checks its independently packaged network consumer',()=>{
  for(const file of ['src/dom-update.ts','scripts/plugin-dom-assets.mjs']){
    const result=selectChecks([file]);assert(result.browser&&result.scripts);assert(result.plugins.includes('network-proxy'));assert(result.plugins.includes('docker'));assert(result.integration.some(row=>row.network));assert(result.integration.some(row=>row.docker));
  }
});

test('motion runtime checks all independently packaged consumers',()=>{
  for(const file of ['src/motion.js','src/motion.d.ts']){const result=selectChecks([file]);assert.equal(result.plugins.length,6);assert(result.browser&&result.terminalInput);assert(result.integration.some(row=>row.network));assert(result.integration.some(row=>row.files&&row.terminal&&row.status&&row.docker&&row.mcp));}
});
test('editor source, manifest and lock select all native consumers and the editor integration', () => {
  for (const file of ['src/page.js', 'package.json', 'package-lock.json']) {
    const plan = selectChecks(['packages/file-editor/' + file]);
    assert.deepEqual(plan.plugins, ['files']);
    assert(plan.scripts && !plan.web && !plan.ssh);
    assert.equal(plan.native.filter(row => row.files && !row.core).length, 5);
    assert.equal(plan.integration.length, 1);
    assert(plan.integration[0].files);
  }
  const mixed = selectChecks(['packages/file-editor/package-lock.json', 'plugins/terminal/package-lock.json']);
  assert(mixed.terminalInput && mixed.native.every(row => row.files && row.terminal));
  assert(mixed.integration.some(row => row.files && row.terminal));
  const workflow = fs.readFileSync('.github/workflows/check.yml', 'utf8');
  assert.match(workflow, /if: matrix\.files\s+run: npm run check --prefix packages\/file-editor/);
});

test('invalid file editor consumer flags cannot silently remove coverage', t => {
  const read = fs.readFileSync;
  t.mock.method(fs, 'readFileSync', (file, ...args) =>
    file instanceof URL && file.pathname.endsWith('/plugins/files/release.json')
      ? JSON.stringify({ build: { fileEditor: 0 } }) : read(file, ...args));
  assert.throws(() => selectChecks(['packages/file-editor/package-lock.json']), /files.*build.fileEditor/);
});

test('shared client runs its own native tests and known script-only regressions stay narrow', () => {
  const client = selectChecks(['crates/plugin-client/src/lib.rs']);
  assert.equal(client.native.filter(row => row.client).length, 5);
  const shell = selectChecks(['scripts/test-terminal-shell.py']);
  assert(shell.integration.some(row => row.terminal)); assert.equal(shell.core, false);
  const release = selectChecks(['scripts/core-release.test.mjs']);
  assert(release.scripts); assert.equal(release.core, false); assert.equal(release.integration.length, 0);
  assert(selectChecks(['scripts/core-release.test.mjs', 'unknown-input']).core);
});

test('test helpers select their existing consumers and download unit tests stay script-only',()=>{
  const cli=selectChecks(['scripts/test-cli-arguments.mjs']);
  assert(cli.scripts&&cli.terminalInput&&cli.browser&&cli.ssh);
  assert.equal(cli.native.length,5);assert(cli.integration.some(row=>row.network));
  const theme=selectChecks(['scripts/test-theme-tokens.mjs']);
  assert(theme.scripts);assert.deepEqual(theme.native,[]);
  assert.equal(theme.integration.length,1);assert(theme.integration[0].status&&theme.integration[0].docker);
  assert(theme.browser&&!theme.terminalInput&&!theme.ssh&&!theme.desktop);
  const themeUi=selectChecks(['scripts/test-theme-ui.mjs']);
  assert(themeUi.browser&&themeUi.scripts);assert.deepEqual(themeUi.native,[]);assert.deepEqual(themeUi.integration,[]);
  const download=selectChecks(['scripts/verified-download.test.mjs']);
  assert(download.scripts);assert.deepEqual(download.native,[]);assert.deepEqual(download.integration,[]);
});
test('shared state selects its native source, SDK and actual three-plugin communication',()=>{for(const file of ['src/component-state.ts','src-tauri/src/shared_state.rs','src-tauri/src/shared_state/delivery.rs','packages/plugin-sdk/src/state.js']){const p=selectChecks([file]);assert(p.communication&&p.sharedClient&&p.core);assert(p.integration.some(t=>t.communication&&t.terminal&&t.files&&t.status));assert.deepEqual(p.plugins,['terminal','files','system-status']);}assert(selectChecks(['plugins/files/ui/tree.js']).communication);});

test('command service selects native core, client, terminal and Docker with real integration', () => {
  const plan=selectChecks(['src-tauri/src/commands.rs']);
  assert(plan.core&&plan.sharedClient&&plan.communication);
  assert.deepEqual(plan.plugins,['terminal','docker']);
  assert.equal(plan.native.length,5);
  assert(plan.integration.some(t=>t.terminal&&t.docker&&t.communication));
});

test('documentation produces an explicit lightweight check without product suites', () => {
  const p = selectChecks(['docs/usage.md', 'docs/reference-v2/files-panel.png', 'README.md', 'plugins/files/CHANGELOG.md']);
  assert.equal(p.checks, false);
  assert.deepEqual(p.native, []);
  assert.deepEqual(p.integration, []);
  assert.equal(p.desktop, false);
  assert.equal(p.netem, false);
});

test('file editor regression selects the file plugin integration',()=>{
  for(const file of ['scripts/test-file-editor-ui.mjs','scripts/file-editor-fixture.mjs']){
    const plan=selectChecks([file]);assert(plan.scripts&&plan.integration[0].files);assert.deepEqual(plan.native,[]);assert(!plan.terminalInput&&!plan.desktop);
  }
});

test('frontend layout keeps UI verification without SSH/network/native source suites', () => {
  const p = selectChecks(['src/shell.css', 'src/workspaces.ts']);
  assert(p.web && p.browser && p.scripts && !p.desktop);
  assert(!p.ssh && !p.terminalInput);
  assert.deepEqual(p.integration, []);
  assert.deepEqual(p.native, []);
});

test('a plugin only selects its own source and normal business tests', () => {
  const mcp=selectChecks(['plugins/mcp/src/tasks.rs']);assert.deepEqual(mcp.plugins,['mcp']);assert.equal(mcp.native.length,5);assert(mcp.native.every(t=>t.mcp&&!t.core));assert(mcp.integration[0].mcp);assert(selectionSummary(mcp).includes('linux-x86_64: mcp'));
  const docker = selectChecks(['plugins/docker/src/runtime.rs']);
  assert.deepEqual(docker.plugins, ['docker']);
  assert.equal(docker.native.length, 5);
  assert(docker.native.every(t => t.docker && !t.core));
  assert.equal(docker.integration.length, 1);
  assert(docker.integration[0].docker);
  assert(selectionSummary(docker).includes('linux-x86_64: docker'));
  const dockerUi = selectChecks(['scripts/test-docker-ui.mjs']);
  assert.deepEqual(dockerUi.native, []);
  assert(dockerUi.integration[0].docker && !dockerUi.integration[0].files && !dockerUi.desktop);
  const status = selectChecks(['plugins/system-status/src/scheduler.rs']);
  assert.deepEqual(status.plugins, ['system-status']);
  assert(status.native.length === 5 && status.native.every(t => t.status && !t.core));
  assert(status.integration.length === 1 && status.integration[0].status);
  assert(selectionSummary(status).includes('linux-x86_64: system-status'));
  for (const [name, field] of [['terminal', 'terminal'], ['files', 'files'], ['network-proxy', 'network']]) {
    const p = selectChecks([`plugins/${name}/src/main.rs`]);
    assert.deepEqual(p.plugins, [name]);
    assert.equal(p.native.length, 5);
    assert(p.native.every(t => t[field] && !t.core));
    assert.equal(p.integration.length, name === 'network-proxy' ? 2 : 1);
    assert(p.integration.every(t => t[field]));
    assert(!p.desktop && !p.web && !p.netem);
  }
  const ui = selectChecks(['plugins/files/ui/tree.js']);
  assert.deepEqual(ui.native, []);
  assert(ui.integration[0].files);
  for (const name of ['terminal', 'files']) {
    const regression = selectChecks([`scripts/test-${name}-ui.mjs`]);
    assert.deepEqual(regression.native, []);
    assert.equal(regression.integration.length, 1);
    assert(regression.integration[0][name]);
  }
  const input = selectChecks(['scripts/test-terminal-input.mjs']);
  assert(input.terminalInput && !input.web && !input.integration.length && !input.native.length);
  for(const file of ['test-terminal-history','test-terminal-search-ui','benchmark-terminal-history','terminal-history.test']){
    const history=selectChecks([`scripts/${file}.mjs`]);assert(history.scripts&&history.terminalInput&&!history.web&&!history.integration.length&&!history.native.length);
  }
});

test('native adapter scopes both architectures of the affected system; common logic stays on Linux', () => {
  for (const [osName, count] of [['windows', 2], ['linux', 2], ['macos', 1]]) {
    const p = selectChecks([`src-tauri/src/desktop_files/${osName}.rs`]);
    assert.equal(p.native.length, count);
    assert(p.native.every(t => t.name.startsWith(`${osName}-`) && t.core));
    assert.equal(p.desktop, false, 'Filesystem adapters use native tests, not an empty desktop job');
  }
  const common = selectChecks(['src-tauri/src/network_metrics.rs']);
  assert.deepEqual(common.native.map(t => t.name), ['linux-x86_64']);
  assert.deepEqual(common.integration, []);
  for (const file of ['src-tauri/src/platform.rs', 'src-tauri/src/updates.rs', 'src-tauri/src/update_network.rs', 'src-tauri/tests/update_network.rs', 'src-tauri/src/storage.rs']) {
    assert.equal(selectChecks([file]).native.length, 5, file);
  }
  const full = selectChecks([], { suite: 'all' });
  for (const file of ['src-tauri/tauri.conf.json', 'src-tauri/tauri.macos.conf.json', 'src-tauri/tauri.release.conf.json', 'src-tauri/capabilities/main.json']) {
    const config = selectChecks([file]);
    assert(config.web && config.browser && !config.desktop && !config.ssh);
    assert.deepEqual(config.integration, []);
    assert.deepEqual(config.plugins, []);
    assert.equal(config.native.length, 5);
    assert(config.native.every(t => t.core && !t.terminal && !t.files && !t.network));
    assert.deepEqual(config.native.map(t => t.workspaces), full.native.map(t => t.workspaces), 'Core scopes must reuse the same cache inputs');
  }
});

test('transport/lifecycle changes retain real integrations and shared inputs/unknown paths expand conservatively', () => {
  const fixtureEvents = selectChecks(['scripts/fixtures/events.js']);
  assert(fixtureEvents.scripts && !fixtureEvents.core && !fixtureEvents.netem);
  assert(fixtureEvents.integration.some(t => t.network));
  assert(fixtureEvents.integration.some(t => t.terminal && t.files && !t.network));
  const nativeClose = selectChecks(['scripts/test-close-native.mjs']);
  assert(nativeClose.desktop && nativeClose.ssh && nativeClose.native.filter(t => t.core).length === 5);
  const pointer = selectChecks(['src-tauri/tests/fixtures/native_pointer.rs']);
  assert(pointer.desktop && pointer.ssh);
  assert.deepEqual(pointer.native.filter(t => t.core).map(t => t.name), ['windows-x86_64', 'windows-aarch64']);
  const opener = selectChecks(['src-tauri/src/desktop_open.rs']);
  assert(opener.browser && !opener.desktop && opener.native.filter(t => t.core).length === 5 && opener.integration[0].files);
  for (const file of ['src-tauri/src/connections/ssh.rs', 'src-tauri/src/plugins/rpc.rs', 'src-tauri/src/session_exec.rs', 'src-tauri/src/session_process/output.rs', 'src-tauri/src/content_export.rs', 'src-tauri/src/streams/capture.rs', 'src-tauri/src/lifecycle.rs', 'src-tauri/src/lifecycle/close.rs', 'src-tauri/src/resource_tasks.rs', 'src-tauri/tests/close_lifecycle.rs', 'src-tauri/tests/lifecycle.rs']) {
    const p = selectChecks([file]);
    assert(p.ssh && p.desktop);
    assert.equal(p.native.filter(t => t.core).length, 5);
    assert(p.integration.some(t => t.network));
    assert(p.integration.some(t => t.files && t.terminal && !t.network));
  }
  for (const file of ['crates/plugin-client/src/lib.rs', 'package-lock.json', '.node-version', '.github/workflows/check.yml', 'scripts/package-plugin.mjs', 'new-adapter.rs', 'src-tauri/src/new_service.rs']) {
    const p = selectChecks([file]);
    assert.equal(p.native.length, 5, file);
    assert(p.native.every(t => t.core && t.terminal && t.files && t.network), file);
    assert(!p.netem, file);
  }
  const sharedUi = selectChecks(['src/text-menu.js', 'packages/plugin-sdk/src/clipboard.js']);
  assert(sharedUi.terminalInput && sharedUi.web && sharedUi.browser && sharedUi.desktop && sharedUi.integration.some(t => t.files));
  const mixed = selectChecks(['docs/usage.md', 'src-tauri/src/platform.rs']);
  assert.equal(mixed.native.length, 5);
  const files = selectChecks(['src-tauri/src/remote_files/operations/copy.rs']);
  assert.equal(files.integration.length, 1);
  assert(files.integration[0].files && !files.integration[0].network && !files.integration[0].terminal);
});

test('published-upgrade verification checks the core fixture and scripts without selecting plugin builds', () => {
  for (const file of ['src-tauri/tests/fixtures/release_upgrade.rs', 'scripts/test-release-upgrade.mjs', '.github/workflows/release-upgrade.yml']) {
    const p = selectChecks([file]);
    assert(p.scripts && p.native.length === 5 && p.native.every(t => t.core));
    assert.deepEqual(p.plugins, []);
    assert.deepEqual(p.integration, []);
    assert.equal(p.workflow, file.endsWith('.yml'));
  }
  for (const file of ['scripts/upgrade-inputs.mjs', 'scripts/upgrade-inputs.test.mjs']) {
    const p = selectChecks([file]);
    assert(p.scripts && !p.native.length && !p.integration.length);
  }
});

test('manual same-ref routes preserve overrides and only netem explicitly enables weak-network tests', () => {
  const standard = selectChecks([], { suite: 'standard' });
  assert(!standard.desktop && !standard.netem && standard.integration[0].network);
  assert.equal(standard.native.length, 1);
  const desktop = selectChecks([], { suite: 'desktop' });
  assert(desktop.desktop && desktop.ssh && desktop.windowsUi && !desktop.browser && !desktop.checks);
  const native = selectChecks([], { suite: 'native-core' });
  assert.equal(native.native.length, 5);
  assert.equal(native.native.filter(t => t.scripts).length, 3);
  const network = selectChecks([], { suite: 'network-plugin' });
  assert(network.native.every(t => t.network && !t.core));
  assert.deepEqual(network.integration, []);
  const all = selectChecks([], { suite: 'all' });
  assert(all.native.every(t => t.core && t.terminal && t.files && t.network));
  assert(!all.netem);
  const netem = selectChecks([], { suite: 'netem' });
  assert(netem.netem && !netem.checks && !netem.desktop);
  assert.deepEqual(netem.native, []);
  assert.throws(() => selectChecks([], { suite: 'bogus' }), /Unknown/);
  assert.equal(selectChecks([], { fallback: 'Missing base' }).native.length, 5);
});

test('PR merge-base excludes upstream-only changes; pushes include deletion and both sides of renames', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'sodeck-check-diff-'));
  const addedPath = process.platform === 'win32' ? 'docs/new file.md' : 'docs/new\nline.md';
  const git = args => execFileSync('git', args, { cwd: root, encoding: 'utf8', windowsHide: true });
  const write = (name, value = name) => { fs.mkdirSync(path.dirname(path.join(root, name)), { recursive: true }); fs.writeFileSync(path.join(root, name), value); };
  const commit = () => { git(['add', '.']); git(['commit', '-m', 'test']); return git(['rev-parse', 'HEAD']).trim(); };
  try {
    git(['init', '-b', 'main']); git(['config', 'user.email', 'test@invalid.test']); git(['config', 'user.name', 'test']);
    write('src/shell.css'); write('docs/中文 file.md'); const before = commit();
    git(['checkout', '-b', 'feature']);
    git(['mv', 'src/shell.css', 'docs/moved.md']);
    fs.unlinkSync(path.join(root, 'docs/中文 file.md')); write(addedPath); const head = commit();
    git(['checkout', 'main']); write('package-lock.json'); const base = commit();
    const result = changedFiles('pull_request', { pull_request: { base: { sha: base }, head: { sha: head } } }, root);
    assert.equal(result.fallback, null);
    assert(!result.files.includes('package-lock.json'));
    assert.deepEqual(new Set(result.files), new Set(['src/shell.css', 'docs/moved.md', 'docs/中文 file.md', addedPath]));
    assert.equal(selectChecks(result.files).web, true);
    assert.deepEqual(changedFiles('push', { before, after: head }, root).files, result.files);
    git(['merge', '--no-edit', 'feature']);
    const merge = git(['rev-parse', 'HEAD']).trim();
    assert.deepEqual(changedFiles('push', { before: base, after: merge }, root).files, result.files);
    assert(changedFiles('push', { before: merge, after: merge }, root).fallback);
    for (const invalidBase of ['0'.repeat(40), 'a'.repeat(40), '--help']) {
      assert(changedFiles('push', { before: invalidBase, after: head }, root).fallback);
    }
  } finally { fs.rmSync(root, { recursive: true, force: true }); }
});

test('successive pushes keep their own delta even when the last one is documentation only', t => {
  const cwd = fs.mkdtempSync(path.join(os.tmpdir(), 'sodeck-push-'));
  t.after(() => fs.rmSync(cwd, { recursive: true, force: true }));
  const git = (...args) => execFileSync('git', args, { cwd, encoding: 'utf8', windowsHide: true }).trim();
  git('init', '-b', 'main');
  git('config', 'user.email', 'test@invalid.test');
  git('config', 'user.name', 'test');
  function push(file, before) {
    fs.mkdirSync(path.join(cwd, path.dirname(file)), { recursive: true });
    fs.writeFileSync(path.join(cwd, file), 'test');
    git('add', file);
    git('commit', '-m', file);
    const after = git('rev-parse', 'HEAD');
    if (before) assert.deepEqual(changedFiles('push', { before, after }, cwd).files, [file]);
    return after;
  }
  const start = push('README.md');
  const plugin = push('plugins/docker/src/runtime.rs', start);
  const core = push('src-tauri/src/storage.rs', plugin);
  const docs = push('docs/usage.md', core);
  const plans = [[start, plugin], [plugin, core], [core, docs]].map(([before, after]) =>
    selectChecks(changedFiles('push', { before, after }, cwd).files));
  assert.equal(plans[0].native.filter(row => row.docker && !row.core).length, 5);
  assert.equal(plans[1].native.filter(row => row.core && !row.docker).length, 5);
  assert(!plans[2].checks && !plans[2].native.length && !plans[2].integration.length);
});

test('mixed scopes retain every consumer regardless of order, duplicates or added docs', () => {
  const files = ['plugins/files/src/lib.rs', 'plugins/docker/src/runtime.rs', 'src/shell.css',
    'scripts/test-network-ui.mjs', '.github/workflows/winget.yml'];
  const comparable = input => {
    const { reasons, plugins, ...plan } = selectChecks(input);
    return { ...plan, plugins: plugins.sort() };
  };
  const plan = comparable(files);
  assert.deepEqual(comparable(['README.md', ...files.toReversed(), ...files]), plan);
  assert(plan.workflow && plan.web && plan.browser && plan.scripts);
  assert.equal(plan.native.filter(row => row.docker && row.files && !row.core).length, 5);
  assert.equal(plan.integration.filter(row => row.network).length, 2);
  assert(plan.integration.some(row => row.files && row.docker && row.communication));
  assert.deepEqual(comparable([...files, 'unmapped-input']), comparable(['.github/workflows/check.yml']));
});

test('integration flags run the matching commands and prepare only their required fixtures', () => {
  const workflow = fs.readFileSync('.github/workflows/check.yml', 'utf8').replaceAll('\r\n', '\n');
  const integration = workflow.split('\n  network:\n')[1].split('\n  desktop:\n')[0];
  const scripts = JSON.parse(fs.readFileSync('package.json', 'utf8')).scripts;
  assert(integration.includes('npm run test:prepare -- --matrix'));
  for (const [field, suites] of Object.entries({
    network: ['network'], files: ['files', 'files:editor'], terminal: ['terminal'], status: ['system-status'],
    docker: ['docker', 'docker:ui', 'docker:process'], mcp: ['mcp', 'mcp:process', 'mcp:ui'], communication: ['communication'],
  })) {
    const steps = integration.split('\n      - ').filter(step => step.includes(`if: matrix.${field}\n`));
    for (const suite of suites) {
      assert(scripts[suite + ':test'] && steps.some(step => step.includes('npm run ci:test -- ' + suite + ':test')), suite);
    }
  }
  const fixtures = row => parseTestPrepareArgs(['--matrix', JSON.stringify(row)]).plugins;
  const docker = selectChecks(['scripts/test-docker-ui.mjs']).integration[0];
  assert(docker.docker && !docker.terminal && !docker.status && !docker.files && !docker.network);
  assert.deepEqual(fixtures(docker), ['terminal', 'network-proxy', 'docker', 'files', 'system-status']);
  assert.deepEqual(fixtures({ communication: true }), ['terminal', 'files', 'system-status']);
  assert.deepEqual(fixtures({ network: true, status: true }), ['network-proxy', 'system-status']);
});

test('bounded summaries keep later inputs and separate shared coverage from unknown paths', () => {
  const paths = Array.from({ length: 6000 }, (_, i) => 'unknown/' + i + '-' + 'x'.repeat(160));
  paths[0] = 'unknown/special\n|\r`**[link](here)';
  const plan = selectChecks([...paths, 'package-lock.json', '.github/workflows/build.yml']);
  const summary = selectionSummary(plan);
  assert(plan.workflow && plan.native.length === 5);
  assert(JSON.stringify(plan).length < 10000);
  assert.match(summary, /Unmapped path.*6000/);
  assert.match(summary, /Shared input.*package-lock.json/);
  assert(!summary.includes('unknown/3-') && !summary.includes('x'.repeat(120)));
  assert(!summary.includes('special\n') && !summary.includes('\r') && !summary.includes('`**[link]'));
  assert.match(summary, /build.yml/);
  const ui = selectionSummary(selectChecks(['scripts/test-connection-configuration-ui.mjs']));
  assert.match(ui, /test-connection-configuration-ui.mjs/);
  assert.match(ui, /No native/);
  assert.match(ui, /No Windows/);
});

test('missing or empty diffs include workflow lint without enabling manual diagnostics', () => {
  for (const plan of [selectChecks([]), selectChecks(['docs/x.md'], { fallback: 'Incomplete diff' })]) {
    assert(plan.workflow && plan.ssh && plan.web && plan.scripts);
    assert.equal(plan.native.length, 5);
    assert.equal(plan.integration.length, 3);
    assert(!plan.windowsUi && !plan.netem);
  }
  assert(!selectChecks(['new-build-input']).workflow);
});

test('summary rejects malformed selection output before treating job statuses as evidence', () => {
  const plan = selectChecks(['src-tauri/src/storage.rs']);
  const needs = { select: { result: 'success', outputs: selectionOutputs(plan) }, checks: { result: 'success' },
    browser: { result: 'success' }, native: { result: 'success' }, desktop: { result: 'skipped' },
    network: { result: 'skipped' }, netem: { result: 'skipped' } };
  assert.deepEqual(checkResults(needs).failures, []);
  for (const change of [
    p => delete p.web, p => p.native = [{}], p => p.native.push(p.native[0]), p => p.native.pop(),
    p => p.native[0].runner = 'another-runner', p => p.native[0].core = false, p => p.plugins = ['unknown'],
    p => p.desktop = true, p => p.browser = false, p => p.reasons = null, p => p.netem = true,
    p => p.integration.push({}), p => p.coreTargets.push('unknown'), p => p.services.push('unknown'),
  ]) {
    const bad = structuredClone(plan);
    change(bad);
    assert.throws(() => selectionOutputs(bad), String(change));
    needs.select.outputs.plan = JSON.stringify(bad);
    assert(checkResults(needs).failures.includes('selection output'), String(change));
  }
});

test('report verifies both matrix outputs including the empty placeholder and detects invalid JSON', () => {
  const full = selectionOutputs(selectChecks([], { suite: 'all' }));
  const empty = selectionOutputs(selectChecks(['docs/usage.md']));
  const failures = outputs => checkResults({ select: { result: 'success', outputs } }).failures;
  for (const suite of ['standard', 'desktop', 'native-core', 'network-plugin', 'all', 'netem']) {
    const outputs = selectionOutputs(selectChecks([], { suite }));
    assert(!failures(outputs).includes('selection output'), suite);
  }
  for (const key of ['plan', 'native_matrix', 'integration_matrix']) {
    for (const value of ['{', undefined, 'null', '{}']) {
      assert(failures({ ...empty, [key]: value }).includes('selection output'), key);
    }
    assert(failures({ ...full, [key]: empty[key] }).includes('selection output'), key);
    assert(failures({ ...empty, [key]: full[key] }).includes('selection output'), key);
  }
  const plan = selectChecks(['plugins/network-proxy/src/lib.rs']);
  plan.integration[0].files = true;
  assert.throws(() => selectionOutputs(plan), /integration row network-linux-x86_64/);
});

test('select and report CLI pass the same matrices through Actions outputs', t => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'sodeck-check-cli-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const event = path.join(dir, 'event.json'), output = path.join(dir, 'output'), summary = path.join(dir, 'summary');
  fs.writeFileSync(event, JSON.stringify({ inputs: { suite: 'network-plugin' } }));
  const env = { ...process.env, GITHUB_EVENT_NAME: 'workflow_dispatch', GITHUB_EVENT_PATH: event,
    GITHUB_OUTPUT: output, GITHUB_STEP_SUMMARY: summary };
  const run = (...args) => execFileSync(process.execPath, ['scripts/select-checks.mjs', ...args], { env, windowsHide: true });
  run();
  const outputs = Object.fromEntries(fs.readFileSync(output, 'utf8').trim().split('\n').map(line => {
    const split = line.indexOf('=');
    return [line.slice(0, split), line.slice(split + 1)];
  }));
  assert.equal(JSON.parse(outputs.native_matrix).include.filter(row => row.network).length, 5);
  assert.deepEqual(JSON.parse(outputs.integration_matrix).include, [targets.find(t => t.name === 'linux-x86_64')]);
  env.CHECK_RESULTS = JSON.stringify({ select: { result: 'success', outputs }, checks: { result: 'success' },
    native: { result: 'success' }, network: { result: 'skipped' }, browser: { result: 'skipped' },
    desktop: { result: 'skipped' }, netem: { result: 'skipped' } });
  run('report');
  assert.match(fs.readFileSync(summary, 'utf8'), /native \| success/);
});

test('summary rejects failed, cancelled or skipped selected jobs rather than reporting a false pass', () => {
  const plan = selectChecks(['src/shell.css']);
  const needs = { select: { result: 'success', outputs: selectionOutputs(plan) },
    checks: { result: 'success' }, browser: { result: 'success' }, desktop: { result: 'skipped' }, network: { result: 'skipped' }, native: { result: 'skipped' }, netem: { result: 'skipped' } };
  assert.deepEqual(checkResults(needs).failures, []);
  for (const result of ['failure', 'cancelled', 'skipped']) {
    assert.deepEqual(checkResults({ ...needs, browser: { result } }).failures, ['browser']);
  }
  const missing = { ...needs }; delete missing.browser;
  assert.deepEqual(checkResults(missing).failures, ['browser']);
  assert(checkResults({ ...needs, select: { result: 'failure' } }).failures.includes('select'));
  assert(checkResults({ ...needs, select: { result: 'success', outputs: {} } }).failures.includes('selection output'));
  assert(checkResults({ ...needs, netem: { result: 'success' } }).failures.includes('netem'));
  assert.match(checkResults(needs).summary, /skipped \(not selected\)/);
  assert.equal(new Set(targets.map(t => t.target)).size, 5);
});

test('core-backed UI has one default Linux owner and keeps manual Windows comparison', () => {
  const workflow = fs.readFileSync('.github/workflows/check.yml', 'utf8').replaceAll('\r\n', '\n');
  const common = workflow.split('\n  checks:\n')[1].split('\n  browser:\n')[0];
  const browser = workflow.split('\n  browser:\n')[1].split('\n  network:\n')[0];
  const desktop = workflow.split('\n  desktop:\n')[1].split('\n  native:\n')[0];
  assert(!common.includes('playwright') && !common.includes('ui:test') && !common.includes('settings:test'));
  assert(browser.includes('libwebkit2gtk-4.1-dev') && browser.includes('npm run ci:test -- ui:test'));
  assert(desktop.includes('if: fromJSON(needs.select.outputs.plan).windowsUi'));
  assert(JSON.parse(fs.readFileSync('package.json', 'utf8')).scripts['ui:test'].includes('npm run settings:test'));
  for (const plan of [selectChecks(['src/settings.css']), selectChecks(['src-tauri/src/desktop_files/windows.rs']),
    selectChecks([], { suite: 'standard' }), selectChecks([], { suite: 'desktop' }), selectChecks([], { suite: 'all' }), selectChecks(['docs/usage.md'])]) {
    assert.equal(Number(plan.browser && plan.web) + Number(plan.windowsUi), Number(plan.web || plan.windowsUi));
  }
});

test('integration groups isolate network on both native architectures from other business', () => {
  const full = selectChecks([], { suite: 'all' });
  assert.deepEqual(full.integration.map(t => t.name), ['network-linux-x86_64', 'network-linux-aarch64', 'business-linux-x86_64']);
  for (const row of full.integration.filter(t => t.network)) assert(!row.files && !row.terminal && !row.docker && !row.status && !row.communication);
  const business = full.integration.find(t => !t.network);
  assert(business.files && business.terminal && business.docker && business.status && business.communication);
  assert.equal(business.target, 'x86_64-unknown-linux-gnu');
  assert(!selectChecks(['plugins/files/ui/tree.js']).integration.some(t => t.network));
  assert.equal(selectChecks(['docs/usage.md']).browser, false);
  assert.equal(selectChecks(['docs/usage.md']).workflow, false);
  assert(selectChecks(['.github/workflows/check.yml']).workflow);
  assert(selectChecks([], { suite: 'all' }).workflow);
});

test('single-file copying selects both files and MCP consumers',()=>{for(const file of ['src-tauri/src/local_files.rs','src-tauri/src/remote_files/operations/copy/state.rs']){const p=selectChecks([file]);assert.equal(p.native.length,5);assert(p.integration.some(t=>t.files&&t.mcp));}});

function coverage(files) {
  const { reasons, ...checks } = selectChecks(files);
  return checks;
}

test('engineering unit tests use the complete script suite and shared consumers retain full coverage', () => {
  const scripts = JSON.parse(fs.readFileSync('package.json', 'utf8')).scripts;
  assert(scripts['scripts:test'].includes('node --test scripts/*.test.mjs'));
  const expected = coverage(['scripts/select-checks.mjs']);
  assert(expected.scripts && !expected.browser && !expected.native.length && !expected.integration.length);
  assert.deepEqual(coverage(['scripts/check-scopes.mjs']), expected);
  for (const name of ['build-boundary', 'configure-ubuntu-mirror', 'desktop-open-targets', 'native-results', 'ui-trace', 'verification-report']) {
    assert.deepEqual(coverage(['scripts/' + name + '.test.mjs']), expected, name);
  }
  for (const name of ['clipboard-sdk', 'clipboard', 'localization', 'plugin-api-version', 'plugin-icon-assets',
    'plugin-menu-assets', 'plugin-peer', 'plugin-sdk', 'plugin-settings-assets', 'scroll-rail', 'theme-contract']) {
    assert.deepEqual(coverage(['scripts/' + name + '.test.mjs']), coverage(['package-lock.json']), name);
  }
});

test('manual catalog and log benchmarks parse and retain their frontend regression', () => {
  for (const file of ['scripts/benchmark-connection-catalog.mjs', 'scripts/benchmark-core-logs.mjs']) {
    execFileSync(process.execPath, ['--check', file], { windowsHide: true });
    assert.deepEqual(coverage([file]), coverage(['src/shell.css']), file);
  }
  assert.deepEqual(coverage(['scripts/benchmark-boundaries.mjs']), coverage(['package-lock.json']));
});

test('plugin unit tests and process entries keep the business suite of their direct consumer', () => {
  const scripts = JSON.parse(fs.readFileSync('package.json', 'utf8')).scripts;
  assert(scripts['files:test'].includes('test-openssh.mjs --files'));
  assert(fs.readFileSync('scripts/test-openssh.mjs', 'utf8').includes('scripts/test-files-process.mjs'));
  assert(scripts['mcp:process:test'].includes('scripts/test-mcp-connections.mjs'));
  const groups = [
    ['test-docker-ui', ['docker-resource-details.test', 'docker-view-refresh.test']],
    ['test-files-ui', ['file-document-read.test', 'file-draft-sync.test', 'file-editor-process.test',
      'file-editor-sdk.test', 'file-mounts.test', 'file-transfer.test', 'test-files-process']],
    ['test-mcp-process', ['mcp-task-presentation.test', 'test-mcp-connections']],
  ];
  for (const [owner, entries] of groups) {
    const expected = coverage(['scripts/' + owner + '.mjs']);
    assert(expected.scripts);
    for (const entry of entries) assert.deepEqual(coverage(['scripts/' + entry + '.mjs']), expected, entry);
  }
  const mixed = coverage(['scripts/test-mcp-connections.mjs', 'scripts/test-files-process.mjs', 'scripts/docker-view-refresh.test.mjs']);
  assert.deepEqual(mixed.native.map(row => row.name), ['linux-x86_64']);
  assert.equal(mixed.integration.length, 1);
  const [business] = mixed.integration;
  assert(business.mcp && business.files && business.docker && !business.terminal && !business.communication);
  for (const shared of ['scripts/test-openssh.mjs', 'packages/plugin-sdk/src/index.js', 'crates/plugin-client/src/lib.rs']) {
    assert.deepEqual(coverage(['scripts/file-editor-sdk.test.mjs', shared]), coverage(['package-lock.json']));
  }
});

test('known frontend tests and imported browser fixtures retain the entire Linux UI suite', () => {
  const tests = ['connection-tree', 'server-actions', 'server-copy', 'server-tags', 'component-data',
    'datetime', 'panel-layout', 'plugin-icons', 'tab-navigation', 'update-notes'];
  const entries = ['test-connection-configuration-ui.mjs', 'test-connection-prompts-ui.mjs', 'test-shell-navigation.mjs',
    'fixtures/console-sync.js', 'test-localization-ui.mjs'];
  const scripts = JSON.parse(fs.readFileSync('package.json', 'utf8')).scripts;
  for (const entry of ['test-connection-ui.mjs', 'test-connection-configuration-ui.mjs', 'test-shell-navigation.mjs', 'localization:test']) {
    assert(scripts['ui:test'].includes(entry), entry);
  }
  assert(scripts['localization:test'].includes('test-localization-ui.mjs'));
  assert(fs.readFileSync('scripts/test-connection-ui.mjs', 'utf8').includes('./test-connection-prompts-ui.mjs'));
  assert(fs.readFileSync('scripts/test-shell-navigation.mjs', 'utf8').includes('./fixtures/console-sync.js'));
  const expected = coverage(['src/shell.css']);
  for (const file of [...tests.map(name => name + '.test.mjs'), ...entries]) {
    assert.deepEqual(coverage(['scripts/' + file]), expected, file);
  }
  const mixed = coverage(['scripts/test-connection-configuration-ui.mjs', 'plugins/files/src/lib.rs']);
  assert(mixed.web && mixed.native.length === 5 && mixed.native.every(row => row.files));
  assert.deepEqual(coverage(['scripts/new-ui.test.mjs']), coverage(['package-lock.json']));
});

test('Docker session fixtures select real Docker business checks',()=>{for(const file of ['scripts/docker-logs-fixture.mjs','scripts/test-docker-logs-process.mjs']){const plan=selectChecks([file]);assert(plan.scripts);assert(plan.integration.some(t=>t.docker));}});

test('native desktop shell selects core targets and browser regression without plugin releases',()=>{const p=selectChecks(['src-tauri/src/desktop_shell.rs','src-tauri/src/desktop_shell/presentation.rs']);assert.equal(p.native.length,5);assert(p.native.every(r=>r.core));assert(p.browser);assert.deepEqual(p.plugins,[]);});

test('login startup ownership, native IPC and setting UI retain their required checks',()=>{
  for(const file of ['src-tauri/src/app_data.rs','src-tauri/src/desktop_startup.rs','src-tauri/src/desktop_startup/instance.rs','src-tauri/src/login_startup.rs']){
    const p=selectChecks([file]);assert.equal(p.native.length,5);assert(p.native.every(r=>r.core));assert(p.browser);
  }
  assert(selectChecks(['scripts/test-application-settings-ui.mjs']).web);
  assert(JSON.parse(fs.readFileSync('package.json','utf8')).scripts['ui:test'].includes('test-application-settings-ui.mjs'));
  const workflow=fs.readFileSync('.github/workflows/build.yml','utf8');
  assert.match(workflow,/libfuse2 openbox x11-utils/);
  assert(fs.readFileSync('scripts/test-core-package.mjs','utf8').includes("'scripts/linux-package-desktop.sh',process.execPath,'scripts/smoke.mjs',executable"),'The desktop session must outlive the original process and its replacement');
});

test("sharing platform adapters and native probes select five core targets without plugin releases",()=>{
 for(const file of ["src-tauri/src/platform/private_files.rs","src-tauri/src/validation/server_sharing.js","src-tauri/src/servers/sharing.rs","src-tauri/tests/server_sharing.rs"]){const p=selectChecks([file]);assert.equal(p.native.filter(row=>row.core).length,5);assert.equal(p.plugins.length,0);}
});
