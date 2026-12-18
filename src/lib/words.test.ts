import { test } from "node:test";
import assert from "node:assert/strict";
import { EditorSelection, EditorState, Text } from "@codemirror/state";
import { bufferPos, countSummary, formatCountSummary, lineCol, parseWordGoal, selectionWords, wordCount, wordsLabel } from "./words.ts";

test("selectionWords sums every non-empty range (#1179)", () => {
  const mk = (...rs: [number, number][]) => EditorState.create({
    doc: "one two three\nfour five six\nseven",
    selection: EditorSelection.create(rs.map(([a, b]) => EditorSelection.range(a, b))),
    extensions: EditorState.allowMultipleSelections.of(true),
  });
  assert.equal(selectionWords(mk([0, 0])), undefined);
  assert.equal(selectionWords(mk([0, 7])), 2);
  assert.equal(selectionWords(mk([0, 7], [14, 18], [30, 30])), 3); // block over two lines + an empty cursor
  assert.equal(selectionWords(mk([3, 3], [30, 30])), undefined);
});

test("lineCol: 1-based line and column of the cursor", () => {
  const doc = Text.of(["* Heading", "", "body text"]);
  assert.equal(lineCol(doc, 0), "L1:C1");
  assert.equal(lineCol(doc, 9), "L1:C10"); // end of line 1
  assert.equal(lineCol(doc, 10), "L2:C1"); // empty line
  assert.equal(lineCol(doc, 15), "L3:C5");
  assert.equal(lineCol(doc, doc.length), "L3:C10");
});

test("wordCount splits on any whitespace", () => {
  assert.equal(wordCount(""), 0);
  assert.equal(wordCount("  \n\t "), 0);
  assert.equal(wordCount("#+title: Notes\n\n* TODO Water  the plants\n"), 6);
});

test("wordCount ignores punctuation-only tokens", () => {
  assert.equal(wordCount("- [ ] item | a | b\n-----"), 3);
  assert.equal(wordCount("Åsa läser 3 böcker"), 4);
});

test("wordCount org skips markup", () => {
  const org = "#+title: My notes\n* TODO Write report :work:\nSCHEDULED: <2026-10-16 Fri>\n:PROPERTIES:\n:ID: abc\n:END:\n- [ ] item\n";
  assert.equal(wordCount(org, true), 6); // My notes, TODO Write report, item
});

test("parseWordGoal reads #+WORDGOAL: from the top lines", () => {
  assert.equal(parseWordGoal("#+TITLE: x\n#+wordgoal: 1500\nbody"), 1500);
  assert.equal(parseWordGoal("body\n#+WORDGOAL: abc"), 0);
  assert.equal(parseWordGoal("#+WORDGOAL: -5"), 0);
  assert.equal(parseWordGoal("\n".repeat(40) + "#+WORDGOAL: 9"), 0);
  assert.equal(wordCount("#+WORDGOAL: 1500\nhello", true), 2); // only the keyword name is skipped
});

test("wordsLabel shows progress to a goal for the whole note", () => {
  assert.equal(wordsLabel(812, undefined, "", 1500), "812 / 1500 words");
  assert.equal(wordsLabel(812, 38, "", 1500), "38 of 812 / 1500 words");
  assert.equal(wordsLabel(812, undefined, "", 0), "812 words");
});

test("wordsLabel shows the selection out of the whole note", () => {
  assert.equal(wordsLabel(412), "412 words");
  assert.equal(wordsLabel(1), "1 word");
  assert.equal(wordsLabel(412, 38), "38 of 412 words");
  assert.equal(wordsLabel(312, undefined, "heading"), "312 words in heading");
  assert.equal(wordsLabel(312, 38, "heading"), "38 of 312 words in heading");
});

