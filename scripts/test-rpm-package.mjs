import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { coreNames, sha256 } from "./core-artifacts.mjs";
import { verifyBinary } from "./verify-binary.mjs";

// Fedora 44 official native manifests, pinned independently for both Linux targets.
export const rpmImages = {
  "x86_64-unknown-linux-gnu": "registry.fedoraproject.org/fedora@sha256:60ab130c75f57f3e6d2120946f4d0ced31315877b2a7eaee2ee2da8a39d73fe1",
  "aarch64-unknown-linux-gnu": "registry.fedoraproject.org/fedora@sha256:137d3eb68f9eb500092733590e5989a0f3b6f2a14886b5c6dfb5c3d67dd4483d",
};
function run(command, args, options = {}) {
  const result = spawnSync(command, args, { encoding: "utf8", stdio: "inherit", timeout: 900_000, ...options });
  if (result.error) throw result.error;
  assert.equal(result.status, 0, `${command} failed: ${result.status}/${result.signal}\n${result.stderr ?? ""}`);
  return result.stdout?.trim();
}
const capture = (command, args) => run(command, args, { stdio: "pipe" });

export function validateRpmReport(report, metadata) {
  const name = coreNames(metadata.version, metadata.target, metadata.rpmRelease).rpm?.[0];
  const archive = metadata.files.find(item => item.name === name);
  assert(archive && report?.passed === true && report.file === name && report.sha256 === archive.sha256
    && report.target === metadata.target && report.version === metadata.version && report.release === metadata.rpmRelease
    && report.image === rpmImages[metadata.target] && report.fedora === "44", "RPM verification identity/source mismatch");
  for (const field of ["installed", "linked", "resources", "launched", "reinstalled", "persisted", "uninstalled", "dataRetained"]) {
    assert.equal(report[field], true, `RPM verification missing: ${field}`);
  }
}

export function verifyRpmPackage(metadata, input) {
  assert.equal(process.platform, "linux");
  assert.equal(metadata.target, `${process.arch === "arm64" ? "aarch64" : "x86_64"}-unknown-linux-gnu`);
  const root = process.cwd(), relative = path.relative(root, path.resolve(input));
  assert(relative && !relative.startsWith("..") && !path.isAbsolute(relative), "RPM inputs must be inside this checkout");
  const output = path.resolve("artifacts/verification/rpm", metadata.target);
  fs.mkdirSync(output, { recursive: true });
  const image = rpmImages[metadata.target];
  run("docker", ["run", "--rm", "--init", "--security-opt", "seccomp=unconfined",
    "--mount", `type=bind,src=${root},dst=/work,readonly`,
    "--mount", `type=bind,src=${path.dirname(process.execPath)},dst=/node,readonly`,
    "--mount", `type=bind,src=${output},dst=/results`, "--workdir", "/work", image,
    "sh", "-c", 'dnf -y install libstdc++ && exec /node/node "$@"', "rpm-verify",
    "scripts/test-rpm-package.mjs", "inside", `/work/${relative.split(path.sep).join("/")}`, metadata.target]);
  const report = JSON.parse(fs.readFileSync(path.join(output, "rpm.json"), "utf8"));
  validateRpmReport(report, metadata);
  return report;
}

