import { EditorState } from "@codemirror/state";
import { test } from "node:test";
import assert from "node:assert/strict";
import { directive, includeFile, includeProps, transcludeProps, outsideBlocks, targets, transcludeTarget } from "./transclude.ts";

test("transcludeTarget reads the #+TRANSCLUDE: link, any case, with or without a description", () => {
  assert.equal(transcludeTarget("#+TRANSCLUDE: [[file:x.org::*Agenda]]"), "file:x.org::*Agenda");
  assert.equal(transcludeTarget("  #+transclude: [[id:abc-1][Agenda]] :level 2"), "id:abc-1");
  assert.equal(transcludeTarget("#+Transclude:[[*Here]]"), "*Here");
  assert.equal(transcludeTarget("text #+TRANSCLUDE: [[id:a]]"), null);
  assert.equal(transcludeTarget("#+TRANSCLUDE: file:x.org"), null);
  assert.equal(transcludeTarget("#+TRANSCLUDE: [[]]"), null);
  assert.equal(transcludeTarget(directive("file:../a b.org::*Héad")), "file:../a b.org::*Héad");
});

test("transcludeProps reads what follows the link (sent to the backend)", () => {
  assert.equal(transcludeProps("#+TRANSCLUDE: [[file:x.org::#cid]] :lines 2-5 :only-contents"), ":lines 2-5 :only-contents");
  assert.equal(transcludeTarget("#+TRANSCLUDE: [[file:x.org::12]] :lines -3"), "file:x.org::12");
  assert.equal(transcludeProps("#+TRANSCLUDE: [[id:a][A]]"), "");
  assert.equal(transcludeProps("no directive"), "");
});

test("includeFile/includeProps read an #+INCLUDE: line, path quoted or bare (#1618)", () => {
  assert.equal(includeFile('#+INCLUDE: "proj/run me.py" src python :lines "5-20"'), "proj/run me.py");
  assert.equal(includeProps('#+INCLUDE: "proj/run me.py" src python :lines "5-20"'), 'src python :lines "5-20"');
  assert.equal(includeFile("  #+include: notes.txt example"), "notes.txt");
  assert.equal(includeProps("#+include: notes.txt"), "");
  assert.equal(includeFile("#+INCLUDE:"), null);
  assert.equal(includeFile('text #+INCLUDE: "x"'), null);
});

test("outsideBlocks skips lines inside #+begin_/#+end_ blocks (as export does); an unclosed block runs to the end", () => {
  const t = "#+TRANSCLUDE: [[a]]";
  assert.deepEqual(outsideBlocks([t, "#+BEGIN_SRC org", t, "#+end_src", t]), [true, false, false, false, true]);
  assert.deepEqual(outsideBlocks(["#+begin_example", t, "#+END_EXAMPLE", "#+begin_quote", t]), [false, false, false, false, false]);
  assert.deepEqual(outsideBlocks([t]), [true]);
});

test("targets matches outsideBlocks semantics and is cached per document", () => {
  const t = "#+TRANSCLUDE: [[a]]";
  const st = (doc: string) => EditorState.create({ doc });
  const s = st([t, "#+BEGIN_SRC org", t, "#+end_src", '#+INCLUDE: "f.org"', "#+begin_quote", t].join("\n"));
  assert.deepEqual(targets(s).map((x) => [x.link, x.inc]), [["a", false], ["file:f.org", true]]);
  assert.equal(targets(s), targets(s));
  assert.deepEqual(targets(st("plain\nnotes")), []);
});
