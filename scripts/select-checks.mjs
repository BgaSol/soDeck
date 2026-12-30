import fs from 'node:fs';
import { fullScope, pluginNames, scopeForPath } from './check-scopes.mjs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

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

function nativeRows(plan) {
  const rows = [];
  for (const target of targets) {
    const active = plan.suite !== 'standard' || target === linux;
    const row = { ...target, core: plan.coreTargets.includes(target.name), client: active && plan.sharedClient,
      scripts: plan.hostScripts && scriptHosts.includes(target.name) };
    for (const name of pluginNames) row[pluginField(name)] = active && plan.plugins.includes(name);
    if (!row.core && !row.client && !row.scripts && !(active && plan.plugins.length)) continue;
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

const flags = ['web', 'scripts', 'terminalInput', 'windowsUi', 'workflow', 'ssh', 'sharedClient', 'communication', 'netem', 'hostScripts'];

// Keep the requested components so a truncated matrix can be detected at report time.
function derivedChecks(plan) {
  const core = plan.coreTargets.length > 0;
  return {
    core, browser: plan.web || plan.terminalInput, desktop: plan.ssh || plan.windowsUi,
    checks: plan.web || plan.scripts || plan.terminalInput || plan.sharedClient || plan.plugins.length > 0 || core,
    native: nativeRows(plan), integration: integrationRows(new Set(plan.services), plan.communication),
  };
}

function scopeLabel(scope) {
  if (!scope) return 'Unmapped path (full coverage)';
  if (scope === fullScope) return 'Shared input (full coverage)';
  if (scope.plugins?.length) return 'Plugin source / build — ' + scope.plugins.join(', ');
  if (scope.core) return 'Core — ' + (scope.core === true ? 'all targets' : scope.core.join(', '));
  if (scope.integration?.length) return 'Integration — ' + scope.integration.join(', ');
  if (scope.web) return 'Frontend and browser';
  if (scope.terminalInput) return 'Terminal input and history';
  return scope.scripts ? 'Script tests' : 'Documentation';
}

function pathExample(file) {
  // Inline code prevents Markdown links or formatting in repository paths.
  const chars = Array.from(file.replace(/[\x00-\x1f|`\u2028\u2029]/g, ' '));
  return '`' + (chars.length > 120 ? chars.slice(0, 119).join('') + '…' : chars.join('')) + '`';
}

export function selectChecks(files, { suite, fallback } = {}) {
  const plan = Object.fromEntries(flags.map(flag => [flag, false]));
  const core = new Set(), plugins = new Set(), integration = new Set();
  function include(scope) {
    for (const flag of flags) plan[flag] ||= Boolean(scope[flag]);
    for (const name of scope.core === true ? targetNames : scope.core ?? []) core.add(name);
    for (const name of scope.plugins ?? []) plugins.add(name);
    for (const name of scope.integration ?? []) integration.add(name);
  }

  plan.reasons = [];
  plan.suite = suite ?? null;
  if (suite != null) {
    plan.reasons.push(`Manual suite: ${suite}`);
    include(manualScope(suite));
  } else if (fallback || !files.length) {
    plan.reasons.push(fallback || 'No changed files; use conservative coverage');
    include(fullScope);
    plan.workflow = true;
  } else {
    const groups = new Map();
    for (const file of files) {
      plan.workflow ||= /^\.github\/(workflows|actions)\//.test(file) && !file.endsWith('.md');
      const scope = scopeForPath(file, targetNames);
      include(scope ?? fullScope);
      const label = scopeLabel(scope);
      if (!groups.has(label)) groups.set(label, { count: 0, examples: [] });
      const group = groups.get(label);
      group.count++;
      if (group.examples.length < 3) group.examples.push(pathExample(file));
    }
    for (const [label, { count, examples }] of groups) {
      plan.reasons.push(`${label} (${count}) — ${examples.join(', ')}${count > examples.length ? ', …' : ''}`);
    }
  }

  plan.coreTargets = targetNames.filter(name => core.has(name));
  plan.plugins = pluginNames.filter(name => plugins.has(name));
  plan.services = pluginNames.filter(name => integration.has(name));
  if (plan.coreTargets.length !== core.size || plan.plugins.length !== plugins.size || plan.services.length !== integration.size) {
    throw new Error('Unrecognized check target or plugin in scope');
  }
  return { ...plan, ...derivedChecks(plan) };
}

function validatePlan(plan) {
  for (const key of flags) {
    if (typeof plan?.[key] !== 'boolean') throw new Error('Expected boolean for ' + key);
  }
  if (!Array.isArray(plan.reasons) || !plan.reasons.length || plan.reasons.some(reason => typeof reason !== 'string')) {
    throw new Error('Invalid selection reasons');
  }
  for (const [key, valid] of [['plugins', pluginNames], ['services', pluginNames], ['coreTargets', targetNames]]) {
    const names = plan[key];
    if (!Array.isArray(names) || new Set(names).size !== names.length || names.some(name => !valid.includes(name))) {
      throw new Error('Invalid or duplicate entry in ' + key);
    }
  }
  if (plan.suite !== null) {
    if (!plan.suite || !isDeepStrictEqual(plan, selectChecks([], { suite: plan.suite }))) throw new Error('Invalid manual suite plan');
  } else if (plan.netem || plan.windowsUi) {
    throw new Error('Manual diagnostic selected for automatic checks');
  }
  for (const [key, expected] of Object.entries(derivedChecks(plan))) {
    if (isDeepStrictEqual(plan[key], expected)) continue;
    const row = Array.isArray(expected) && expected.find((item, i) => !isDeepStrictEqual(plan[key]?.[i], item));
    throw new Error('Inconsistent ' + key + (row ? ' row ' + row.name : ''));
  }
}

// Actions needs a nonempty include even when the job condition skips an empty matrix.
const matrix = rows => ({ include: rows.length ? rows : [linux] });

export function selectionOutputs(plan) {
  validatePlan(plan);
  return { plan: JSON.stringify(plan), native_matrix: JSON.stringify(matrix(plan.native)),
    integration_matrix: JSON.stringify(matrix(plan.integration)) };
}

function readSelection(outputs) {
  function read(key) {
    try { return JSON.parse(outputs?.[key]); }
    catch { throw new Error('Missing or invalid JSON for ' + key); }
  }
  const plan = read('plan');
  validatePlan(plan);
  for (const key of ['native', 'integration']) {
    if (!isDeepStrictEqual(read(key + '_matrix'), matrix(plan[key]))) throw new Error('Mismatched ' + key + '_matrix');
  }
  return plan;
}

export function selectionSummary(plan) {
  const frontend = [plan.web && 'Linux full UI + production build', plan.terminalInput && 'terminal input and history',
    plan.scripts && 'script tests', plan.workflow && 'actionlint'].filter(Boolean);
  const desktop = [plan.ssh && 'native SSH', plan.windowsUi && 'manual full UI comparison'].filter(Boolean);
  const native = plan.native.map(row => {
    const tasks = [row.core && 'core', row.client && 'plugin-client',
      ...pluginNames.filter(name => row[pluginField(name)]), row.scripts && 'scripts'];
    return row.name + ': ' + tasks.filter(Boolean).join(', ');
  });
  const integrations = plan.integration.map(row => {
    const tasks = pluginNames.filter(name => row[pluginField(name)]);
    if (row.communication) tasks.push('component communication');
    return row.name + ': ' + tasks.join(', ');
  });
  return ['## Selected checks', '', ...plan.reasons.map(reason => '- ' + reason), '',
    '| Scope | Selection |', '| --- | --- |',
    '| Documentation | Always checks tracked Markdown and local file links |',
    `| Frontend / browser / scripts | ${frontend.join(', ') || 'No matching frontend or script checks'} |`,
    `| Plugin format | ${plan.plugins.join(', ') || 'No plugin source selected'} |`,
    `| Native source tests | ${native.join('<br>') || 'No native targets selected'} |`,
    `| Normal integration | ${integrations.join('<br>') || 'No business or network suite selected'} |`,
    `| Windows desktop | ${desktop.join(' + ') || 'No Windows SSH or manual UI check selected'} |`,
    `| Weak network | ${plan.netem ? 'Both native Linux targets' : 'Only the manual netem suite selects this check'} |`, '',
    'Job results appear separately. See the matrix jobs for individual steps. Package and upgrade checks run independently.', ''].join('\n');
}

export function checkResults(needs) {
  const failures = [];
  if (needs.select?.result !== 'success') failures.push('select');
  let plan;
  try { plan = readSelection(needs.select?.outputs); }
  catch (error) {
    failures.push('selection output');
    return { summary: `## Invalid selection output\n\n${error.message}\n`, failures };
  }
  const expected = { checks: plan.checks, browser: plan.browser, network: plan.integration.length > 0, desktop: plan.desktop, native: plan.native.length > 0, netem: plan.netem };
  const lines = ['## Executed job results', '', '| Job | Result |', '| --- | --- |'];
  for (const [job, selected] of Object.entries(expected)) {
    const result = needs[job]?.result || 'missing';
    lines.push(`| ${job} | ${result}${selected ? '' : ' (not selected)'} |`);
    if ((selected && result !== 'success') || (!selected && result !== 'skipped')) failures.push(job);
  }
  return { summary: `${selectionSummary(plan)}${lines.join('\n')}\n`, failures };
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
    const outputs = selectionOutputs(plan);
    fs.appendFileSync(process.env.GITHUB_OUTPUT, Object.entries(outputs).map(([key, value]) => `${key}=${value}\n`).join(''));
    fs.appendFileSync(process.env.GITHUB_STEP_SUMMARY, selectionSummary(plan));
  }
}
