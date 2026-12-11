import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

export const targets = [
  { name: 'windows-x86_64', runner: 'windows-2025', target: 'x86_64-pc-windows-msvc' },
  { name: 'windows-aarch64', runner: 'windows-11-arm', target: 'aarch64-pc-windows-msvc' },
  { name: 'linux-x86_64', runner: 'ubuntu-22.04', target: 'x86_64-unknown-linux-gnu' },
  { name: 'linux-aarch64', runner: 'ubuntu-22.04-arm', target: 'aarch64-unknown-linux-gnu' },
  { name: 'macos-aarch64', runner: 'macos-15', target: 'aarch64-apple-darwin' },
];
const pluginNames = ['terminal', 'files', 'network-proxy', 'system-status', 'docker', 'mcp'];
const git = (cwd, args) => execFileSync('git', args, { cwd, encoding: 'utf8', windowsHide: true,
  stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 16 * 1024 * 1024 });

export function changedFiles(eventName, event, cwd = process.cwd()) {
  try {
    let base, head;
    if (eventName === 'pull_request') {
      base = event.pull_request.base.sha;
      head = event.pull_request.head.sha;
    } else if (eventName === 'push') {
      base = event.before;
      head = event.after;
    } else {
      throw new Error('unsupported event');
    }
    for (const sha of [base, head]) {
      if (!/^[a-f0-9]{40}$/.test(sha) || /^0+$/.test(sha)) throw new Error('missing commit');
      git(cwd, ['cat-file', '-e', `${sha}^{commit}`]);
    }
    if (eventName === 'pull_request') base = git(cwd, ['merge-base', base, head]).trim();
    // Both sides of renames must count; -z preserves spaces, Unicode and newlines.
    const files = git(cwd, ['diff', '--name-only', '--no-renames', '-z', base, head, '--']).split('\0').filter(Boolean);
    return { files, fallback: files.length ? null : 'No changed files; use conservative coverage' };
  } catch {
    return { files: [], fallback: 'Cannot determine the complete diff; use conservative coverage' };
  }
}

