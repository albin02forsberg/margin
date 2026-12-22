import { test } from "node:test";
import assert from "node:assert/strict";
import { srcAt, srcBlocks, resultsChange, diagramKey, headerArgs, tangleFiles, parseVars, named, callAt, babelJob, tableInput, shellVars, varsFor, valueCode, blockArgs, fileArgs, expandNoweb, resultsMode, resultsDrawer, resultsWrap, evalMode, wrapCode, resultsStatus, resultsAt, cacheKey, tableOutput, resultsTable, runOrder, fileTarget, resultsFile, withFile, inlineForms, inlineAt, inlineResult, jobArgs, postJob, noteArgs, type Tangled, type Job } from "./babel.ts";
import { execFileSync } from "node:child_process";

test("headerArgs reads :key value pairs, quoted values and bare keys", () => {
  assert.deepEqual(headerArgs('  #+BEGIN_SRC sh :tangle bin/x.sh :shebang "#!/bin/sh -e"  :mkdirp yes :noweb'), { tangle: "bin/x.sh", shebang: "#!/bin/sh -e", mkdirp: "yes", noweb: "" });
  assert.deepEqual(headerArgs("#+begin_src sh"), {});
  assert.deepEqual(headerArgs("#+begin_src python :var a=1 b=2"), { var: "a=1 b=2" });
});

test("tangleFiles groups blocks by target, in order, and skips the rest", () => {
  const t = [
    "* Setup",
    '#+begin_src sh :tangle ./bin/run.sh :shebang "#!/bin/sh"',
    "echo one",
    "#+end_src",
    "#+begin_src sh",
    "not tangled",
    "#+end_src",
    "  #+begin_src conf :tangle no",
    "  skipped",
    "  #+end_src",
    "  #+begin_src sh :tangle bin\\run.sh :mkdirp yes",
    "    if true; then",
    "      echo two",
    "    fi",
    "",
    "  #+end_src",
    "#+begin_src python :tangle yes",
    "print(1)",
    "#+end_src",
  ].join("\n");
  assert.deepEqual(tangleFiles(t, "setup.org"), [
    { path: "bin/run.sh", content: "#!/bin/sh\necho one\n\nif true; then\n  echo two\nfi\n", exec: true, mkdirp: true, blocks: 2 },
    { path: "setup.py", content: "print(1)\n", exec: false, mkdirp: false, blocks: 1 },
  ]);
  assert.deepEqual(tangleFiles("#+begin_src org :tangle yes\n* x\n#+end_src", "a.org"), []);
  assert.deepEqual(tangleFiles("#+begin_src sh\nls\n#+end_src", "a.org"), []);
  assert.deepEqual(tangleFiles("#+begin_src sh :tangle e.sh\n#+end_src", "a.org"), [{ path: "e.sh", content: "\n", exec: false, mkdirp: false, blocks: 1 }]);
});

test("resultsMode reads :results (silent, none, append; the rest replaces)", () => {
  const m = (l: string) => resultsMode(headerArgs(`#+begin_src sh ${l}`));
  assert.equal(m(""), "replace");
  assert.equal(m(":results output"), "replace");
  assert.equal(m(":results silent"), "silent");
  assert.equal(m(":results none"), "none");
  assert.equal(m(":results output append"), "append");
  assert.equal(m(":results SILENT"), "silent");
});

test("resultsChange with append adds : lines after the old result, or writes plainly with none", () => {
  const ap = (t: string, o: string, append = false) => t.slice(0, 0) + ((c) => t.slice(0, c.from) + c.insert + t.slice(c.to))(resultsChange(t, srcAt(t, 5)!, o, "", append));
  const t = "#+begin_src sh\nx\n#+end_src\n\n#+RESULTS:\n: a\nafter";
  assert.equal(ap(t, "b\nc", true), "#+begin_src sh\nx\n#+end_src\n\n#+RESULTS:\n: a\n: b\n: c\nafter");
  const bare = "#+begin_src sh\nx\n#+end_src";
  assert.equal(ap(bare, "b", true), ap(bare, "b"));
});

test("append to a drawer, table or empty result keeps order in one #+RESULTS:", () => {
  const ap = (t: string, o: string, append = true) => ((c) => t.slice(0, c.from) + c.insert + t.slice(c.to))(resultsChange(t, srcAt(t, 5)!, o, "", append));
  const src = "#+begin_src sh\nx\n#+end_src\n\n";
  assert.equal(ap(src + "#+RESULTS[abc]:\n:RESULTS:\na\n:END:\nafter", "b"), src + "#+RESULTS[abc]:\n: a\n: b\nafter");
  const two = ap(ap(src + "#+RESULTS:\n:RESULTS:\na\n:END:\n", "b"), "c");
  assert.equal(two, src + "#+RESULTS:\n: a\n: b\n: c\n");
  assert.equal(ap(src + "#+RESULTS:\n| 1 | 2 |\nafter", "b"), src + "#+RESULTS:\n: | 1 | 2 |\n: b\nafter");
  assert.equal(ap(ap(src + "#+RESULTS:\n| 1 |\n", "b"), "z", false), src + "#+RESULTS:\n: z\n");
  assert.equal(ap(src + "#+RESULTS:\n* Heading", "b"), src + "#+RESULTS:\n: b\n* Heading");
});

test("append to a table result realigns it and drops a repeated header", () => {
  const ap = (t: string, o: string, ind = "", hd = true) => ((c) => t.slice(0, c.from) + c.insert + t.slice(c.to))(resultsChange(t, { ...srcAt(t, 5)!, indent: ind }, o, "", true, undefined, "", true, "", hd));
  const src = "#+begin_src sh\nx\n#+end_src\n\n";
  assert.equal(ap(src + "#+RESULTS:\n| a | b |\n|---+---|\n| 1 | 2 |\nafter", "| a | b |\n|---+---|\n| 100 | 2 |"), src + "#+RESULTS:\n|   a | b |\n|-----+---|\n|   1 | 2 |\n| 100 | 2 |\nafter");
  assert.equal(ap(src + "#+RESULTS:\n| 1 |\n", "| 22 |"), src + "#+RESULTS:\n|  1 |\n| 22 |\n");
  const h = src + "#+RESULTS:\n| a | b |\n|---+---|\n| 1 | 2 |\n";
  assert.equal(ap(h, "| a | b |\n| 3 | 4 |", "", false), src + "#+RESULTS:\n| a | b |\n|---+---|\n| 1 | 2 |\n| a | b |\n| 3 | 4 |\n", "no header var: rows kept");
  assert.equal(ap(src + "#+RESULTS:\n| ok |\n", "| ok |"), src + "#+RESULTS:\n| ok |\n| ok |\n", "headerless table keeps a repeated row");
  assert.equal(ap(src + "#+RESULTS:\n| 1 | 2 |\n", "| 1 | 2 |"), src + "#+RESULTS:\n| 1 | 2 |\n| 1 | 2 |\n");
  assert.equal(ap(src + "#+RESULTS:\n|---|\n", "|---|"), src + "#+RESULTS:\n|---|\n|---|\n", "rule rows kept");
});

test(":cache yes writes #+RESULTS[hash]:, resultsAt reads it back, append keeps the name and takes the new hash", () => {
  const ch = (t: string, o: string, name = "", append = false, hash = "") => ((c) => t.slice(0, c.from) + c.insert + t.slice(c.to))(resultsChange(t, srcAt(t, 5)!, o, name, append, undefined, hash));
  const src = "#+begin_src sh\nx\n#+end_src", s = srcAt(src, 5)!;
  const a = ch(src, "1", "n", false, "ab12");
  assert.equal(a, src + "\n\n#+RESULTS[ab12]: n\n: 1");
  assert.equal(resultsAt(a, s.end)?.hash, "ab12");
  assert.equal(resultsAt(src + "\n#+RESULTS:\n: 1", s.end)?.hash, "");
  assert.equal(ch(a, "2", "n", false, "cd34"), src + "\n\n#+RESULTS[cd34]: n\n: 2", "a hashed result is replaced");
  assert.equal(ch(a, "2", "n"), src + "\n\n#+RESULTS: n\n: 2", "no :cache: plain head");
  assert.equal(ch(src + "\n#+RESULTS:\n: 1\nafter", "2", "", false, "ff"), src + "\n#+RESULTS[ff]:\n: 2\nafter", "an unhashed result is replaced");
  assert.equal(ch(a, "2", "n", true, "cd34"), src + "\n\n#+RESULTS[cd34]: n\n: 1\n: 2");
  assert.equal(ch(src + "\n#+RESULTS:\n| 1 |\nafter", "2", "", true, "ee"), src + "\n#+RESULTS[ee]:\n: | 1 |\n: 2\nafter");
  // :var reads a hashed result like any other; a block with one needs no run first
  const nb = "#+NAME: foo\n#+begin_src sh :cache yes\necho 1\n#+end_src\n\n#+RESULTS[ab]: foo\n: 1\n\n#+begin_src sh :var x=foo\necho $x\n#+end_src";
  assert.equal(resultsChange(src, s, "1", "", false, "quote", "ab").insert, "\n\n#+RESULTS[ab]:\n#+begin_quote\n1\n#+end_quote", ":cache and :wrap together");
  assert.deepEqual(named(nb, "foo")?.result, "1");
  assert.deepEqual((babelJob(nb, nb.indexOf("echo $x")) as { vars: unknown }).vars, [["x", "1", "ref"]]);
});

