import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { wingetVersion, releaseInstallers, prepareWinget, renderManifests, validatePrepared, submissionState, originalPackageRun, previousCoreTag, validateNativeReports } from "./winget-release.mjs";
import { sha256 } from "./core-artifacts.mjs";

const source = "a".repeat(40), tag = "v2.15.0";
const bytes = Buffer.from("synthetic installer"), digest = createHash("sha256").update(bytes).digest("hex");
function fixture(version = "2.15.0") {
  const fixtureTag = `v${version}`;
  const config = { version, productName: "SoDeck", identifier: "com.bgasol.sodeck", bundle: { windows: { nsis: { installMode: "both" } } } };
  const release = { id: 10, tag_name: fixtureTag, html_url: `https://github.com/BgaSol/soDeck/releases/tag/${fixtureTag}`, draft: false, prerelease: false, assets: ["x64", "arm64"].map((arch, index) => ({
    id: index + 1, name: `SoDeck_${version}_${arch}-setup.exe`, state: "uploaded", size: bytes.length, digest: `sha256:${digest}`,
    browser_download_url: `https://github.com/BgaSol/soDeck/releases/download/${fixtureTag}/SoDeck_${version}_${arch}-setup.exe`,
  })) };
  const run = { id: 12, path: ".github/workflows/build.yml", head_sha: source, status: "completed" };
  const jobs = ["windows-x86_64", "windows-aarch64", "linux-x86_64", "linux-aarch64", "macos-aarch64"].flatMap(name => [name, `verify-${name}`].map(name => ({ name, conclusion: "success", status: "completed" })));
  const api = {
    repository: "BgaSol/soDeck",
    async get(route) {
      if (route.startsWith("/git/ref/tags/")) return { object: { type: "commit", sha: source } };
      if (route.startsWith("/releases/tags/")) return release;
      if (route.startsWith("/actions/runs/")) return run;
      throw new Error(`Unexpected GET ${route}`);
    },
    async text(file, commit) { assert.equal(file, "src-tauri/tauri.conf.json"); assert.equal(commit, source); return JSON.stringify(config); },
    async list(route) {
      if (route.includes("/assets")) return release.assets;
      if (route.includes("/jobs")) return jobs;
      if (route.includes("/workflows/")) return [run];
      throw new Error(`Unexpected list ${route}`);
    },
  };
  return { config, release, api, jobs, run };
}
function directory(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "sodeck-winget-test-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  return root;
}

test("WinGet accepts only exact stable core versions", () => {
  assert.equal(wingetVersion(tag), "2.15.0");
  for (const value of [undefined, "latest", "2.15.0", "v02.15.0", "v2.15.0-beta", "plugin-files-v2.15.0", "v2.15.0\n"]) assert.throws(() => wingetVersion(value));
});

test("Native installation driver refuses non-hosted environments before changing anything", () => {
  const result = spawnSync(process.execPath, ["scripts/test-winget-package.mjs"], { encoding: "utf8", windowsHide: true, env: { ...process.env, GITHUB_ACTIONS: "false", RUNNER_ENVIRONMENT: "self-hosted" } });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /isolated GitHub-hosted Windows runner/);
});

test("Upgrade baseline uses numeric core versions and excludes plugins, drafts and prereleases", () => {
  const releases = ["v2.9.0", "v2.14.0", "v2.15.0", "plugin-files-v2.14.1", "v2.16.0"].map(tag_name => ({ tag_name }));
  releases.push({ tag_name: "v2.14.9", draft: true }, { tag_name: "v2.14.8", prerelease: true });
  assert.equal(previousCoreTag(releases, tag), "v2.14.0");
  assert.throws(() => previousCoreTag(releases, "v2.0.0"));
});

test("Release selection rejects drafts, plugin tags and different source identities", () => {
  const { release, config } = fixture();
  for (const patch of [{ draft: true }, { prerelease: true }, { tag_name: "plugin-files-v2.15.0" }, { html_url: "https://example.org/release" }]) assert.throws(() => releaseInstallers({ ...release, ...patch }, tag, config));
  for (const patch of [{ version: "2.16.0" }, { productName: "other" }, { identifier: "other" }, { bundle: {} }]) assert.throws(() => releaseInstallers(release, tag, { ...config, ...patch }));
});

