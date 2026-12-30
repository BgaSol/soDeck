import fs from 'node:fs';

export const pluginNames = ['terminal', 'files', 'network-proxy', 'system-status', 'docker', 'mcp'];
const communicating = ['terminal', 'files', 'system-status'];
const scripts = { scripts: true };
const ui = { ...scripts, web: true };
const sharedUi = { ...ui, terminalInput: true, integration: pluginNames };
const communication = { ...ui, communication: true, integration: [...communicating, 'docker'] };
const coreUi = { ...ui, core: true };
const linux = ['linux-x86_64'];
const docker = { ...scripts, integration: ['docker'] };
const files = { ...scripts, integration: ['files'] };
const mcp = { ...scripts, core: linux, integration: ['mcp'] };
export const fullScope = {
  ...sharedUi, core: true, sharedClient: true, hostScripts: true, ssh: true,
  communication: true, plugins: pluginNames,
};

const engineeringTests = new Set([
  'cli-arguments', 'verified-download', 'core-release', 'release-metadata', 'collect-core', 'cargo-package',
  'resolve-native-inputs', 'prepare-native-packages', 'run-ci-suite', 'build-boundary', 'configure-ubuntu-mirror',
  'desktop-open-targets', 'native-results', 'ui-trace', 'verification-report',
]);
const frontendTests = new Set([
  'connection-tree', 'server-actions', 'server-copy', 'server-tags', 'component-data',
  'datetime', 'panel-layout', 'plugin-icons', 'tab-navigation', 'update-notes',
]);
const dockerTests = new Set([
  'docker-presentation', 'docker-port-presentation', 'docker-logs', 'docker-tree-layout',
  'docker-resource-details', 'docker-view-refresh',
]);
const fileTests = new Set([
  'file-document-read', 'file-draft-sync', 'file-editor-process', 'file-editor-sdk', 'file-mounts', 'file-transfer',
]);
const browserEntries = new Set([
  'test-logs-messages-ui.mjs', 'test-plugin-icons-ui.mjs', 'test-theme-ui.mjs', 'test-connection-ui.mjs',
  'test-connection-end-ui.mjs', 'test-connection-configuration-ui.mjs', 'test-connection-prompts-ui.mjs',
  'test-desktop-ui.mjs', 'test-desktop-shell-ui.mjs', 'test-application-settings-ui.mjs', 'test-production-ui.mjs',
  'test-server-ui.mjs', 'test-settings-ui.mjs', 'test-workspace-ui.mjs', 'test-workbench-interactions.mjs',
  'test-workbench-layout.mjs', 'test-shell-navigation.mjs', 'fixtures/console-sync.js', 'test-localization-ui.mjs',
]);

