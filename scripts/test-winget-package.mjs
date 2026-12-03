// Installs and removes SoDeck only on a clean GitHub-hosted native Windows runner.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn, spawnSync } from "node:child_process";
import { sha256, cleanupWindowsUninstaller } from "./core-artifacts.mjs";
import { validatePrepared, windowsTargets } from "./winget-release.mjs";
import { verifyBinary } from "./verify-binary.mjs";

assert(process.platform === "win32" && process.env.GITHUB_ACTIONS === "true" && process.env.RUNNER_ENVIRONMENT === "github-hosted", "Run installation tests on an isolated GitHub-hosted Windows runner");
const architecture = process.arch === "arm64" ? "arm64" : "x64", target = windowsTargets[architecture];
const output = path.resolve(process.argv[2] || "artifacts/winget"), baselineOutput = path.join(output, "baseline");
const { selection, directory: manifests } = validatePrepared(output);
const { selection: baseline, directory: baselineManifests } = validatePrepared(baselineOutput);
const report = { architecture, target, version: selection.version, source: selection.source, baselineTag: baseline.tag, baselineSelectionSha256: sha256(path.join(baselineOutput, "selection.json")), selectionSha256: sha256(path.join(output, "selection.json")), toolCommit: process.env.GITHUB_SHA, passed: false, scopes: [] };
const winget = process.env.WINGET_EXE || "winget";
function run(command, args, env = {}) {
  // Keep WinGet attached to the runner console and preserve live diagnostics for shell stalls.
  const consoleCommand = command === winget;
  let observer;
  if (consoleCommand && ["install", "upgrade"].includes(args[0])) {
    const diagnostics = path.join(output, "reports", `${architecture}-local-installer`);
    fs.mkdirSync(diagnostics, { recursive: true });
    const ready = path.join(diagnostics, `${Date.now()}.ready`);
    observer = spawn("pwsh.exe", ["-NoProfile", "-NonInteractive", "-File", "scripts/winget-local-installer.ps1"], { windowsHide: true, stdio: "inherit", env: { ...process.env, SODECK_WINGET_DIAGNOSTICS: diagnostics, SODECK_WINGET_OUTPUT: output, SODECK_WINGET_ARCHITECTURE: architecture, SODECK_WINGET_READY: ready } });
    const deadline = Date.now() + 10_000;
    while (!fs.existsSync(ready) && Date.now() < deadline) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 50);
    if (!fs.existsSync(ready)) { observer.kill(); throw new Error("Isolated local-installer helper did not initialize"); }
    fs.unlinkSync(ready);
  }
  const result = spawnSync(command, args, { encoding: "utf8", windowsHide: !consoleCommand, stdio: consoleCommand ? "inherit" : "pipe", timeout: 120_000, maxBuffer: 8 * 1024 * 1024, env: { ...process.env, ...env } });
  observer?.kill();
  process.stdout.write(result.stdout || ""); process.stderr.write(result.stderr || "");
  if (result.error?.code === "ETIMEDOUT") {
    const snapshot = spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", "Get-CimInstance Win32_Process | Where-Object { $_.Name -match 'sodeck|webview2setup|SoDeck_.*setup|consent' } | Select-Object Name,ProcessId,ParentProcessId,CommandLine | ConvertTo-Json -Compress; Get-Process | Where-Object { $_.MainWindowTitle } | Select-Object ProcessName,MainWindowTitle | ConvertTo-Json -Compress"], { windowsHide: true, encoding: "utf8", timeout: 15000 });
    process.stderr.write(snapshot.stdout || snapshot.stderr || "");
  }
  if (result.error) throw result.error;
  assert.equal(result.status, 0, `${path.basename(command)} failed: ${result.status}`);
  return result.stdout;
}
const powershell = script => run("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", script]);
const registration = hive => {
  const value = powershell(`$ErrorActionPreference='Stop'; $key='${hive}:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\SoDeck'; try {Get-ItemProperty -LiteralPath $key -ErrorAction Stop | Select-Object DisplayName,Publisher,DisplayVersion,InstallLocation,CurrentUser,AllUsers | ConvertTo-Json -Compress} catch [System.Management.Automation.ItemNotFoundException] {} catch {Write-Error $_; exit 1}; exit 0`);
  return value.trim() ? JSON.parse(value) : null;
};
const modes = [
  { scope: "user", mode: "CurrentUser", hive: "HKCU", install: path.join(process.env.LOCALAPPDATA, "Programs", "SoDeck") },
  { scope: "machine", mode: "AllUsers", hive: "HKLM", install: path.join(process.env.ProgramW6432 || process.env.ProgramFiles, "SoDeck") },
];
// Refuse before any installation or system setting change, including the opposite scope.
for (const { hive, install } of modes) { assert.equal(registration(hive), null, "An existing SoDeck installation must not be touched"); assert(!fs.existsSync(install), "An existing SoDeck directory must not be touched"); }
assert.equal(powershell("@(Get-Process -Name sodeck -ErrorAction SilentlyContinue).Count").trim(), "0");
const defaultData = path.join(process.env.APPDATA, "com.bgasol.sodeck");
assert(!fs.existsSync(defaultData), "Use a clean user without existing SoDeck data");
const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "sodeck-winget-native-")));
const marker = path.join(defaultData, "winget-preserve-probe.txt");
fs.mkdirSync(defaultData, { recursive: true }); fs.writeFileSync(marker, "synthetic user data\n");
const sourceArgs = ["--accept-source-agreements", "--disable-interactivity", "--verbose-logs"];
function installArgs(manifest, scope, silent = false) {
  return ["install", "--manifest", manifest, "--scope", scope, "--architecture", architecture, "--accept-package-agreements", ...sourceArgs, ...(silent ? ["--silent"] : [])];
}
function checkRegistration(mode, version) {
  const entry = registration(mode.hive);
  assert(entry, "Missing SoDeck registration");
  assert.equal(entry.DisplayName, "SoDeck"); assert.equal(entry.Publisher, "bgasol"); assert.equal(entry.DisplayVersion, version);
  assert.equal(path.resolve(entry.InstallLocation.replaceAll('"', "")).toLowerCase(), mode.install.toLowerCase());
  assert.equal(entry[mode.mode], "1");
  assert.equal(registration(mode.hive === "HKCU" ? "HKLM" : "HKCU"), null, "Unexpected second installation scope");
}
function preserved() { assert.equal(fs.readFileSync(marker, "utf8"), "synthetic user data\n"); }
function uninstall(mode) {
  run(winget, ["uninstall", "--manifest", manifests, "--scope", mode.scope, "--silent", ...sourceArgs]);
  // NSIS can return from its launcher while the temporary uninstaller still runs.
  const deadline = Date.now() + 30_000;
  while ((fs.existsSync(path.join(mode.install, "sodeck.exe")) || registration(mode.hive)) && Date.now() < deadline) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 200);
  assert.equal(registration(mode.hive), null);
  assert(!fs.existsSync(path.join(mode.install, "sodeck.exe")));
  preserved();
}
try {
  run(winget, ["validate", "--manifest", manifests, "--disable-interactivity"]);
  run(winget, ["settings", "--enable", "LocalManifestFiles", "--disable-interactivity"]);
  try {
    run(winget, ["install", "--manifest", manifests, "--accept-package-agreements", ...sourceArgs]);
    const installed = modes.filter(mode => registration(mode.hive));
    assert.equal(installed.length, 1, "Default installation did not select one scope");
    checkRegistration(installed[0], selection.version);
    verifyBinary(path.join(installed[0].install, "sodeck.exe"), target);
    assert.equal(powershell("@(Get-Process -Name sodeck -ErrorAction SilentlyContinue).Count").trim(), "0", "Default unattended installation launched the app");
    report.defaultInstall = true; report.defaultScope = installed[0].scope;
  } finally {
    for (const mode of modes) if (registration(mode.hive)) uninstall(mode);
  }
  for (const mode of modes) {
    const result = { scope: mode.scope }, executable = path.join(mode.install, "sodeck.exe"), data = path.join(root, mode.scope);
    report.scopes.push(result);
    let installed = false;
    try {
      installed = true;
      run(winget, installArgs(manifests, mode.scope));
      checkRegistration(mode, selection.version);
      assert.equal(powershell("@(Get-Process -Name sodeck -ErrorAction SilentlyContinue).Count").trim(), "0", "Unattended installation launched the app");
      result.freshInstall = true;
      verifyBinary(executable, target);
      run(process.execPath, ["scripts/smoke.mjs", executable], { SODECK_TEST_DATA_DIR: data, SODECK_PACKAGE_ONLY: "1", SODECK_EXPECT_CORE_VERSION: selection.version, SODECK_EXPECT_TARGET: target });
      result.smoke = true;
      uninstall(mode); installed = false;
      for (const manual of [true, false]) {
        installed = true;
        if (manual) {
          const item = baseline.installers.find(item => item.architecture === architecture);
          run(path.join(baselineOutput, "packages", item.name), ["/S", `/${mode.mode}`]);
        } else run(winget, installArgs(baselineManifests, mode.scope, true));
        checkRegistration(mode, baseline.version);
        // Same synthetic setting as the production login-startup implementation.
        const startup = `"${executable}" --login-start`;
        powershell(`$ErrorActionPreference='Stop'; $key='HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run'; New-Item -Path $key -Force | Out-Null; New-ItemProperty -LiteralPath $key -Name 'com.bgasol.sodeck' -Value '${startup.replaceAll("'", "''")}' -PropertyType String -Force | Out-Null`);
        run(winget, ["upgrade", "--manifest", manifests, "--scope", mode.scope, "--architecture", architecture, "--silent", "--accept-package-agreements", ...sourceArgs]);
        checkRegistration(mode, selection.version); preserved();
        const actual = powershell("(Get-ItemProperty -LiteralPath 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run').'com.bgasol.sodeck'").trim();
        assert.equal(actual, startup, "Upgrade removed the user's login startup setting");
        run(process.execPath, ["scripts/smoke.mjs", executable], { SODECK_TEST_DATA_DIR: data, SODECK_PACKAGE_ONLY: "1", SODECK_VERIFY_PERSISTED: "1", SODECK_EXPECT_CORE_VERSION: selection.version, SODECK_EXPECT_TARGET: target });
        result[manual ? "manualInstallUpgrade" : "wingetInstallUpgrade"] = true;
        uninstall(mode); installed = false;
      }
      installed = true;
      run(winget, installArgs(manifests, mode.scope, true));
      checkRegistration(mode, selection.version); preserved();
      uninstall(mode); installed = false;
      Object.assign(result, { reinstall: true, uninstall: true, dataPreserved: true, autostartPreserved: true });
    } finally {
      if (installed && fs.existsSync(path.join(mode.install, "uninstall.exe"))) {
        run(path.join(mode.install, "uninstall.exe"), ["/S", `/${mode.mode}`, `_?=${mode.install}`]);
        assert.equal(registration(mode.hive), null);
        cleanupWindowsUninstaller(mode.install);
      }
    }
  }
  report.passed = true;
  report.localManifestSystemConfirmation = "The isolated local-manifest harness unblocks only the exact Release SHA-256 cache EXE; this does not verify source-install reputation or absence of OS prompts.";
} catch (error) {
  report.error = String(error.stack || error);
  // Compare the same verified bytes through the existing direct NSIS path; never treat this as a WinGet pass.
  if (!modes.some(mode => registration(mode.hive))) {
    const mode = modes[0], item = selection.installers.find(item => item.architecture === architecture);
    try {
      run(path.join(output, "packages", item.name), ["/S", "/CurrentUser"]);
      checkRegistration(mode, selection.version);
      report.directInstallerProbe = "passed";
    } catch (probeError) { report.directInstallerProbe = String(probeError); }
    finally {
      if (registration(mode.hive) && fs.existsSync(path.join(mode.install, "uninstall.exe"))) {
        run(path.join(mode.install, "uninstall.exe"), ["/S", "/CurrentUser", `_?=${mode.install}`]);
        cleanupWindowsUninstaller(mode.install);
      }
    }
  }
  throw error;
}
finally {
  try { run(winget, ["settings", "--disable", "LocalManifestFiles", "--disable-interactivity"]); }
  catch (error) { report.passed = false; report.cleanupError = String(error); process.exitCode = 1; }
  fs.mkdirSync(path.join(output, "reports"), { recursive: true });
  const diagnosticLogs = path.join(process.env.LOCALAPPDATA, "Packages/Microsoft.DesktopAppInstaller_8wekyb3d8bbwe/LocalState/DiagOutputDir");
  if (fs.existsSync(diagnosticLogs)) fs.cpSync(diagnosticLogs, path.join(output, "reports", `${architecture}-logs`), { recursive: true });
  fs.writeFileSync(path.join(output, "reports", `${architecture}.json`), JSON.stringify(report, null, 2) + "\n");
  assert.equal(path.dirname(root), fs.realpathSync(os.tmpdir()));
  fs.rmSync(root, { recursive: true, force: true, maxRetries: 8, retryDelay: 250 });
  // The startup marker and APPDATA probe live only on this disposable runner.
}
