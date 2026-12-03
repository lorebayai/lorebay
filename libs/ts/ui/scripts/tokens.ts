import { mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parse } from "yaml";

type TokenMap = Record<string, unknown>;
type Declarations = Map<string, string>;

function record(value: unknown, token: string): TokenMap {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`${token}: expected a token mapping`);
  }
  return value as TokenMap;
}

function scalar(value: unknown, token: string): string {
  if (
    (typeof value !== "string" && typeof value !== "number") ||
    (typeof value === "number" && !Number.isFinite(value))
  ) {
    throw new Error(`${token}: expected a string or number`);
  }
  return String(value);
}

function stringLiteral(value: unknown, token: string): string {
  const escapes: Record<string, string> = {
    '"': '\\"',
    "\\": "\\\\",
    "\b": "\\b",
    "\t": "\\t",
    "\n": "\\n",
    "\f": "\\f",
    "\r": "\\r",
  };
  const escaped = scalar(value, token).replace(
    /["\\\p{Cc}\u2028\u2029\uD800-\uDFFF]/gu,
    (character) =>
      escapes[character] ??
      "\\u" + character.charCodeAt(0).toString(16).padStart(4, "0"),
  );
  return '"' + escaped + '"';
}

function literal(value: unknown, token: string): string {
  const result = scalar(value, token);
  if (/[{}]/.test(result)) {
    throw new Error(`${token}: unsupported token reference ${result}`);
  }
  return result;
}

function yaml(source: string, token: string): TokenMap {
  try {
    const value: unknown = parse(source);
    return record(value, token);
  } catch (error) {
    throw new Error(`${token}: invalid YAML`, { cause: error });
  }
}

function kebab(value: string): string {
  return value
    .replace(/([a-z])([A-Z])/g, "$1-$2")
    .replaceAll(" ", "-")
    .toLowerCase();
}

function section(source: string, heading: string): string {
  const lines = source.split(/\r?\n/);
  const start = lines.indexOf(`## ${heading}`);
  if (start === -1) throw new Error(`${heading}: missing section`);
  const end = lines.findIndex(
    (line, index) => index > start && /^## /.test(line),
  );
  return lines.slice(start + 1, end === -1 ? undefined : end).join("\n");
}

function cells(line: string): string[] {
  return line
    .trim()
    .slice(1, -1)
    .split("|")
    .map((cell) => cell.replaceAll("`", "").trim());
}

function table(source: string, heading: string, headers: string[]): string[][] {
  const lines = section(source, heading).split("\n");
  const start = lines.findIndex(
    (line) =>
      line.trim().startsWith("|") &&
      cells(line).join("|") === headers.join("|"),
  );
  const separator = lines[start + 1];
  if (start === -1 || !separator || !/^\|[\s:|\-]+\|$/.test(separator)) {
    throw new Error(`${heading}: missing ${headers.join(" / ")} table`);
  }
  const rows: string[][] = [];
  for (const line of lines.slice(start + 2)) {
    if (!line.trim().startsWith("|")) break;
    const row = cells(line);
    if (row.length !== headers.length || row.some((cell) => !cell)) {
      throw new Error(`${heading}.${row[0] ?? "table"}: invalid table row`);
    }
    rows.push(row);
  }
  if (!rows.length) throw new Error(`${heading}: empty table`);
  return rows;
}

function emit(selector: string, declarations: Declarations): string {
  return `${selector} {\n${[...declarations].map(([name, value]) => `  ${name}: ${value};`).join("\n")}\n}`;
}

function generate(source: string): { css: string; typescript: string } {
  const frontMatter = /^---\r?\n([\s\S]*?)\r?\n---(?:\r?\n|$)/.exec(
    source,
  )?.[1];
  if (!frontMatter) throw new Error("front matter: missing YAML block");
  const design = yaml(frontMatter, "front matter");
  const root: Declarations = new Map([["color-scheme", "light dark"]]);
  const dark: Declarations = new Map([["color-scheme", "dark"]]);
  const references = new Map<string, string>();
  const add = (
    group: string,
    name: string,
    property: string,
    value: unknown,
  ) => {
    root.set(property, literal(value, `${group}.${name}`));
    references.set(`${group}.${name}`, property);
  };

  const colors = record(design.colors, "colors");
  for (const [name, value] of Object.entries(colors)) {
    const color = literal(value, `colors.${name}`);
    if (name.startsWith("illustration-")) {
      add("colors", name, `--${name}`, color);
    } else if (name.endsWith("-dark")) {
      if (!(name.slice(0, -5) in colors)) {
        throw new Error(`colors.${name}: missing light twin`);
      }
    } else {
      const twin = `${name}-dark`;
      if (!(twin in colors)) throw new Error(`colors.${name}: missing ${twin}`);
      add("colors", name, `--color-${name}`, color);
      dark.set(`--color-${name}`, literal(colors[twin], `colors.${twin}`));
    }
  }

  const families = new Set<string>();
  for (const [family, fallbacks] of table(source, "Typography", [
    "Family",
    "Fallbacks",
  ])) {
    if (
      !family ||
      !fallbacks ||
      !["Fraunces", "Instrument Sans", "IBM Plex Mono", "Google Sans"].includes(
        family,
      )
    ) {
      throw new Error(
        `Typography.${family ?? "family"}: unsupported font family`,
      );
    }
    const quote = (name: string) => (name.includes(" ") ? `"${name}"` : name);
    const names = [
      ...(family === "IBM Plex Mono" || family === "Google Sans"
        ? []
        : [`"${family} Variable"`]),
      `"${family}"`,
      ...fallbacks.split(",").map((name) => quote(name.trim())),
    ];
    root.set(`--font-${kebab(family)}`, names.join(", "));
    families.add(family);
  }

  const typography = record(design.typography, "typography");
  const typographyProperties = new Set([
    "fontFamily",
    "fontSize",
    "fontWeight",
    "lineHeight",
    "letterSpacing",
    "fontVariation",
  ]);
  for (const [name, value] of Object.entries(typography)) {
    const token = `typography.${name}`;
    const level = record(value, token);
    for (const [property, entry] of Object.entries(level)) {
      if (!typographyProperties.has(property))
        throw new Error(`${token}.${property}: unknown property`);
      literal(entry, `${token}.${property}`);
    }
    const family = scalar(level.fontFamily, `${token}.fontFamily`);
    const size = scalar(level.fontSize, `${token}.fontSize`);
    const weight = scalar(level.fontWeight, `${token}.fontWeight`);
    const lineHeight = scalar(level.lineHeight, `${token}.lineHeight`);
    if (!families.has(family))
      throw new Error(`${token}.fontFamily: unknown family ${family}`);
    if (!/^\d+(?:\.\d+)?px$/.test(size))
      throw new Error(`${token}.fontSize: expected px`);
    if (!/^\d+$/.test(weight))
      throw new Error(`${token}.fontWeight: expected a weight`);
    if (!/^\d+(?:\.\d+)?$/.test(lineHeight))
      throw new Error(`${token}.lineHeight: expected a number`);
    add(
      "typography",
      name,
      `--type-${name}`,
      `${weight} ${String(Number.parseFloat(size) / 16)}rem/${lineHeight} var(--font-${kebab(family)})`,
    );
    for (const [property, suffix] of [
      ["letterSpacing", "tracking"],
      ["fontVariation", "variation"],
    ] as const) {
      if (level[property] !== undefined) {
        root.set(
          `--type-${name}-${suffix}`,
          scalar(level[property], `${token}.${property}`),
        );
      }
    }
  }

  for (const [group, prefix] of [
    ["rounded", "radius"],
    ["spacing", "space"],
  ] as const) {
    for (const [name, value] of Object.entries(record(design[group], group))) {
      add(group, name, `--${prefix}-${name}`, value);
    }
  }

  for (const [name, light, night] of table(source, "Elevation & Depth", [
    "Token",
    "Light",
    "Dark",
    "Use",
  ])) {
    if (!name || !light || !night)
      throw new Error("Elevation & Depth: invalid shadow row");
    if (!name.startsWith("shadow-"))
      throw new Error(`${name}: expected shadow token`);
    root.set(`--${name}`, literal(light, name));
    dark.set(`--${name}`, literal(night, name));
  }

  for (const heading of ["Motion", "Marketing pages"]) {
    for (const [name, value] of table(source, heading, [
      "Token",
      "Value",
      "Use",
    ])) {
      if (!name || !value) throw new Error(`${heading}: invalid token row`);
      root.set(`--${name}`, literal(value, name));
    }
  }

  const componentsYaml = /```yaml\s*\n([\s\S]*?)\n```/.exec(
    section(source, "Components"),
  )?.[1];
  if (!componentsYaml) throw new Error("components: missing YAML block");
  const components = record(
    yaml(componentsYaml, "components").components,
    "components",
  );
  const componentProperties = new Set([
    "backgroundColor",
    "textColor",
    "typography",
    "rounded",
    "padding",
    "height",
    "width",
    "size",
  ]);
  for (const [name, value] of Object.entries(components)) {
    for (const [property, entry] of Object.entries(
      record(value, `components.${name}`),
    )) {
      const token = `components.${name}.${property}`;
      if (!componentProperties.has(property))
        throw new Error(`${token}: unknown property`);
      let resolved = scalar(entry, token);
      if (/[{}]/.test(resolved)) {
        const reference = /^\{([^{}]+)\}$/.exec(resolved)?.[1];
        const target = reference ? references.get(reference) : undefined;
        if (!target)
          throw new Error(`${token}: unknown token reference ${resolved}`);
        resolved = `var(${target})`;
      }
      root.set(`--${name}-${kebab(property)}`, resolved);
    }
  }

  const timings = [
    ["tooltipDelayMs", "duration-tooltip-delay"],
    ["loadingDelayMs", "duration-loading-delay"],
    ["toastDurationMs", "duration-toast"],
  ] as const;
  const exports = timings.map(([name, token]) => {
    const value = root.get(`--${token}`);
    if (!value || !/^\d+(?:\.\d+)?ms$/.test(value))
      throw new Error(`${token}: expected milliseconds (ms)`);
    return `export const ${name}: number = ${String(Number.parseFloat(value))};`;
  });
  exports.push(
    `export const surfaceLight: string = ${stringLiteral(colors.surface, "colors.surface")};`,
    `export const surfaceDark: string = ${stringLiteral(colors["surface-dark"], "colors.surface-dark")};`,
  );
  return {
    css: `${emit(":root", root)}\n\n@media (prefers-color-scheme: dark) {\n${emit(
      ':root:not([data-theme="light"])',
      dark,
    )
      .split("\n")
      .map((line) => `  ${line}`)
      .join(
        "\n",
      )}\n}\n\n${emit(':root[data-theme="light"]', new Map([["color-scheme", "light"]]))}\n\n${emit(':root[data-theme="dark"]', dark)}\n`,
    typescript: `${exports.join("\n")}\n`,
  };
}

try {
  const designPath =
    process.argv[2] ??
    fileURLToPath(new URL("../design/DESIGN.md", import.meta.url));
  const outDir =
    process.argv[3] ??
    fileURLToPath(new URL("../src/styles/", import.meta.url));
  const generated = generate(await readFile(designPath, "utf8"));
  await mkdir(outDir, { recursive: true });
  const files = [
    ["tokens.css", generated.css],
    ["tokens.ts", generated.typescript],
  ] as const;
  const temporaryPaths: string[] = [];
  try {
    for (const [name, contents] of files) {
      const temporaryPath = resolve(
        outDir,
        `.${name}.${String(process.pid)}.tmp`,
      );
      temporaryPaths.push(temporaryPath);
      await writeFile(temporaryPath, contents);
    }
    for (const [index, [name]] of files.entries()) {
      const temporaryPath = temporaryPaths[index];
      if (!temporaryPath) throw new Error(`${name}: missing temporary file`);
      await rename(temporaryPath, resolve(outDir, name));
    }
  } finally {
    await Promise.all(temporaryPaths.map((path) => rm(path, { force: true })));
  }
} catch (error) {
  console.error(
    error instanceof Error ? error.message : "Token generation failed",
  );
  process.exitCode = 1;
}