function scriptScope(file) {
  if (file === 'test-cli-arguments.mjs') return fullScope;
  if (file === 'test-theme-tokens.mjs') return { ...ui, integration: ['system-status', 'docker'] };
  if (/^(winget-release(?:\.test)?\.mjs|winget-(tools|local-installer)\.ps1|test-winget-package\.mjs)$/.test(file)) return scripts;
  if (/^(smoke(?:\.test)?|core-artifacts|core-release|release-metadata|collect-core|resolve-native-inputs|prepare-native-packages|verification-report|test-core-package|test-rpm-package|test-macos-login-package)\.mjs$/.test(file)) return scripts;
  if (/^(upgrade-inputs|select-checks|check-scopes|check-docs)(?:\.test)?\.mjs$/.test(file)) return scripts;
  if (file.endsWith('.test.mjs')) {
    const name = file.slice(0, -'.test.mjs'.length);
    if (engineeringTests.has(name)) return scripts;
    if (frontendTests.has(name)) return ui;
    if (dockerTests.has(name)) return docker;
    if (fileTests.has(name)) return files;
    if (name === 'mcp-task-presentation') return mcp;
  }
  if (browserEntries.has(file)) return ui;
  if (file === 'benchmark-connection-catalog.mjs' || file === 'benchmark-core-logs.mjs') return ui;

  if (['component-workbench-fixture.mjs', 'directory-follow.test.mjs', 'test-directory-follow-integration.mjs'].includes(file)) return communication;
  if (file === 'fixtures/events.js') return { ...scripts, integration: ['terminal', 'files', 'network-proxy'] };
  if (file === 'workbench-transfer-fixture.mjs') return { ...ui, communication: true, integration: communicating };
  if (file === 'test-close-native.mjs' || file === 'native-pointer.ps1') return { ...coreUi, ssh: true };

  if (/^(network-tools|network-presentation\.test|test-network-(netem|ui|process|commands))\.mjs$/.test(file)) {
    return { ...scripts, integration: ['network-proxy'] };
  }
  if (/^test-system-status-(ui|package)\.mjs$/.test(file)) return { ...scripts, integration: ['system-status'] };
  if (file === 'fixtures/docker-tunnel-candidates.json') {
    const consumers = ['network-proxy', 'docker'];
    return { ...scripts, plugins: consumers, integration: consumers };
  }
  if (/^(docker-process|docker-logs-fixture|test-docker(?:-(ui|process|logs-process|package|ports-ui|tree-ui|native))?)\.mjs$/.test(file)) return docker;
  if (/^test-mcp(?:-(ui|process|connections))?\.mjs$/.test(file)) return mcp;
  if (/^(test-files-(ui|process)|test-file-editor-ui|file-editor-fixture)\.mjs$/.test(file)) return files;
  if (file === 'test-terminal-ui.mjs' || file === 'test-terminal-shell.py') return { ...scripts, integration: ['terminal'] };
  if (/^test-terminal-powershell(?:-pty)?\.mjs$/.test(file)) return { ...scripts, plugins: ['terminal'], ssh: true };
  if (/^(test-terminal-(input|startup-ui|reading-ui|history|search-ui)|benchmark-terminal-history|terminal-(reading|history)\.test)\.mjs$/.test(file)) {
    return { ...scripts, terminalInput: true };
  }
}

function coreScope(file, targetNames) {
  if (file === 'tests/server_sharing.rs') return { ...coreUi, ssh: true };
  if (/^src\/(platform\/|validation\/|validation\.rs$)/.test(file)) return coreUi;
  if (/^(src|tests)\/commands(\/|\.)/.test(file)) {
    return { ...communication, core: true, sharedClient: true, plugins: ['terminal', 'docker'] };
  }
  if (/^(installer-hooks\.nsh|tauri(?:\.[a-z-]+)?\.conf\.json|capabilities\/.+\.json)$/.test(file)) return coreUi;

  const platform = file.match(/^src\/desktop_files\/(windows|linux|macos)\.rs$/);
  if (platform) return { core: targetNames.filter(t => t.startsWith(platform[1] + '-')), integration: ['files'] };
  if (file === 'src/desktop_open.rs') return { ...coreUi, integration: ['files'] };
  if (file === 'tests/fixtures/native_pointer.rs') return { ...ui, core: ['windows-x86_64', 'windows-aarch64'], ssh: true };
  if (file === 'tests/fixtures/mcp_flow.rs') return mcp;
  if (file === 'tests/fixtures/docker_flow.rs') return { core: linux, integration: ['docker'] };
  if (file === 'tests/fixtures/process_output_flow.rs') return { core: true, integration: ['docker', 'terminal'] };
  if (file === 'src/network_metrics.rs') return { ...scripts, core: linux };
  if (file === 'src/settings/declaration.rs') return { ...ui, core: linux };
  if (/^(src|tests)\/(connections|streams|plugins|session_exec|session_target|session_process|remote_execution|execution_output|content_export|core|lib|main|model|lifecycle|close_lifecycle|resource_tasks|resource_owner|platform|servers|workbench)(\/|\.|_)/.test(file)) {
    return { ...coreUi, ssh: true, sharedClient: true, integration: pluginNames };
  }
  if (file === 'src/local_files.rs' || file.startsWith('src/remote_files/operations')) {
    return { ...coreUi, integration: ['files', 'mcp'] };
  }
  const service = file.match(/^(src|tests)\/(network|terminal|remote_files|desktop_files)(\/|\.|_)/);
  if (service) {
    const plugin = { network: 'network-proxy', terminal: 'terminal', remote_files: 'files', desktop_files: 'files' };
    return { ...coreUi, integration: [plugin[service[2]]] };
  }
  if (/^(src|tests)\/(weather|updates|update_network|desktop_updates|desktop_behavior|desktop_shell|desktop_startup|app_data|login_startup|settings|storage|windows|window_config|workspaces|component_ui|official_plugins)(\/|\.)/.test(file)) return coreUi;
}

