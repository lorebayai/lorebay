import { existsSync, readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import {
  parse,
  TYPE,
  type MessageFormatElement,
} from "@formatjs/icu-messageformat-parser";

/** A locale's messages under a `messages/` folder, by `<area>.<dotted key>`. */
export function readCatalog(
  root: string,
  locale: string,
): Map<string, unknown> {
  const messages = new Map<string, unknown>();
  const add = (key: string, value: unknown) => {
    if (typeof value === "object" && value !== null)
      for (const [name, inner] of Object.entries(value))
        add(`${key}.${name}`, inner);
    else messages.set(key, value);
  };
  const folder = path.join(root, locale);
  for (const file of areaFiles(folder))
    add(
      file.slice(0, -".json".length),
      JSON.parse(readFileSync(path.join(folder, file), "utf8")),
    );
  return messages;
}

function areaFiles(folder: string): string[] {
  return existsSync(folder)
    ? readdirSync(folder).filter((file) => file.endsWith(".json"))
    : [];
}

/** The ICU arguments and tags a message takes, such as `{count}` and `<v>`. */
function takes(message: unknown): string {
  if (typeof message !== "string") throw new Error("not text");
  const found = new Set<string>();
  const visit = (elements: readonly MessageFormatElement[]) => {
    for (const element of elements) {
      if (element.type === TYPE.literal || element.type === TYPE.pound)
        continue;
      if (element.type === TYPE.tag) {
        found.add(`<${element.value}>`);
        visit(element.children);
        continue;
      }
      found.add(`{${element.value}}`);
      if (element.type === TYPE.plural || element.type === TYPE.select)
        for (const option of Object.values(element.options))
          visit(option.value);
    }
  };
  visit(parse(message));
  return [...found].sort().join(" ") || "nothing";
}

/** A message that asks a person to type a `lorebay` command. */
export const namesCommand = /(?<![\w./-])lorebay [a-z]/;

/**
 * Compares each locale's catalogs with English under every `messages/` folder.
 * Returns one line per problem, so an empty list passes.
 */
export function checkCatalogs(
  messageRoots: readonly string[],
  locales: readonly string[],
): string[] {
  const problems: string[] = [];
  for (const root of messageRoots) {
    const english = readCatalog(root, "en");
    const index = path.join(root, "index.ts");
    const imports = existsSync(index) ? readFileSync(index, "utf8") : undefined;
    for (const locale of locales) {
      const report = (problem: string) => {
        problems.push(`${root}/${locale}: ${problem}`);
      };
      if (imports !== undefined && !imports.includes(`from "./${locale}"`))
        report("index.ts doesn't import it");
      const localeIndex = path.join(root, locale, "index.ts");
      if (existsSync(localeIndex)) {
        const areas = readFileSync(localeIndex, "utf8");
        for (const file of areaFiles(path.join(root, locale)))
          if (!areas.includes(`from "./${file}"`))
            report(`its index.ts doesn't import ${file}`);
      }
      const messages = readCatalog(root, locale);
      for (const key of english.keys())
        if (!messages.has(key)) report(`${key} is missing`);
      for (const [key, message] of messages) {
        if (message === "") report(`${key} is empty`);
        // The CLI's own pages are the one place a command stands.
        const command =
          typeof message === "string" && namesCommand.test(message);
        if (
          command &&
          !/^(?:account|account-access)\.cli(?:\.|[A-Z])/.test(key)
        )
          report(`${key} asks a person to run a command`);
        if (!english.has(key)) {
          report(`${key} has no English message`);
          continue;
        }
        try {
          const own = takes(message);
          const expected = takes(english.get(key));
          if (own !== expected)
            report(`${key} takes ${own}, and English takes ${expected}`);
        } catch (error) {
          report(`${key} does not parse: ${String(error)}`);
        }
      }
    }
  }
  return problems;
}
