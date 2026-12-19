import { test } from "node:test";
import assert from "node:assert/strict";
import { EditorState } from "@codemirror/state";
import { headingObject, headingStep, parentHeading, srcObject } from "./orgvim.ts";

// 1 #+title  2 * One  3 alpha  4 ** Sub  5 beta  6 *** Deep  7 * Two  8 ** Empty  9 *** Kid  10 ""
const s = EditorState.create({ doc: "#+title: N\n* One\nalpha\n** Sub\nbeta\n*** Deep\n* Two\n** Empty\n*** Kid\n" });

test("headingStep: ]] / [[ with counts, stopping at the last one", () => {
  assert.equal(headingStep(s, 1, 1), 2);
  assert.equal(headingStep(s, 3, 1), 4);
  assert.equal(headingStep(s, 3, 1, 3), 7);
  assert.equal(headingStep(s, 3, 1, 99), 9);
  assert.equal(headingStep(s, 9, 1), null);
  assert.equal(headingStep(s, 5, -1), 4);
  assert.equal(headingStep(s, 4, -1), 2);
  assert.equal(headingStep(s, 2, -1), null);
});

test("parentHeading: g{ goes to the ancestor of the heading at the cursor", () => {
  assert.equal(parentHeading(s, 6), 4);
  assert.equal(parentHeading(s, 5), 2); // body of ** Sub
  assert.equal(parentHeading(s, 6, 2), 2);
  assert.equal(parentHeading(s, 6, 5), 2);
  assert.equal(parentHeading(s, 9), 8);
  assert.equal(parentHeading(s, 3), null); // top level
  assert.equal(parentHeading(s, 1), null); // before the first heading
});

test("headingObject: ah takes the subtree, ih the body to the next heading", () => {
  assert.deepEqual(headingObject(s, 3, false), { from: 2, to: 6 });
  assert.deepEqual(headingObject(s, 2, true), { from: 3, to: 3 });
  assert.deepEqual(headingObject(s, 5, true), { from: 5, to: 5 });
  assert.deepEqual(headingObject(s, 8, false), { from: 8, to: 9 }); // last subtree: not the empty last line
  assert.equal(headingObject(s, 8, true), null); // empty body
  assert.equal(headingObject(s, 9, true), null); // only the trailing empty line
  assert.equal(headingObject(s, 1, false), null); // before the first heading
  const t = EditorState.create({ doc: "* A\nx\ny" });
  assert.deepEqual(headingObject(t, 1, true), { from: 2, to: 3 });
});

test("srcObject: aS with fences, iS without; outside or unterminated is null", () => {
  const d = EditorState.create({ doc: "* H\n#+BEGIN_SRC python\nprint(1)\nx = 2\n#+END_SRC\ntext\n  #+begin_src sh\n  #+end_src\n#+begin_src js\nopen\n" });
  assert.deepEqual(srcObject(d, 3, false), { from: 2, to: 5 });
  assert.deepEqual(srcObject(d, 2, true), { from: 3, to: 4 });
  assert.deepEqual(srcObject(d, 5, true), { from: 3, to: 4 });
  assert.equal(srcObject(d, 1, false), null);
  assert.equal(srcObject(d, 6, false), null);
  assert.deepEqual(srcObject(d, 8, false), { from: 7, to: 8 });
  assert.equal(srcObject(d, 7, true), null); // empty block
  assert.equal(srcObject(d, 10, false), null); // unterminated
});