test("cacheKey is a stable SHA-1 of code, vars and header args (not :cache)", async () => {
  const k = await cacheKey("echo 1", [["x", "1", "num"]], { cache: "yes", results: "output" });
  assert.match(k, /^[0-9a-f]{40}$/);
  assert.equal(await cacheKey("echo 1", [["x", "1", "num"]], { results: "output", cache: "no" }), k, "key order and :cache don't count");
  assert.notEqual(await cacheKey("echo 2", [["x", "1", "num"]], { results: "output" }), k, "code");
  assert.notEqual(await cacheKey("echo 1", [["x", "2", "num"]], { results: "output" }), k, "a :var value");
  assert.notEqual(await cacheKey("echo 1", [["x", "1", "num"]], { results: "output", dir: "a" }), k, "a header arg");
  assert.equal(await cacheKey("echo 1", [["x", "1", "num"]], { results: "output" }, undefined), k, "no :stdin keeps the key");
  const s = await cacheKey("echo 1", [["x", "1", "num"]], { results: "output" }, "a\n");
  assert.notEqual(s, k, ":stdin text");
  assert.notEqual(await cacheKey("echo 1", [["x", "1", "num"]], { results: "output" }, "b\n"), s, "changed :stdin text");
});

test("fileArgs ignores #+PROPERTY inside closed blocks, but not after an unclosed #+begin_", () => {
  const code = "#+begin_src sh\nx\n#+end_src\n";
  const ex = "#+begin_example\n#+PROPERTY: header-args :tangle /etc/x\n#+end_example\n";
  assert.deepEqual(tangleFiles(ex + code, "n.org"), []);
  const nested = "#+begin_src org\n#+begin_example\n#+PROPERTY: header-args :tangle a.sh\n#+end_example\n#+end_src\n";
  assert.deepEqual(fileArgs(nested + code), {});
  assert.equal(blockArgs(ex + code, srcBlocks(ex + code)[0]).tangle, undefined);
  assert.deepEqual(fileArgs(ex + "#+PROPERTY: header-args :tangle yes\n" + code), { "": { tangle: "yes" } });
  assert.deepEqual(fileArgs("#+begin_quote\n#+PROPERTY: header-args :dir /tmp\n" + code), { "": { dir: "/tmp" } });
  // an unclosed block, then another of the same kind: both are paragraphs; a closed one of another kind still hides its lines
  assert.deepEqual(fileArgs("#+begin_quote\n#+begin_quote\n#+PROPERTY: header-args :dir /tmp\n#+begin_example\n#+PROPERTY: header-args :dir /x\n#+end_example\n"), { "": { dir: "/tmp" } });
});

test("fileArgs appends org's header-args+ / header-args:LANG+ lines; a plain line resets", () => {
  const p = (...l: string[]) => fileArgs(l.map((x) => "#+PROPERTY: " + x).join("\n"));
  assert.deepEqual(p("header-args :results silent", "header-args+ :dir scripts", "header-args:sh+ :var env=\"prod\""),
    { "": { results: "silent", dir: "scripts" }, sh: { var: 'env="prod"' } });
  assert.deepEqual(p("header-args:sh :var a=1 :dir x", "header-args:SH+ :var b=2 :dir y"), { sh: { var: "a=1 b=2", dir: "y" } });
  assert.deepEqual(p("header-args :dir x", "header-args+ :results silent", "header-args :tangle t.sh"), { "": { tangle: "t.sh" } });
  assert.deepEqual(p("header-args+x :dir x"), {});
  const t = "#+PROPERTY: header-args :results silent\n#+PROPERTY: header-args+ :dir scripts\n#+begin_src sh\necho\n#+end_src";
  assert.deepEqual(blockArgs(t, srcBlocks(t)[0]), { results: "silent", dir: "scripts" });
});

test("fileArgs handles a large note with thousands of blocks and an unclosed one", () => {
  const blk = "#+begin_src sh\necho x\n#+end_src\n" + "text\n".repeat(7);
  const t = blk.repeat(3000) + "#+begin_quote\n" + blk.repeat(3000) + "#+PROPERTY: header-args :dir /tmp\n";
  assert.deepEqual(fileArgs(t), { "": { dir: "/tmp" } });
});

test("a :results silent dependency still resolves to a need job (runBlock writes it regardless)", () => {
  const nb = "#+NAME: foo\n#+begin_src sh :results silent\necho 1\n#+end_src\n\n#+begin_src sh :var x=foo\necho $x\n#+end_src";
  const j = babelJob(nb, nb.indexOf("echo $x")) as { need: { name: string } };
  assert.equal(j.need.name, "foo");
});

test("diagramKey ignores indentation, escapes and blank lines (same fixture as export.rs)", () => {
  const [b] = srcBlocks("  #+begin_src mermaid\n    graph TD  \n\n      A --> B\n    ,* x\n  #+end_src\n");
  assert.equal(diagramKey(b.code), "graph TD\nA --> B\n* x");
});

const apply = (text: string, c: { from: number; to: number; insert: string }) => text.slice(0, c.from) + c.insert + text.slice(c.to);
const run = (text: string, pos: number, out: string) => apply(text, resultsChange(text, srcAt(text, pos)!, out));

const doc = "* H\n#+begin_src sh :results output\nls\n,* x\n,#+end_src\n#+end_src\nafter";

test("srcAt finds the enclosing block, its begin and end lines included", () => {
  const s = srcAt(doc, doc.indexOf("ls"))!;
  assert.deepEqual(s, { lang: "sh", code: "ls\n* x\n#+end_src", indent: "", from: 4, end: doc.indexOf("\nafter") });
  assert.equal(srcAt(doc, doc.indexOf("#+begin"))?.lang, "sh");
  assert.equal(srcAt(doc, doc.indexOf("\nafter"))?.lang, "sh", "end of the #+end_src line");
  assert.equal(srcAt(doc, 0), null);
  assert.equal(srcAt(doc, doc.indexOf("after")), null);
  assert.equal(srcAt("#+begin_src sh\necho", 16), null, "unclosed");
  assert.equal(srcAt("#+BEGIN_SRC\n#+END_SRC", 0)?.code, "", "empty, no language");
  assert.equal(srcAt("#+begin_quote\nx\n#+end_quote", 15), null, "not a src block");
});

test("srcBlocks lists every closed block (a mermaid diagram among them) and stops at an unclosed one", () => {
  const t = "#+BEGIN_SRC mermaid\ngraph TD\n  A --> B\n#+END_SRC\ntext\n  #+begin_src sh\nls\n  #+end_src\n#+begin_src mermaid\nopen";
  assert.deepEqual(srcBlocks(t).map((s) => [s.lang, s.code, t.slice(s.from, s.end)]), [
    ["mermaid", "graph TD\n  A --> B", "#+BEGIN_SRC mermaid\ngraph TD\n  A --> B\n#+END_SRC"],
    ["sh", "ls", "  #+begin_src sh\nls\n  #+end_src"],
  ]);
  assert.deepEqual(srcBlocks("#+begin_quote\nx\n#+end_quote"), []);
});

test("resultsChange inserts #+RESULTS: after a blank line, as : lines", () => {
  const t = "#+begin_src sh\necho\n#+end_src\nnext";
  assert.equal(run(t, 0, "a\n\n#+end_src\n"), "#+begin_src sh\necho\n#+end_src\n\n#+RESULTS:\n: a\n:\n: #+end_src\nnext");
  assert.equal(run("#+begin_src sh\n#+end_src", 0, ""), "#+begin_src sh\n#+end_src\n\n#+RESULTS:", "at the end of the doc, empty output");
  assert.equal(run("  #+begin_src sh\n  #+end_src\n", 0, "x"), "  #+begin_src sh\n  #+end_src\n\n  #+RESULTS:\n  : x\n", "indented");
});

test("resultsChange replaces the results that follow, shorter or longer", () => {
  const t = "#+begin_src sh\n#+end_src\n\n#+RESULTS:\n: old 1\n: old 2\n:\n\ntext";
  assert.equal(run(t, 0, "new"), "#+begin_src sh\n#+end_src\n\n#+RESULTS:\n: new\n\ntext");
  assert.equal(run(t, 0, "1\n2\n3\n4"), "#+begin_src sh\n#+end_src\n\n#+RESULTS:\n: 1\n: 2\n: 3\n: 4\n\ntext");
  const direct = "#+begin_src sh\n#+end_src\n#+results[ab12]:\n: old\n:not a result line";
  assert.equal(run(direct, 0, "n"), "#+begin_src sh\n#+end_src\n#+RESULTS:\n: n\n:not a result line");
  const other = "#+begin_src sh\n#+end_src\n\n* Heading\n#+RESULTS:\n: x";
  assert.equal(run(other, 0, "n"), "#+begin_src sh\n#+end_src\n\n#+RESULTS:\n: n\n\n* Heading\n#+RESULTS:\n: x", "only results right after the block");
});