export function selectChecks(files, { suite, fallback } = {}) {
  const plan = { web: false, scripts: false, terminalInput: false, browser: false, desktop: false, windowsUi: false, workflow: false, ssh: false,
    sharedClient: false, communication:false, netem: false, plugins: [], native: [], integration: [], reasons: [] };
  const coreTargets = new Set(), scriptTargets = new Set(), plugins = new Set(), integration = new Set();
  const pluginTargets = Object.fromEntries(pluginNames.map(name => [name, new Set()]));
  const allTargets = targets.map(t => t.name);
  const core = (names = allTargets) => names.forEach(name => coreTargets.add(name));
  const plugin = name => { plugins.add(name); allTargets.forEach(t => pluginTargets[name].add(t)); };
  const ui = () => { plan.web = plan.scripts = plan.browser = true; };
  const sharedUi = () => { ui(); plan.terminalInput = true; pluginNames.forEach(name => integration.add(name)); };
  const communication=()=>{plan.communication=true;ui();['terminal','files','system-status','docker'].forEach(name=>integration.add(name));};
  const full = () => {
    sharedUi(); communication(); core(); plan.desktop = plan.ssh = plan.sharedClient = true;
    pluginNames.forEach(plugin);
    ['windows-x86_64', 'linux-x86_64', 'macos-aarch64'].forEach(t => scriptTargets.add(t));
  };
  const standard = () => {
    sharedUi(); core(['linux-x86_64']); plan.sharedClient = true;
    for (const name of pluginNames) { plugins.add(name); pluginTargets[name].add('linux-x86_64'); }
  };

  if (suite) {
    plan.reasons.push(`Manual suite: ${suite}`);
    if (suite === 'all') full();
    else if (suite === 'standard') {
      standard();
      // Browser regressions run on Linux; desktop is a Windows-only diagnostic override.
      plan.desktop = false;
      integration.delete('terminal'); integration.delete('files');
    } else if (suite === 'desktop') plan.desktop = plan.ssh = plan.windowsUi = true;
    else if (suite === 'native-core') {
      core(); ['windows-x86_64', 'linux-x86_64', 'macos-aarch64'].forEach(t => scriptTargets.add(t));
    } else if (suite === 'network-plugin') plugin('network-proxy');
    else if (suite === 'netem') plan.netem = true;
    else throw new Error(`Unknown check suite: ${suite}`);
  } else if (fallback || !files.length) {
    plan.reasons.push(fallback || 'No changed files; use conservative coverage'); full();
  } else {
    for (const file of files) {
      if (file.endsWith('.md') || file.startsWith('docs/')) continue;
      if (/^src\/motion\.(js|d\.ts)$/.test(file)) {sharedUi();pluginNames.forEach(plugin);continue;}
      if (file === 'src/dom-update.ts' || file === 'scripts/plugin-dom-assets.mjs') { ui(); for(const name of ['network-proxy','docker']){plugin(name);integration.add(name);} continue; }
      if (file === 'src-tauri/tests/server_sharing.rs') { core(); ui(); plan.ssh=true; continue; }
      if (file.startsWith('src-tauri/src/platform/')) { core(); ui(); continue; }
      if (file.startsWith('src-tauri/src/validation/') || file === 'src-tauri/src/validation.rs') { core(); ui(); continue; }
      if (file === 'scripts/test-cli-arguments.mjs') { full(); continue; }
      if (file === 'scripts/test-theme-tokens.mjs') { ui(); integration.add('system-status'); integration.add('docker'); continue; }
      if (file.startsWith('.github/workflows/') || file.startsWith('.github/actions/')) plan.workflow = true;
      if (file === '.github/workflows/winget.yml' || /^scripts\/(winget-release(?:\.test)?\.mjs|winget-(tools|local-installer)\.ps1|test-winget-package\.mjs)$/.test(file)) { plan.scripts = true; continue; }
      if (file === '.github/workflows/build.yml' || /^scripts\/(smoke(?:\.test)?|core-artifacts|core-release|release-metadata|collect-core|resolve-native-inputs|prepare-native-packages|verification-report|test-core-package|test-rpm-package|test-macos-login-package)\.mjs$/.test(file)) {
        plan.scripts = true;
        continue;
      }
      if (['src-tauri/tests/fixtures/release_upgrade.rs', 'scripts/test-release-upgrade.mjs', '.github/workflows/release-upgrade.yml'].includes(file)) { core(); plan.scripts = true; continue; }
      if (/^scripts\/upgrade-inputs(?:\.test)?\.mjs$/.test(file)) { plan.scripts = true; continue; }
      if (/^(src\/component-state\.ts|src-tauri\/src\/shared_state(\/|\.)|packages\/plugin-sdk\/src\/state\.js|scripts\/(test-component-communication\.mjs|component-state\.test\.mjs|fixtures\/shared-state\.json))$/.test(file)||file==='src-tauri/src/shared_state.rs'||file.startsWith('src-tauri/src/shared_state/')){communication();core();plan.sharedClient=true;['terminal','files','system-status'].forEach(plugin);continue;}
      if (/^src-tauri\/(src|tests)\/commands(\/|\.)/.test(file)) {communication();core();plan.sharedClient=true;plugin('terminal');plugin('docker');continue;}
      if (file.startsWith('crates/plugin-protocol/') || file.startsWith('packages/plugin-sdk/') || file === 'scripts/plugin-sdk-assets.mjs') { full(); continue; }
      if (file.startsWith('src/')) {
        if (/^src\/(ui\.css|themes\.css|text-menu\.|menu-position\.|font-loader\.)/.test(file)) sharedUi();
        else ui();
        if (file === 'src/clipboard.ts') { sharedUi(); core(); }
        continue;
      }
      if(file.startsWith('packages/file-editor/')){plan.scripts=true;for(const name of pluginNames){const meta=JSON.parse(fs.readFileSync(new URL('../plugins/'+name+'/release.json',import.meta.url),'utf8'));if(meta.build?.fileEditor){plugin(name);integration.add(name);}}continue;}
      if (file.startsWith('plugins/shared/')) { sharedUi(); continue; }
      if (file === 'src-tauri/installer-hooks.nsh' || /^src-tauri\/(tauri(?:\.[a-z-]+)?\.conf\.json|capabilities\/.+\.json)$/.test(file)) {
        core(); ui();
        continue;
      }
      const match = file.match(/^plugins\/(terminal|files|network-proxy|system-status|docker|mcp)\/(.+)$/);
      if (match) {
        const [, name, relative] = match;
        if(['terminal','files','system-status'].includes(name))plan.communication=true;
        plan.scripts = true;
        integration.add(name);
        if (name === 'terminal') plan.terminalInput = true;
        if (!/^(ui\/|ui-src\/|release\.json$)/.test(relative)) plugin(name);
        continue;
      }
      const platform = file.match(/^src-tauri\/src\/desktop_files\/(windows|linux|macos)\.rs$/);
      if (platform) {
        core(allTargets.filter(t => t.startsWith(`${platform[1]}-`)));
        integration.add('files');
        continue;
      }
      if (file === 'src-tauri/src/desktop_open.rs') { core(); ui(); integration.add('files'); continue; }
      if (file === 'scripts/test-desktop-shell-ui.mjs') { ui(); continue; }
      if (file === 'src-tauri/tests/fixtures/native_pointer.rs') { core(['windows-x86_64', 'windows-aarch64']); ui(); plan.ssh = true; continue; }
      if (['src-tauri/src/network_metrics.rs', 'src-tauri/src/settings/declaration.rs'].includes(file)) {
        core(['linux-x86_64']); plan.scripts = true;
        if (file.includes('settings')) ui();
        continue;
      }
      if (/^src-tauri\/(src|tests)\/(connections|streams|plugins|session_exec|session_target|session_process|remote_execution|execution_output|content_export|core|lib|main|model|lifecycle|close_lifecycle|resource_tasks|resource_owner|platform|servers|workbench)(\/|\.|_)/.test(file)) {
        core(); ui();
        plan.ssh = plan.sharedClient = true;
        pluginNames.forEach(name => integration.add(name));
        continue;
      }
      if(file==='src-tauri/src/local_files.rs' || file.startsWith('src-tauri/src/remote_files/operations')) {core();ui();integration.add('files');integration.add('mcp');continue;}
      const service = file.match(/^src-tauri\/(src|tests)\/(network|terminal|remote_files|desktop_files)(\/|\.|_)/);
      if (service) {
        core(); ui();
        integration.add(service[2] === 'network' ? 'network-proxy' : service[2] === 'terminal' ? 'terminal' : 'files');
        continue;
      }
      if (/^src-tauri\/(src|tests)\/(weather|updates|update_network|desktop_updates|desktop_behavior|desktop_shell|desktop_startup|app_data|login_startup|settings|storage|windows|window_config|workspaces|component_ui|official_plugins)(\/|\.)/.test(file)) {
        core(); ui();
        continue;
      }
      if (/^scripts\/(select-checks|check-docs|cli-arguments|verified-download|core-release|release-metadata|collect-core|cargo-package|resolve-native-inputs|prepare-native-packages|run-ci-suite)\.test\.mjs$/.test(file) || /^scripts\/(select-checks|check-docs)\.mjs$/.test(file)) { plan.scripts = true; continue; }
      if (/^scripts\/(connection-tree|server-actions|server-copy|server-tags)\.test\.mjs$/.test(file)) { ui(); continue; }
      if(['scripts/component-workbench-fixture.mjs','scripts/directory-follow.test.mjs','scripts/test-directory-follow-integration.mjs'].includes(file)){communication();plan.scripts=true;integration.add('docker');continue;}
      if (file === 'scripts/fixtures/events.js') { plan.scripts = true; ['terminal', 'files', 'network-proxy'].forEach(name => integration.add(name)); continue; }
      if(file==='scripts/workbench-transfer-fixture.mjs'){ui();plan.communication=true;['terminal','files','system-status'].forEach(name=>integration.add(name));continue;}
      if (file === 'scripts/test-close-native.mjs' || file === 'scripts/native-pointer.ps1') { core(); ui(); plan.ssh = true; continue; }
      if (/^scripts\/test-network-netem\.mjs$/.test(file)) { plan.scripts = true; integration.add('network-proxy'); continue; }
      if (/^scripts\/(network-tools|network-presentation\.test|test-network-(ui|process|commands))\.mjs$/.test(file)) { plan.scripts = true; integration.add('network-proxy'); continue; }
      if (/^scripts\/test-system-status-(ui|package)\.mjs$/.test(file)) { plan.scripts = true; integration.add('system-status'); continue; }
      if (file==='scripts/fixtures/docker-tunnel-candidates.json'){plan.scripts=true;plugin('docker');plugin('network-proxy');integration.add('docker');integration.add('network-proxy');continue;}
      if (/^scripts\/docker-(presentation|port-presentation|logs|tree-layout)\.test\.mjs$/.test(file)) { plan.scripts = true; integration.add('docker'); continue; }
      if (/^scripts\/(docker-process|docker-logs-fixture|test-docker(?:-(ui|process|logs-process|package|ports-ui|tree-ui|native))?)\.mjs$/.test(file)) { plan.scripts = true; integration.add('docker'); continue; }
      if (/^scripts\/test-mcp(?:-(ui|process))?\.mjs$/.test(file) || file === 'src-tauri/tests/fixtures/mcp_flow.rs') { plan.scripts = true; core(['linux-x86_64']); integration.add('mcp'); continue; }
      if (file === 'src-tauri/tests/fixtures/docker_flow.rs') { core(['linux-x86_64']); integration.add('docker'); continue; }
      if (file === 'src-tauri/tests/fixtures/process_output_flow.rs') { core(); integration.add('docker'); integration.add('terminal'); continue; }
      const pluginUiTest = file.match(/^scripts\/test-(terminal|files)-ui\.mjs$/);
      if (/^scripts\/(test-file-editor-ui|file-editor-fixture)\.mjs$/.test(file)) { plan.scripts = true; integration.add('files'); continue; }
      if (pluginUiTest) { plan.scripts = true; integration.add(pluginUiTest[1]); continue; }
      if (file === 'scripts/test-terminal-shell.py') { plan.scripts = true; integration.add('terminal'); continue; }
      if (['scripts/test-terminal-input.mjs','scripts/test-terminal-startup-ui.mjs'].includes(file)) { plan.scripts = plan.terminalInput = true; continue; }
      if (/^scripts\/(terminal-reading\.test|test-terminal-reading-ui)\.mjs$/.test(file)) { plan.scripts = plan.terminalInput = true; continue; }
      if (/^scripts\/test-terminal-powershell(?:-pty)?\.mjs$/.test(file)) { plan.scripts = true; plugin('terminal');plan.desktop=plan.ssh=true;continue; }
      if (/^scripts\/(test-terminal-(history|search-ui)|benchmark-terminal-history|terminal-history\.test)\.mjs$/.test(file)) { plan.scripts = plan.terminalInput = true; continue; }
      if (/^scripts\/test-(logs-messages-ui|plugin-icons-ui|theme-ui|connection-ui|connection-end-ui|desktop-ui|desktop-shell-ui|application-settings-ui|production-ui|server-ui|settings-ui|workspace-ui|workbench-interactions|workbench-layout)\.mjs$/.test(file)) { ui(); continue; }
      plan.reasons.push(`Shared build input or unmapped path: ${file.replace(/[\r\n|`]/g, ' ')}`);
      full();
    }
    if (!plan.reasons.length) plan.reasons.push('Selected from changed components and native adapters');
  }

  const clientTarget = t => plan.sharedClient && (suite !== 'standard' || t.name === 'linux-x86_64');
  plan.plugins = [...plugins];
  plan.native = targets.filter(t => clientTarget(t) || coreTargets.has(t.name) || scriptTargets.has(t.name) || pluginNames.some(p => pluginTargets[p].has(t.name)))
    .map(t => {
      const row = { ...t, core: coreTargets.has(t.name), client: clientTarget(t), scripts: scriptTargets.has(t.name) };
      for (const name of pluginNames) row[name === 'network-proxy' ? 'network' : name === 'system-status' ? 'status' : name] = pluginTargets[name].has(t.name);
      // Core scopes share the existing full-core key; plugin-only jobs keep their small cache.
      row.workspaces = [row.core ? 'src-tauri -> target' : null, (row.core || row.client) ? 'crates/plugin-client -> target' : null,
        ...pluginNames.filter(p => row.core || pluginTargets[p].has(t.name)).map(p => `plugins/${p} -> target`)].filter(Boolean).join('\n');
      return row;
    });
  const business = { network: false, docker: integration.has('docker'), mcp: integration.has('mcp'), communication: plan.communication,
    terminal: integration.has('terminal'), files: integration.has('files'), status: integration.has('system-status') };
  plan.integration = [
    ...targets.filter(t => t.name.startsWith('linux-') && integration.has('network-proxy'))
      .map(t => ({ ...t, name: `network-${t.name}`, network: true, docker: false, mcp: false, communication: false, terminal: false, files: false, status: false })),
    ...(Object.values(business).some(Boolean) ? [{ ...targets[2], name: 'business-linux-x86_64', ...business }] : []),
  ];
  plan.browser ||= plan.terminalInput;
  plan.desktop ||= plan.ssh;
  if (suite === 'all') plan.workflow = true;
  plan.core = coreTargets.size > 0;
  plan.checks = plan.web || plan.scripts || plan.terminalInput || plan.sharedClient || plan.plugins.length > 0 || plan.core;
  return plan;
}

export function selectionSummary(plan) {
  return ['## Selected checks', '', ...plan.reasons.map(reason => `- ${reason}`), '',
    '| Scope | Selection |', '| --- | --- |',
    '| Documentation | Always: tracked Markdown structure and local file links |',
    `| Frontend / browser / scripts | ${[plan.web && 'Linux full UI + production build', plan.terminalInput && 'terminal input', plan.scripts && 'script tests', plan.workflow && 'actionlint'].filter(Boolean).join(', ') || 'Skipped'} |`,
    `| Plugin format | ${plan.plugins.join(', ') || 'Skipped'} |`,
    `| Native source tests | ${plan.native.map(t => `${t.name}: ${[t.core && 'core', t.client && 'plugin-client', t.terminal && 'terminal', t.files && 'files', t.network && 'network', t.status && 'system-status', t.docker && 'docker', t.mcp && 'mcp', t.scripts && 'scripts'].filter(Boolean).join(', ')}`).join('<br>') || 'Skipped'} |`,
    `| Normal integration | ${plan.integration.map(t => `${t.name}: ${[t.network && 'network', t.terminal && 'terminal', t.files && 'files', t.status && 'system-status', t.docker && 'docker',t.mcp && 'mcp',t.communication&&'component communication'].filter(Boolean).join(', ')}`).join('<br>') || 'Skipped'} |`,
    `| Windows desktop | ${plan.desktop ? [plan.ssh && 'native SSH', plan.windowsUi && 'manual full UI comparison'].filter(Boolean).join(' + ') : 'Skipped'} |`,
    `| Weak network | ${plan.netem ? 'Explicit manual netem: both native Linux targets' : 'Skipped; manual netem only, including for all'} |`, '',
    'Selections are not test results. Installed-package checks and published-package/upgrade verification remain independent.', ''].join('\n');
}

export function checkResults(needs) {
  const failures = [];
  if (needs.select?.result !== 'success') failures.push('select');
  const plan = JSON.parse(needs.select?.outputs?.plan || '{}');
  const valid = typeof plan.checks === 'boolean' && typeof plan.browser === 'boolean' && typeof plan.desktop === 'boolean' && typeof plan.netem === 'boolean'
    && Array.isArray(plan.native) && Array.isArray(plan.integration) && Array.isArray(plan.plugins);
  if (!valid) failures.push('selection output');
  const expected = { checks: plan.checks, browser: plan.browser, network: plan.integration?.length > 0, desktop: plan.desktop, native: plan.native?.length > 0, netem: plan.netem };
  const lines = ['## Executed job results', '', '| Job | Result |', '| --- | --- |'];
  for (const [job, selected] of Object.entries(expected)) {
    const result = needs[job]?.result || 'missing';
    lines.push(`| ${job} | ${result}${selected ? '' : ' (not selected)'} |`);
    if ((selected && result !== 'success') || (!selected && result !== 'skipped')) failures.push(job);
  }
  return { summary: `${valid ? selectionSummary(plan) : ''}${lines.join('\n')}\n`, failures };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (process.argv[2] === 'report') {
    const result = checkResults(JSON.parse(process.env.CHECK_RESULTS));
    fs.appendFileSync(process.env.GITHUB_STEP_SUMMARY, result.summary);
    if (result.failures.length) throw new Error(`Required selected jobs did not pass: ${result.failures.join(', ')}`);
  } else {
    const event = JSON.parse(fs.readFileSync(process.env.GITHUB_EVENT_PATH, 'utf8'));
    const options = process.env.GITHUB_EVENT_NAME === 'workflow_dispatch' ? { suite: event.inputs?.suite || 'standard' }
      : changedFiles(process.env.GITHUB_EVENT_NAME, event);
    const plan = selectChecks(options.files || [], options);
    fs.appendFileSync(process.env.GITHUB_OUTPUT, `plan=${JSON.stringify(plan)}\nnative_matrix=${JSON.stringify({ include: plan.native.length ? plan.native : [targets[2]] })}\nintegration_matrix=${JSON.stringify({ include: plan.integration.length ? plan.integration : [targets[2]] })}\n`);
    fs.appendFileSync(process.env.GITHUB_STEP_SUMMARY, selectionSummary(plan));
  }
}
