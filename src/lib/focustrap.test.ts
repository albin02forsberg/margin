import { test } from "node:test";
import assert from "node:assert/strict";
import { tabTarget } from "./focustrap.ts";

test("tabTarget wraps at the ends only", () => {
  assert.equal(tabTarget(3, 2, false), 0);
  assert.equal(tabTarget(3, 0, true), 2);
  assert.equal(tabTarget(3, -1, true), 2);
  assert.equal(tabTarget(3, 1, false), null);
  assert.equal(tabTarget(3, 1, true), null);
  assert.equal(tabTarget(0, -1, false), -1);
});