test("resultsChange replaces block, drawer, table and file-link results; unclosed ones are left alone", () => {
  const head = "#+begin_src sh\n#+end_src\n";
  for (const old of ["#+begin_example\nx\n: y\n#+end_example", "#+BEGIN_SRC sh\nx\n#+END_SRC", ":RESULTS:\nx\n:END:", "| a | b |\n|---+---|\n| 1 | 2 |", "[[file:a.png]]"]) {
    assert.equal(run(`${head}#+RESULTS:\n${old}\nafter`, 0, "n"), `${head}#+RESULTS:\n: n\nafter`, old);
  }
  assert.equal(run(`${head}#+RESULTS:\n| a |\npara | x`, 0, "n"), `${head}#+RESULTS:\n: n\npara | x`, "table stops at first non-table line");
  const open = `${head}#+RESULTS:\n#+begin_example\nx\nafter`;
  assert.equal(run(open, 0, "n"), `${head}#+RESULTS:\n: n\n#+begin_example\nx\nafter`, "unclosed block kept");
  const drawer = `${head}#+RESULTS:\n:RESULTS:\nx`;
  assert.equal(run(drawer, 0, "n"), `${head}#+RESULTS:\n: n\n:RESULTS:\nx`, "unclosed drawer kept");
});

test("headerArgs keeps quoted var values whole and joins repeated :var", () => {
  assert.deepEqual(headerArgs('#+begin_src sh :var a="x y" :results output :var b=totals'), { var: 'a="x y" b=totals', results: "output" });
  assert.deepEqual(parseVars('a="x, y" b=totals,c=2'), [["a", '"x, y"'], ["b", "totals"], ["c", "2"]]);
});

test("shellVars quotes values so ', $() and backquotes stay text", { skip: process.platform === "win32" }, () => {
  const v = "it's $(echo pwned) `id` \"q\"\nline 2";
  assert.equal(shellVars([["x", "a'b"]]), "x='a'\\''b'\n");
  assert.equal(execFileSync("sh", ["-c", shellVars([["x", v]]) + 'printf %s "$x"']).toString(), v);
});

test("varsFor writes string variables in the block's language", () => {
  const v = "it's #{x} $y \\ \"q\"\nline 2", run = (bin: string, flag: string, lang: string, tail: string) => execFileSync(bin, [flag, varsFor(lang, [["x", v]]) + tail]).toString();
  assert.equal(varsFor("SH", [["x", "a"]]), shellVars([["x", "a"]]));
  assert.equal(varsFor("python", [["x", "a\"b"]]), 'x = "a\\"b"\n');
  assert.equal(varsFor("ruby", [["x", "a'b\\"]]), "x = 'a\\'b\\\\'\n");
  assert.equal(varsFor("perl", [["x", "$y"]]), "$x = '$y';\n");
  const has = (b: string) => { try { execFileSync(b, ["--version"], { stdio: "ignore" }); return true; } catch { return false; } };
  if (has("python3")) assert.equal(run("python3", "-c", "python", "import sys; sys.stdout.write(x)"), v);
  if (has("node")) assert.equal(run("node", "-e", "node", "process.stdout.write(x)"), v);
  if (has("ruby")) assert.equal(run("ruby", "-e", "ruby", "print x"), v);
  if (has("perl")) assert.equal(run("perl", "-e", "perl", "print $x"), v);
});

test("valueCode wraps python and node blocks so return gives the result, unless :results output", () => {
  assert.equal(valueCode("python", "x = 1\n\nreturn x"), "def __margin_main():\n    x = 1\n    \n    return x\n    pass\n__r = __margin_main()\nif __r is not None: print(__r)\n");
  assert.equal(valueCode("Python3", 's = """a\nb"""', "value"), 'def __margin_main():\n    s = """a\n    b"""\n    pass\n__r = __margin_main()\nif __r is not None: print(__r)\n', "triple-quoted text is indented too, as in ob-python");
  assert.equal(valueCode("node", "return 1"), "const __r = (function () {\nreturn 1\n})();\nif (__r !== undefined) console.log(__r);\n");
  for (const [lang, code, res] of [["python", "return 1", "output"], ["node", "return 1", "replace OUTPUT"], ["python", "from math import *\nprint(pi)", ""], ["sh", "echo 1", ""], ["ruby", "puts 1", ""], ["perl", "print 1", "value"]])
    assert.equal(valueCode(lang, code, res), code, `${lang} ${res}`);
  const has = (b: string) => { try { execFileSync(b, ["--version"], { stdio: "ignore" }); return true; } catch { return false; } };
  const run = (bin: string, flag: string, lang: string, code: string, res = "") => execFileSync(bin, [flag, varsFor(lang, [["k", "3"]]) + valueCode(lang, code, res)]).toString();
  if (has("python3")) {
    assert.equal(run("python3", "-c", "python", "def f(n):\n  return n * 2\nreturn f(6) + len(k)"), "13\n");
    assert.equal(run("python3", "-c", "python", "print('hi')"), "hi\n", "nothing returned: no None line");
    assert.equal(run("python3", "-c", "python", ""), "", "an empty block runs");
    assert.equal(run("python3", "-c", "python", "print('hi')", "output"), "hi\n");
  }
  if (has("node")) {
    assert.equal(run("node", "-e", "node", "const f = (n) => n * 2;\nreturn f(6) + k.length"), "13\n");
    assert.equal(run("node", "-e", "node", "console.log('hi')"), "hi\n");
  }
});

test("valueCode puts vars inside the python function, so a :var can be reassigned; __future__ goes first", () => {
  const v = varsFor("python", [["x", "3", "num"]]), run = (lang: string, bin: string, flag: string, code: string, res = "") => execFileSync(bin, [flag, valueCode(lang, code, res, varsFor(lang, [["x", "3", "num"]]))]).toString();
  assert.equal(run("python", "python3", "-c", "x = x + 1\nreturn x"), "4\n");
  assert.equal(run("python", "python3", "-c", "x += 1\nreturn x"), "4\n");
  assert.equal(run("python", "python3", "-c", "from __future__ import annotations\nx += 1\nprint(x)", "output"), "4\n");
  assert.equal(run("python", "python3", "-c", "from __future__ import annotations\nx += 1\nreturn x"), "4\n");
  assert.equal(run("node", "node", "-e", "x += 1; return x"), "4\n");
  assert.equal(valueCode("sh", "echo", "", "k='1'\n"), "k='1'\necho");
  assert.ok(v.startsWith("x = 3"));
});

test("varsFor writes numbers and table results as numbers and lists, as org does (sh keeps strings)", () => {
  const tbl = "| name | n |\n| it's \"q\" | 3 |\n| x | -1.5 |\n| 007 | |";
  const vars: [string, string, string][] = [["k", "3", "num"], ["s", "3", "str"], ["r", "42", "ref"], ["t", tbl, "ref"], ["w", "| a |", "str"]];
  assert.equal(varsFor("python", vars), 'k = 3\ns = "3"\nr = 42\nt = [["name", "n"], ["it\'s \\"q\\"", 3], ["x", -1.5], ["007", ""]]\nw = "| a |"\n');
  assert.equal(varsFor("ruby", vars.slice(0, 4)), "k = 3\ns = '3'\nr = 42\nt = [['name', 'n'], ['it\\'s \"q\"', 3], ['x', -1.5], ['007', '']]\n");
  assert.equal(varsFor("perl", [["k", "3", "num"], ["t", "| a | 1 |", "ref"]]), "$k = 3;\n$t = [['a', 1]];\n");
  assert.equal(varsFor("sh", vars.slice(0, 2)), "k='3'\ns='3'\n");
  const t = `#+NAME: tbl\n| a | 1 |\n| b | 2 |\n\n#+begin_src python :var k=3 q="3" z=007 rows=tbl\necho\n#+end_src`;
  const j = babelJob(t, t.indexOf("echo"));
  assert.ok(j && "src" in j);
  assert.deepEqual(j.vars, [["k", "3", "num"], ["q", "3", "str"], ["z", "007", "str"], ["rows", "| a | 1 |\n| b | 2 |", "ref"]]);
  const has = (b: string) => { try { execFileSync(b, ["--version"], { stdio: "ignore" }); return true; } catch { return false; } };
  const run = (bin: string, flag: string, lang: string, tail: string) => execFileSync(bin, [flag, varsFor(lang, vars) + tail]).toString();
  if (has("python3")) assert.equal(run("python3", "-c", "python", "print(k * 2, s * 2, r + 1, t[2][1] * 2, t[1][0], sum(len(x) for x in t))"), "6 33 43 -3.0 it's \"q\" 8\n");
  if (has("node")) assert.equal(run("node", "-e", "node", "console.log(k + 1, s + 1, r + 1, t[1][1] + 1, t[1][0])"), "4 31 43 4 it's \"q\"\n");
  if (has("ruby")) assert.equal(run("ruby", "-e", "ruby", "puts [k * 2, s * 2, r + 1, t[1][1] + 1, t[1][0]].join(' ')"), "6 33 43 4 it's \"q\"\n");
  if (has("perl")) assert.equal(run("perl", "-e", "perl", "print join(' ', $k * 2, $s x 2, $r + 1, $t->[1][1] + 1, $t->[1][0], scalar @$t), qq(\\n)"), "6 33 43 4 it's \"q\" 4\n");
});

