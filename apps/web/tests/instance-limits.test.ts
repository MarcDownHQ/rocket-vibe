import { test } from "node:test";
import assert from "node:assert/strict";
import {
  GIB,
  MIB,
  emailsPerMinute,
  quotaBytes,
  quotaUnits,
} from "../src/instance-limits.ts";

test("a quota shows in whole GiB when it is some, else in MiB", () => {
  assert.deepEqual(quotaUnits(5 * GIB), { count: 5, gib: true });
  assert.deepEqual(quotaUnits(512 * MIB), { count: 512, gib: false });
  assert.deepEqual(quotaUnits(0), { count: 0, gib: false });
  assert.deepEqual(quotaUnits(MIB + 1), { count: 2, gib: false });
});

test("a quota is whole units up to the server's store", () => {
  assert.equal(quotaBytes("5", true), "5368709120");
  assert.equal(quotaBytes(" 512 ", false), "536870912");
  assert.equal(quotaBytes("0", true), "0");
  assert.equal(quotaBytes("50", true), String(50 * GIB));
  assert.equal(quotaBytes("51200", false), String(50 * GIB));
  for (const refused of ["51", "-1", "1.5", "1e3", "", "abc"])
    assert.equal(quotaBytes(refused, true), undefined, refused);
});

test("the e-mail budget is 1 to 10,000 a minute", () => {
  assert.equal(emailsPerMinute("120"), 120);
  assert.equal(emailsPerMinute("1"), 1);
  assert.equal(emailsPerMinute("10000"), 10_000);
  for (const refused of ["0", "10001", "-5", "2.5", ""])
    assert.equal(emailsPerMinute(refused), undefined, refused);
});
