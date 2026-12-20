// Only disposable keys. Never depend on the maintainer account's release key.
import test from "node:test";
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { mkdtempSync, readFileSync, unlinkSync, rmdirSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { initializeKey, readKey, checkKey, transferKey } from "./update-key.mjs";

test("Current-user protection, pinning and encrypted backup round trip", { skip: process.platform !== "win32" }, () => {
  const dir = mkdtempSync(join(tmpdir(), "firem-dpapi-"));
  const [file, pin, backup, restored] = ["test.dpapi", "pin.hex", "backup.pem", "restored.dpapi"].map(n => join(dir, n));
  const password = randomBytes(40);
  try {
    initializeKey(file, pin);
    assert.throws(() => initializeKey(file, pin), /replace/);
    const hex = readFileSync(pin, "utf8").trim();
    assert.match(hex, /^[0-9a-f]{64}$/);
    assert.equal(readFileSync(file).includes("BEGIN PRIVATE KEY"), false);
    assert.throws(() => checkKey(readKey(file), "00".repeat(32)), /mismatch/);
    transferKey("Backup", file, hex, backup, Buffer.from(password));
    assert.match(readFileSync(backup, "utf8"), /^-----BEGIN ENCRYPTED PRIVATE KEY-----/);
    assert.throws(() => transferKey("Restore", restored, hex, backup, randomBytes(40)));
    assert.throws(() => transferKey("Restore", restored, "00".repeat(32), backup, Buffer.from(password)), /mismatch/);
    assert.equal(existsSync(restored), false);
    transferKey("Restore", restored, hex, backup, Buffer.from(password));
    checkKey(readKey(restored), hex);
    assert.throws(() => transferKey("Restore", restored, hex, backup, Buffer.from(password)), /EEXIST/);
  } finally {
    password.fill(0);
    for (const f of [file, pin, backup, restored]) if (existsSync(f)) unlinkSync(f);
    rmdirSync(dir);
  }
});
