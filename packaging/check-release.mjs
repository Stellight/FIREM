// Recheck only a final, immutable signed release. No signing credentials required.
import { createHash, createPublicKey, verify } from "node:crypto";
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export function checkEnvelopes(stage, version, hex) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw Error("A stable VERSION is required");
  if (!/^[0-9a-f]{64}$/i.test(hex ?? "")) throw Error("Trusted FIREM_UPDATE_PUBLIC_KEY required");
  const key = createPublicKey({
    format: "jwk",
    key: { kty: "OKP", crv: "Ed25519", x: Buffer.from(hex, "hex").toString("base64url") },
  });
  const files = ["portable.zip", "setup.exe"].map(kind => "FIREM-" + version + "-" + kind);
  const names = files.flatMap(file => [file, file + ".sig"]);
  const entries = readdirSync(stage, { withFileTypes: true });
  if (entries.length !== names.length || entries.some(e => !e.isFile() || !names.includes(e.name)))
    throw Error("Unexpected release contents");
  return files.map(filename => {
    const path = join(stage, filename);
    const envelope = readFileSync(path + ".sig");
    const body = envelope.subarray(64);
    if (!body.length || envelope.length > 8192 || !verify(null, body, key, envelope.subarray(0, 64)))
      throw Error("Invalid release signature for " + filename);
    const data = readFileSync(path);
    const sha256 = createHash("sha256").update(data).digest("hex");
    // Require precisely the manifest emitted by package.mjs, including platform and version.
    const expected = JSON.stringify({ filename, version, platform: "windows-x86_64", sha256, size: data.length });
    if (!body.equals(Buffer.from(expected))) throw Error("Release manifest mismatch for " + filename);
    return { filename, sha256, size: data.length };
  });
}

if (pathToFileURL(process.argv[1]).href === import.meta.url) {
  process.chdir(fileURLToPath(new URL("../", import.meta.url)));
  const version = readFileSync("VERSION", "utf8").trim();
  const stage = resolve("target/distribution/signed", version);
  try {
    const files = checkEnvelopes(stage, version, process.env.FIREM_UPDATE_PUBLIC_KEY);
    const env = Object.fromEntries(Object.entries(process.env)
      .filter(([name]) => name.toUpperCase() !== "FIREM_SIGNING_KEY"));
    execFileSync("pwsh.exe", [
      "-NoProfile", "-File", "packaging/verify-staged.ps1", "-Stage", stage, "-PublicAudit",
    ], { env, stdio: ["ignore", "pipe", "inherit"] });
    console.log(JSON.stringify({ version, verified: true, files }, null, 2));
  } catch (error) {
    console.log(JSON.stringify({ version, verified: false, reason: error.message }, null, 2));
    process.exitCode = 2;
  }
}