const nb = [
  "#+NAME: totals",
  "#+begin_src sh",
  "echo 42",
  "#+end_src",
  "",
  "#+RESULTS: totals",
  ": 42",
  "",
  "#+NAME: fresh",
  "#+begin_src sh :var n=totals",
  'echo "$n"',
  "#+end_src",
  "",
  "#+NAME: greet",
  "#+HEADER: :results output",
  '#+begin_src sh :var who="world" n=fresh',
  'echo "hi $who"',
  "#+end_src",
  "",
  "#+NAME: tbl",
  "| a | 1 |",
  "",
  "#+RESULTS: loose",
  "#+begin_example",
  "  x",
  "    y",
  "#+end_example",
  "",
  '#+CALL: greet(who="you", n=3)',
  "#+CALL: nope()",
].join("\n");

test("named finds a named block with its results, a named table and #+RESULTS: name", () => {
  assert.equal(named(nb, "totals")?.result, "42");
  assert.equal(named(nb, "totals")?.src?.code, "echo 42");
  assert.deepEqual([named(nb, "fresh")?.src?.code, named(nb, "fresh")?.result], ['echo "$n"', null]);
  assert.deepEqual(named(nb, "tbl"), { src: null, result: "| a | 1 |" });
  assert.deepEqual(named(nb, "loose"), { src: null, result: "x\n  y" });
  assert.equal(named(nb, "missing"), null);
});

test("callAt reads a #+CALL: line and its arguments", () => {
  assert.deepEqual(callAt('x\n  #+call: f(a=1, b="c d")\ny', 5), { name: "f", args: [["a", "1"], ["b", '"c d"']], indent: "  ", end: 27 });
  assert.equal(callAt("#+CALL: f", 0)?.name, "f");
  assert.equal(callAt("text", 0), null);
});

test("babelJob resolves :var from results, runs a missing dependency first and applies #+CALL: args", () => {
  const at = (s: string) => nb.indexOf(s);
  const fresh = babelJob(nb, at('echo "$n"'));
  assert.ok(fresh && "src" in fresh);
  assert.deepEqual([fresh.vars, fresh.name, fresh.at], [[["n", "42", "ref"]], "fresh", fresh.src]);
  // greet needs fresh's results: fresh runs first, with its own vars resolved.
  assert.deepEqual(babelJob(nb, at('echo "hi')), { need: fresh });
  const call = babelJob(nb, at("#+CALL: greet"));
  assert.ok(call && "src" in call);
  assert.deepEqual([call.vars, call.name, call.src.code, call.at.end], [[["who", "you", "str"], ["n", "3", "num"]], "", 'echo "hi $who"', at("\n#+CALL: nope")]);
  assert.deepEqual(babelJob(nb, at("#+CALL: nope")), { error: "No code block named “nope” in this note." });
  assert.equal(babelJob(nb, at("| a")), null);
});

test("babelJob reports unknown names, cycles and dependency chains without running anything", () => {
  const blk = (name: string, vars: string, res = "") => `#+NAME: ${name}\n#+begin_src sh :var ${vars}\necho\n#+end_src\n${res}\n`;
  assert.deepEqual(babelJob(blk("a", "x=ghost"), 20), { error: ":var x=ghost: no #+NAME: ghost in this note; nothing ran." });
  assert.deepEqual(babelJob(blk("a", "x=a", "#+RESULTS: a\n: 1"), 20), { error: ":var x=a is a cycle (a → a); nothing ran." });
  assert.deepEqual(babelJob(blk("a", "x=b") + blk("b", "y=a"), 20), { error: ":var y=a is a cycle (a → b → a); nothing ran." });
  const need = (j: unknown) => (j as { need: { name: string } }).need.name;
  const c = blk("c", "z=1"), b = blk("b", "y=c"), a = blk("a", "x=b");
  assert.equal(need(babelJob(a + b + c, 20)), "c");
  assert.equal(need(babelJob(a + b + c.replace("\n\n", "\n#+RESULTS: c\n: 1\n\n"), 20)), "b");
  assert.equal(need(babelJob("#+CALL: a()\n" + a + b + c, 3)), "c");
  assert.deepEqual(babelJob(blk("a", "x=b") + blk("b", "y=c") + blk("c", "z=a"), 20), { error: ":var z=a is a cycle (a → b → c → a); nothing ran." });
  assert.deepEqual(babelJob(blk("a", "1x=2"), 20), { error: ":var 1x: not a shell variable name." });
});

test(":post NAME(x=*this*) runs NAME on the result: *this* is the result, other args over its :vars", () => {
  const up = "#+NAME: up\n#+begin_src sh :var data=\"\" n=1\necho \"$data\" | tr a-z A-Z\n#+end_src\n";
  const j = postJob(up, "up(data=*this*, n=2)", "hi\nthere\n", ["me"]) as Job;
  assert.equal(j.name, "up");
  assert.deepEqual(j.vars, [["n", "2", "num"], ["data", "hi\nthere", "str"]]);
  assert.deepEqual((postJob(up, "up(*this*)", "42", []) as Job).vars, [["data", "", "str"], ["n", "1", "num"], ["this", "42", "num"]], "bare *this* binds this; a number is a number");
  assert.deepEqual((postJob(up, "up", "x", []) as Job).vars, [["data", "", "str"], ["n", "1", "num"]], "no args: its own :vars");
  const tbl = "| a | b |\n|---+---|\n| 1 | 2 |";
  assert.deepEqual((postJob(up, "up(data=*this*)", tbl + "\n", []) as Job).vars.find(([k]) => k === "data"), ["data", "| 1 | 2 |", "ref", "| a | b |"], "a table is a table :var, header split off");
  assert.deepEqual(postJob(up, "ghost(x=*this*)", "", []), { error: ":post ghost: no code block named “ghost” in this note; the result is the block's own." });
  assert.deepEqual(postJob(up, "up(data=*this*)", "", ["me", "up"]), { error: ":post up is a cycle (me → up → up); the result is the block's own." });
  assert.deepEqual(postJob(up, "up(data=nope)", "", []), { error: ":var data=nope: no #+NAME: nope in this note; the result is the block's own." });
  const dep = up.replace(":var data", ":var m=gen data") + "\n#+NAME: gen\n#+begin_src sh\necho 1\n#+end_src\n";
  assert.deepEqual(postJob(dep, "up(data=*this*)", "", []), { error: ":post up: “gen” has no results yet; run it first. The result is the block's own." });
});

test(":stdin NAME feeds the named results as the block's input, resolved like a :var", () => {
  const run = (head: string, rest = "") => babelJob(`#+begin_src sh ${head}\nwc -l\n#+end_src\n${rest}`, 3);
  const stdin = (j: unknown) => (j as Job).stdin;
  assert.equal(stdin(run("")), undefined);
  assert.equal(stdin(run(":stdin data", "#+NAME: data\n: a\n: b\n")), "a\nb\n", "text, one trailing newline");
  const tbl = "#+NAME: t\n| n | v |\n|---+---|\n| a | 1 |\n| b | 2 |\n";
  assert.equal(stdin(run(":stdin t", tbl)), "n\tv\na\t1\nb\t2\n", "a table whole, tab-separated, rules dropped");
  assert.equal(stdin(run(":stdin t :colnames yes", tbl)), "a\t1\nb\t2\n", ":colnames still applies");
  assert.deepEqual(run(":stdin ghost"), { error: ":stdin ghost: no #+NAME: ghost in this note; nothing ran." });
  const self = "#+NAME: me\n#+begin_src sh :stdin me\ncat\n#+end_src\n#+RESULTS: me\n: 1\n";
  assert.deepEqual(babelJob(self, 15), { error: ":stdin me is a cycle (me → me); nothing ran." });
  // A block without results runs first; its own :stdin comes along.
  const dep = "#+NAME: gen\n#+begin_src sh :stdin seed\ncat\n#+end_src\n\n#+NAME: seed\n: s\n";
  const j = run(":stdin gen", dep) as { need: Job };
  assert.equal(j.need.name, "gen");
  assert.equal(j.need.stdin, "s\n");
  assert.equal(stdin(run(":stdin gen", dep.replace("\n\n#+NAME: seed", "\n#+RESULTS: gen\n: out\n\n#+NAME: seed"))), "out\n");
});

test("resultsChange writes #+RESULTS: name and replaces it on a rerun", () => {
  const t = "#+NAME: n\n#+begin_src sh\necho\n#+end_src\nafter";
  const once = apply(t, resultsChange(t, srcAt(t, 12)!, "1", "n"));
  assert.equal(once, "#+NAME: n\n#+begin_src sh\necho\n#+end_src\n\n#+RESULTS: n\n: 1\nafter");
  assert.equal(apply(once, resultsChange(once, srcAt(once, 12)!, "2", "n")), "#+NAME: n\n#+begin_src sh\necho\n#+end_src\n\n#+RESULTS: n\n: 2\nafter");
  assert.equal(named(once, "n")?.result, "1");
});

