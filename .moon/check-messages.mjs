import { readFileSync } from "node:fs";
import { gzipSync } from "node:zlib";

import {
  checkCatalogs,
  readCatalog,
} from "../libs/ts/web/src/catalog-check.ts";

// Every page sends the browser every message; past this size, split them by route.
const limit = 40 * 1024;
const roots = ["libs/ts/ui/messages", "libs/ts/web/messages"];
const locales = JSON.parse(readFileSync("locales.json", "utf8"));

const problems = checkCatalogs(roots, locales);
for (const locale of locales) {
  const messages = roots.map((root) => [...readCatalog(root, locale)]);
  const size = gzipSync(JSON.stringify(messages)).length;
  console.log(`${locale}: ${size} bytes of messages, compressed`);
  if (size > limit)
    problems.push(
      `${locale}: over ${limit} bytes; split the messages by route`,
    );
}
if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
