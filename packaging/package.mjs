import {
  createHash,
  createPublicKey,
  generateKeyPairSync,
  sign,
  verify,
} from "node:crypto";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  renameSync,
  writeFileSync,
} from "node:fs";
import { readKey } from "./update-key.mjs";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { resolve, join, relative, isAbsolute, sep } from "node:path";

process.chdir(fileURLToPath(new URL("../", import.meta.url)));
const version = readFileSync("VERSION", "utf8").trim();
if (!readFileSync("crates/service/Cargo.toml","utf8").includes(`\nversion = "${version}"`)) throw Error("Service version mismatch");
if (!/^\d+\.\d+\.\d+(-[a-z0-9.-]+)?$/.test(version))
  throw Error("Invalid version");
const test = process.argv.includes("--test-key");
const preflight = process.argv.includes("--preflight");
if (process.argv.length > 3 || (process.argv.length === 3 && !test && !preflight))
  throw Error("Unknown packaging option");
if (test && !/-(dev|rc\.\d+)$/.test(version))
  throw Error("Test keys are forbidden on stable releases");
const keyPath = process.env.FIREM_SIGNING_KEY;
function updateKey() {
  if (!test && !keyPath) throw Error("Release signing key required");
  if (!test) {
    const path = relative(realpathSync("."), realpathSync(keyPath));
    if (!isAbsolute(path) && !path.startsWith(".." + sep))
      throw Error("Keep the release signing key outside the repository");
  }
  const key = test
    ? generateKeyPairSync("ed25519").privateKey
    : readKey(keyPath);
  if (key.asymmetricKeyType !== "ed25519")
    throw Error("Expected Ed25519 signing key");
  const pub = createPublicKey(key);
  const hex = Buffer.from(pub.export({ format: "jwk" }).x, "base64url").toString("hex");
  if (!test && process.env.FIREM_UPDATE_PUBLIC_KEY?.toLowerCase() !== hex)
    throw Error("FIREM_UPDATE_PUBLIC_KEY must match the release signing key");
  return { key, pub, hex };
}

const projectPin = readFileSync("packaging/update-public-key.hex", "utf8").trim();
const dist = resolve("target/distribution");
const release = join(dist, "signed", version);
const childEnv = Object.fromEntries(Object.entries(process.env)
  .filter(([name]) => name.toUpperCase() !== "FIREM_SIGNING_KEY"));
if (preflight) {
  const checks = {
    updateKeyPair: false,
    projectPin: false,
    versionAvailable: !existsSync(release),
    ...JSON.parse(execFileSync("pwsh.exe",
      ["-NoProfile", "-File", "packaging/signing-preflight.ps1"],
      { env: childEnv, encoding: "utf8" })),
  };
  try {
    const { hex } = updateKey();
    checks.updateKeyPair = true;
    checks.projectPin = hex === projectPin;
  } catch { /* Never include private paths or provider errors in the report. */ }
  const ready = Object.values(checks).every(value => value === true);
  console.log(JSON.stringify({ version, ready, checks }, null, 2));
  process.exit(ready ? 0 : 2);
}
const { key, pub, hex } = updateKey();
if (!test && hex !== projectPin) throw Error("Release signing key does not match the FIREM public key");
const env = {
  ...childEnv,
  FIREM_UPDATE_PUBLIC_KEY: hex,
  FIREM_SIGNING_MODE: test ? "test" : "release",
};
if (!test && existsSync(release)) throw Error("Signed version already exists");
mkdirSync(dist, { recursive: true });
const staging = mkdtempSync(resolve("target/package-"));
const options = [
  "-NoProfile",
  "-File",
  "packaging/build.ps1",
  "-Version",
  version,
  "-OutputDirectory",
  staging,
];
if (test)
  console.warn("Test build with a one-time update key, no publisher signature");
else options.push("-ReleaseSigning");
execFileSync("pwsh.exe", options, { env, stdio: "inherit" });
const artifacts = [];
for (const suffix of ["portable.zip", "setup.exe"]) {
  const filename = "FIREM-" + version + "-" + suffix;
  const path = join(staging, filename);
  const data = readFileSync(path);
  const sha256 = createHash("sha256").update(data).digest("hex");
  const body = Buffer.from(
    JSON.stringify({
      filename,
      version,
      platform: "windows-x86_64",
      sha256,
      size: data.length,
    }),
  );
  const signature = sign(null, body, key);
  if (!verify(null, body, pub, signature))
    throw Error("Detached signature verification failed");
  writeFileSync(path + ".sig", Buffer.concat([signature, body]), {
    flag: "wx",
  });
  artifacts.push(filename, filename + ".sig");
  console.log(filename, sha256);
}
execFileSync("pwsh.exe", [
  "-NoProfile", "-File", "packaging/verify-staged.ps1", "-Stage", staging,
  ...(test ? ["-TestKey"] : []),
], { env, stdio: "inherit" });
// Publish production releases as a single directory only after every signature passes.
if (test) {
  for (const file of artifacts)
    renameSync(join(staging, file), join(dist, file));
} else {
  mkdirSync(join(dist, "signed"), { recursive: true });
  renameSync(staging, release);
  console.log("Signed artifacts", release);
}