// Return only additions. Unrecognized paths are handled conservatively by the caller.
export function scopeForPath(file, targetNames) {
  if (file.endsWith('.md') || file.startsWith('docs/')) return {};
  if (/^src\/motion\.(js|d\.ts)$/.test(file)) return { ...sharedUi, plugins: pluginNames };
  if (file === 'src/dom-update.ts' || file === 'scripts/plugin-dom-assets.mjs') {
    const consumers = ['network-proxy', 'docker'];
    return { ...ui, plugins: consumers, integration: consumers };
  }
  if (['.github/workflows/winget.yml', '.github/workflows/build.yml'].includes(file)) return scripts;
  if (['src-tauri/tests/fixtures/release_upgrade.rs', 'scripts/test-release-upgrade.mjs', '.github/workflows/release-upgrade.yml'].includes(file)) {
    return { ...scripts, core: true };
  }
  if (['src/component-state.ts', 'packages/plugin-sdk/src/state.js', 'src-tauri/src/shared_state.rs',
    'scripts/test-component-communication.mjs', 'scripts/component-state.test.mjs', 'scripts/fixtures/shared-state.json'].includes(file) ||
    file.startsWith('src-tauri/src/shared_state/')) {
    return { ...communication, core: true, sharedClient: true, plugins: communicating };
  }
  if (file.startsWith('crates/plugin-protocol/') || file.startsWith('crates/plugin-client/') || file.startsWith('packages/plugin-sdk/')) return fullScope;
  if (['package.json', 'package-lock.json', '.node-version', 'rust-toolchain.toml', '.github/workflows/check.yml',
    'scripts/plugin-sdk-assets.mjs', 'scripts/test-openssh.mjs', 'scripts/package-plugin.mjs',
    'src-tauri/tests/fixtures/catalog.rs', 'src-tauri/tests/fixtures/plugin.rs'].includes(file)) return fullScope;
  if (file.startsWith('src-tauri/')) return coreScope(file.slice('src-tauri/'.length), targetNames);
  if (file.startsWith('scripts/')) return scriptScope(file.slice('scripts/'.length));
  if (file === 'src/clipboard.ts') return { ...sharedUi, core: true };
  if (/^src\/(ui\.css|themes\.css|text-menu\.|menu-position\.|font-loader\.)/.test(file) || file.startsWith('plugins/shared/')) return sharedUi;
  if (file.startsWith('src/')) return ui;
  if (file.startsWith('packages/file-editor/')) {
    const consumers = pluginNames.filter(name => {
      const manifest = new URL('../plugins/' + name + '/release.json', import.meta.url);
      const { build } = JSON.parse(fs.readFileSync(manifest, 'utf8'));
      if (build === undefined) return false;
      if (!build || typeof build !== 'object' || Array.isArray(build) ||
          (build.fileEditor !== undefined && typeof build.fileEditor !== 'boolean')) {
        throw new Error('Invalid plugins/' + name + '/release.json build.fileEditor flag');
      }
      return build.fileEditor === true;
    });
    if (!consumers.length) throw new Error('No build.fileEditor consumer for editor changes');
    return { ...scripts, plugins: consumers, integration: consumers };
  }
  const plugin = file.match(/^plugins\/([^/]+)\/(.+)$/);
  if (plugin && pluginNames.includes(plugin[1])) {
    const [, name, relative] = plugin;
    return {
      ...scripts, communication: communicating.includes(name), terminalInput: name === 'terminal',
      plugins: /^(ui\/|ui-src\/|release\.json$)/.test(relative) ? [] : [name], integration: [name],
    };
  }
}
