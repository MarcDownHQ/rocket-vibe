import { test } from "node:test";
import assert from "node:assert/strict";
import { sweepVaults, vaultLock } from "../src/crypto/vault.ts";
import { all, purgeAccount, read, write, type Account } from "../src/store.ts";
import { memoryIndexedDB } from "./storage.ts";
globalThis.indexedDB = memoryIndexedDB();
const origin = "https://vibez.test";
Object.defineProperty(globalThis, "location", {
  value: { origin },
  configurable: true,
});
const held = new Set<string>(),
  requested: string[] = [];
type Grant = (lock: object | null) => Promise<unknown>;
Object.defineProperty(globalThis, "navigator", {
  value: {
    locks: {
      async request(
        name: string,
        options: { ifAvailable?: boolean } | Grant,
        work?: Grant,
      ) {
        const run = typeof options === "function" ? options : work!;
        requested.push(name);
        if (held.has(name)) {
          assert.equal(
            typeof options === "object" && options.ifAvailable,
            true,
          );
          return run(null);
        }
        held.add(name);
        try {
          return await run({});
        } finally {
          held.delete(name);
        }
      },
    },
  },
  configurable: true,
});
const scope = (user: string, device = "device") =>
  JSON.stringify([origin, "instance", "epoch", user, device]);
const account = (user: string): Account => ({
  key: "instance:epoch:" + user,
  instance: "instance",
  epoch: "epoch",
  session: {
    token: "token-" + user,
    user: { id: user, username: user, display_name: user },
    expires_at: "2099-01-01T00:00:00Z",
  },
});
async function vaults(): Promise<string[]> {
  const db = await new Promise<IDBDatabase>((resolve) => {
    const request = indexedDB.open("vibez-private", 1);
    request.onsuccess = () => resolve(request.result);
  });
  return new Promise((resolve) => {
    const keys: string[] = [],
      request = db.transaction("vaults").objectStore("vaults").openCursor();
    request.onsuccess = () => {
      const cursor = request.result;
      if (!cursor) return resolve(keys.sort());
      keys.push(String(cursor.key));
      cursor.continue();
    };
  });
}
async function seed(...scopes: string[]) {
  const db = await new Promise<IDBDatabase>((resolve) => {
    const request = indexedDB.open("vibez-private", 1);
    request.onupgradeneeded = () => {
      if (!request.result.objectStoreNames.contains("vaults"))
        request.result.createObjectStore("vaults");
    };
    request.onsuccess = () => resolve(request.result);
  });
  const existing = await vaults();
  await new Promise<void>((resolve) => {
    const tx = db.transaction("vaults", "readwrite");
    for (const value of existing) tx.objectStore("vaults").delete(value);
    for (const value of scopes) tx.objectStore("vaults").put({}, value);
    tx.oncomplete = () => resolve();
  });
}
test("signing out deletes every vault of the account, its legacy factor receipts and nothing else", async () => {
  const ana = account("ana");
  await seed(scope("ana"), scope("ana", "other"), scope("bob"));
  await write("accounts", ana.key, ana);
  await write("operations", ana.key + ":renew", { next_token: "n" });
  await write("operations", "factor:" + "a".repeat(64), { next_token: "f" });
  requested.length = 0;
  await purgeAccount(ana);
  assert.deepEqual(await vaults(), [scope("bob")]);
  assert.deepEqual(
    requested.sort(),
    [vaultLock(scope("ana")), vaultLock(scope("ana", "other"))].sort(),
  );
  assert.equal(await read("accounts", ana.key), undefined);
  assert.equal(await read("operations", "factor:" + "a".repeat(64)), undefined);
});
test("the startup sweep keeps saved accounts and vaults a tab still holds", async () => {
  const bob = account("bob");
  await seed(scope("ana"), scope("bob"), scope("carol"), "not json");
  for (const saved of await all<Account>("accounts")) await purgeAccount(saved);
  await write("accounts", bob.key, bob);
  held.add(vaultLock(scope("carol")));
  try {
    await sweepVaults(async () =>
      (await all<Account>("accounts")).map((saved) => ({
        instance: saved.instance,
        epoch: saved.epoch,
        user: saved.session.user.id,
      })),
    );
  } finally {
    held.delete(vaultLock(scope("carol")));
  }
  assert.deepEqual(await vaults(), [scope("bob"), scope("carol")].sort());
});
test("the sweep reads the saved accounts under each vault's lock", async () => {
  await seed(scope("dave"), scope("erin"));
  const locked: boolean[] = [];
  await sweepVaults(async () => {
    locked.push(
      held.has(vaultLock(scope("dave"))) || held.has(vaultLock(scope("erin"))),
    );
    return [{ instance: "instance", epoch: "epoch", user: "dave" }];
  });
  assert.deepEqual(locked, [true, true]);
  assert.deepEqual(await vaults(), [scope("dave")]);
});
