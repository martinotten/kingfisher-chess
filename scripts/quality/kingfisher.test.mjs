// Run with: node --test scripts/quality/kingfisher.test.mjs
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { classifyMutationRun, hasExecutableLines, isKingfisherSource } from "./kingfisher.mjs";

const SCRIPT = fileURLToPath(new URL("kingfisher.mjs", import.meta.url));
const CONFIG = JSON.stringify({
  thresholds: { diffCoverage: { lines: 90, branches: 90 }, mutation: { rust: 95 } },
});

function write(root, file, content) {
  mkdirSync(dirname(join(root, file)), { recursive: true });
  writeFileSync(join(root, file), content);
}

function git(root, ...args) {
  return execFileSync("git", args, {
    cwd: root,
    encoding: "utf8",
    env: {
      ...process.env,
      GIT_AUTHOR_NAME: "Test",
      GIT_AUTHOR_EMAIL: "test@example.com",
      GIT_COMMITTER_NAME: "Test",
      GIT_COMMITTER_EMAIL: "test@example.com",
    },
  });
}

function commit(root, message) {
  git(root, "add", "-A");
  git(root, "-c", "commit.gpgsign=false", "commit", "-q", "-m", message);
  return git(root, "rev-parse", "HEAD").trim();
}

// A repository whose base commit predates kingfisher/.
function baseRepository() {
  const root = mkdtempSync(join(tmpdir(), "kingfisher-diff-"));
  git(root, "init", "-q");
  write(root, "quality/config.json", CONFIG);
  write(root, "README.md", "before kingfisher\n");
  const base = commit(root, "base");
  write(
    root,
    "kingfisher/crates/domain/src/lib.rs",
    "//! Domain rules.\n\nmod flow;\n",
  );
  write(
    root,
    "kingfisher/crates/domain/src/flow.rs",
    "//! One flow.\n\npub fn answer() -> u8 {\n    42\n}\n",
  );
  write(
    root,
    "kingfisher/crates/domain/src/flow/tests.rs",
    "#[test]\nfn tests_answer() {\n    assert_eq!(super::answer(), 42);\n}\n",
  );
  commit(root, "add kingfisher");
  return { root, base };
}

function runDiffCoverage(root, base, lcov, env = {}) {
  write(root, "coverage/kingfisher.lcov", lcov);
  return spawnSync(process.execPath, [SCRIPT, "diff-coverage", base], {
    cwd: root,
    encoding: "utf8",
    env: { ...process.env, ...env },
  });
}

// --- pure logic ---------------------------------------------------------------------------------

test("kingfisher sources are Rust files under src, excluding test files", () => {
  assert.ok(isKingfisherSource("kingfisher/checks/src/lib.rs"));
  assert.ok(isKingfisherSource("kingfisher/crates/domain/src/flow.rs"));
  assert.ok(isKingfisherSource("kingfisher/crates/adapters/engine/src/flow/part.rs"));
  assert.ok(!isKingfisherSource("kingfisher/crates/domain/tests/corpus.rs"));
  assert.ok(!isKingfisherSource("kingfisher/crates/domain/src/flow/tests.rs"));
  assert.ok(!isKingfisherSource("kingfisher/crates/domain/src/flow/tests/part.rs"));
  assert.ok(!isKingfisherSource("kingfisher/crates/domain/src/flow_test.rs"));
  assert.ok(!isKingfisherSource("crates/ec-db/src/pool.rs"));
  assert.ok(!isKingfisherSource("kingfisher/crates/domain/src/flow.txt"));
});

test("a file of docs, attributes and module declarations has no executable lines", () => {
  const onlyModules = [
    "//! Domain rules.\n",
    "/* block /* nested */ comment */\n",
    "#![allow(missing_docs)]\n",
    "#[cfg(test)]\n",
    "mod flow;\n",
    "pub(crate) mod other;\n",
    "#[doc = \"mod not_really;\"]\n",
    "mod real;\n",
  ].join("\n");
  assert.equal(hasExecutableLines(onlyModules), false);
  assert.equal(hasExecutableLines(""), false);
  assert.equal(hasExecutableLines("// just a comment\n"), false);
});

test("any item besides module declarations is executable", () => {
  assert.equal(hasExecutableLines("mod flow;\nuse flow::answer;\n"), true);
  assert.equal(hasExecutableLines("mod flow;\npub fn answer() -> u8 { 42 }\n"), true);
  assert.equal(hasExecutableLines("#[cfg(test)]\nmod tests {\n    #[test]\n    fn a() {}\n}\n"), true);
  assert.equal(hasExecutableLines("pub enum Answer { Yes }\n"), true);
});

