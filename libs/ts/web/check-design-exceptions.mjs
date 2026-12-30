import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const webDir = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(webDir, "../../..");
const repoPath = "libs/ts/web/design-exceptions.json";
const knownRules = [
  "font-size",
  "font-weight",
  "page-width",
  "surface-gradient",
];

function readExceptions(text, label) {
  const data = JSON.parse(text);
  if (!data || typeof data !== "object" || Array.isArray(data)) {
    throw new Error(`${label}: expected a JSON object mapping rule to files.`);
  }
  const keys = Object.keys(data);
  const badKeys = keys.filter((key) => !knownRules.includes(key));
  const missingKeys = knownRules.filter((key) => !keys.includes(key));
  if (badKeys.length || missingKeys.length) {
    throw new Error(
      `${label}: rules must match known set (unknown: ${badKeys.join(", ") || "none"}; missing: ${missingKeys.join(", ") || "none"}).`,
    );
  }
  return data;
}

function parseBaseArg(argv) {
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--base") return argv[i + 1] ?? "";
    if (argv[i].startsWith("--base=")) return argv[i].slice("--base=".length);
  }
  return "";
}

function resolveBase(explicitBase) {
  if (explicitBase) {
    return execFileSync(
      "git",
      ["rev-parse", "--verify", `${explicitBase}^{commit}`],
      { cwd: webDir, encoding: "utf8" },
    ).trim();
  }
  for (const candidate of ["origin/main", "main"]) {
    try {
      return execFileSync("git", ["merge-base", candidate, "HEAD"], {
        cwd: webDir,
        encoding: "utf8",
        stdio: ["ignore", "pipe", "ignore"],
      }).trim();
    } catch {
      continue;
    }
  }
  throw new Error(
    "Cannot resolve a base commit for design-exceptions.json; pass --base <ref> or fetch origin/main.",
  );
}

const current = readExceptions(
  readFileSync(join(webDir, "design-exceptions.json"), "utf8"),
  repoPath,
);
const errors = [];

for (const rule of knownRules) {
  const files = current[rule];
  if (!Array.isArray(files)) {
    errors.push(`${rule}: expected an array of relative paths.`);
    continue;
  }
  for (let i = 0; i < files.length; i++) {
    const file = files[i];
    if (
      typeof file !== "string" ||
      !file.startsWith("src/") ||
      file.includes("..")
    ) {
      errors.push(`${rule}: invalid path ${JSON.stringify(file)}.`);
      continue;
    }
    if (!existsSync(join(webDir, file))) {
      errors.push(`${rule}: missing file ${file}.`);
    }
    if (i > 0 && files[i - 1] >= file) {
      errors.push(`${rule}: list must be sorted and unique near ${file}.`);
    }
  }
}

const baseRef = resolveBase(parseBaseArg(process.argv.slice(2)));
const listed = execFileSync(
  "git",
  ["ls-tree", "--name-only", baseRef, "--", repoPath],
  { cwd: repoRoot, encoding: "utf8" },
).trim();

if (listed === repoPath) {
  const baseText = execFileSync("git", ["show", `${baseRef}:${repoPath}`], {
    cwd: repoRoot,
    encoding: "utf8",
  });
  const base = readExceptions(baseText, `${baseRef}:${repoPath}`);
  for (const rule of knownRules) {
    const allowed = new Set(base[rule]);
    for (const file of current[rule]) {
      if (!allowed.has(file)) {
        errors.push(
          `${rule}: new exception ${file} is not allowed; fix the screen instead.`,
        );
      }
    }
  }
}

if (errors.length) {
  console.error(errors.join("\n"));
  process.exit(1);
}
