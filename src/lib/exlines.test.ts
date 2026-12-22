import { test } from "node:test";
import assert from "node:assert/strict";
import { address, copyLines, insertLines, moveLines, stripHeader, shiftLines, type LineEdit } from "./exlines.ts";

/** Apply a LineEdit to the joined text. */
const run = (lines: string[], e: LineEdit | string) => { if (typeof e === "string") return e; const t = lines.join("\n"); return t.slice(0, e.from) + e.insert + t.slice(e.to); };
const L = ["a", "b", "c", "d", "e"];

test("move down, up, to the top and the end", () => {
  assert.equal(run(L, moveLines(L, 0, 1, 4)), "c\nd\na\nb\ne");
  assert.equal(run(L, moveLines(L, 3, 4, 1)), "a\nd\ne\nb\nc");
  assert.equal(run(L, moveLines(L, 2, 2, 0)), "c\na\nb\nd\ne");
  assert.equal(run(L, moveLines(L, 0, 0, 5)), "b\nc\nd\ne\na");
  assert.equal((moveLines(L, 3, 4, 1) as LineEdit).cursor, 2);
  assert.equal((moveLines(L, 0, 0, 5) as LineEdit).cursor, 4);
});
test("move next to itself is a no-op; into itself is rejected", () => {
  assert.equal(run(L, moveLines(L, 1, 2, 1)), L.join("\n"));
  assert.equal(run(L, moveLines(L, 1, 2, 3)), L.join("\n"));
  assert.match(run(L, moveLines(L, 1, 3, 2)), /into itself/);
});
test("copy", () => {
  assert.equal(run(L, copyLines(L, 0, 1, 5)), "a\nb\nc\nd\ne\na\nb");
  assert.equal(run(L, copyLines(L, 3, 3, 0)), "d\na\nb\nc\nd\ne");
  assert.equal(run(L, copyLines(L, 1, 1, 1)), "a\nb\nb\nc\nd\ne");
  assert.equal((copyLines(L, 0, 1, 5)).cursor, 6);
});
test("shift keeps blank lines empty and stops at column 0", () => {
  assert.deepEqual(shiftLines(["a", "", " b"], 0, 2, 1, 2, "  "), ["    a", "", "     b"]);
  assert.deepEqual(shiftLines(["    a", " b", "\tc"], 0, 2, -1, 1, "  "), ["  a", "b", "c"]);
  assert.deepEqual(shiftLines(["a", "b"], 1, 1, -1, 3, "  "), ["a", "b"]);
});
test("insert below a line, at the top and at the end", () => {
  assert.equal(run(L, insertLines(L, 2, ["x", "y"])), "a\nb\nx\ny\nc\nd\ne");
  assert.equal(run(L, insertLines(L, 0, ["x"])), "x\na\nb\nc\nd\ne");
  assert.equal(run(L, insertLines(L, 5, ["x"])), "a\nb\nc\nd\ne\nx");
  assert.equal(insertLines(L, 2, ["x", "y"]).cursor, 3);
});
test("stripHeader drops the drawer and #+ lines, keeps the body", () => {
  assert.deepEqual(stripHeader(":PROPERTIES:\n:ID: 1\n:END:\n#+title: T\n#+filetags: :a:\n\n* Head\ntext\n"), ["* Head", "text"]);
  assert.deepEqual(stripHeader("#+title: T\nbody"), ["body"]);
  assert.deepEqual(stripHeader("plain\n\nlast"), ["plain", "", "last"]);
  assert.deepEqual(stripHeader(""), []);
  assert.deepEqual(stripHeader("#+title: only\n"), []);
});
test("addresses", () => {
  const m = (c: string) => (c === "a" ? 2 : undefined);
  assert.equal(address("5", 1, 9, m), 5);
  assert.equal(address("$", 1, 9, m), 9);
  assert.equal(address("0", 3, 9, m), 0);
  assert.equal(address(".+2", 3, 9, m), 5);
  assert.equal(address("-1", 3, 9, m), 2);
  assert.equal(address("$-1", 3, 9, m), 8);
  assert.equal(address("'a", 3, 9, m), 2);
  assert.equal(address("'z", 3, 9, m), null);
  assert.equal(address("10", 3, 9, m), null);
  assert.equal(address("", 3, 9, m), null);
  assert.equal(address("x", 3, 9, m), null);
});