test("Both Windows installers require unique official URLs, sizes and digests", () => {
  const { release, config } = fixture();
  assert.deepEqual(releaseInstallers(release, tag, config).map(item => item.architecture), ["x64", "arm64"]);
  assert.throws(() => releaseInstallers({ ...release, assets: release.assets.slice(0, 1) }, tag, config));
  assert.throws(() => releaseInstallers({ ...release, assets: [...release.assets, release.assets[0]] }, tag, config));
  for (const patch of [{ browser_download_url: "https://mirror.example.org/app.exe" }, { browser_download_url: "https://github.com/BgaSol/soDeck/releases/latest/download/app.exe" }, { size: 0 }, { digest: null }, { state: "new" }]) assert.throws(() => releaseInstallers({ ...release, assets: [{ ...release.assets[0], ...patch }, release.assets[1]] }, tag, config));
});

test("Original package provenance excludes skipped/reuse, failed and ambiguous runs", async () => {
  const { api, run, jobs } = fixture();
  assert.equal((await originalPackageRun(api, source)).id, run.id);
  jobs.find(job => job.name === 'verify-macos-aarch64').conclusion = 'failure';
  assert.equal((await originalPackageRun(api, source)).id, run.id, 'A later verified reuse must not replace original package provenance');
  jobs[0].conclusion = "skipped";
  await assert.rejects(originalPackageRun(api, source), /original five-platform/);
  jobs[0].conclusion = "failure";
  await assert.rejects(originalPackageRun(api, source));
  jobs[0].conclusion = "success";
  api.list = async route => route.includes("/jobs") ? jobs : [run, { ...run, id: 13 }];
  await assert.rejects(originalPackageRun(api, source));
  assert.equal((await originalPackageRun(api, source, "12")).id, 12);
  run.head_sha = "b".repeat(40);
  await assert.rejects(originalPackageRun(api, source, "12"));
});

test("Manifest preparation downloads real bytes and preserves four architecture/scope combinations", async t => {
  const root = directory(t), { api } = fixture();
  const selection = await prepareWinget(api, tag, root, { request: async () => new Response(bytes) });
  assert.equal(selection.source, source);
  assert.equal(selection.packageRun.id, 12);
  const { files } = validatePrepared(root), installer = files["BgaSol.SoDeck.installer.yaml"];
  assert.equal(Object.keys(files).length, 4);
  assert.equal((installer.match(/- Architecture:/g) ?? []).length, 4);
  assert.equal((installer.match(/Scope: user/g) ?? []).length, 2);
  assert.equal((installer.match(/Scope: machine/g) ?? []).length, 2);
  assert.equal((installer.match(/Custom: \/CurrentUser/g) ?? []).length, 2);
  assert.equal((installer.match(/Custom: \/AllUsers/g) ?? []).length, 2);
  assert(installer.includes("InstallerType: nullsoft\n") && installer.includes("Upgrade: /UPDATE\n"));
  assert(!installer.includes("RequireExplicitUpgrade"));
  assert(files["BgaSol.SoDeck.locale.en-US.yaml"].includes("Publisher: bgasol\n"));
  assert.throws(() => renderManifests({ ...selection, version: "2.16.0" }));
});

test("Manifest preparation fails on HTTP and content mismatch without producing a receipt", async t => {
  for (const response of [() => new Response("no", { status: 404 }), () => new Response("wrong")]) {
    const root = directory(t), { api } = fixture();
    await assert.rejects(prepareWinget(api, tag, root, { request: async () => response() }));
    assert(!fs.existsSync(path.join(root, "selection.json")));
  }
});