test("failed baselines and errors never count as tested", () => {
  for (const status of [0, 2, 3]) {
    assert.equal(classifyMutationRun(status, true), "tested");
  }
  assert.equal(classifyMutationRun(0, false), "no-mutants");
  assert.equal(classifyMutationRun(2, false), "error");
  assert.equal(classifyMutationRun(3, false), "error");
  for (const status of [1, 4, 70, null, undefined]) {
    assert.equal(classifyMutationRun(status, true), "error");
    assert.equal(classifyMutationRun(status, false), "error");
  }
});

test("combine passes, fails on survivors and never passes an untested part", () => {
  const root = mkdtempSync(join(tmpdir(), "kingfisher-combine-"));
  try {
    write(root, "quality/config.json", CONFIG);
    const save = (name, result) => {
      const file = join(root, `${name}.json`);
      writeFileSync(file, JSON.stringify(result));
      return file;
    };
    const run = (...files) =>
      spawnSync(process.execPath, [SCRIPT, "combine", ...files], {
        cwd: root,
        encoding: "utf8",
      });
    const passing = save("pass", {
      counts: { killed: 19, survived: 1 },
      survivors: ["kingfisher/x.rs:1"],
      broken: [],
    });
    const passingResult = run(passing);
    assert.equal(passingResult.status, 0, passingResult.stdout + passingResult.stderr);
    assert.match(passingResult.stdout, /Score on changed code: 95\.0%/);
    assert.match(passingResult.stdout, /kingfisher\/x\.rs:1/);

    const failing = save("fail", {
      counts: { killed: 1, survived: 7 },
      survivors: [],
      broken: [],
    });
    assert.equal(run(failing).status, 1);

    const empty = save("empty", { counts: { killed: 0, survived: 0 }, survivors: [], broken: [] });
    const emptyResult = run(empty);
    assert.equal(emptyResult.status, 0);
    assert.match(emptyResult.stdout, /No mutants in the changed code/);

    const broken = save("broken", {
      counts: { killed: 0, survived: 0 },
      survivors: [],
      broken: ["kingfisher"],
      errors: ["cargo-mutants exited with 4"],
    });
    const brokenResult = run(broken);
    assert.equal(brokenResult.status, 1);
    assert.match(brokenResult.stdout, /mutants were not tested/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

// --- end to end diff coverage -------------------------------------------------------------------

test("diff coverage passes a base before kingfisher and ignores module-only files and tests", () => {
  const { root, base } = baseRepository();
  try {
    const summary = join(root, "summary.md");
    const lcov = [
      "SF:kingfisher/crates/domain/src/flow.rs",
      "DA:3,1",
      "DA:4,1",
      "BRDA:3,0,0,1",
      "BRDA:3,0,1,1",
      "end_of_record",
    ].join("\n");
    const r = runDiffCoverage(root, base, lcov, { GITHUB_STEP_SUMMARY: summary });
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /Changed lines: 2\/2 covered \(100\.0%, gate 90%\)/);
    assert.match(r.stdout, /Changed branches: 2\/2 covered \(100\.0%, gate 90%\)/);
    assert.match(readFileSync(summary, "utf8"), /### Kingfisher diff coverage/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("diff coverage lists uncovered lines and files missing from the report", () => {
  const { root, base } = baseRepository();
  try {
    write(root, "kingfisher/crates/domain/src/extra.rs", "pub fn extra() {}\n");
    commit(root, "add an uncovered source file");
    const lcov = [
      "SF:kingfisher/crates/domain/src/flow.rs",
      "DA:3,1",
      "DA:4,0",
      "BRDA:3,0,0,1",
      "BRDA:3,0,1,0",
      "end_of_record",
    ].join("\n");
    const r = runDiffCoverage(root, base, lcov);
    assert.equal(r.status, 1, r.stdout + r.stderr);
    assert.match(r.stdout, /Changed lines: 1\/2 covered \(50\.0%, gate 90%\)/);
    assert.match(r.stdout, /Changed branches: 1\/2 covered \(50\.0%, gate 90%\)/);
    assert.match(r.stdout, /kingfisher\/crates\/domain\/src\/flow\.rs:4/);
    assert.match(r.stdout, /changed source files in no coverage report: kingfisher\/crates\/domain\/src\/extra\.rs/);
    assert.ok(!/lib\.rs/.test(r.stdout), r.stdout);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