test("named() finds a block among thousands without rescanning the note per block", () => {
  const text = Array.from({ length: 2000 }, (_, i) => `#+NAME: b${i}\n#+caption: c\n#+begin_src sh\necho ${i}\n#+end_src\n`).join("\n");
  assert.equal(named(text, "b1999")?.src?.code.trim(), "echo 1999");
  assert.equal(named(text, "b0")?.src?.code.trim(), "echo 0");
  assert.equal(named("#+NAME: x\r\n#+begin_src sh\r\necho\r\n#+end_src\r\n", "x")?.src?.lang, "sh");
});

test("blockArgs merges #+PROPERTY: header-args, header-args:LANG, #+HEADER: lines and the begin line", () => {
  const t = [
    "#+PROPERTY: header-args :tangle all.sh :mkdirp yes",
    "#+property: header-args:sh :var who=\"sh\"",
    "#+HEADER: :var stray=1",
    "",
    "#+NAME: a",
    "#+HEADER: :var x=1 :tangle far.sh",
    "#+header: :tangle near.sh",
    "#+begin_src sh :var y=2",
    "echo",
    "#+end_src",
    "#+begin_src python",
    "print(1)",
    "#+end_src",
  ].join("\n");
  const [sh, py] = srcBlocks(t);
  assert.deepEqual(blockArgs(t, sh), { tangle: "near.sh", mkdirp: "yes", var: 'who="sh" x=1 y=2' });
  assert.deepEqual(blockArgs(t, py), { tangle: "all.sh", mkdirp: "yes" });
  assert.deepEqual((tangleFiles(t, "n.org") as Tangled[]).map((f) => [f.path, f.blocks]), [["near.sh", 1], ["all.sh", 1]]);
  assert.deepEqual(blockArgs("#+HEADER: :var a=1\r\n#+begin_src sh\r\n#+end_src", srcBlocks("#+HEADER: :var a=1\r\n#+begin_src sh\r\n#+end_src")[0]), { var: "a=1" });
});

test("blockArgs reads the :header-args: properties of the headings a block is under", () => {
  const drawer = (...p: string[]) => [":PROPERTIES:", ...p, ":END:"];
  const t = [
    "#+PROPERTY: header-args :dir top :results silent",
    "#+begin_src sh",
    "#+end_src",
    "* Build",
    "SCHEDULED: <2026-12-21 Mon>",
    ...drawer(":header-args: :dir build :var a=1", ":HEADER-ARGS:SH: :tangle b.sh"),
    "#+begin_example",
    "* Not a heading",
    ...drawer(":header-args: :dir nope"),
    "#+end_example",
    "** Child",
    ...drawer(":header-args:sh: :dir child :var b=2"),
    "#+HEADER: :var c=3",
    "#+begin_src sh :var d=4",
    "#+end_src",
    "#+begin_src python",
    "#+end_src",
    "** Sibling",
    "#+begin_src SH",
    "#+end_src",
    "* Next",
    ":PROPERTIES:",
    ":header-args: :dir unclosed",
    "#+begin_src sh",
    "#+end_src",
  ].join("\n");
  const [top, child, py, sib, next] = srcBlocks(t).map((s) => blockArgs(t, s));
  assert.deepEqual(top, { dir: "top", results: "silent" }, "a block before the first heading");
  assert.deepEqual(child, { dir: "child", results: "silent", tangle: "b.sh", var: "a=1 b=2 c=3 d=4" });
  assert.deepEqual(py, { dir: "build", results: "silent", var: "a=1" }, "header-args:sh is for sh blocks only");
  assert.deepEqual(sib, { dir: "build", results: "silent", tangle: "b.sh", var: "a=1" }, "not a sibling's properties");
  assert.deepEqual(next, { dir: "top", results: "silent" }, "a drawer needs its :END:");
  assert.deepEqual((tangleFiles(t, "n.org") as Tangled[]).map((f) => [f.path, f.blocks]), [["b.sh", 2]]);
  const j = babelJob(t, t.indexOf("#+begin_src sh :var d=4"));
  assert.ok(j && "src" in j);
  assert.deepEqual(j.vars.map(([k, v]) => k + v), ["a1", "b2", "c3", "d4"]);
  const cut = "* A\n:PROPERTIES:\n:header-args: :dir a\n** B\n:END:\n#+begin_src sh\n#+end_src";
  assert.deepEqual(blockArgs(cut, srcBlocks(cut)[0]), {}, "a heading ends an unclosed drawer");
});

test("babelJob reads :var from #+PROPERTY: and #+HEADER:, the begin line winning", () => {
  const t = "#+PROPERTY: header-args :var a=1 b=2\n#+HEADER: :var b=3\n#+begin_src sh :var c=4 a=5\necho\n#+end_src";
  const j = babelJob(t, t.indexOf("echo"));
  assert.ok(j && "src" in j);
  assert.deepEqual(new Map(j.vars.map(([k, v]) => [k, v])), new Map([["a", "5"], ["b", "3"], ["c", "4"]]));
});

test("expandNoweb inserts named blocks with the line's prefix, nested, and leaves :noweb no and heredocs alone", () => {
  const t = [
    "#+NAME: greet",
    "#+begin_src sh :noweb yes",
    "  echo hi",
    "  <<who>>",
    "#+end_src",
    "#+NAME: who",
    "#+begin_src sh",
    "echo me",
    "echo <<raw>>",
    "#+end_src",
    "#+begin_src sh :noweb yes :tangle out.sh",
    "main() {",
    "  <<greet>>",
    "}",
    "cat <<EOF",
    "x <<<y>>",
    "EOF",
    "#+end_src",
    "#+begin_src sh :noweb no",
    "<<greet>>",
    "#+end_src",
  ].join("\n");
  const [greet, , main, off] = srcBlocks(t);
  assert.deepEqual(expandNoweb(t, greet, "run"), { code: "  echo hi\n  echo me\n  echo <<raw>>" });
  assert.deepEqual(expandNoweb(t, main, "run"), { code: "main() {\n  echo hi\n  echo me\n  echo <<raw>>\n}\ncat <<EOF\nx <<<y>>\nEOF" });
  assert.deepEqual(expandNoweb(t, off, "run"), { code: "<<greet>>" });
  assert.deepEqual(tangleFiles(t, "n.org"), [{ path: "out.sh", content: "main() {\n  echo hi\n  echo me\n  echo <<raw>>\n}\ncat <<EOF\nx <<<y>>\nEOF\n", exec: false, mkdirp: false, blocks: 1 }]);
  const j = babelJob(t, t.indexOf("main()"));
  assert.ok(j && "code" in j);
  assert.equal(j.code, (expandNoweb(t, main, "run") as { code: string }).code);
});

test("expandNoweb follows :noweb per mode (also from #+PROPERTY:) and reports cycles and unknown names", () => {
  const t = (args: string, body = "<<a>>") => `#+NAME: a\n#+begin_src sh\necho a\n#+end_src\n#+begin_src sh ${args}\n${body}\n#+end_src`;
  const b = (s: string) => srcBlocks(s)[1];
  assert.deepEqual(expandNoweb(t(":noweb tangle"), b(t(":noweb tangle")), "run"), { code: "<<a>>" });
  assert.deepEqual(expandNoweb(t(":noweb tangle"), b(t(":noweb tangle")), "tangle"), { code: "echo a" });
  assert.deepEqual(expandNoweb(t(":noweb eval"), b(t(":noweb eval")), "tangle"), { code: "<<a>>" });
  assert.deepEqual(expandNoweb(t(":noweb maybe"), b(t(":noweb maybe")), "run"), { code: "<<a>>" });
  const p = "#+PROPERTY: header-args :noweb yes\n" + t("");
  assert.deepEqual(expandNoweb(p, b(p), "run"), { code: "echo a" });
  assert.deepEqual(expandNoweb(t(":noweb yes", "<<nope>>"), b(t(":noweb yes", "<<nope>>")), "run"), { error: "<<nope>>: no code block named “nope” in this note; nothing ran." });
  const cyc = "#+NAME: x\n#+begin_src sh :noweb yes\n<<y>>\n#+end_src\n#+NAME: y\n#+begin_src sh :noweb yes\n<<x>>\n#+end_src";
  assert.deepEqual(expandNoweb(cyc, srcBlocks(cyc)[0], "run"), { error: "<<x>> is a cycle (x → y → x); nothing ran." });
  assert.deepEqual(babelJob(cyc, 30), { error: "<<x>> is a cycle (x → y → x); nothing ran." });
  assert.deepEqual(tangleFiles(cyc.replace(":noweb yes\n<<y>>", ":noweb yes :tangle o.sh\n<<y>>"), "n.org"), { error: "<<x>> is a cycle (x → y → x); nothing was tangled." });
});

