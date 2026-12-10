import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const [command, ...args] = process.argv.slice(2);
if (!command)
  throw new Error("Provide the packaged application or its launcher");

const directory =
  process.env.SODECK_TEST_DATA_DIR ||
  fs.mkdtempSync(path.join(os.tmpdir(), "sodeck-package-"));
function launch(persisted = false) {
  const report = path.join(directory, "smoke-result.json");
  fs.rmSync(report, { force: true });
  const failure = path.join(directory, "smoke-error.txt");
  fs.rmSync(failure, { force: true });
  const networkReport = path.join(directory, "network-smoke-result.json");
  fs.rmSync(networkReport, { force: true });
  const weatherReport = path.join(directory, 'weather-native.json');
  fs.rmSync(weatherReport, { force: true });
  const extra = ["--smoke-test", "--test-data-dir", directory];
  if(process.env.SODECK_TEST_LOGIN_START==='1'||process.env.SODECK_TEST_LOGIN_RESTART==='1')extra.push('--login-start');
  if(process.env.SODECK_TEST_LOGIN_RESTART==='1')extra.push('--startup-restart-test');
  if (process.env.SODECK_PACKAGE_ONLY === "1") extra.push("--package-only");
  if (process.env.SODECK_TEST_CLIPBOARD === "1") extra.push("--clipboard-test");
  if (process.env.SODECK_TEST_DESKTOP_FILES) extra.push("--desktop-files-test", path.resolve(process.env.SODECK_TEST_DESKTOP_FILES));
  if (process.env.SODECK_TEST_SSH_CONFIG) extra.push("--ssh-test-config", path.resolve(process.env.SODECK_TEST_SSH_CONFIG));
  if (process.env.SODECK_TEST_DESKTOP_OPEN) extra.push("--desktop-open-test", path.resolve(process.env.SODECK_TEST_DESKTOP_OPEN));
  if (persisted) extra.push("--verify-persisted");
  if (process.env.SODECK_TEST_UPDATE_BUNDLE) extra.push("--update-bundle-test", path.resolve(process.env.SODECK_TEST_UPDATE_BUNDLE));
  const result = spawnSync(command, [...args, ...extra], {
    stdio: "inherit",
    ...(process.platform === 'win32' ? { env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: path.join(directory, 'webview2') } } : {}),
    timeout: process.env.SODECK_TEST_NETWORK_PLUGIN ? 120_000 : process.env.SODECK_PACKAGE_ONLY === '1' || process.env.SODECK_TEST_TERMINAL_PLUGIN || process.env.SODECK_TEST_MACOS_LOGIN === '1' ? 90_000 : 30_000,
  });
  if(process.env.SODECK_TEST_LOGIN_RESTART==='1'&&result.status===0){const deadline=Date.now()+30000;while(!fs.existsSync(report)&&!fs.existsSync(failure)&&Date.now()<deadline)Atomics.wait(new Int32Array(new SharedArrayBuffer(4)),0,0,100);}
  if (fs.existsSync(failure)) {
    const log = path.join(directory, 'logs/current.jsonl');
    if (fs.existsSync(log)) {
      // Isolated smoke data only. Include the plugin's real error, not just the
      // host-side wait that noticed it, before the temporary directory is removed.
      const failures = fs.readFileSync(log, 'utf8').split('\n').filter(line => {
        try { const record = JSON.parse(line); return record.level === 'error' || record.level === 'warn'; } catch { return false; }
      });
      console.error(failures.slice(-10).join('\n'));
    }
    throw new Error(fs.readFileSync(failure, "utf8"));
  }
  if (result.error) throw result.error;
  if (result.status !== 0)
    throw new Error(
      `Packaged application failed: exit=${result.status}, signal=${result.signal}`,
    );
  if (
    !fs.existsSync(report) ||
    !JSON.parse(fs.readFileSync(report, "utf8")).completed || !(process.env.SODECK_PACKAGE_ONLY === "1" ? JSON.parse(fs.readFileSync(report, "utf8")).packageNative : JSON.parse(fs.readFileSync(report, "utf8")).workspaceNative)
    || (process.env.SODECK_TEST_SSH_CONFIG && !JSON.parse(fs.readFileSync(report, "utf8")).sshNative)
    || (process.env.SODECK_TEST_CLIPBOARD === "1" && !JSON.parse(fs.readFileSync(report, "utf8")).clipboardNative)
    || (process.env.SODECK_TEST_DESKTOP_FILES && !JSON.parse(fs.readFileSync(report, "utf8")).desktopFilesNative)
    || (process.env.SODECK_TEST_DESKTOP_OPEN && !JSON.parse(fs.readFileSync(report, "utf8")).desktopOpenNative)
    || (process.env.SODECK_TEST_NETWORK_PLUGIN && (!fs.existsSync(networkReport) || !JSON.parse(fs.readFileSync(networkReport, "utf8")).completed))
  )
    throw new Error(
      "Packaged application did not complete the current smoke-test protocol",
    );
  const actual = JSON.parse(fs.readFileSync(report, "utf8"));
  if(process.env.SODECK_TEST_LOGIN_RESTART==='1'&&Number.isInteger(actual.pid)){
    const deadline=Date.now()+10000;let running=true;
    while(running&&Date.now()<deadline){try{process.kill(actual.pid,0);Atomics.wait(new Int32Array(new SharedArrayBuffer(4)),0,0,50);}catch(error){if(error.code==='ESRCH')running=false;else throw error;}}
    if(running)throw Error('Replacement smoke process reported before completing exit');
  }
  if(process.env.SODECK_TEST_LOGIN_RESTART==='1'&&(!actual.desktopStartupNative||!actual.loginRegistrationIoNative||!actual.loginRestartNative))throw Error('Login startup, registration IO or replacement restart validation missing');
  if(process.env.SODECK_REQUIRE_DESKTOP_SHELL==='1' && !actual.desktopShellNative) throw new Error('Native tray/background package validation missing');
  if(process.env.SODECK_REQUIRE_DESKTOP_SHELL==='1' && actual.target==='aarch64-apple-darwin' && !actual.macosApplicationPolicyNative) throw new Error('Native macOS application policy validation missing');
  if(process.env.SODECK_PACKAGE_ONLY==='1' && !actual.pluginIconsNative) throw new Error('Native plugin icon package validation missing');
  if(process.env.SODECK_PACKAGE_ONLY==='1' && !actual.serverSharingNative) throw new Error('Native server sharing package validation missing');
  if(process.env.SODECK_PACKAGE_ONLY==='1' && !actual.logsMessagesNative) throw new Error('Native logs/messages package validation missing');
  if(process.env.SODECK_PACKAGE_ONLY==='1' && !actual.workbenchSelectionNative) throw new Error('Native workbench selection validation missing');
  if(process.env.SODECK_PACKAGE_ONLY==='1' && !actual.updatesNative) throw new Error('Native updates validation missing');
  if(process.env.SODECK_PACKAGE_ONLY==='1' && !actual.weatherAmbienceNative) throw new Error('Native weather ambience validation missing');
  if(process.env.SODECK_PACKAGE_ONLY==='1' && fs.existsSync(weatherReport)) {
    const target = actual.target;
    if(!/^[a-z0-9_-]+$/.test(target))throw new Error('Missing native weather target');
    const output=path.resolve(process.env.SODECK_WEATHER_REPORT_DIR || 'artifacts/verification');fs.mkdirSync(output,{recursive:true});
    fs.copyFileSync(weatherReport,path.join(output,`weather-${target}${persisted?'-reopen':''}.json`));
  }
  if(process.env.SODECK_PACKAGE_ONLY==='1' && (!actual.localizationMainWebViewNative || !actual.localizationMultiWindowNative)) throw new Error('Native initial language and two-window localization validation missing');
  if ((process.env.SODECK_EXPECT_CORE_VERSION && actual.version !== process.env.SODECK_EXPECT_CORE_VERSION)
      || (process.env.SODECK_EXPECT_TARGET && actual.target !== process.env.SODECK_EXPECT_TARGET))
    throw new Error(`Packaged application version/target mismatch: ${actual.version ?? "missing"} ${actual.target ?? "missing"}`);
}
try {
  launch(process.env.SODECK_VERIFY_PERSISTED === "1");
  // A file probe changes its provider to text during the first launch and cannot be replayed.
  if (process.env.SODECK_VERIFY_PERSISTED !== "1" && !process.env.SODECK_TEST_DESKTOP_FILES && !process.env.SODECK_TEST_DESKTOP_OPEN) launch(true);
  console.log(
    process.env.SODECK_PACKAGE_ONLY === "1"
      ? "Packaged app rendered, persisted isolated data, reopened and exited successfully."
      : process.env.SODECK_TEST_DESKTOP_FILES
      ? "Packaged app verified native file clipboard and exited successfully."
      : "Packaged app rendered, moved workspaces between native windows, closed secondary windows, saved catalog records, reopened persisted data and exited successfully.",
  );
} finally {
  // This path was created by mkdtemp in this process, never supplied by the user.
  // WebView2 may release its temporary file handles shortly after the app exits.
  if (!process.env.SODECK_TEST_DATA_DIR)
    fs.rmSync(directory, { recursive: true, force: true, maxRetries: 8, retryDelay: 250 });
}
