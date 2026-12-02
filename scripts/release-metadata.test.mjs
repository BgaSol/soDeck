import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { currentPluginApi } from "./plugin-api-version.mjs";
import { checkTag, generate, pluginConfig, coreConfig } from "./release-metadata.mjs";

test("plugin build and release commands require an explicit plugin selection", () => {
  const env = { ...process.env };
  delete env.GITHUB_REF_NAME;
  delete env.GITHUB_REF_TYPE;
  delete env.GITHUB_OUTPUT;
  for (const [script, args] of [["package-plugin.mjs", []], ["release-metadata.mjs", ["--kind", "plugin"]]]) {
    const result = spawnSync(process.execPath, [fileURLToPath(new URL(script, import.meta.url)), ...args], { env, encoding: "utf8" });
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /Specify a plugin with --plugin/);
  }
  for (const plugin of ["terminal", "files", "network-proxy"]) {
    const config = pluginConfig(plugin);
    assert.equal(config.id, `sodeck.${plugin}`);
    checkTag(config, `plugin-${plugin}-v${config.version}`);
  }
});

test("component tags stay independent", () => {
  const config = { tag: "plugin-fixture-v1.2.3" };
  checkTag(config, "plugin-fixture-v1.2.3");
  assert.throws(() => checkTag(config, "v1.2.3"));
  assert.throws(() => checkTag(config, "plugin-files-v1.2.3"));
});
test("plugin manifest includes only packages with matching component, version and hash", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "sodeck-release-test-"));
  try {
    const config = { id: "test.fixture", version: "1.2.3", apiVersion: "1", tag: "plugin-fixture-v1.2.3", notes: "test fixture" };
    const archive = Buffer.from("plugin archive");
    fs.writeFileSync(path.join(root, "fixture.zip"), archive);
    const metadata = { id: config.id, version: config.version, apiVersion: "1", target: "aarch64-pc-windows-msvc", file: "fixture.zip", sha256: createHash("sha256").update(archive).digest("hex") };
    const file = path.join(root, "plugin-windows.json");
    fs.writeFileSync(file, JSON.stringify(metadata));
    const manifest = generate("plugin", config, root);
    assert.deepEqual(Object.keys(manifest.platforms), [metadata.target]);
    assert.match(manifest.platforms[metadata.target].url, /plugin-fixture-v1.2.3\/fixture.zip$/);
    fs.writeFileSync(path.join(root, "fixture.zip"), "corrupt");
    assert.throws(() => generate("plugin", config, root), /hash mismatch/);
  } finally { fs.rmSync(root, { recursive: true, force: true }); }
});
test("core manifests select signatures per native target and require the signed artifact", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "sodeck-core-release-test-"));
  try {
    const directory = path.join(root, "aarch64-apple-darwin"); fs.mkdirSync(directory);
    const config = { id: "sodeck.core", version: "1.0.0", tag: "v1.0.0", notes: "" };
    fs.writeFileSync(path.join(directory, "SoDeck.dmg"), "installer");
    assert.throws(() => generate("core", config, root), /Missing updater artifact/);
    fs.writeFileSync(path.join(directory, "SoDeck.app.tar.gz.sig"), "signature");
    assert.throws(() => generate("core", config, root), /Missing signed artifact/);
    fs.writeFileSync(path.join(directory, "SoDeck.app.tar.gz"), "app");
    assert.equal(generate("core", config, root).platforms["aarch64-apple-darwin"].signature, "signature");
  } finally { fs.rmSync(root, { recursive: true, force: true }); }
});
test("Linux core updates select AppImage signatures alongside DEB and legacy signatures", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "sodeck-linux-release-test-"));
  try {
    const directory = path.join(root, "aarch64-unknown-linux-gnu"); fs.mkdirSync(directory);
    for (const file of ["SoDeck.AppImage", "SoDeck.deb", "SoDeck.rpm", "SoDeck.AppImage.tar.gz"]) {
      fs.writeFileSync(path.join(directory, file), "package");
      fs.writeFileSync(path.join(directory, `${file}.sig`), `signature:${file}`);
    }
    const manifest = generate("core", { id: "sodeck.core", version: "1.0.0", tag: "v1.0.0", notes: "" }, root);
    assert.equal(manifest.platforms["aarch64-unknown-linux-gnu"].signature, "signature:SoDeck.AppImage");
    assert.match(manifest.platforms["aarch64-unknown-linux-gnu"].url, /SoDeck.AppImage$/);
  } finally { fs.rmSync(root, { recursive: true, force: true }); }
});

test("core update API metadata uses the canonical protocol version",()=>{ assert.equal(coreConfig().apiVersion,currentPluginApi()); });
