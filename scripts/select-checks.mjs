import fs from 'node:fs';
import { fullScope, pluginNames, scopeForPath } from './check-scopes.mjs';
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

const targetNames = targets.map(t => t.name);
const scriptHosts = ['windows-x86_64', 'linux-x86_64', 'macos-aarch64'];
const linux = targets.find(t => t.name === 'linux-x86_64');
const pluginField = name => ({ 'network-proxy': 'network', 'system-status': 'status' })[name] ?? name;

function manualScope(suite) {
  switch (suite) {
    case 'all': return { ...fullScope, workflow: true };
    case 'standard': return {
      web: true, scripts: true, terminalInput: true, core: [linux.name], sharedClient: true,
      plugins: pluginNames, integration: ['network-proxy', 'system-status', 'docker', 'mcp'],
    };
    case 'desktop': return { ssh: true, windowsUi: true };
    case 'native-core': return { core: true, hostScripts: true };
    case 'network-plugin': return { plugins: ['network-proxy'] };
    case 'netem': return { netem: true };
    default: throw new Error(`Unknown check suite: ${suite}`);
  }
}

function nativeRows(core, plugins, plan, linuxOnly, hostScripts) {
  const rows = [];
  for (const target of targets) {
    const active = !linuxOnly || target === linux;
    const row = { ...target, core: core.has(target.name), client: active && plan.sharedClient,
      scripts: hostScripts && scriptHosts.includes(target.name) };
    for (const name of pluginNames) row[pluginField(name)] = active && plugins.has(name);
    if (!row.core && !row.client && !row.scripts && !(active && plugins.size)) continue;
    // Core scopes share the existing full-core key; plugin-only jobs keep their small cache.
    row.workspaces = [row.core && 'src-tauri -> target', (row.core || row.client) && 'crates/plugin-client -> target',
      ...pluginNames.filter(p => row.core || row[pluginField(p)]).map(p => `plugins/${p} -> target`)].filter(Boolean).join('\n');
    rows.push(row);
  }
  return rows;
}

function integrationRows(integration, communication) {
  const rows = [];
  if (integration.has('network-proxy')) {
    for (const target of targets.filter(t => t.name.startsWith('linux-'))) {
      rows.push({ ...target, name: 'network-' + target.name, network: true, docker: false, mcp: false,
        communication: false, terminal: false, files: false, status: false });
    }
  }
  const business = { network: false, docker: integration.has('docker'), mcp: integration.has('mcp'), communication,
    terminal: integration.has('terminal'), files: integration.has('files'), status: integration.has('system-status') };
  if (Object.values(business).some(Boolean)) rows.push({ ...linux, name: 'business-' + linux.name, ...business });
  return rows;
}

const flags = ['web', 'scripts', 'terminalInput', 'windowsUi', 'workflow', 'ssh', 'sharedClient', 'communication', 'netem'];

export function selectChecks(files, { suite, fallback } = {}) {
  const plan = Object.fromEntries(flags.map(flag => [flag, false]));
  const core = new Set(), plugins = new Set(), integration = new Set();
  let hostScripts = false;
  function include(scope) {
    for (const flag of flags) plan[flag] ||= Boolean(scope[flag]);
    for (const name of scope.core === true ? targetNames : scope.core ?? []) core.add(name);
    for (const name of scope.plugins ?? []) plugins.add(name);
    for (const name of scope.integration ?? []) integration.add(name);
    hostScripts ||= Boolean(scope.hostScripts);
  }

  plan.reasons = [];
  if (suite) {
    plan.reasons.push(`Manual suite: ${suite}`);
    include(manualScope(suite));
  } else if (fallback || !files.length) {
    plan.reasons.push(fallback || 'No changed files; use conservative coverage');
    include(fullScope);
  } else {
    for (const file of files) {
      plan.workflow ||= /^\.github\/(workflows|actions)\//.test(file) && !file.endsWith('.md');
      const scope = scopeForPath(file, targetNames);
      if (!scope) plan.reasons.push(`Shared build input or unmapped path: ${file.replace(/[\r\n|`]/g, ' ')}`);
      include(scope ?? fullScope);
    }
    if (!plan.reasons.length) plan.reasons.push('Selected from changed components and native adapters');
  }

  plan.plugins = pluginNames.filter(name => plugins.has(name));
  plan.native = nativeRows(core, plugins, plan, suite === 'standard', hostScripts);
  plan.integration = integrationRows(integration, plan.communication);
  plan.browser = plan.web || plan.terminalInput;
  plan.desktop = plan.ssh || plan.windowsUi;
  plan.core = core.size > 0;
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
