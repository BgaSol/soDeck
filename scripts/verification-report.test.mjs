import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { targets, sha256, coreNames, artifactMetadata } from "./core-artifacts.mjs";
import { rpmImages } from "./test-rpm-package.mjs";
import { verifyReports } from "./verification-report.mjs";
import { pluginArtifacts } from "./plugin-release.mjs";
test("release consumes five successful reports bound to the exact source and package bytes", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "sodeck-verification-test-"));
  const reports = path.join(root, "reports"); fs.mkdirSync(reports);
  const commit = "a".repeat(40), config = { id: "sodeck.terminal", version: "1.2.3", apiVersion: "1" };
  const write = (file, value) => fs.writeFileSync(file, JSON.stringify(value));
  try {
    for (const target of targets) {
      const file = target + ".zip"; fs.writeFileSync(path.join(root, file), target);
      const item = { ...config, target, commit, file, size: Buffer.byteLength(target), sha256: sha256(path.join(root, file)) };
      write(path.join(root, `plugin-${target}.json`), item);
      write(path.join(reports, `terminal-${target}.json`), { ...item, passed: true });
    }
    assert.equal(pluginArtifacts(root, config, commit).length, 5);
    verifyReports("terminal", root, reports, commit);
    assert.throws(() => pluginArtifacts(root, config, "b".repeat(40)), /source/);
    const resultFile = path.join(reports, `terminal-${targets[0]}.json`), result = JSON.parse(fs.readFileSync(resultFile));
    write(resultFile, { ...result, passed: false }); assert.throws(() => verifyReports("terminal", root, reports, commit), /failed/);
    write(resultFile, result); fs.writeFileSync(path.join(root, targets[0] + ".zip"), "changed");
    assert.throws(() => verifyReports("terminal", root, reports, commit), /bytes/);
    assert.throws(() => pluginArtifacts(root, config, commit), /bytes/);
    fs.rmSync(resultFile); assert.throws(() => verifyReports("terminal", root, reports, commit));
  } finally { assert.equal(path.dirname(root), os.tmpdir()); fs.rmSync(root, { recursive: true, force: true }); }
});

test("RPM reports require the native image, package identity, exact bytes and every installation receipt", t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "sodeck-rpm-report-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const reports = path.join(root, "reports"); fs.mkdirSync(reports);
  const commit = "a".repeat(40), version = "2.14.0";
  for (const target of targets) {
    const directory = path.join(root, target); fs.mkdirSync(directory);
    const names = coreNames(version, target, "1");
    for (const file of Object.values(names).flat()) fs.writeFileSync(path.join(directory, file), file);
    const metadata = artifactMetadata(directory, version, target, commit, "1");
    fs.writeFileSync(path.join(directory, "core-artifact.json"), JSON.stringify(metadata));
    const rpm = names.rpm ? { file: names.rpm[0], sha256: sha256(path.join(directory, names.rpm[0])), target, version, release: "1",
      image: rpmImages[target], fedora: "44", passed: true, installed: true, linked: true, resources: true, launched: true,
      reinstalled: true, persisted: true, uninstalled: true, dataRetained: true } : undefined;
    fs.writeFileSync(path.join(reports, `core-${target}.json`), JSON.stringify({ ...metadata, passed: true, rpm }));
  }
  verifyReports("core", root, reports, commit);
  const file = path.join(reports, `core-${targets[2]}.json`), original = JSON.parse(fs.readFileSync(file));
  for (const mutate of [r => delete r.rpm, r => r.rpm.image = rpmImages[targets[3]], r => r.rpm.sha256 = "b".repeat(64),
    r => r.rpm.target = targets[3], r => r.rpm.passed = false,
    ...["installed", "linked", "resources", "launched", "reinstalled", "persisted", "uninstalled", "dataRetained"].map(field => r => r.rpm[field] = false)]) {
    const changed = structuredClone(original); mutate(changed); fs.writeFileSync(file, JSON.stringify(changed));
    assert.throws(() => verifyReports("core", root, reports, commit), /RPM verification/);
  }
});
