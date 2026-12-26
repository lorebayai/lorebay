import { globSync, readFileSync } from "node:fs";
import path from "node:path";
import { gzipSync } from "node:zlib";

import {
  checkCatalogs,
  namesCommand,
  readCatalog,
} from "../libs/ts/web/src/catalog-check.ts";
import { baseAreas } from "../libs/ts/web/src/next/base-areas.ts";

// The browser gets the base areas and a route's own; past this size, a route draws too much.
const limit = 40 * 1024;
const roots = ["libs/ts/ui/messages", "libs/ts/web/messages"];
const locales = JSON.parse(readFileSync("locales.json", "utf8"));
const read = (file) => readFileSync(file, "utf8");

// The README's table of folders and areas: the first rule that matches a path under `src/` wins.
const byName = (names) =>
  new RegExp(`^(next/(pages|actions)|tables|server)/(${names})`);
const owners = [
  [/^views\/export\//, "dataExport"],
  [
    byName(
      "exports|use-export|export-client|export-page|settings-export|namespace-export|export-read",
    ),
    "dataExport",
  ],
  [/^patterns\/widget-(grid|gallery)\//, "widgetPatterns"],
  [/^patterns\/(period-grid|map-graph)\//, "goalCharts"],
  [
    /^patterns\/(timeline-chart|line-chart|age-histogram|bar-series)\//,
    "charts",
  ],
  [/^patterns\/diff-view\//, "diffView"],
  [/^patterns\/markdown-editor\//, "markdownEditor"],
  [/^(primitives|patterns|blocks|brand|marketing)\//],
  [/^product\/agents\/harness-logo\//, "shared"],
  [/^product\/agents\/spend-figure\/cumulative-label\./, "shared"],
  [/^product\/agents\/spend-figure\//, "agentWidgets"],
  [/^product\/goals\/live-view\//, "goalLive"],
  [/^product\/goals\/(check-row|target-readings)\//, "goalChecks"],
  [
    /^product\/goals\/(proposal-card|finding-form|span-strip|update-card|goal-history)\//,
    "goalCards",
  ],
  [/^product\/widgets\/(agent-spend|asked-by-you)\//, "agentWidgets"],
  [
    /^product\/widgets\/(cant-open|evidence-for-checks|storage)\//,
    "fileWidgets",
  ],
  [/^product\/widgets\/goals\/home-content\./, "homeWidgets"],
  [
    /^product\/widgets\/(since-you-looked\/home-content\.|this-week\/|done-lately\/|get-started\/)/,
    "homeOnlyWidgets",
  ],
  [
    /^product\/widgets\/(waiting-on-people|deadlines|since-you-looked)\//,
    "spaceOverview",
  ],
  [/^product\/([a-z]+)\//],
  [/^views\/agents\/joining\/(consent-view|org-pick)/, "account"],
  [/^views\/people\/audit-log\//, "audit"],
  [/^shell\/api-reference\//, "apiReference"],
  [/^views\/(home|agents|people|account)\//],
  [/^views\/catch-up\/catch-up\/feed\/feed-loading\./, "shell"],
  [/^views\/catch-up\//, "catchUp"],
  [/^views\/spaces\/files\/files-page\/files-loading\./, "spaces"],
  [
    /^views\/spaces\/knowledge\/(library|editor|health|personal-context)\//,
    "library",
  ],
  [
    /^views\/spaces\/spaces\/space-settings\/space-settings-loading\./,
    "spaces",
  ],
  [/^views\/spaces\/spaces\/members\/members-model\./, "spaces"],
  [
    /^views\/spaces\/spaces\/(space-settings|members|remove-someone)\//,
    "spaceManage",
  ],
  [/^views\/spaces\/spaces\/space-overview\/(?!model\.)/, "spaceOverview"],
  [/^views\/spaces\/outlines\/goal-live-view\//, "goalOutlines"],
  [
    /^views\/spaces\/goals\/(goal-page|goals-list)\/(?!checks-tab\.)/,
    "goalPages",
  ],
  [/^views\/spaces\/requests\/step-up\//, "requestStepUp"],
  [/^views\/spaces\/([a-z]+)\//],
  [/^(views\/spaces\/|widgets\.|next\/layouts\/space)/, "spaces"],
  [/^core-roles\./, "people"],
  [/^next\/auth\//, "account"],
  [byName("api-reference"), "apiReference"],
  [byName("audit"), "audit"],
  [byName("join-tools|connect-ai"), "connectAi"],
  [byName("agent|my-agents|connector|use-agent|use-join"), "agents"],
  [byName("space-(settings|members)(?!-loading)"), "spaceManage"],
  [byName("space|unpin|join-space|namespace|notice-namespace"), "spaces"],
  [/^next\/pages\/(overview|use-setup-card)/, "spaceOverview"],
  [byName("member|people"), "people"],
  [/^next\/pages\/file-panel-error\./, "spaces"],
  [byName("file|notice-files"), "files"],
  [byName("task|use-task"), "tasks"],
  [byName("request-step-up"), "requestStepUp"],
  [byName("request|focused-request|review-decision|answer-action"), "requests"],
  [/^next\/pages\/knowledge/, "library"],
  [/^next\/(actions|handlers)\/personal-context/, "knowledge"],
  [byName("knowledge"), "knowledge"],
  [byName("start"), "home"],
  [byName("inbox|feed"), "catchUp"],
  [
    byName(
      "account|auth|cli-code|consent|forgot-password|new-password|second-step|" +
        "settings|personal|sign-|setup-link|unsubscribe|link-notice|" +
        "use-second-step|notice-change",
    ),
    "account",
  ],
];
function areaOf(file) {
  for (const [rule, area] of owners) {
    const match = file.match(rule);
    if (match) return area ?? match[1];
  }
  return "shell";
}

/** A locale's messages by the area name code uses: `catch-up.json` holds `catchUp`. */
const catalog = (root, locale) =>
  [...readCatalog(root, locale)].map(([key, message]) => [
    key.replace(/^[^.]+/, (area) =>
      area.replace(/-(\w)/g, (_, letter) => letter.toUpperCase()),
    ),
    message,
  ]);

// Read as whole objects, so no key of theirs is written out.
const readWhole = ["web.shell.pageNames.", "web.shell.pageTitles."];
const problems = checkCatalogs(roots, locales);
for (const file of globSync("libs/rust/*/messages/*/mail.ftl")) {
  for (const [index, line] of read(file).split(/\r?\n/).entries()) {
    if (!line.startsWith("#") && namesCommand.test(line))
      problems.push(`${file}:${index + 1}: asks a person to run a command`);
  }
}
const keys = new Set(
  roots.flatMap((root) =>
    catalog(root, "en").map(
      ([key]) => `${path.basename(path.dirname(root))}.${key}`,
    ),
  ),
);
const used = new Set();
for (const root of ["libs/ts/ui/src", "libs/ts/web/src"]) {
  const pkg = path.basename(path.dirname(root));
  for (const name of globSync("**/*.{ts,tsx}", { cwd: root })) {
    if (/(^|\/)(sample|story-data)\/|\.stories\.tsx$/.test(name)) continue;
    const literals = read(path.join(root, name)).matchAll(
      /["'`]((?:ui|web)\.\w+(?:\.\w+)+)["'`]/g,
    );
    for (const [, key] of literals) {
      const [from, area] = key.split(".");
      used.add(key);
      if (!keys.has(key)) problems.push(`${root}/${name}: no message ${key}`);
      else if (from !== pkg || area !== areaOf(name))
        problems.push(
          `${root}/${name}: ${key} is not one of ${pkg}.${areaOf(name)}'s keys`,
        );
    }
  }
}
for (const key of keys)
  if (!used.has(key) && !readWhole.some((prefix) => key.startsWith(prefix)))
    problems.push(`${key}: no source reads it`);

/** The areas each page, loading, error or not-found view of the web app is sent: its own and those of the layouts above it. */
function routeAreas() {
  const app = "apps/app/src/app";
  // Route folders hold brackets, which a glob pattern reads as character classes.
  const layouts = globSync("**/layout.tsx", { cwd: app });
  const listAreas = (text) =>
    [...text.matchAll(/"([\w.]+)"/g)].map(([, area]) => area);
  const sourceOf = (file) => {
    const web = read(path.join(app, file)).match(
      /@lorebay\/web\/next\/([\w/-]+)/,
    );
    return web ? read(`libs/ts/web/src/next/${web[1]}.tsx`) : "";
  };
  const areasOf = (file) => {
    const given = sourceOf(file).match(/withAreas\(\s*\[([^\]]*)\]/)?.[1] ?? "";
    return listAreas(given);
  };
  const branchAreasOf = (file) =>
    [...sourceOf(file).matchAll(/<Messages\s+areas=\{\s*\[([^\]]*)\]/g)].map(
      ([, given]) => listAreas(given),
    );
  return globSync("**/{page,loading,error,not-found}.tsx", {
    cwd: app,
  }).flatMap((page) => {
    const above = layouts.filter((layout) =>
      page.startsWith(layout.slice(0, -"layout.tsx".length)),
    );
    const base = [...above, page].flatMap(areasOf);
    const branches = branchAreasOf(page);
    return branches.length
      ? branches.map((branch) => ({ page, areas: [...base, ...branch] }))
      : [{ page, areas: base }];
  });
}

const routes = routeAreas();
for (const locale of locales) {
  const catalogs = roots.map((root) => catalog(root, locale));
  const sizes = routes.map(({ page, areas }) => {
    const sent = catalogs.map((messages, at) => {
      const pkg = Object.keys(baseAreas)[at];
      const base = Object.values(baseAreas)[at];
      return messages.filter(([key]) => {
        const area = key.split(".")[0];
        return (
          base.includes(area) ||
          areas.includes(area) ||
          areas.includes(`${pkg}.${area}`)
        );
      });
    });
    return { page, size: gzipSync(JSON.stringify(sent)).length };
  });
  const [largest] = sizes.sort((a, b) => b.size - a.size);
  console.log(
    `${locale}: at most ${largest.size} bytes of messages, compressed`,
  );
  for (const { page, size } of sizes)
    if (size > limit)
      problems.push(`${locale}: ${page} is sent over ${limit} bytes`);
}

if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