test("Submission input validation catches edited manifests, packages and unexpected files", async t => {
  const root = directory(t), { api } = fixture();
  await prepareWinget(api, tag, root, { request: async () => new Response(bytes) });
  const { directory: manifests } = validatePrepared(root);
  const file = path.join(manifests, "BgaSol.SoDeck.yaml"), original = fs.readFileSync(file);
  fs.appendFileSync(file, "# modified\n");
  assert.throws(() => validatePrepared(root), /changed/);
  fs.writeFileSync(file, original);
  fs.writeFileSync(path.join(manifests, "unexpected.yaml"), "x");
  assert.throws(() => validatePrepared(root), /Unexpected/);
  fs.unlinkSync(path.join(manifests, "unexpected.yaml"));
  fs.writeFileSync(path.join(root, "packages", "SoDeck_2.15.0_x64-setup.exe"), Buffer.alloc(bytes.length));
  assert.throws(() => validatePrepared(root), /installer changed/);
});

test("Submission requires both native reports bound to the exact candidate, baseline and complete scopes", async t => {
  const root = directory(t), { api } = fixture();
  await prepareWinget(api, tag, root, { request: async () => new Response(bytes) });
  await prepareWinget(fixture("2.14.0").api, "v2.14.0", path.join(root, "baseline"), { request: async () => new Response(bytes) });
  assert.throws(() => validateNativeReports(root));
  fs.mkdirSync(path.join(root, "reports"));
  const report = { passed: true, defaultInstall: true, source, version: "2.15.0", baselineTag: "v2.14.0", baselineSelectionSha256: sha256(path.join(root, "baseline/selection.json")), selectionSha256: sha256(path.join(root, "selection.json")), scopes: ["user", "machine"].map(scope => ({ scope, freshInstall: true, manualInstallUpgrade: true, wingetInstallUpgrade: true, reinstall: true, smoke: true, uninstall: true, dataPreserved: true, autostartPreserved: true })) };
  for (const architecture of ["x64", "arm64"]) fs.writeFileSync(path.join(root, "reports", `${architecture}.json`), JSON.stringify({ ...report, architecture }));
  validateNativeReports(root);
  fs.writeFileSync(path.join(root, "reports/arm64.json"), JSON.stringify({ ...report, architecture: "x64" }));
  assert.throws(() => validateNativeReports(root));
  fs.writeFileSync(path.join(root, "reports/arm64.json"), JSON.stringify({ ...report, architecture: "arm64", scopes: report.scopes.slice(0, 1) }));
  assert.throws(() => validateNativeReports(root));
  fs.writeFileSync(path.join(root, "reports/arm64.json"), JSON.stringify({ ...report, architecture: "arm64", selectionSha256: "0".repeat(64) }));
  assert.throws(() => validateNativeReports(root));
});

test("Already merged manifests are reused only when all contents agree", async () => {
  const { config, release } = fixture(), selection = { tag, version: "2.15.0", installers: releaseInstallers(release, tag, config) };
  const files = renderManifests(selection);
  const api = { get: async () => Object.keys(files).map(name => ({ name })), text: async file => files[path.basename(file)] };
  assert.equal((await submissionState(api, selection, files)).status, "merged");
  api.text = async file => ("# Created using wingetcreate 1.28.1.0\n" + files[path.basename(file)]).replaceAll("\n", "\r\n");
  assert.equal((await submissionState(api, selection, files)).status, "merged", "Pinned submit serializer comments and line endings must not create a false conflict");
  api.text = async () => "different upstream metadata";
  await assert.rejects(submissionState(api, selection, files), /differs/);
});

test("Existing PRs and incomplete or failed searches stop submission, with exact version matching", async () => {
  const api = { get: async () => null }, selection = { version: "2.15.0" };
  const response = items => async () => Response.json({ total_count: items.length, items });
  assert.equal((await submissionState(api, selection, {}, response([{ title: "New version: BgaSol.SoDeck 2.15.01" }]))).status, "new");
  await assert.rejects(submissionState(api, selection, {}, response([{ title: "New version: BgaSol.SoDeck version 2.15.0", html_url: "https://github.com/microsoft/winget-pkgs/pull/1" }])), /Existing WinGet PR/);
  await assert.rejects(submissionState(api, selection, {}, async () => new Response("error", { status: 500 })));
  await assert.rejects(submissionState(api, selection, {}, async () => Response.json({ incomplete_results: true, total_count: 0, items: [] })));
});