test("resultsMode reads :results from #+HEADER and the file property", () => {
  const t = "#+PROPERTY: header-args :results silent\n#+HEADER: :results append\n#+begin_src sh\necho 1\n#+end_src\n#+begin_src sh\necho 2\n#+end_src\n";
  const [a, b] = srcBlocks(t);
  assert.equal(resultsMode(blockArgs(t, a)), "append");
  assert.equal(resultsMode(blockArgs(t, b)), "silent");
});

test("tangleFiles expands <<refs>> in a large note, first duplicate name wins", () => {
  const n = 600, parts = Array.from({ length: n }, (_, i) => `#+name: p${i}\n#+begin_src sh\necho ${i}\n#+end_src`);
  const t = [...parts, "#+name: p0\n#+begin_src sh\necho dup\n#+end_src", `#+begin_src sh :noweb yes :tangle all.sh\n${parts.map((_, i) => `<<p${i}>>`).join("\n")}\n#+end_src`].join("\n");
  const r = tangleFiles(t, "n.org");
  assert.ok(Array.isArray(r));
  assert.equal(r[0].content, Array.from({ length: n }, (_, i) => `echo ${i}`).join("\n") + "\n");
});

test("expandNoweb: with several refs on a line, the prefix holds earlier refs as their last line", () => {
  const run = (a: string) => { const t = `#+NAME: a\n#+begin_src sh\n${a}\n#+end_src\n#+NAME: b\n#+begin_src sh\nB1\nB2\n#+end_src\n#+begin_src sh :noweb yes\nx <<a>> <<b>>\n#+end_src`; return expandNoweb(t, srcAt(t, t.indexOf("x <<a"))!, "run"); };
  assert.deepEqual(run("A"), { code: "x A B1\nx A B2" });
  assert.deepEqual(run("A1\nA2"), { code: "x A1\nx A2 B1\nx A2 B2" });
});

test("resultsStatus: none stays quiet, silent shows the first line, a failure always warns", () => {
  assert.equal(resultsStatus("none", 0, "hi"), "");
  assert.equal(resultsStatus("silent", 0, "\nhi\nyo"), "Ran the block: hi");
  assert.equal(resultsStatus("silent", 0, ""), "Ran the block.");
  assert.equal(resultsStatus("none", 2, ""), "⚠ The block exited with 2.");
  assert.equal(resultsStatus("silent", null, ""), "⚠ The block was stopped.");
});