function inside(input, target) {
  assert.equal(process.platform, "linux");
  assert.equal(target, `${process.arch === "arm64" ? "aarch64" : "x86_64"}-unknown-linux-gnu`);
  assert.equal(process.getuid(), 0, "RPM verification must start in a fresh isolated container");
  const metadata = JSON.parse(fs.readFileSync(path.join(input, target, "core-artifact.json"), "utf8"));
  const names = coreNames(metadata.version, target, metadata.rpmRelease);
  const archive = path.join(input, target, names.rpm[0]);
  const report = { file: names.rpm[0], sha256: sha256(archive), target, version: metadata.version,
    release: metadata.rpmRelease, image: rpmImages[target], fedora: capture("rpm", ["-E", "%fedora"]), passed: false };
  try {
    assert.equal(report.fedora, "44");
    const identity = capture("rpm", ["-qp", "--qf", "%{NAME} %{VERSION} %{RELEASE} %{ARCH}", archive]);
    assert.equal(identity, `so-deck ${metadata.version} ${metadata.rpmRelease} ${process.arch === "arm64" ? "aarch64" : "x86_64"}`);
    report.requires = capture("rpm", ["-qp", "--requires", archive]).split("\n");
    // Install the product before desktop test tools, so their dependencies cannot hide missing RPM requirements.
    run("dnf", ["-y", "install", archive]);
    report.installed = true;
    verifyBinary("/usr/bin/sodeck", target);
    const linked = capture("ldd", ["/usr/bin/sodeck"]);
    assert(!linked.includes("not found"), linked); report.linked = true;
    const installed = capture("rpm", ["-ql", "so-deck"]).split("\n");
    const desktop = installed.find(file => file.endsWith(".desktop"));
    assert(desktop && installed.some(file => file.includes("/icons/hicolor/") && file.endsWith(".png")));
    for (const name of ["LICENSE", "NOTICE"]) {
      const resource = installed.find(file => file.endsWith(`/${name}`));
      assert(resource && sha256(resource) === sha256(`/work/${name}`), `RPM resource missing or changed: ${name}`);
    }
    report.resources = true;
    run("dnf", ["-y", "install", "shadow-utils", "util-linux", "xorg-x11-server-Xvfb", "xorg-x11-xauth", "dbus-x11", "openbox", "xprop", "xdg-utils", "desktop-file-utils"]);
    run("desktop-file-validate", [desktop]);
    run("dbus-uuidgen", ["--ensure"]);
    run("useradd", ["--create-home", "sodeck-verify"]);
    const home = "/home/sodeck-verify", data = `${home}/data`;
    fs.mkdirSync(`${home}/runtime`, { mode: 0o700 }); fs.mkdirSync(data);
    run("chown", ["-R", "sodeck-verify:sodeck-verify", home]);
    function smoke(persisted = false) {
      run("runuser", ["-u", "sodeck-verify", "--", "env", `HOME=${home}`, `XDG_RUNTIME_DIR=${home}/runtime`,
        `SODECK_TEST_DATA_DIR=${data}`, `SODECK_WEATHER_REPORT_DIR=${home}/weather-reports`, "SODECK_PACKAGE_ONLY=1", "SODECK_TEST_LOGIN_RESTART=1", "SODECK_REQUIRE_DESKTOP_SHELL=1",
        `SODECK_EXPECT_TARGET=${target}`, `SODECK_EXPECT_CORE_VERSION=${metadata.version}`,
        `SODECK_TEST_UPDATE_BUNDLE=${path.join(input, target, names.appimage[0])}`, `SODECK_VERIFY_PERSISTED=${persisted ? "1" : "0"}`,
        "WEBKIT_DISABLE_DMABUF_RENDERER=1", "WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1",
        "dbus-run-session", "--", "xvfb-run", "-a", "sh", "scripts/linux-package-desktop.sh", "/node/node", "scripts/smoke.mjs", "/usr/bin/sodeck"]);
      fs.copyFileSync(`${data}/smoke-result.json`, `/results/${persisted ? "reinstalled" : "installed"}-smoke.json`);
      fs.cpSync(`${home}/weather-reports`, `/results/${persisted ? "reinstalled" : "installed"}-weather`, {recursive:true});
    }
    smoke(); report.launched = true;
    run("dnf", ["-y", "reinstall", archive]); report.reinstalled = true;
    smoke(true); report.persisted = true;
    run("dnf", ["-y", "remove", "so-deck"]);
    const query = spawnSync("rpm", ["-q", "so-deck"], { encoding: "utf8" });
    assert.equal(query.status, 1);
    assert(!fs.existsSync("/usr/bin/sodeck") && !fs.existsSync(desktop));
    report.uninstalled = true;
    assert(fs.existsSync(`${data}/smoke-result.json`)); report.dataRetained = true;
    report.passed = true;
    validateRpmReport(report, metadata);
  } catch (error) { report.error = String(error.stack ?? error); throw error; }
  finally { fs.writeFileSync("/results/rpm.json", JSON.stringify(report, null, 2) + "\n"); }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  assert.equal(process.argv[2], "inside", "Run RPM verification through test-core-package.mjs");
  inside(process.argv[3], process.argv[4]);
}
