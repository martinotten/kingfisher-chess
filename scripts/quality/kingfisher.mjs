#!/usr/bin/env node
// Quality gates for the `kingfisher/` workspace. Run from the repository root:
//   node scripts/quality/kingfisher.mjs coverage
//   node scripts/quality/kingfisher.mjs diff-coverage <base-sha>
//   node scripts/quality/kingfisher.mjs mutation <base-sha>
//   node scripts/quality/kingfisher.mjs combine <result.json>...
// Thresholds come from quality/config.json. Mutation supports MUTATION_SHARD=k/n and
// MUTATION_RESULT=<file> like scripts/quality/mutation.mjs.
import { execFileSync, spawnSync } from "node:child_process";
import {
  appendFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { pathToFileURL } from "node:url";
import { changedLines, diffCoverage, parseLcov } from "./diff-coverage.mjs";
import {
  CARGO_MUTANTS_TESTED,
  DIFF_PREFIX,
  combineResults,
  rustCounts,
  score,
} from "./mutation.mjs";

const WORKSPACE = "kingfisher";
const LCOV = "coverage/kingfisher.lcov";

const git = (...args) =>
  execFileSync("git", ["-c", "core.quotePath=false", ...args], {
    encoding: "utf8",
    maxBuffer: 1 << 28,
  });

function report(lines) {
  const text = lines.join("\n");
  console.log(text);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${text}\n`);
}

function thresholds() {
  return JSON.parse(readFileSync("quality/config.json", "utf8")).thresholds;
}

const pct = ({ covered, total }) => (total ? (100 * covered) / total : 100);

export function isKingfisherSource(file) {
  const match = /^kingfisher\/(?:.*\/)?src\/(.+\.rs)$/.exec(file);
  if (!match) return false;
  const parts = match[1].split("/");
  const name = parts.pop();
  if (parts.includes("tests")) return false;
  return !/^(?:tests?\.rs|test_.*\.rs|.*_tests?\.rs)$/.test(name);
}

// Removes comments, string literals and attributes; enough to tell whether a source file has
// any item besides `mod` declarations. A parse failure is left in place and counts as code.
function stripRustNoise(source) {
  let out = "";
  let i = 0;
  const n = source.length;
  const skipBlockComment = () => {
    let depth = 1;
    i += 2;
    while (i < n && depth > 0) {
      if (source[i] === "/" && source[i + 1] === "*") {
        depth++;
        i += 2;
      } else if (source[i] === "*" && source[i + 1] === "/") {
        depth--;
        i += 2;
      } else {
        i++;
      }
    }
  };
  const skipQuoted = (quote) => {
    i++;
    while (i < n) {
      if (source[i] === "\\") {
        i += 2;
        continue;
      }
      if (source[i] === quote) {
        i++;
        return;
      }
      i++;
    }
  };
  const skipAttribute = () => {
    i++;
    if (source[i] === "!") i++;
    while (i < n && /\s/.test(source[i])) i++;
    if (source[i] !== "[") return;
    let depth = 0;
    while (i < n) {
      const ch = source[i];
      if (ch === "/" && source[i + 1] === "/") {
        while (i < n && source[i] !== "\n") i++;
      } else if (ch === "/" && source[i + 1] === "*") {
        skipBlockComment();
      } else if (ch === '"') {
        skipQuoted('"');
      } else if (ch === "[") {
        depth++;
        i++;
      } else if (ch === "]") {
        depth--;
        i++;
        if (depth === 0) return;
      } else {
        i++;
      }
    }
  };
  while (i < n) {
    const ch = source[i];
    if (ch === "/" && source[i + 1] === "/") {
      while (i < n && source[i] !== "\n") i++;
    } else if (ch === "/" && source[i + 1] === "*") {
      skipBlockComment();
      out += " ";
    } else if (ch === "#") {
      skipAttribute();
      out += " ";
    } else if (ch === '"') {
      const start = i;
      skipQuoted('"');
      out += source.slice(start, i);
    } else {
      out += ch;
      i++;
    }
  }
  return out;
}

export function hasExecutableLines(source) {
  const stripped = stripRustNoise(source);
  const rest = stripped
    .replace(/\b(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+[A-Za-z_][A-Za-z0-9_]*\s*;/g, "")
    .replace(/[\s;]+/g, "");
  return rest.length > 0;
}

function fileHasNoExecutableLines(file, root = process.cwd()) {
  const path = resolve(root, file);
  return existsSync(path) && !hasExecutableLines(readFileSync(path, "utf8"));
}

function makeLcovPathsRelative(file, root = process.cwd()) {
  const workspaceRoot = resolve(root, WORKSPACE);
  const rootPrefix = `${resolve(root)}${sep}`;
  const lines = readFileSync(file, "utf8")
    .split("\n")
    .map((line) => {
      if (!line.startsWith("SF:")) return line;
      const raw = line.slice(3).trim().replace(/^file:\/\//, "");
      if (raw.startsWith(rootPrefix)) return `SF:${raw.slice(rootPrefix.length).split(sep).join("/")}`;
      let abs;
      if (isAbsolute(raw)) abs = raw;
      else if (existsSync(resolve(workspaceRoot, raw))) abs = resolve(workspaceRoot, raw);
      else if (existsSync(resolve(root, raw))) abs = resolve(root, raw);
      else abs = resolve(workspaceRoot, raw);
      return `SF:${relative(root, abs).split(sep).join("/")}`;
    });
  writeFileSync(file, lines.join("\n"));
}

function runCoverage() {
  const root = process.cwd();
  const workspaceRoot = resolve(root, WORKSPACE);
  const lcov = resolve(root, LCOV);
  mkdirSync(dirname(lcov), { recursive: true });
  const env = { ...process.env };
  delete env.CARGO_TARGET_DIR;
  env.CARGO_LLVM_COV_TARGET_DIR = resolve(workspaceRoot, "target/llvm-cov-target");
  const clean = spawnSync("cargo", ["llvm-cov", "clean", "--profraw-only"], {
    cwd: workspaceRoot,
    env,
    stdio: "inherit",
  });
  if (clean.error) throw clean.error;
  let status = clean.status;
  if (clean.status === 0) {
    const run = spawnSync(
      "cargo",
      [
        "llvm-cov",
        "--workspace",
        "--locked",
        "--all-features",
        "--lcov",
        "--output-path",
        lcov,
      ],
      { cwd: workspaceRoot, env, stdio: "inherit" },
    );
    if (run.error) throw run.error;
    status = run.status;
  }
  if (existsSync(lcov)) makeLcovPathsRelative(lcov, root);
  const lines = ["### Kingfisher coverage", `Report: ${LCOV}`];
  if (existsSync(lcov)) {
    const coverage = parseLcov([readFileSync(lcov, "utf8")], root);
    let total = 0;
    let covered = 0;
    for (const { lines: entries } of coverage.values()) {
      for (const hits of entries.values()) {
        total++;
        if (hits > 0) covered++;
      }
    }
    lines.push(`Lines: ${covered}/${total} covered (${pct({ covered, total }).toFixed(1)}%)`);
  }
  if (status !== 0) lines.push("", `FAILED: cargo llvm-cov exited with ${status ?? "an error"}`);
  report(lines);
  return status === 0 ? 0 : 1;
}

function changedSourceFiles(base) {
  const diff = git(
    "diff",
    "-U0",
    "--no-color",
    ...DIFF_PREFIX,
    `${base}...HEAD`,
    "--",
    WORKSPACE,
  );
  const changed = new Map();
  for (const [file, lines] of changedLines(diff)) {
    if (isKingfisherSource(file)) changed.set(file, lines);
  }
  return changed;
}

function diffCoverageSummary(result, threshold, fail) {
  return [
    "### Kingfisher diff coverage",
    `Changed lines: ${result.lines.covered}/${result.lines.total} covered (${pct(result.lines).toFixed(1)}%, gate ${threshold.lines}%)`,
    `Changed branches: ${result.branches.covered}/${result.branches.total} covered (${pct(result.branches).toFixed(1)}%, gate ${threshold.branches}%)`,
    ...(fail.length ? ["", "FAILED:", ...fail.map((f) => `  ${f}`)] : []),
    ...(result.uncovered.length
      ? ["", "Uncovered changed lines:", ...result.uncovered.map((u) => `  ${u}`)]
      : []),
  ];
}

function runDiffCoverage(base) {
  const root = process.cwd();
  const changed = changedSourceFiles(base);
  const lcov = resolve(root, LCOV);
  const missingReport = existsSync(lcov) ? null : LCOV;
  const coverage = parseLcov(missingReport ? [] : [readFileSync(lcov, "utf8")], root);
  for (const file of [...changed.keys()]) {
    if (!coverage.has(file) && fileHasNoExecutableLines(file, root)) changed.delete(file);
  }
  const result = diffCoverage(coverage, changed, { isSource: isKingfisherSource });
  const threshold = thresholds().diffCoverage;
  const fail = [];
  if (missingReport) fail.push(`coverage report missing: ${missingReport}`);
  if (pct(result.lines) < threshold.lines)
    fail.push(`lines ${pct(result.lines).toFixed(1)}% < ${threshold.lines}%`);
  if (pct(result.branches) < threshold.branches)
    fail.push(`branches ${pct(result.branches).toFixed(1)}% < ${threshold.branches}%`);
  if (result.missingFiles.length)
    fail.push(`changed source files in no coverage report: ${result.missingFiles.join(", ")}`);
  report(diffCoverageSummary(result, threshold, fail));
  return fail.length ? 1 : 0;
}

// cargo-mutants exit codes that mean "the mutants were tested": 0 all caught, 2 some missed,
// 3 some timed out. Exit 4 (the unmutated baseline failed) and 1/70 (errors) measured nothing.
export function classifyMutationRun(status, hasOutcomes) {
  if (status === null || status === undefined) return "error";
  if (!CARGO_MUTANTS_TESTED.has(status)) return "error";
  if (!hasOutcomes) return status === 0 ? "no-mutants" : "error";
  return "tested";
}

function readMissed(dir) {
  const file = join(dir, "missed.txt");
  if (!existsSync(file)) return [];
  return readFileSync(file, "utf8")
    .trim()
    .split("\n")
    .filter(Boolean)
    .map((l) => `  ${WORKSPACE}/${l.trim()}`);
}

function workspaceDiff(base) {
  return git(
    "diff",
    "--no-color",
    ...DIFF_PREFIX,
    `--relative=${WORKSPACE}`,
    `${base}...HEAD`,
    "--",
    WORKSPACE,
  );
}

// cargo-mutants mutates files in place; the checkout must never be the tree it mutates.
function stageWorkspace() {
  const stage = mkdtempSync(join(tmpdir(), "kingfisher-mutants-"));
  for (const file of git("ls-files", "-z", "--", WORKSPACE).split("\0").filter(existsSync)) {
    mkdirSync(dirname(join(stage, file)), { recursive: true });
    cpSync(file, join(stage, file), { verbatimSymlinks: true });
  }
  return stage;
}

function mutationResult(diff, root) {
  const empty = { counts: { killed: 0, survived: 0 }, survivors: [], broken: [] };
  if (!diff.trim() || !/^diff --git a\/.*\.rs b\/.*\.rs$/m.test(diff)) {
    return { ...empty, noMutants: true };
  }
  const stage = stageWorkspace();
  try {
    const part = (process.env.MUTATION_SHARD || "all").replace("/", "-of-");
    const out = resolve(root, "reports/mutation", `${WORKSPACE}-${part}`);
    rmSync(out, { recursive: true, force: true });
    mkdirSync(out, { recursive: true });
    const patch = join(out, "changes.diff");
    writeFileSync(patch, diff);
    const shard = process.env.MUTATION_SHARD ? ["--shard", process.env.MUTATION_SHARD] : [];
    const target = resolve(root, process.env.CARGO_TARGET_DIR ?? `${WORKSPACE}/target/mutants`);
    const run = spawnSync(
      "cargo",
      [
        "mutants",
        "--dir",
        join(stage, WORKSPACE),
        "--in-place",
        "--workspace",
        "--all-features",
        "-C=--locked",
        "--no-shuffle",
        "--in-diff",
        patch,
        "--output",
        out,
        ...shard,
      ],
      {
        cwd: resolve(root, WORKSPACE),
        stdio: "inherit",
        env: { ...process.env, CARGO_TARGET_DIR: target },
      },
    );
    if (run.error) {
      return {
        ...empty,
        broken: [WORKSPACE],
        errors: [run.error.message],
      };
    }
    const outcomes = join(out, "mutants.out", "outcomes.json");
    const kind = classifyMutationRun(run.status, existsSync(outcomes));
    if (kind === "error") {
      return {
        ...empty,
        broken: [WORKSPACE],
        errors: [`cargo-mutants exited with ${run.status ?? "an error"}`],
      };
    }
    if (kind === "no-mutants") return { ...empty, noMutants: true };
    const result = JSON.parse(readFileSync(outcomes, "utf8"));
    return {
      counts: rustCounts(result),
      survivors: readMissed(join(out, "mutants.out")),
      broken: [],
    };
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}

function mutationVerdict(result) {
  const threshold = thresholds().mutation.rust;
  if (result.broken?.length || result.errors?.length) {
    report([
      "### Kingfisher mutation",
      "FAILED: mutants were not tested",
      ...(result.errors ?? []).map((e) => `  ${e}`),
      ...(result.broken?.length ? [`  not tested: ${result.broken.join(", ")}`] : []),
    ]);
    return 1;
  }
  const total = result.counts.killed + result.counts.survived;
  if (!total) {
    report(["### Kingfisher mutation", "No mutants in the changed code; gate passes."]);
    return 0;
  }
  const s = score(result.counts);
  report([
    "### Kingfisher mutation",
    `Score on changed code: ${s.toFixed(1)}% (gate ${threshold}%) — killed ${result.counts.killed}, survived ${result.counts.survived}`,
    ...(result.survivors.length ? ["", "Surviving mutants:", ...result.survivors] : []),
  ]);
  return s >= threshold ? 0 : 1;
}

function runMutation(base) {
  const root = process.cwd();
  const result = mutationResult(workspaceDiff(base), root);
  if (process.env.MUTATION_RESULT) {
    writeFileSync(process.env.MUTATION_RESULT, JSON.stringify(result, null, 2));
    if (result.noMutants) return 0;
    return result.broken?.length || result.errors?.length ? 1 : 0;
  }
  return mutationVerdict(result);
}

function runCombine(files) {
  const results = files.map((file) => JSON.parse(readFileSync(file, "utf8")));
  const combined = combineResults(results);
  combined.errors = results.flatMap((r) => r.errors ?? []);
  return mutationVerdict(combined);
}

function main([command, first, ...rest]) {
  if (command === "coverage") return runCoverage();
  if (command === "diff-coverage" && first) return runDiffCoverage(first);
  if (command === "mutation" && first) return runMutation(first);
  if (command === "combine" && first) return runCombine([first, ...rest]);
  console.error(
    "usage: kingfisher.mjs coverage | diff-coverage <base-sha> | mutation <base-sha> | combine <file>...",
  );
  return 2;
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (error) {
    report(["### Kingfisher", `FAILED: ${error.message}`]);
    process.exitCode = 1;
  }
}
