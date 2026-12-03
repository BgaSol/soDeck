import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { execFileSync, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { coreNames, sha256 } from "./core-artifacts.mjs";
import { assetRecord, nativeGithub, writeVerifiedDownload } from "./native-github.mjs";
import { tagCommit } from "./resolve-native-inputs.mjs";

export const repository = "BgaSol/soDeck", packageId = "BgaSol.SoDeck", manifestVersion = "1.28.0";
export const windowsTargets = { x64: "x86_64-pc-windows-msvc", arm64: "aarch64-pc-windows-msvc" };
const upstream = "microsoft/winget-pkgs";
const relativeDirectory = version => `manifests/b/BgaSol/SoDeck/${version}`;
const releaseUrl = tag => `https://github.com/${repository}/releases/tag/${tag}`;
const assetUrl = (tag, name) => `https://github.com/${repository}/releases/download/${tag}/${name}`;

export function wingetVersion(tag) {
  assert(/^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(tag ?? ""), "Provide an exact stable core tag: vX.Y.Z");
  return tag.slice(1);
}

export function previousCoreTag(releases, tag) {
  const parts = value => wingetVersion(value).split(".").map(Number);
  const compare = (left, right) => { const a = parts(left), b = parts(right); return a[0] - b[0] || a[1] - b[1] || a[2] - b[2]; };
  const tags = releases.filter(item => !item.draft && !item.prerelease && /^v\d+\.\d+\.\d+$/.test(item.tag_name)).map(item => item.tag_name).filter(value => compare(value, tag) < 0).sort(compare);
  assert(tags.length, "Provide an older published core tag for upgrade verification");
  return tags.at(-1);
}

export function releaseInstallers(release, tag, config) {
  const version = wingetVersion(tag);
  assert(release?.tag_name === tag && release.draft === false && release.prerelease === false && release.html_url === releaseUrl(tag), "Use the exact published stable core Release");
  assert.equal(config.version, version, "Core tag/source version mismatch");
  assert.equal(config.productName, "SoDeck");
  assert.equal(config.identifier, "com.bgasol.sodeck");
  assert.equal(config.bundle?.windows?.nsis?.installMode, "both", "Revalidate WinGet scopes after changing the installer");
  return Object.entries(windowsTargets).map(([architecture, target]) => {
    const name = coreNames(version, target).nsis[0];
    const matches = release.assets.filter(item => item.name === name);
    assert.equal(matches.length, 1, `Missing or duplicate installer: ${name}`);
    const asset = matches[0], record = assetRecord(asset, name);
    assert.equal(asset.browser_download_url, assetUrl(tag, name), "Installer must be the versioned official Release asset");
    return { architecture, target, ...record, url: asset.browser_download_url };
  });
}

// The small fixed manifest has no free-form YAML input or extra runtime dependency.
export function renderManifests(selection) {
  const { tag, version, installers } = selection;
  assert.equal(wingetVersion(tag), version);
  assert.deepEqual(installers.map(item => item.architecture), ["x64", "arm64"]);
  for (const item of installers) {
    assert.equal(item.url, assetUrl(tag, coreNames(version, windowsTargets[item.architecture]).nsis[0]));
    assert(/^[a-f0-9]{64}$/.test(item.sha256));
  }
  const header = type => `# yaml-language-server: $schema=https://aka.ms/winget-manifest.${type}.${manifestVersion}.schema.json\n\nPackageIdentifier: ${packageId}\nPackageVersion: ${version}\n`;
  const footer = type => `ManifestType: ${type}\nManifestVersion: ${manifestVersion}\n`;
  const nodes = installers.flatMap(item => ["user", "machine"].map(scope => `- Architecture: ${item.architecture}\n  Scope: ${scope}\n  InstallerUrl: ${item.url}\n  InstallerSha256: ${item.sha256.toUpperCase()}\n  InstallerSwitches:\n    Custom: /${scope === "user" ? "CurrentUser" : "AllUsers"}\n`)).join("");
  return {
    [`${packageId}.yaml`]: header("version") + "DefaultLocale: en-US\n" + footer("version"),
    [`${packageId}.installer.yaml`]: header("installer") + `InstallerType: nullsoft\nInstallerSwitches:\n  Silent: /S\n  SilentWithProgress: /S\n  Upgrade: /UPDATE\nUpgradeBehavior: install\nProductCode: SoDeck\nElevationRequirement: elevatesSelf\nInstallers:\n${nodes}` + footer("installer"),
    [`${packageId}.locale.en-US.yaml`]: header("defaultLocale") + `PackageLocale: en-US\nPublisher: bgasol\nPublisherUrl: https://github.com/BgaSol\nPublisherSupportUrl: https://github.com/${repository}/issues\nPackageName: SoDeck\nPackageUrl: https://github.com/${repository}\nLicense: Apache-2.0\nLicenseUrl: https://github.com/${repository}/blob/${tag}/LICENSE\nShortDescription: A cross-platform remote server workbench for operations.\nDescription: Manage remote server connections and use terminals, files, tunnels, system status, and Docker through separately installed plugins.\nMoniker: sodeck\nTags:\n- ssh\n- remote\n- server\n- terminal\nReleaseNotesUrl: ${releaseUrl(tag)}\nInstallationNotes: Business plugins are installed separately in SoDeck. Exit SoDeck before upgrading or uninstalling.\n` + footer("defaultLocale"),
    [`${packageId}.locale.zh-CN.yaml`]: header("locale") + `PackageLocale: zh-CN\nPublisher: bgasol\nPackageName: SoDeck\nLicense: Apache-2.0\nShortDescription: 面向运维人员的跨平台远程服务器工作台。\nDescription: 管理远程服务器连接，通过独立安装的插件使用终端、文件、网络隧道、系统状态和 Docker。\nReleaseNotesUrl: ${releaseUrl(tag)}\nInstallationNotes: 业务插件在 SoDeck 内独立安装。升级或卸载前请退出 SoDeck。\n` + footer("locale"),
  };
}

export async function originalPackageRun(api, source, id) {
  assert(/^[a-f0-9]{40}$/.test(source), "Invalid package source commit");
  if (id !== undefined) assert(/^[1-9]\d*$/.test(String(id)), "Invalid original package run ID");
  const runs = id ? [await api.get(`/actions/runs/${id}`)] : await api.list(`/actions/workflows/build.yml/runs?head_sha=${source}&status=completed`, "workflow_runs");
  const matching = [];
  for (const run of runs) {
    if (run.path !== ".github/workflows/build.yml" || run.status !== "completed" || run.head_sha !== source) continue;
    const jobs = await api.list(`/actions/runs/${run.id}/jobs?filter=latest`, "jobs");
    const names = ["windows-x86_64", "windows-aarch64", "linux-x86_64", "linux-aarch64", "macos-aarch64"];
    // Verification may have succeeded in a later reuse run; package provenance stays original.
    if (names.every(name => jobs.filter(job => job.name === name && job.conclusion === "success" && job.status === "completed").length === 1)) matching.push(run);
  }
  assert.equal(matching.length, 1, "Specify one original five-platform package run for this source; reuse/metadata-only runs are not package sources");
  return { id: matching[0].id, url: `https://github.com/${repository}/actions/runs/${matching[0].id}` };
}

export async function prepareWinget(api, tag, output, { packageRun, request = fetch } = {}) {
  assert.equal(api.repository, repository);
  const version = wingetVersion(tag);
  assert(!fs.existsSync(path.join(output, "selection.json")), "Use a fresh output directory, or validate the existing preparation");
  if (packageRun) assert(/^[1-9]\d*$/.test(String(packageRun)), "Invalid package run ID");
  const source = await tagCommit(api, tag);
  assert(source, "Published core source tag is missing");
  const [release, config] = await Promise.all([api.get(`/releases/tags/${tag}`), api.text("src-tauri/tauri.conf.json", source).then(JSON.parse)]);
  // Refresh the asset list instead of relying on the first Release response page.
  release.assets = await api.list(`/releases/${release.id}/assets`);
  const installers = releaseInstallers(release, tag, config);
  const run = await originalPackageRun(api, source, packageRun);
  const selection = { packageId, tag, version, source, releaseId: release.id, releaseUrl: release.html_url, packageRun: run, manifestVersion, installers };
  const directory = path.resolve(output, relativeDirectory(version)), downloads = path.resolve(output, "packages");
  fs.mkdirSync(directory, { recursive: true });
  for (const item of installers) {
    const file = path.join(downloads, item.name), signal = AbortSignal.timeout(120_000);
    const response = await request(item.url, { signal });
    if (!response.ok) { await response.body?.cancel(); throw new Error(`Installer download failed: HTTP ${response.status}`); }
    await writeVerifiedDownload(response, file, item, { signal });
  }
  const files = renderManifests(selection);
  for (const [name, contents] of Object.entries(files)) fs.writeFileSync(path.join(directory, name), contents);
  fs.writeFileSync(path.resolve(output, "selection.json"), JSON.stringify(selection, null, 2) + "\n");
  return selection;
}

export function validatePrepared(output) {
  const selection = JSON.parse(fs.readFileSync(path.join(output, "selection.json"), "utf8"));
  assert.equal(selection.packageId, packageId);
  assert.equal(selection.manifestVersion, manifestVersion);
  assert(/^[a-f0-9]{40}$/.test(selection.source));
  assert(Number.isSafeInteger(selection.releaseId) && selection.releaseId > 0);
  assert.equal(selection.releaseUrl, releaseUrl(selection.tag));
  assert(Number.isSafeInteger(selection.packageRun?.id) && selection.packageRun.id > 0);
  assert.equal(selection.packageRun.url, `https://github.com/${repository}/actions/runs/${selection.packageRun.id}`);
  const directory = path.resolve(output, relativeDirectory(selection.version));
  const files = renderManifests(selection);
  assert.deepEqual(fs.readdirSync(directory).sort(), Object.keys(files).sort(), "Unexpected manifest files");
  for (const [name, contents] of Object.entries(files)) assert.equal(fs.readFileSync(path.join(directory, name), "utf8"), contents, `Prepared manifest changed: ${name}`);
  for (const item of selection.installers) {
    assert.equal(item.name, coreNames(selection.version, item.target).nsis[0]);
    assert.equal(item.target, windowsTargets[item.architecture]);
    const file = path.join(output, "packages", item.name);
    assert.equal(fs.statSync(file).size, item.size);
    assert.equal(sha256(file), item.sha256, `Prepared installer changed: ${item.name}`);
  }
  return { selection, directory, files };
}

export function validateNativeReports(output) {
  const { selection } = validatePrepared(output), selectionSha256 = sha256(path.join(output, "selection.json"));
  const { selection: baseline } = validatePrepared(path.join(output, "baseline"));
  assert.equal(previousCoreTag([{ tag_name: baseline.tag }], selection.tag), baseline.tag);
  for (const architecture of Object.keys(windowsTargets)) {
    const report = JSON.parse(fs.readFileSync(path.join(output, "reports", `${architecture}.json`), "utf8"));
    assert(report.passed && report.defaultInstall && report.architecture === architecture && report.source === selection.source && report.version === selection.version && report.selectionSha256 === selectionSha256 && report.baselineTag === baseline.tag && report.baselineSelectionSha256 === sha256(path.join(output, "baseline/selection.json")), `Missing or mismatched native ${architecture} verification`);
    assert.deepEqual(report.scopes.map(item => item.scope), ["user", "machine"]);
    for (const scope of report.scopes) for (const key of ["freshInstall", "manualInstallUpgrade", "wingetInstallUpgrade", "reinstall", "smoke", "uninstall", "dataPreserved", "autostartPreserved"]) assert.equal(scope[key], true, `${architecture}/${scope.scope}: incomplete ${key}`);
  }
}

export async function submissionState(api, selection, files, request = fetch, token) {
  const route = `/contents/${relativeDirectory(selection.version)}`;
  const existing = await api.get(route, true);
  if (existing) {
    assert.deepEqual(existing.map(item => item.name).sort(), Object.keys(files).sort(), "Upstream version has different manifest files");
    // The pinned submit tool adds a generator comment and writes CRLF; field order
    // already follows its serializer. Other upstream edits still require review.
    const normalize = text => text.replaceAll("\r\n", "\n").replace(/^# Created using wingetcreate [^\n]+\n/, "");
    for (const item of existing) assert.equal(normalize(await api.text(`${relativeDirectory(selection.version)}/${item.name}`, "master")), normalize(files[item.name]), "Upstream version differs; do not replace it");
    return { status: "merged", url: `https://github.com/${upstream}/tree/master/${relativeDirectory(selection.version)}` };
  }
  const query = `repo:${upstream} is:pr is:open "${packageId}" "${selection.version}" in:title`;
  const response = await request(`https://api.github.com/search/issues?q=${encodeURIComponent(query)}&per_page=100`, {
    headers: { Accept: "application/vnd.github+json", ...(token ? { Authorization: `Bearer ${token}` } : {}) }, signal: AbortSignal.timeout(120_000),
  });
  assert(response.ok, `Cannot check existing WinGet PRs: ${response.status}`);
  const result = await response.json();
  assert(!result.incomplete_results && result.total_count < 100, "Incomplete upstream PR search; do not submit");
  // Search tokenizes version numbers: only an exact ID/version pair counts.
  const matches = result.items.filter(item => item.title.includes(packageId) && new RegExp(`(?:^|[^0-9.])${selection.version.replaceAll(".", "\\.")}(?:$|[^0-9.])`).test(item.title));
  if (matches.length) throw new Error(`Existing WinGet PR requires inspection; do not duplicate: ${matches.map(item => item.html_url).join(", ")}`);
  return { status: "new" };
}

function run(command, args, env = process.env) {
  const result = spawnSync(command, args, { stdio: "inherit", windowsHide: true, timeout: 600_000, env });
  if (result.error) throw result.error;
  assert.equal(result.status, 0, `${path.basename(command)} failed: ${result.status}`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { values, positionals } = parseArgs({ allowPositionals: true, options: {
    tag: { type: "string" }, output: { type: "string", default: "artifacts/winget" }, "package-run": { type: "string" },
    "with-baseline": { type: "boolean", default: false }, "from-tag": { type: "string" },
  } });
  const [mode] = positionals;
  assert(positionals.length === 1 && ["prepare", "validate", "submit"].includes(mode), "Use prepare, validate or submit");
  if (process.env.GITHUB_REPOSITORY) assert.equal(process.env.GITHUB_REPOSITORY, repository);
  const output = path.resolve(values.output);
  if (mode === "prepare") {
    const token = process.env.GH_TOKEN || execFileSync("gh", ["auth", "token"], { encoding: "utf8", windowsHide: true }).trim();
    const api = nativeGithub(repository, token);
    // PRs only validate the current published package; publishing/recovery always pins a tag.
    const tag = values.tag || process.env.WINGET_TAG || (process.env.GITHUB_EVENT_NAME === "pull_request" ? (await api.get("/releases/latest")).tag_name : null);
    wingetVersion(tag);
    if (values["with-baseline"]) {
      const baseline = values["from-tag"] || previousCoreTag(await api.list("/releases"), tag);
      assert.equal(previousCoreTag([{ tag_name: baseline }], tag), baseline, "Baseline must be older than the candidate");
      await prepareWinget(api, baseline, path.join(output, "baseline"));
    }
    const selection = await prepareWinget(api, tag, output, { packageRun: values["package-run"] });
    if (process.env.GITHUB_OUTPUT) fs.appendFileSync(process.env.GITHUB_OUTPUT, `version=${selection.version}\ntag=${selection.tag}\n`);
    console.log(`Prepared ${packageId} ${selection.version}: source ${selection.source}; original packages ${selection.packageRun.url}`);
  } else {
    const { selection, directory, files } = validatePrepared(output);
    run(process.env.WINGET_EXE || "winget", ["validate", "--manifest", directory, "--disable-interactivity"]);
    if (mode === "submit") {
      validateNativeReports(output);
      const token = process.env.WINGET_CREATE_GITHUB_TOKEN;
      assert(token, "Set WINGET_CREATE_GITHUB_TOKEN before submitting the verified manifests");
      const api = nativeGithub(repository, token);
      const source = await tagCommit(api, selection.tag);
      assert.equal(source, selection.source, "Source tag changed after verification");
      const release = await api.get(`/releases/${selection.releaseId}`);
      release.assets = await api.list(`/releases/${selection.releaseId}/assets`);
      const config = JSON.parse(await api.text("src-tauri/tauri.conf.json", source));
      assert.deepEqual(releaseInstallers(release, selection.tag, config), selection.installers, "Release changed after verification");
      await originalPackageRun(api, source, selection.packageRun.id);
      const state = await submissionState(nativeGithub(upstream, token), selection, files, fetch, token);
      if (state.status === "merged") console.log(`Already merged: ${state.url}`);
      else {
        // Never retry this mutation automatically: an error can mean the PR was created.
        run(process.env.WINGETCREATE_EXE || "wingetcreate", ["submit", directory, "--prtitle", `New version: ${packageId} version ${selection.version}`, "--no-open"], { ...process.env, WINGET_CREATE_GITHUB_TOKEN: token });
      }
    }
    if (process.env.GITHUB_STEP_SUMMARY) fs.appendFileSync(process.env.GITHUB_STEP_SUMMARY, `\n${packageId} ${selection.version}: ${mode} succeeded.\n\n- Release: ${selection.releaseUrl}\n- Source: ${selection.source}\n- Original packages: ${selection.packageRun.url}\n- Installers: ${selection.installers.map(item => `${item.name} SHA-256 ${item.sha256}`).join("; ")}\n\nSubmission is not confirmation of merge or source availability.\n`);
  }
}