test("bufferPos: All / Top / Bot / percent like the Emacs mode-line", () => {
  assert.equal(bufferPos(0, 500, 400), "All");
  assert.equal(bufferPos(0, 500, 500), "All");
  assert.equal(bufferPos(0, 0, 0), "All");
  assert.equal(bufferPos(0, 500, 1500), "Top");
  assert.equal(bufferPos(1000, 500, 1500), "Bot");
  assert.equal(bufferPos(999.5, 500, 1500), "Bot"); // 1px tolerance
  assert.equal(bufferPos(500, 500, 1500), "50%");
  assert.equal(bufferPos(333, 500, 1500), "33%");
});

test("countSummary: selection ranges, note, narrowed range (#1495)", () => {
  const mk = (doc: string, ...rs: [number, number][]) => EditorState.create({
    doc, selection: EditorSelection.create(rs.map(([a, b]) => EditorSelection.range(a, b))),
    extensions: EditorState.allowMultipleSelections.of(true),
  });
  const d = "one two\nthree\nfour 😀 åäö\n";
  assert.deepEqual(countSummary(mk(d, [0, 0])), { scope: "Note", lines: 3, words: 5, chars: 25 });
  assert.deepEqual(countSummary(mk(d, [0, 0]), false, { from: 8, to: 13 }), { scope: "Note", lines: 1, words: 1, chars: 5 });
  assert.deepEqual(countSummary(mk(d, [0, 3], [8, 13])), { scope: "Selection", lines: 2, words: 2, chars: 8 });
  assert.deepEqual(countSummary(mk("", [0, 0])), { scope: "Note", lines: 0, words: 0, chars: 0 });
  assert.equal(formatCountSummary({ scope: "Selection", lines: 1, words: 1, chars: 1304 }), "Selection: 1 line, 1 word, 1,304 characters");
  assert.equal(formatCountSummary({ scope: "Note", lines: 0, words: 2, chars: 1 }), "Note: 0 lines, 2 words, 1 character");
});

test("wordCount skips org blocks and comments (#1494)", () => {
  assert.equal(wordCount("one\n#+begin_src js\nlet a = 1;\n:END:\n#+end_src\ntwo\n# a comment\nthree", true), 3);
  assert.equal(wordCount("#+BEGIN_EXAMPLE\nx y\n#+END_EXAMPLE\n#+begin_comment\nz\n#+end_comment\n#+begin_export html\n<b>\n#+end_export\nok", true), 1);
  assert.equal(wordCount("#+begin_quote\nsaid so\n#+end_quote\n#hashtag word\n#", true), 4);
  assert.equal(wordCount("a\n#+begin_src\nb c\nd", true), 4); // unterminated counts as prose (#1498)
  assert.equal(wordCount("#+begin_src\nb c\n# d", false), 4);
});

test("wordCount: unterminated blocks and nested #+end_ (#1498)", () => {
  assert.equal(wordCount("intro words here\n#+begin_src python\nprint(1)\nmore prose after that the user wrote\nand another line of text", true), 16);
  assert.equal(wordCount("#+begin_src org\n#+begin_quote\nhidden\n#+end_quote\nalso hidden\n#+end_src\nx y", true), 2);
  assert.equal(wordCount("a\n#+begin_src\nhidden words\n#+END_SRC\nb", true), 2);
  assert.equal(wordCount("a\n#+begin_src\nhidden\n#+end_srcfoo\nstill\n#+end_src\nb", true), 2);
});

test("wordCount: unterminated drawer counts as prose (#1507)", () => {
  assert.equal(wordCount("intro\n:notes:\nthese are real words the user wrote\nand more here", true), 12);
  assert.equal(wordCount("a\n:PROPERTIES:\n:ID: x\n:END:\nb", true), 2);
  assert.equal(wordCount(":END:\n:foo:\nx y", true), 4);
});

test("wordCount: many unterminated drawers/blocks stay linear (#1516)", () => {
  const n = 20000;
  assert.equal(wordCount(":a:\nx\n".repeat(n), true), 2 * n);
  assert.equal(wordCount("#+begin_src\nx\n".repeat(n), true), n);
  assert.equal(wordCount(":a:\nx\n:END:\n".repeat(n), true), 0);
  assert.equal(wordCount("#+begin_src\nx\n#+end_src\ny\n".repeat(n), true), n);
});