test("resultsChange with :wrap puts the output in a begin/end block, escaped and replaced on re-run", () => {
  const apply = (t: string, o: string, wrap?: string, append = false) => ((c) => t.slice(0, c.from) + c.insert + t.slice(c.to))(resultsChange(t, srcBlocks(t)[0], o, "n", append, wrap));
  const t = "#+NAME: n\n#+begin_src sh\nx\n#+end_src";
  const q = apply(t, "a\n", "quote");
  assert.equal(q, t + "\n\n#+RESULTS: n\n#+begin_quote\na\n#+end_quote");
  assert.equal(apply(q + "\nafter\n", "b\nc", "quote"), t + "\n\n#+RESULTS: n\n#+begin_quote\nb\nc\n#+end_quote\nafter\n");
  assert.match(apply(t, "a", ""), /#\+begin_results\na\n#\+end_results$/, "bare :wrap is results");
  assert.match(apply(t, "a", "src sh"), /#\+begin_src sh\na\n#\+end_src$/);
  assert.match(apply(q, "z", "example"), /#\+begin_example\nz\n#\+end_example$/, "a different wrap replaces the old block");
  const e = apply(t, "#+end_quote\n* h\nok", "quote");
  assert.match(e, /\n,#\+end_quote\n,\* h\nok\n#\+end_quote$/);
  assert.equal(named(e, "n")?.result, "#+end_quote\n* h\nok", "escapes are undone when :var reads it");
  assert.equal(apply(q, "z", "quote", true), apply(q, "z", undefined, true), "append ignores wrap");
});

test("tableInput: header from a rule under row 1, :colnames, :rownames, :hlines", () => {
  const t = "| n | v |\n|---+---|\n| a | 1 |\n| b | 2 |";
  assert.deepEqual(tableInput(t, {}), { text: "| a | 1 |\n| b | 2 |", header: "| n | v |" });
  assert.deepEqual(tableInput(t, { colnames: "no" }), { text: "| n | v |\n| a | 1 |\n| b | 2 |", header: undefined });
  assert.deepEqual(tableInput("| a | 1 |\n| b | 2 |", { colnames: "yes" }), { text: "| b | 2 |", header: "| a | 1 |" });
  assert.deepEqual(tableInput("| a | 1 |\n| b | 2 |", {}), { text: "| a | 1 |\n| b | 2 |", header: undefined });
  assert.deepEqual(tableInput(t, { rownames: "yes" }), { text: "| 1 |\n| 2 |", header: "| v |" });
  assert.equal(tableInput("| h |\n|---|\n| a |\n|---|\n| b |", { hlines: "yes" }).text, "| a |\n|---|\n| b |");
  assert.equal(varsFor("python", [["t", "| a |\n|---|\n| b |", "ref"]]), 't = [["a"], "hline", ["b"]]\n');
  assert.deepEqual(tableInput("| h |\n|---|", {}), { text: "", header: "| h |" });
  assert.deepEqual(tableInput("plain", {}), { text: "plain" });
});

test("babelJob hands a :var table to the block without its header, per the block's :colnames", () => {
  const doc = (a: string) => `#+NAME: t\n#+RESULTS: t\n| n |\n|---|\n| 1 |\n\n#+begin_src python :var x=t${a}\nx\n#+end_src\n`;
  const job = (a: string) => { const d = doc(a), j = babelJob(d, d.indexOf("x\n#+end") ); return j as any; };
  assert.deepEqual(job("").vars, [["x", "| 1 |", "ref", "| n |"]]);
  assert.deepEqual(job(" :colnames no").vars, [["x", "| n |\n| 1 |", "ref"]]);
});

test("tableOutput: plain text splits on tabs, else whitespace; JSON non-arrays too", () => {
  assert.equal(tableOutput("a b\tc\n1\t2\n"), "| a b | c |\n| 1   | 2 |");
  assert.equal(tableOutput("a 1\n\nbb   22\n"), "| a  |  1 |\n| bb | 22 |");
  assert.equal(tableOutput("x\ny\n"), "| x |\n| y |");
  assert.equal(tableOutput("a b c\nd e\n"), "| a | b | c |\n| d | e |   |");
  assert.equal(tableOutput("1,2\n", "| n |"), "| n   |\n|-----|\n| 1,2 |");
  assert.equal(tableOutput("42"), "| 42 |");
  assert.equal(tableOutput("\n"), null);
  assert.equal(tableOutput("[1,2]"), "| 1 | 2 |");
});

test("tableOutput: | lines, JSON rows, header re-added, ragged rows, cells with |, fallbacks", () => {
  assert.equal(tableOutput("|a|1|\n|bb|22|\n"), "| a  |  1 |\n| bb | 22 |");
  assert.equal(tableOutput('[["a", 1], ["b", null]]\n', "| n | v |"), "| n | v |\n|---+---|\n| a | 1 |\n| b |   |");
  assert.equal(tableOutput("[[1], [2, 3]]"), "| 1 |   |\n| 2 | 3 |", "ragged rows are padded");
  assert.equal(tableOutput('["x|y", "a\\nb"]'), "| x\\verty | a b |", "a flat list is one row");
  assert.equal(tableOutput("[]"), "");
  assert.equal(tableOutput("[]", "| h |"), "| h |\n|---|");
  assert.equal(tableOutput("[1]", "| a | b |"), "| a | b |\n|---+---|\n| 1 |   |", "as wide as the header");
  for (const o of ["", "\n\n"]) assert.equal(tableOutput(o), null, JSON.stringify(o));
  assert.equal(tableOutput("hello"), "| hello |");
  assert.equal(tableOutput('{"a": 1}'), '| {"a": | 1} |', "an object is just text");
  assert.equal(resultsTable({ results: "value table append" }), true);
  assert.equal(resultsTable({ results: "append" }), false);
  assert.equal(resultsMode({ results: "table append" }), "append", ":results table append still appends");
});

test("resultsChange writes a table result unprefixed, replaces it on re-run and appends rows", () => {
  const apply = (t: string, o: string, append = false) => ((c) => t.slice(0, c.from) + c.insert + t.slice(c.to))(resultsChange(t, srcBlocks(t)[0], o, "", append, undefined, "", true));
  const t = "  #+begin_src python\n  x\n  #+end_src";
  const a = apply(t, "| a | 1 |");
  assert.equal(a, t + "\n\n  #+RESULTS:\n  | a | 1 |");
  assert.equal(apply(a + "\nafter", "| b |"), t + "\n\n  #+RESULTS:\n  | b |\nafter");
  assert.equal(apply(a, "| c | 2 |", true), a + "\n  | c | 2 |");
  assert.equal(named(apply(a, "| c | 2 |", true).replace("#+RESULTS:", "#+RESULTS: r"), "r")?.result, "| a | 1 |\n| c | 2 |");
  assert.equal(apply(t + "\n#+RESULTS:\n: old", "| c |", true), t + "\n#+RESULTS:\n: old\n  : | c |", "appended to `: ` lines it stays `: ` lines");
});

test("babelJob carries a :var table's stripped header; valueCode prints python and node lists as JSON in table mode", () => {
  const doc = (a: string) => `#+NAME: t\n#+RESULTS: t\n| n |\n|---|\n| 1 |\n\n#+begin_src python :var x=t${a}\nx\n#+end_src\n`;
  const job = (a: string) => { const d = doc(a); return babelJob(d, d.indexOf("x\n#+end")) as any; };
  assert.equal(job("").header, "| n |");
  assert.equal(job(" :colnames no").header, undefined);
  assert.equal(job(' :var y="s"').header, "| n |");
  const has = (b: string) => { try { execFileSync(b, ["--version"], { stdio: "ignore" }); return true; } catch { return false; } };
  const run = (bin: string, lang: string, code: string, table = true) => execFileSync(bin, [lang === "python" ? "-c" : "-e", valueCode(lang, code, "", "", table)]).toString();
  if (has("python3")) {
    assert.equal(tableOutput(run("python3", "python", "return [('a', 1), ['b', None]]"), "| k | v |"), "| k | v |\n|---+---|\n| a | 1 |\n| b |   |");
    assert.equal(run("python3", "python", "return 'hi'"), "hi\n");
    assert.equal(run("python3", "python", "return [1]", false), "[1]\n");
  }
  if (has("node")) {
    assert.equal(tableOutput(run("node", "node", "return [['a', 1], ['b|c']]")), "| a       | 1 |\n| b\\vertc |   |");
    assert.equal(run("node", "node", "return 'hi'"), "hi\n");
  }
});

test("evalMode reads :eval, inherited from #+PROPERTY and overridden per block", () => {
  const m = (a: string) => evalMode(headerArgs(`#+begin_src sh ${a}`));
  assert.deepEqual(["", ":eval yes", ":eval no", ":eval NEVER", ":eval query", ":eval no-export", ":eval never-export", ":eval query-export", ":eval"].map(m),
    ["yes", "yes", "no", "no", "query", "yes", "yes", "yes", "yes"]);
  const t = "#+PROPERTY: header-args :eval no\n#+begin_src sh\na\n#+end_src\n#+begin_src sh :eval yes\nb\n#+end_src";
  const [a, b] = srcBlocks(t);
  assert.equal(evalMode(blockArgs(t, a)), "no");
  assert.equal(evalMode(blockArgs(t, b)), "yes");
});

test("wrapCode puts :prologue and :epilogue around the code, not into tangling", () => {
  assert.equal(wrapCode("echo b", {}), "echo b");
  assert.equal(wrapCode("echo b", { prologue: "set -e", epilogue: "echo c" }), "set -e\necho b\necho c");
  assert.equal(wrapCode("echo b", { prologue: " ", epilogue: "echo c" }), "echo b\necho c");
  assert.deepEqual(headerArgs('#+begin_src sh :prologue "set -euo pipefail" :epilogue "echo x"'), { prologue: "set -euo pipefail", epilogue: "echo x" });
  const doc = '#+PROPERTY: header-args:sh :prologue "set -e"\n#+HEADER: :epilogue "echo z"\n#+begin_src sh :tangle a.sh\necho b\n#+end_src\n';
  const src = srcBlocks(doc)[0], args = blockArgs(doc, src);
  assert.equal(wrapCode("echo b", args), "set -e\necho b\necho z");
  const t = tangleFiles(doc, "n.org");
  assert.ok(Array.isArray(t) && !t[0].content.includes("set -e"));

});

test("runOrder lists the blocks a batch runs in order, skipping mermaid and :wrap src results, stable as results are written", () => {
  const t = "* A\n#+begin_src sh\necho 1\n#+end_src\n\n#+begin_src mermaid\ngraph TD\n#+end_src\n* B\n  #+begin_src sh :wrap src sh\n  echo 2\n  #+end_src\n";
  const at = (x: string) => runOrder(x).map((p) => srcBlocks(x).find((s) => s.from === p)!.code);
  assert.deepEqual(at(t), ["echo 1", "  echo 2"]);
  assert.deepEqual(runOrder(""), []);
  // Results written under each block, the second one as a src block of its own: same entries, same order.
  let x = t;
  for (const k of [1, 0]) {
    const s = srcBlocks(x).find((b) => b.from === runOrder(x)[k])!;
    const c = resultsChange(x, s, "out", "", false, k ? "src sh" : undefined);
    x = x.slice(0, c.from) + c.insert + x.slice(c.to);
  }
  assert.equal(srcBlocks(x).length, 4, "the :wrap src result is a block");
  assert.deepEqual(at(x), ["echo 1", "  echo 2"]);
});

test(":results file: fileTarget joins :output-dir and :file, relative to the note's folder; others are refused", () => {
  const f = (a: string) => fileTarget(headerArgs(`#+begin_src sh ${a}`));
  assert.equal(f(":file x.png"), null, ":file alone does nothing special");
  assert.equal(f(":results output file :file out/x.txt"), "out/x.txt", "output file: stdout goes to the same target");
  assert.equal(resultsFile(headerArgs("#+begin_src sh :results silent file")), "file");
  assert.equal(resultsFile(headerArgs("#+begin_src sh :results file output")), "output");
  assert.equal(resultsFile(headerArgs("#+begin_src sh :results output")), "");
  assert.match((f(":results output file") as { error: string }).error, /output goes to/);
  assert.equal(f(":results output file :file ../x.txt") !== null && typeof f(":results output file :file ../x.txt"), "object");
  assert.equal(f(":results file :file x.png"), "x.png");
  assert.equal(f(":results file :file ./img/x.png"), "img/x.png");
  assert.equal(f(":results file :output-dir img/ :file x.png"), "img/x.png");
  assert.equal(f(':results file :file "img\\x.png"'), "img/x.png", "Windows separators become /");
  for (const bad of [":file /tmp/x.png", ":file ../x.png", ":file a/../../x", ":file ~/x.png", ":file C:\\x.png", ":output-dir .. :file x.png", ""]) {
    const r = f(":results file " + bad);
    assert.ok(r !== null && typeof r === "object", bad);
  }
  assert.match((f(":results file") as { error: string }).error, /needs :file/);
});

test(":results file writes #+RESULTS: with a file link, replacing any result, also on append", async () => {
  const t = "#+begin_src sh :results file :file x.png\necho > \"$file\"\n#+end_src";
  const src = srcBlocks(t)[0], apply = (x: string, c: { from: number; to: number; insert: string }) => x.slice(0, c.from) + c.insert + x.slice(c.to);
  const once = apply(t, resultsChange(t, src, "ignored", "", false, undefined, "", false, "x.png"));
  assert.equal(once, t + "\n\n#+RESULTS:\n[[file:x.png]]");
  assert.equal(apply(once, resultsChange(once, src, "", "", true, undefined, "", false, "y.png")), t + "\n\n#+RESULTS:\n[[file:y.png]]");
  const old = t + "\n\n#+RESULTS: n\n: a\n: b\n\nafter";
  assert.equal(apply(old, resultsChange(old, src, "", "n", false, undefined, "ab", false, "x.png")), t + "\n\n#+RESULTS[ab]: n\n[[file:x.png]]\n\nafter");
  assert.equal(resultsAt(once, src.end)!.body, "[[file:x.png]]", "read back as one link");
  // The :cache hash covers :file and :output-dir like any other header argument.
  const k = (a: string) => cacheKey("x", [], headerArgs(`#+begin_src sh :results file ${a}`));
  assert.notEqual(await k(":file a.png"), await k(":file b.png"));
  assert.notEqual(await k(":file a.png"), await k(":file a.png :output-dir img"));
});

test(":results file passes the absolute path as `file` in each language; a :var file= wins", () => {
  const v = withFile([["n", "3", "num"]], "/notes/x.png");
  assert.equal(varsFor("sh", v), "n='3'\nfile='/notes/x.png'\n");
  assert.equal(varsFor("python", v), 'n = 3\nfile = "/notes/x.png"\n');
  assert.equal(varsFor("node", v), 'n = 3\nfile = "/notes/x.png"\n');
  assert.equal(varsFor("ruby", v), "n = 3\nfile = '/notes/x.png'\n");
  assert.equal(varsFor("perl", v), "$n = 3;\n$file = '/notes/x.png';\n");
  assert.deepEqual(withFile([["file", "mine.png", "str"]], "/notes/x.png"), [["file", "mine.png", "str"]]);
});

test("runOrder includes #+CALL: lines outside blocks, in document order", () => {
  const t = "* A\n#+NAME: f\n#+begin_src sh :var x=1\necho $x\n#+end_src\n#+CALL: f(x=2)\n#+RESULTS: f\n: 2\n* B\n#+begin_src org\n#+CALL: f(x=3)\n#+end_src\n  #+call: f(x=4)\n";
  const first = (p: number) => t.slice(p).split("\n")[0];
  assert.deepEqual(runOrder(t).map(first), ["#+begin_src sh :var x=1", "#+CALL: f(x=2)", "#+begin_src org", "  #+call: f(x=4)"]);
  assert.ok(runOrder(t).every((p) => srcAt(t, p) || callAt(t, p)));
});

test("inlineForms finds src_LANG[hdr]{code} with balanced braces and call_NAME[hdr](args)[hdr], not mid-word", () => {
  const l = "Sum: src_sh[:results silent]{f() { echo {a}; }; f} and call_sq[:var y=2](x=3)[:results replace] end";
  const [s, c] = inlineForms(l);
  assert.deepEqual(s, { from: 5, to: 50, head: ":results silent", lang: "sh", code: "f() { echo {a}; }; f" });
  assert.deepEqual(c, { from: 55, to: l.indexOf(" end"), head: ":var y=2 :results replace", name: "sq", args: [["x", "3"]] });
  assert.deepEqual(inlineForms("src_sh{echo hi"), [], "unbalanced");
  assert.deepEqual(inlineForms("foo_call_x(1) a-src_sh{x} call_x without parens"), []);
  assert.equal((inlineForms("(src_sh{x})")[0] as { code: string }).code, "x");
});

test("inlineAt: only with the cursor inside the form, outside blocks, keyword lines and code spans", () => {
  const t = "Line src_sh{echo hi} and src_sh{echo 2} text\n";
  assert.equal(inlineAt(t, 5)?.from, 5);
  assert.equal(inlineAt(t, 12)?.to, 20);
  assert.equal(inlineAt(t, 20), null, "just after the closing }");
  assert.equal(inlineAt(t, 2), null, "plain text on the same line");
  assert.equal((inlineAt(t, 30) as { code: string }).code, "echo 2", "the form around the cursor");
  assert.equal(inlineAt("x call_sq(x=1) y", 8)?.to, 14);
  assert.equal(inlineAt("x call_sq(x=1) y", 14), null, "just after the closing )");
  assert.equal(inlineAt("#+begin_example\nsrc_sh{x}\n#+end_example\n", 18), null);
  assert.equal(inlineAt("#+begin_example\nsrc_sh{x}\n", 18)?.from, 16, "an unclosed block is text");
  assert.equal(inlineAt("# src_sh{x}", 4), null);
  assert.equal(inlineAt("see ~src_sh{x}~ and =call_a()= ok", 6), null);
  assert.equal(inlineAt("see =call_a()= ok", 7), null);
});

test("inlineResult writes {{{results(=out=)}}} after the form, replaces it on a re-run, first line only", () => {
  const t = "A src_sh{echo hi} b";
  const run = (x: string, out: string) => { const c = inlineResult(x, { to: 17 }, out); return x.slice(0, c.from) + c.insert + x.slice(c.to); };
  const once = run(t, "hi\n");
  assert.equal(once, "A src_sh{echo hi} {{{results(=hi=)}}} b");
  assert.equal(run(once, "hi\n"), once, "idempotent");
  assert.equal(run(once, "a, b\nmore\n"), "A src_sh{echo hi} {{{results(=a\\, b=)}}} b");
  assert.equal(run(t, ""), "A src_sh{echo hi} {{{results()}}} b");
  assert.equal(run(t, "x}}}y"), "A src_sh{echo hi} {{{results(=x}} }y=)}}} b");
  const c = inlineResult(once, { to: 17 }, "saved\n", "img/a.png");
  assert.equal(once.slice(0, c.from) + c.insert + once.slice(c.to), "A src_sh{echo hi} {{{results([[file:img/a.png]])}}} b", ":results file links the file");
});

test("babelJob runs inline forms: src_ with its args over heading args, call_ with its args over the block's :var", () => {
  const t = "* H\n:PROPERTIES:\n:header-args:sh: :dir /tmp\n:END:\nRun src_sh[:var x=1 :results silent]{echo $x} now.\n\n#+NAME: sq\n#+begin_src sh :var n=2\necho $((n*n))\n#+end_src\n\nIt is call_sq(n=3)[:results replace].\n";
  const j = babelJob(t, t.indexOf("echo $x")) as Job;
  assert.equal(j.src.inline, true);
  assert.equal(j.code, "echo $x");
  assert.deepEqual(j.vars, [["x", "1", "num"]]);
  assert.deepEqual(j.inline, { from: t.indexOf("src_sh"), to: t.indexOf(" now."), head: ":var x=1 :results silent" });
  const a = jobArgs(t, j);
  assert.equal(a.dir, "/tmp");
  assert.equal(a.results, "silent");
  const c = babelJob(t, t.indexOf("call_sq") + 2) as Job;
  assert.equal(c.src.code, "echo $((n*n))");
  assert.deepEqual(c.vars, [["n", "3", "num"]]);
  assert.equal(c.inline!.to, t.indexOf(".\n", t.indexOf("call_sq")));
  assert.equal(jobArgs(t, c).results, "replace");
  assert.equal(babelJob(t, t.indexOf("Run")), null, "plain text: Ctrl+Enter keeps its default");
  assert.deepEqual(babelJob("call_nope()", 1), { error: "No code block named “nope” in this note." });
});

test(":var of a :results file result is the file's path (joined to the note's folder), not the link", () => {
  const nb = (l: string) => `#+NAME: plot\n#+begin_src sh :results file :file x.png\nx\n#+end_src\n\n#+RESULTS: plot\n${l}\n\n#+begin_src sh :var img=plot\necho $img\n#+end_src\n`;
  const v = (l: string, dir?: string) => (babelJob(nb(l), nb(l).indexOf("echo $img"), dir) as { vars: unknown }).vars;
  assert.deepEqual(v("[[file:img/x.png]]", "/n/notes"), [["img", "/n/notes/img/x.png", "str"]]);
  assert.deepEqual(v("[[file:img/x.png]]"), [["img", "img/x.png", "str"]], "no folder: as written");
  assert.deepEqual(v("[[file:/abs/x.png]]", "/n"), [["img", "/abs/x.png", "str"]]);
  assert.deepEqual(v("[[file:x.org::*Head]]", "/n/"), [["img", "/n/x.org", "str"]], "::search stripped");
  assert.deepEqual(v(": plain", "/n"), [["img", "plain", "ref"]]);
});

test("resultsChange with :results drawer writes a :results: drawer, replaced, appended inside and read back", () => {
  const apply = (t: string, o: string, append = false, wrap?: string, drawer = true) => ((c) => t.slice(0, c.from) + c.insert + t.slice(c.to))(resultsChange(t, srcBlocks(t)[0], o, "n", append, wrap, "", false, "", false, drawer));
  const t = "#+NAME: n\n#+begin_src sh\nx\n#+end_src";
  const d = apply(t, "a\nb\n");
  assert.equal(d, t + "\n\n#+RESULTS: n\n:results:\na\nb\n:end:");
  assert.equal(apply(d + "\nafter\n", "z"), t + "\n\n#+RESULTS: n\n:results:\nz\n:end:\nafter\n", "re-run replaces");
  assert.equal(apply(d + "\nafter\n", "c", true), t + "\n\n#+RESULTS: n\n:results:\na\nb\nc\n:end:\nafter\n", "append goes inside");
  assert.equal(apply(d, "c", true, undefined, false), t + "\n\n#+RESULTS: n\n: a\n: b\n: c", "without the flag a drawer becomes : lines");
  assert.match(apply(t + "\n\n#+RESULTS: n\n: o", "c", true), /\n: o\n:results:\nc\n:end:$|: o\n: c$/, "other results keep the old path");
  const e = apply(t, "* h\n#+x\n:END:\nok");
  assert.match(e, /\n:results:\n,\* h\n,#\+x\n,:END:\nok\n:end:$/);
  assert.equal(named(e, "n")?.result, "* h\n#+x\n:END:\nok", "escapes are undone");
  assert.equal(resultsAt(e + "\nafter", srcBlocks(e)[0].end)?.to, e.length, "the drawer is not closed early");
  assert.match(apply(t, "a", false, "quote"), /#\+begin_quote/, ":wrap wins");
  assert.equal(apply(t, ""), t + "\n\n#+RESULTS: n\n:results:\n:end:");
});

test("resultsDrawer and resultsWrap read :results words", () => {
  assert.ok(resultsDrawer({ results: "replace drawer" }) && resultsDrawer({ results: "RAW" }) && !resultsDrawer({ results: "table" }));
  assert.equal(resultsWrap({ results: "org" }), "src org");
  assert.equal(resultsWrap({ results: "org", wrap: "quote" }), "quote");
  assert.equal(resultsWrap({}), undefined);
});

test("a passed note gives the same job as computing it", () => {
  const t = "#+PROPERTY: header-args :var a=1\n#+NAME: x\n#+BEGIN_SRC sh\necho $a\n#+END_SRC\n\n#+BEGIN_SRC sh :post x(this=*this*)\necho hi\n#+END_SRC\n";
  const pos = t.lastIndexOf("echo hi"), note = noteArgs(t);
  assert.deepEqual(babelJob(t, pos, "", note), babelJob(t, pos));
  assert.deepEqual(postJob(t, "x(this=*this*)", "hi", [], "", note), postJob(t, "x(this=*this*)", "hi", []));
});
