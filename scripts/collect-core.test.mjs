import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { generate } from "./release-metadata.mjs";
import { coreNames, validateCoreArtifacts } from "./core-artifacts.mjs";

for (const target of ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"]) test(`collects native RPM and signature from standard Tauri output: ${target}`, () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "sodeck-rpm-collection-"));
  try {
    fs.mkdirSync(path.join(root, "src-tauri"));
    fs.writeFileSync(path.join(root, "src-tauri/tauri.conf.json"), JSON.stringify({ version: "2.14.0", bundle: { linux: { rpm: { release: "1" } } } }));
    const names = coreNames("2.14.0", target, "1");
    for (const [kind, files] of Object.entries(names)) {
      const source = path.join(root, `src-tauri/target/${target}/release/bundle`, kind);
      fs.mkdirSync(source, { recursive: true });
      for (const file of files) fs.writeFileSync(path.join(source, file), file);
    }
    const commit = "a".repeat(40);
    const result = spawnSync(process.execPath, [fileURLToPath(new URL("./collect-core.mjs", import.meta.url)), target], { cwd: root, encoding: "utf8", env: { ...process.env, GITHUB_SHA: commit } });
    assert.equal(result.status, 0, result.stderr);
    const verified = validateCoreArtifacts(path.join(root, "artifacts/core"), { id: "sodeck.core", version: "2.14.0", rpmRelease: "1" }, commit);
    assert.equal(verified.assets.length, 6);
    assert(verified.assets.some(file => file.endsWith(names.rpm[1])));
  } finally { fs.rmSync(root, { recursive: true, force: true }); }
});

test("macOS collected archives use the same versioned asset names as tauri-action", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "sodeck-collection-test-"));
  try {
    const target = "aarch64-apple-darwin";
    const source = path.join(root, `src-tauri/target/${target}/release/bundle/macos`);
    fs.mkdirSync(source, { recursive: true });
    fs.writeFileSync(path.join(root, "src-tauri/tauri.conf.json"), '{"version":"0.2.0"}');
    fs.writeFileSync(path.join(source, "SoDeck.app.tar.gz"), "app");
    fs.writeFileSync(path.join(source, "SoDeck.app.tar.gz.sig"), "signature");
    const dmg = path.join(root, `src-tauri/target/${target}/release/bundle/dmg`);
    fs.mkdirSync(dmg); fs.writeFileSync(path.join(dmg, "SoDeck_0.2.0_aarch64.dmg"), "installer");
    const result = spawnSync(process.execPath, [fileURLToPath(new URL("./collect-core.mjs", import.meta.url)), target], { cwd: root, encoding: "utf8", env: { ...process.env, GITHUB_SHA: "a".repeat(40) } });
    assert.equal(result.status, 0, result.stderr);
    const manifest = generate("core", { id: "sodeck.core", version: "0.2.0", tag: "v0.2.0", notes: "" }, path.join(root, "artifacts/core"));
    assert.match(manifest.platforms[target].url, /SoDeck_0.2.0_aarch64.app.tar.gz$/);
    assert.equal(manifest.platforms[target].signature, "signature");
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});
