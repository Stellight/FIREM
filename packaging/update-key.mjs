// Only run on the trusted local signing account. No plaintext private key in arguments, files or logs.
import { execFileSync } from "node:child_process";
import { createPrivateKey, createPublicKey, generateKeyPairSync, randomBytes, sign, verify } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

function dpapi(bytes, operation) {
  const shell = join(process.env.SystemRoot, "System32", "WindowsPowerShell", "v1.0", "powershell.exe");
  const command = `
    $ErrorActionPreference = 'Stop'
    Add-Type -AssemblyName System.Security
    $buffer = New-Object System.IO.MemoryStream
    [Console]::OpenStandardInput().CopyTo($buffer)
    $outputBytes = [Security.Cryptography.ProtectedData]::${operation}($buffer.ToArray(), $null, 'CurrentUser')
    [Console]::OpenStandardOutput().Write($outputBytes, 0, $outputBytes.Length)
  `;
  try {
    return execFileSync(shell, ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", command],
      { input: bytes, windowsHide: true, stdio: ["pipe", "pipe", "ignore"], timeout: 15000 });
  } catch {
    throw Error("Windows DPAPI failed. Use the original signing account and key.");
  }
}

export function readKey(file) {
  const bytes = readFileSync(file);
  const pem = file.toLowerCase().endsWith(".dpapi") ? dpapi(bytes, "Unprotect") : bytes;
  try { return createPrivateKey(pem); }
  finally { pem.fill(0); }
}

export function publicHex(key) {
  if (key.asymmetricKeyType !== "ed25519") throw Error("Expected Ed25519 signing key");
  return Buffer.from(createPublicKey(key).export({ format: "jwk" }).x, "base64url").toString("hex");
}

export function checkKey(key, pinned) {
  if (publicHex(key) !== pinned) throw Error("Update public key mismatch");
  const challenge = Buffer.concat([Buffer.from("FIREM key check\0"), randomBytes(32)]);
  if (!verify(null, challenge, createPublicKey(key), sign(null, challenge, key)))
    throw Error("Local update key self-test failed");
}

export function initializeKey(file, pin) {
  if (!file.endsWith(".dpapi") || existsSync(file) || existsSync(pin))
    throw Error("Refusing to replace signing material");
  const { privateKey } = generateKeyPairSync("ed25519");
  saveProtected(privateKey, file);
  const hex = publicHex(privateKey);
  checkKey(readKey(file), hex);
  writeFileSync(pin, hex + "\n", { flag: "wx" });
}

function saveProtected(privateKey, file) {
  const pem = Buffer.from(privateKey.export({ type: "pkcs8", format: "pem" }));
  try { writeFileSync(file, dpapi(pem, "Protect"), { flag: "wx", mode: 0o600 }); }
  finally { pem.fill(0); }
}

// Interactive, user-initiated export to an encrypted PKCS#8 file, or restore on a new PC.
export function transferKey(action, file, pin, backup, passphrase) {
  try {
    if (passphrase.length < 24) throw Error("Use a long, random backup password");
    const format = { type: "pkcs8", format: "pem", passphrase };
    if (action === "Backup") {
      const key = readKey(file);
      checkKey(key, pin);
      const encrypted = key.export({ ...format, cipher: "aes-256-cbc" });
      checkKey(createPrivateKey({ ...format, key: encrypted }), pin);
      writeFileSync(backup, encrypted, { flag: "wx", mode: 0o600 });
    } else if (action === "Restore") {
      const encrypted = readFileSync(backup, "utf8");
      if (!encrypted.startsWith("-----BEGIN ENCRYPTED PRIVATE KEY-----")) throw Error("Expected encrypted PKCS#8");
      const key = createPrivateKey({ ...format, key: encrypted });
      checkKey(key, pin);
      saveProtected(key, file);
      checkKey(readKey(file), pin);
    } else throw Error("Unknown key operation");
  } finally { passphrase.fill(0); }
}
