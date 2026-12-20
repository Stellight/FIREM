// Exercise rejection paths without contacting a timestamp server or accessing a real key.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { checkEnvelopes } from "./check-release.mjs";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { mkdtempSync, writeFileSync, unlinkSync, rmdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const cwd = fileURLToPath(new URL("../", import.meta.url));
const env = Object.fromEntries(
  Object.entries(process.env).filter(([k]) => !/^FIREM_/i.test(k)),
);
function rejects(cmd, args, reason) {
  const result = spawnSync(cmd, args, {
    cwd,
    env,
    encoding: "utf8",
    timeout: 15000,
  });
  assert.ifError(result.error);
  assert.notEqual(result.status, 0);
  assert.match(result.stderr.replace(/\x1B\[[0-9;]*m/g, ""), reason);
}
const pack = ["packaging/package.mjs"];
rejects(process.execPath, pack, /Release signing key required/);
rejects(process.execPath, [...pack, "--test-key", "--preflight"], /Unknown packaging option/);
function inspect() {
  const result = spawnSync(process.execPath, [...pack, "--preflight"], {
    cwd, env, encoding: "utf8", timeout: 20000,
  });
  assert.ifError(result.error);
  assert.equal(result.status, 2);
  assert.equal(result.stderr, "");
  assert.ok(!result.stdout.includes(dir));
  const report = JSON.parse(result.stdout);
  assert.equal(report.ready, false);
  assert.equal(report.checks.certificate, false);
  return report.checks;
}
const dir = mkdtempSync(join(tmpdir(), "firem-sign-"));
const file = join(dir, "test.pem");
try {
  assert.equal(inspect().updateKeyPair, false);
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  writeFileSync(file, privateKey.export({ type: "pkcs8", format: "pem" }), {
    mode: 0o600,
  });
  env.FIREM_SIGNING_KEY = file;
  env.FIREM_UPDATE_PUBLIC_KEY = "00".repeat(32);
  rejects(process.execPath, pack, /must match the release signing key/);
  assert.equal(inspect().updateKeyPair, false);
  env.FIREM_UPDATE_PUBLIC_KEY = Buffer.from(publicKey.export({ format: "jwk" }).x, "base64url").toString("hex");
  env.FIREM_TIMESTAMP_URL = "https://example.invalid";
  env.FIREM_SIGNTOOL = process.execPath;
  const report = inspect();
  assert.equal(report.updateKeyPair, true);
  assert.equal(report.projectPin, false);
  rejects(process.execPath, pack, /does not match the FIREM public key/);
  assert.equal(report.timestampUrl, true);
  assert.equal(report.signTool, false);
  delete env.FIREM_TIMESTAMP_URL;
  delete env.FIREM_SIGNTOOL;
  console.log("Read-only preflight, key matching, redaction and wrong SignTool rejection passed");
} finally {
  unlinkSync(file);
  rmdirSync(dir);
  delete env.FIREM_SIGNING_KEY;
}
const check = [
  "-NoProfile",
  "-Command",
  "$ErrorActionPreference='Stop'; . ./packaging/authenticode.ps1; Get-FiremSigningConfig",
];
rejects("pwsh.exe", check, /Set FIREM_CERT_THUMBPRINT/);
env.FIREM_CERT_THUMBPRINT = "0".repeat(40);
env.FIREM_TIMESTAMP_URL = "http://example.invalid";
rejects("pwsh.exe", check, /HTTPS RFC 3161/);
env.FIREM_TIMESTAMP_URL = "https://example.invalid";
rejects("pwsh.exe", check, /current code signing certificate/);
console.log(
  "Missing key, mismatched key, thumbprint, timestamp and certificate rejection passed",
);

// Exercise public-only checks on isolated synthetic artifacts, never executable files.
const bundle = mkdtempSync(join(tmpdir(), "firem-envelope-"));
const fixtures = [];
try {
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  const pinned = Buffer.from(publicKey.export({ format: "jwk" }).x, "base64url").toString("hex");
  const version = "1.0.0";
  const verify = () => checkEnvelopes(bundle, version, pinned);
  function put(name, data) {
    const path = join(bundle, name);
    writeFileSync(path, data, { flag: "wx" });
    fixtures.push(path);
  }
  for (const kind of ["setup.exe", "portable.zip"]) {
    const filename = "FIREM-" + version + "-" + kind;
    const data = Buffer.from("sample " + kind);
    const sha256 = createHash("sha256").update(data).digest("hex");
    const body = Buffer.from(JSON.stringify({
      filename, version, platform: "windows-x86_64", sha256, size: data.length,
    }));
    put(filename, data);
    put(filename + ".sig", Buffer.concat([sign(null, body, privateKey), body]));
  }
  assert.equal(verify().length, 2);
  assert.throws(() => checkEnvelopes(bundle, version + "-rc.14", pinned), /stable VERSION/);
  assert.throws(() => checkEnvelopes(bundle, version, "00".repeat(32)), /Invalid release signature/);
  writeFileSync(fixtures[0], "changed");
  assert.throws(verify, /manifest mismatch/);
  put("extra.txt", "unexpected");
  assert.throws(verify, /Unexpected release contents/);
  console.log("Independent release envelopes, stable version, key pinning, digest and file list passed");
} finally {
  for (const path of fixtures) unlinkSync(path);
  rmdirSync(bundle);
}
