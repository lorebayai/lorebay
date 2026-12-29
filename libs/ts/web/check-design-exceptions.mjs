import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const webDir = dirname(fileURLToPath(import.meta.url));
const repoPath = "libs/ts/web/design-exceptions.json";
const knownRules = [
  "font-size",
  "font-weight",
  "multiple-primary-buttons",
  "page-width",
  "surface-gradient",
  "text-transform",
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

function findBaseRef() {
  if (process.env.MOON_BASE) return process.env.MOON_BASE;
  for (const candidate of ["origin/main", "main"]) {
    try {
      return execFileSync("git", ["merge-base", candidate, "HEAD"], {
        cwd: webDir,
        encoding: "utf8",
        stdio: ["ignore", "pipe", "ignore"],
      }).trim();
    } catch {
      // Try next candidate.
    }
  }
  return "";
}

const baseRef = findBaseRef();
if (baseRef) {
  let baseText = "";
  try {
    baseText = execFileSync("git", ["show", `${baseRef}:${repoPath}`], {
      cwd: webDir,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    });
  } catch {
    // The base commit predates design-exceptions.json.
  }
  if (baseText) {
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
}

if (errors.length) {
  console.error(errors.join("\n"));
  process.exit(1);
}
