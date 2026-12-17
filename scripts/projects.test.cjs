const { execFileSync } = require("node:child_process");
const fs = require("node:fs"),
  path = require("node:path"),
  assert = require("node:assert/strict");
const base = fs.mkdtempSync(
  path.join(require("node:os").tmpdir(), "fdera projects "),
);
try {
  const git = (...args) =>
    execFileSync("git", args, { cwd: base, stdio: "pipe" });
  for (const repo of ["alpha", "beta"]) {
    git("init", "-b", "main", repo);
    git(
      "-C",
      repo,
      "-c",
      "user.name=Test",
      "-c",
      "user.email=test@example.com",
      "commit",
      "--allow-empty",
      "-m",
      "init",
    );
  }
  git("-C", "alpha", "worktree", "add", "--detach", "../linked checkout");
  git(
    "-C",
    "alpha",
    "worktree",
    "lock",
    "--reason",
    "in use",
    "../linked checkout",
  );
  fs.writeFileSync(path.join(base, "linked checkout", "new.txt"), "dirty");
  git("-C", "alpha", "branch", "baseline");
  git("-C", "alpha", "branch", "--set-upstream-to=baseline", "main");
  git("-C", "alpha", "-c", "user.name=Test", "-c", "user.email=test@example.com",
    "commit", "--allow-empty", "-m", "ahead");
  const data = JSON.parse(
    execFileSync(process.env.FDERA_BIN || "target/debug/fdera", [
      "projects",
      ...["linked checkout", "beta", "alpha", "missing"].map((p) =>
        path.join(base, p),
      ),
    ]),
  );
  assert.equal(data.projects.length, 2);
  assert.equal(data.errors.length, 1);
  const trees = data.projects[0].trees;
  assert.equal(trees.length, 2);
  assert.equal(trees[0].status, "Clean");
  assert.equal(trees[0].upstream, "baseline");
  assert.equal(trees[0].ahead, 1);
  assert.equal(trees[0].behind, 0);
  assert.equal(trees[1].changes, 1);
  assert.equal(trees[1].upstream, undefined);
  assert.equal(trees[1].status, "Modified");
  assert.equal(trees[1].locked, "in use");
  assert.equal(trees[1].detached, true);
  console.log(
    "Passed: two repositories, duplicate linked path, missing path, clean, dirty, locked, detached",
  );
} finally {
  fs.rmSync(base, { recursive: true, force: true });
}
