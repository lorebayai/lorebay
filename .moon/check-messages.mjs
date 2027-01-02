import { existsSync, globSync, readFileSync } from "node:fs";
import path from "node:path";
import { gzipSync } from "node:zlib";
import ts from "typescript";

import {
  checkCatalogs,
  namesCommand,
  readCatalog,
} from "../libs/ts/web/src/catalog-check.ts";
import { baseAreas } from "../libs/ts/web/src/next/base-areas.ts";

// The browser gets the base areas and a route's own; past this size, a route draws too much.
const limit = 40 * 1024;
// Pages over this are printed, so a change sees which ones are close to the limit.
const nearLimit = 36 * 1024;
const roots = ["libs/ts/ui/messages", "libs/ts/web/messages"];
const locales = JSON.parse(readFileSync("locales.json", "utf8"));
const read = (file) => readFileSync(file, "utf8");

// See libs/ts/web/messages/README.md: the first rule that matches a path under `src/` wins.
const byName = (names) =>
  new RegExp(`^(next/(pages|actions)|tables|server)/(${names})`);
const owners = [
  [/^shell\/change-summary-facts\./, "changeSummary"],
  [/^views\/people\/members\/member-effects\./, ["people", "changeSummary"]],
  [
    /^views\/account\/accounts\/profile\/profile-delete-dialog\./,
    ["account", "changeSummary"],
  ],
  [/^views\/export\//, "dataExport"],
  [
    byName(
      "exports|use-export|export-client|export-page|settings-export|namespace-export|export-read",
    ),
    "dataExport",
  ],
  [/^patterns\/widget-grid\//, "widgetPatterns"],
  [/^patterns\/(period-grid|map-graph)\//, "goalCharts"],
  [
    /^patterns\/(timeline-chart|line-chart|age-histogram|bar-series)\//,
    "charts",
  ],
  [/^patterns\/diff-view\//, "diffView"],
  [/^patterns\/markdown-editor\//, "markdownEditor"],
  [
    /^primitives\/(qr-code|otp-input\/backup-code-input|toggle-chips)/,
    ["primitives", "compositions"],
  ],
  [
    /^patterns\/(copy-field|danger-zone|dot-strip)\//,
    ["patterns", "compositions"],
  ],
  [
    /^product\/files\/(storage-bar\/|link-card\/link-card\.)/,
    ["files", "compositions"],
  ],
  [
    /^product\/requests\/(anchor-chip|answer-card|face-tab|request-row|suggest-composer|waiting-on-banner)\//,
    ["requests", "compositions"],
  ],
  [
    /^product\/shared\/(actor-mark|halo|not-me-action|prompt-copy|provenance-line\/relayed-decision|read-only-hold|sample-rows|step-up-gate|tombstone)/,
    ["shared", "compositions"],
  ],
  [/^product\/knowledge\/(byline|scan-notice)\//, "knowledgeParts"],
  [
    /^product\/spaces\/(space-card\/space-directory-parts|space-list\/(loading|record-pane|rows))\./,
    ["spaces", "spaceParts"],
  ],
  [/^(primitives|patterns|blocks|brand|marketing)\//],
  [/^product\/agents\/harness-logo\//, "shared"],
  [/^product\/agents\/spend-figure\/cumulative-label\./, "shared"],
  [/^product\/agents\/spend-figure\//, "agentWidgets"],
  [/^product\/goals\/check-pips\//, ["goals", "shared"]],
  [/^product\/goals\/live-view\//, "goalLive"],
  [/^product\/goals\/(check-row|target-readings)\//, "goalChecks"],
  [
    /^product\/goals\/(proposal-card|finding-form|span-strip|update-card|goal-history)\//,
    "goalCards",
  ],
  [/^product\/widgets\/connected-tools\//, "agents"],
  [/^product\/widgets\/(agent-spend|asked-by-you)\//, "agentWidgets"],
  [
    /^product\/widgets\/(cant-open|evidence-for-checks|storage)\//,
    "fileWidgets",
  ],
  [/^product\/widgets\/goals\/home-content\./, "homeWidgets"],
  [
    /^product\/widgets\/((since-you-looked|live-now)\/home-content\.|this-week\/|done-lately\/|get-started\/)/,
    "homeOnlyWidgets",
  ],
  [
    /^product\/widgets\/(waiting-on-people|deadlines|since-you-looked|knowledge-health|live-now)\//,
    "spaceOverview",
  ],
  [/^product\/([a-z]+)\//],
  [/^views\/agents\/(agent-view|disconnect)\//, "agentPages"],
  [/^views\/agents\/joining\/connector-view\./, ["agentPages", "connectAi"]],
  [/^views\/agents\/my-agents\/failed-recovery\./, ["agents", "agentPages"]],
  [/^views\/agents\/joining\/consent-view\./, "accountAccess"],
  [/^views\/account\/accounts\/sign-in\/cli-sign-in-view\./, "accountAccess"],
  [/^views\/agents\/(connect-ai\/|join-prompt\/)/, ["agents", "connectAi"]],
  [/^views\/people\/audit-log\//, "audit"],
  [/^shell\/api-reference\//, "apiReference"],
  [/^views\/(home|agents|people|account)\//],
  [/^views\/catch-up\/catch-up\/feed\/feed-loading\./, "shell"],
  [/^views\/catch-up\//, "catchUp"],
  [/^views\/spaces\/files\/file-attribution\./, "fileAttribution"],
  [/^views\/spaces\/files\/files-page\/files-loading\./, "spaces"],
  [/^views\/spaces\/tasks\/task-page\/task-loading\./, "spaces"],
  [/^views\/spaces\/tasks\/task-page\/add-file\./, "taskFiles"],
  [/^views\/spaces\/tasks\/task-page\/offer-/, "taskOffer"],
  [/^views\/spaces\/knowledge\/review\//, ["knowledge", "knowledgeReview"]],
  [
    /^views\/spaces\/knowledge\/(library|editor|health|personal-context)\//,
    ["library", "knowledgeErase"],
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
  [/^views\/spaces\/tasks\/tasks-list\/task-fold\./, ["tasks", "shell"]],
  [/^views\/spaces\/tasks\/tasks-board\//, ["tasks", "taskBoard"]],
  [
    /^views\/spaces\/requests\/focused-request\//,
    ["requests", "focusedRequest"],
  ],
  [/^next\/pages\/request-move\./, ["requests", "requestPages", "requestMove"]],
  [
    /^views\/spaces\/requests\/(waiting-on-people|hand-off)\//,
    ["requests", "requestPages"],
  ],
  [
    /^views\/spaces\/requests\/waiting-on-you\/review-evidence\./,
    ["requests", "requestReview"],
  ],
  [
    /^views\/spaces\/requests\/step-up\/(step-up-view|evidence)\./,
    ["requests", "requestReview", "stepUpView"],
  ],
  [
    /^views\/spaces\/requests\/step-up\/(rule-step-up|goal-step-up|approval-step-up|step-up-shell)/,
    ["stepUp", "goalStepUp", "requestStepUp", "requests"],
  ],
  [/^views\/spaces\/([a-z]+)\//],
  [/^(views\/spaces\/|widgets\.|next\/layouts\/space)/, "spaces"],
  [/^core-roles\./, "people"],
  [/^next\/auth\//, "account"],
  [byName("api-reference"), "apiReference"],
  [byName("audit"), "audit"],
  [byName("join-tools|connect-ai|use-join-control"), "connectAi"],
  [/^next\/pages\/agent-panel-error\./, "shell"],
  [/^tables\/connector\./, "agentPages"],
  [
    byName("agent|my-agents|connector|use-agent|use-join"),
    ["agents", "agentPages"],
  ],
  [byName("space-(settings|members)(?!-loading)"), "spaceManage"],
  [
    /^next\/(pages\/space-front|actions\/space-layout)\./,
    ["spaces", "pageServer"],
  ],
  [byName("space|unpin|join-space|namespace|notice-namespace"), "spaces"],
  [/^next\/pages\/(overview|use-setup-card)/, ["spaceOverview", "pageServer"]],
  [byName("member|people"), "people"],
  [byName("comments|use-record-comments"), "comments"],
  [/^next\/pages\/(file|task)-panel-error\./, "spaces"],
  [byName("file|notice-files"), "files"],
  [byName("task-offer"), "taskOffer"],
  [byName("task-proposal-erase"), ["knowledge", "knowledgeErase"]],
  [/^next\/pages\/task\./, ["tasks", "pageServer"]],
  [byName("task|use-task"), "tasks"],
  [byName("goal-live"), ["goalOutlines", "goalPages", "goals"]],
  [byName("goal"), ["goalPages", "goals"]],
  [
    byName("request-step-up"),
    ["stepUp", "goalStepUp", "requestStepUp", "requests"],
  ],
  [/^next\/pages\/request-projection\./, ["requests", "requestProjection"]],
  [
    /^next\/pages\/(focused-request-client|request)\./,
    ["requests", "focusedRequest"],
  ],
  [
    byName("request|focused-request|review-decision|answer-action"),
    ["requests", "requestPages"],
  ],
  [/^server\/knowledge(-review)?\./, ["knowledge", "knowledgeServer"]],
  [/^next\/pages\/knowledge/, ["library", "knowledge", "knowledgeErase"]],
  [/^next\/(actions|handlers)\/personal-context/, "knowledge"],
  [byName("knowledge"), "knowledge"],
  [/^next\/pages\/home\./, ["shell", "pageServer"]],
  [byName("start"), "home"],
  [byName("inbox|feed"), "catchUp"],
  [byName("cli-code|consent"), "accountAccess"],
  [
    byName(
      "account|auth|forgot-password|new-password|second-step|" +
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
checkRequestCardMessages();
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
      const owner = areaOf(name);
      const areas = Array.isArray(owner) ? owner : [owner];
      if (!keys.has(key)) problems.push(`${root}/${name}: no message ${key}`);
      else if (from !== pkg || !areas.includes(area))
        problems.push(
          `${root}/${name}: ${key} is not one of ${areas.map((name) => `${pkg}.${name}`).join(" or ")}'s keys`,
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
checkRouteMessages();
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
  // A page with branches is listed once, at its largest.
  const near = new Map();
  for (const { page, size } of sizes)
    if (size > nearLimit && !near.has(page)) near.set(page, size);
  for (const [page, size] of near)
    console.log(`${locale}: ${page} is near the limit at ${size} bytes`);
  for (const { page, size } of sizes)
    if (size > limit)
      problems.push(`${locale}: ${page} is sent over ${limit} bytes`);
}

if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}

/**
 * Checks that every client component reachable from each route, layout, branch
 * and fallback only reads message keys from the base or the areas sent to it.
 */
function checkRouteMessages() {
  const app = "apps/app/src/app";
  const srcRoots = {
    "@lorebay/ui/": "libs/ts/ui/src",
    "@lorebay/web/": "libs/ts/web/src",
  };
  // Exact `file:symbol` readers that shared views reference behind props a live route omits.
  const unreachableReaders = {
    "libs/ts/web/src/next/pages/agent-loading.tsx": [
      "libs/ts/web/src/views/agents/agent-view/agent-view.tsx:AgentView",
    ],
    "libs/ts/web/src/next/pages/agent-panel-loading.tsx": [
      "libs/ts/web/src/views/agents/agent-view/agent-view.tsx:AgentView",
    ],
    "libs/ts/web/src/next/pages/home.tsx": [
      "libs/ts/ui/src/product/widgets/agent-spend/home-content.tsx:HomeAgentSpend",
      "libs/ts/ui/src/product/widgets/asked-by-you/home-content.tsx:HomeAskedByYou",
      "libs/ts/ui/src/product/widgets/goals/home-content.tsx:HomeGoals",
      "libs/ts/ui/src/product/widgets/storage/home-content.tsx:HomeStorage",
      "libs/ts/ui/src/product/widgets/get-started/home-content.tsx:HomeGetStarted",
      "libs/ts/web/src/views/agents/join-prompt/join-view.tsx:WaitingStatus",
    ],
    "libs/ts/web/src/next/pages/files.tsx": [
      "libs/ts/ui/src/product/widgets/evidence-for-checks/evidence-for-checks.tsx:EvidenceForChecks",
      "libs/ts/ui/src/product/widgets/latest-results/latest-results.tsx:Arrivals",
      "libs/ts/ui/src/patterns/bar-series/bar-series.tsx:BarSeries",
      "libs/ts/ui/src/product/widgets/storage/home-content.tsx:HomeStorage",
      "libs/ts/ui/src/product/widgets/storage/storage.tsx:Storage",
      "libs/ts/web/src/views/spaces/files/file-view/file-view.tsx:FileView",
      "libs/ts/web/src/views/spaces/tasks/task-page/task-result-review.tsx:TaskResultReview",
    ],
    "libs/ts/web/src/next/pages/file.tsx": [
      "libs/ts/web/src/views/spaces/goals/goal-page/checks-tab.tsx:ChecksTab",
    ],
    "libs/ts/web/src/next/pages/file-panel.tsx": [
      "libs/ts/web/src/views/spaces/goals/goal-page/checks-tab.tsx:ChecksTab",
    ],
    "libs/ts/web/src/next/pages/tasks.tsx": [
      "libs/ts/web/src/views/spaces/tasks/tasks-board/goal-map-view.tsx:GoalMapView",
    ],
    "libs/ts/web/src/next/pages/task.tsx": [
      "libs/ts/web/src/views/spaces/requests/step-up/step-up-view.tsx:StepUpView",
    ],
    "libs/ts/web/src/next/pages/task-panel.tsx": [
      "libs/ts/web/src/views/spaces/requests/step-up/step-up-view.tsx:StepUpView",
    ],
    "libs/ts/web/src/next/pages/goal-live.tsx": [
      "libs/ts/web/src/views/spaces/outlines/goal-live-view/period-grid-view.tsx:StandingPeriodGrid",
      "libs/ts/web/src/views/spaces/outlines/goal-live-view/focused-confirmation.tsx:FocusedConfirmation",
      "libs/ts/web/src/views/spaces/requests/step-up/step-up-view.tsx:CapturedStepUpView",
    ],
    "libs/ts/web/src/next/pages/goal.tsx": [
      "libs/ts/ui/src/patterns/bar-series/bar-series.tsx:BarSeries",
    ],
    "libs/ts/web/src/next/pages/my-agents.tsx": [
      "libs/ts/ui/src/product/widgets/agent-spend/agent-spend.tsx:AgentSpend",
      "libs/ts/web/src/views/agents/my-agents/agent-detail.tsx:AgentWrites",
    ],
    "libs/ts/web/src/next/pages/agent.tsx": [
      "libs/ts/web/src/views/agents/my-agents/agent-detail.tsx:AgentWrites",
    ],
    "libs/ts/web/src/next/pages/agent-panel.tsx": [
      "libs/ts/web/src/views/agents/my-agents/agent-detail.tsx:AgentWrites",
    ],
  };
  const keyPattern = /^(?:ui|web)\.\w+(?:\.\w+)+$/;
  const exportMaps = [
    ["libs/ts/ui/package.json", "libs/ts/ui"],
    ["libs/ts/web/package.json", "libs/ts/web"],
  ].reduce((map, [pkgPath, dir]) => {
    const pkg = JSON.parse(read(pkgPath));
    for (const [sub, target] of Object.entries(pkg.exports ?? {})) {
      if (sub === "." || sub.includes("*")) continue;
      const file =
        typeof target === "string" ? target : (target.default ?? target.import);
      if (typeof file === "string")
        map.set(pkg.name + sub.slice(1), path.join(dir, file));
    }
    return map;
  }, new Map());
  const tryCache = new Map();
  const resolveFile = (base) => {
    if (tryCache.has(base)) return tryCache.get(base);
    const hit = [
      "",
      ".ts",
      ".tsx",
      ".mts",
      ".js",
      ".jsx",
      "/index.ts",
      "/index.tsx",
    ]
      .map((ext) => base + ext)
      .find((file) => existsSync(file) && /\.(ts|tsx|mts|js|jsx)$/.test(file));
    tryCache.set(base, hit ?? null);
    return hit ?? null;
  };
  const resolveSpec = (from, spec) => {
    for (const [prefix, dir] of Object.entries(srcRoots))
      if (spec.startsWith(prefix))
        return (
          resolveFile(path.join(dir, spec.slice(prefix.length))) ??
          exportMaps.get(spec) ??
          null
        );
    if (spec.startsWith("."))
      return resolveFile(
        path.relative(process.cwd(), path.resolve(path.dirname(from), spec)),
      );
    return null;
  };
  const isTypeOnly = (node) =>
    ts.isTypeNode(node) ||
    ts.isTypeAliasDeclaration(node) ||
    ts.isInterfaceDeclaration(node) ||
    ts.isTypeParameterDeclaration(node);
  const collect = (node, refs, keys) => {
    if (!node || isTypeOnly(node)) return;
    if (ts.isStringLiteralLike(node) && keyPattern.test(node.text)) {
      keys.add(node.text);
      return;
    }
    if (ts.isIdentifier(node)) {
      const p = node.parent;
      if (
        p &&
        ((ts.isPropertyAccessExpression(p) && p.name === node) ||
          (ts.isPropertyAssignment(p) && p.name === node) ||
          (ts.isMethodDeclaration(p) && p.name === node) ||
          (ts.isJsxAttribute(p) && p.name === node))
      )
        return;
      refs.add(node.text);
      return;
    }
    ts.forEachChild(node, (child) => collect(child, refs, keys));
  };
  const bindNames = (name, out) => {
    if (ts.isIdentifier(name)) out.push(name.text);
    else if (ts.isObjectBindingPattern(name) || ts.isArrayBindingPattern(name))
      for (const el of name.elements)
        if (ts.isBindingElement(el)) bindNames(el.name, out);
  };
  const hasMod = (node, kind) =>
    Boolean(node.modifiers?.some((mod) => mod.kind === kind));
  const modules = new Map();
  const parseModule = (file) => {
    if (modules.has(file)) return modules.get(file);
    if (!existsSync(file)) return null;
    const sf = ts.createSourceFile(
      file,
      read(file),
      ts.ScriptTarget.Latest,
      true,
      file.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS,
    );
    const first = sf.statements[0];
    const directive =
      first &&
      ts.isExpressionStatement(first) &&
      ts.isStringLiteral(first.expression) &&
      (first.expression.text === "use client" ||
        first.expression.text === "use server")
        ? first.expression.text
        : null;
    const locals = new Map();
    const exports = new Map();
    const imports = new Map();
    const reexports = new Map();
    const starExports = [];
    const initRefs = new Set();
    const initKeys = new Set();
    const addLocal = (name, node) => {
      const entry = locals.get(name) ?? { refs: new Set(), keys: new Set() };
      collect(node, entry.refs, entry.keys);
      locals.set(name, entry);
    };
    for (const st of sf.statements) {
      if (
        ts.isImportDeclaration(st) &&
        ts.isStringLiteral(st.moduleSpecifier)
      ) {
        const c = st.importClause;
        if (!c || c.isTypeOnly) continue;
        const target = resolveSpec(file, st.moduleSpecifier.text);
        if (!target) continue;
        if (c.name)
          imports.set(c.name.text, { file: target, remote: "default" });
        const b = c.namedBindings;
        if (b && ts.isNamespaceImport(b))
          imports.set(b.name.text, { file: target, remote: "*" });
        else if (b && ts.isNamedImports(b))
          for (const el of b.elements)
            if (!el.isTypeOnly)
              imports.set(el.name.text, {
                file: target,
                remote: (el.propertyName ?? el.name).text,
              });
      } else if (ts.isExportDeclaration(st) && !st.isTypeOnly) {
        const ec = st.exportClause;
        if (st.moduleSpecifier && ts.isStringLiteral(st.moduleSpecifier)) {
          const target = resolveSpec(file, st.moduleSpecifier.text);
          if (!target) continue;
          if (!ec) starExports.push(target);
          else if (ts.isNamespaceExport(ec))
            reexports.set(ec.name.text, { file: target, remote: "*" });
          else if (ts.isNamedExports(ec))
            for (const el of ec.elements)
              if (!el.isTypeOnly)
                reexports.set(el.name.text, {
                  file: target,
                  remote: (el.propertyName ?? el.name).text,
                });
        } else if (ec && ts.isNamedExports(ec)) {
          for (const el of ec.elements)
            if (!el.isTypeOnly)
              exports.set(el.name.text, (el.propertyName ?? el.name).text);
        }
      } else if (ts.isExportAssignment(st) && !st.isExportEquals) {
        addLocal("default", st.expression);
        exports.set("default", "default");
      } else if (ts.isFunctionDeclaration(st) || ts.isClassDeclaration(st)) {
        const isDefault = hasMod(st, ts.SyntaxKind.DefaultKeyword);
        const name = st.name?.text ?? (isDefault ? "default" : null);
        if (name) {
          addLocal(name, st);
          if (hasMod(st, ts.SyntaxKind.ExportKeyword))
            exports.set(isDefault ? "default" : name, name);
        }
      } else if (ts.isVariableStatement(st)) {
        const isExport = hasMod(st, ts.SyntaxKind.ExportKeyword);
        for (const decl of st.declarationList.declarations) {
          const names = [];
          bindNames(decl.name, names);
          for (const name of names) {
            addLocal(name, decl.initializer);
            if (isExport) exports.set(name, name);
          }
        }
      } else if (ts.isEnumDeclaration(st)) {
        addLocal(st.name.text, st);
        if (hasMod(st, ts.SyntaxKind.ExportKeyword))
          exports.set(st.name.text, st.name.text);
      } else if (
        !ts.isTypeAliasDeclaration(st) &&
        !ts.isInterfaceDeclaration(st) &&
        !(
          ts.isExpressionStatement(st) &&
          ts.isStringLiteral(st.expression) &&
          (st.expression.text === "use client" ||
            st.expression.text === "use server")
        )
      ) {
        collect(st, initRefs, initKeys);
      }
    }
    const mod = {
      file,
      sf,
      directive,
      locals,
      exports,
      imports,
      reexports,
      starExports,
      initRefs,
      initKeys,
    };
    modules.set(file, mod);
    return mod;
  };
  const resolveExport = (file, name, seen = new Set()) => {
    const key = `${file}\0${name}`;
    if (seen.has(key)) return null;
    seen.add(key);
    const mod = parseModule(file);
    if (!mod) return null;
    if (mod.exports.has(name)) {
      const local = mod.exports.get(name);
      if (mod.locals.has(local)) return { mod, local };
      if (mod.imports.has(local)) {
        const imp = mod.imports.get(local);
        return imp.remote === "*"
          ? { mod: parseModule(imp.file), local: "*" }
          : resolveExport(imp.file, imp.remote, seen);
      }
    }
    if (mod.reexports.has(name)) {
      const re = mod.reexports.get(name);
      return re.remote === "*"
        ? { mod: parseModule(re.file), local: "*" }
        : resolveExport(re.file, re.remote, seen);
    }
    if (name !== "default")
      for (const star of mod.starExports) {
        const hit = resolveExport(star, name, seen);
        if (hit) return hit;
      }
    return null;
  };
  const traceKeys = (seeds, skipReaders = new Set()) => {
    const seen = new Set();
    const found = new Map();
    const work = [...seeds];
    const pushAll = (file) => {
      const mod = parseModule(file);
      if (!mod || mod.directive === "use server") return;
      for (const name of [...mod.exports.keys(), ...mod.reexports.keys()])
        work.push({ file, name });
      for (const star of mod.starExports) pushAll(star);
    };
    while (work.length) {
      const item = work.pop();
      if (!item.file) continue;
      const target = item.local
        ? { mod: parseModule(item.file), local: item.local }
        : item.name === "*"
          ? null
          : resolveExport(item.file, item.name);
      if (!item.local && item.name === "*") {
        pushAll(item.file);
        continue;
      }
      if (!target?.mod || target.mod.directive === "use server") continue;
      if (target.local === "*") {
        pushAll(target.mod.file);
        continue;
      }
      if (skipReaders.has(`${target.mod.file}:${target.local}`)) continue;
      const visit = `${target.mod.file}\0${target.local}`;
      if (seen.has(visit)) continue;
      seen.add(visit);
      const entry = target.mod.locals.get(target.local);
      if (!entry) continue;
      for (const k of [...entry.keys, ...target.mod.initKeys])
        if (!found.has(k)) found.set(k, target.mod.file);
      for (const ref of [...entry.refs, ...target.mod.initRefs]) {
        if (target.mod.locals.has(ref))
          work.push({ file: target.mod.file, local: ref });
        else if (target.mod.imports.has(ref)) {
          const imp = target.mod.imports.get(ref);
          if (imp.remote === "*") pushAll(imp.file);
          else work.push({ file: imp.file, name: imp.remote });
        }
      }
    }
    return found;
  };
  const listAreas = (text) =>
    [...text.matchAll(/"([\w.]+)"/g)].map(([, area]) => area);
  const serverSeeds = (rootFile, ignoreLinkNotice) => {
    const seen = new Set();
    const main = [];
    const branches = [];
    const walk = (file, name, bucket) => {
      if (!file || !existsSync(file)) return;
      if (
        ignoreLinkNotice &&
        file.endsWith("/link-notice.tsx") &&
        file !== rootFile
      )
        return;
      const mod = parseModule(file);
      if (!mod || mod.directive === "use server") return;
      if (mod.directive === "use client") {
        bucket.push({ file, name });
        return;
      }
      const visit = `${file}\0${name}\0${bucket === main ? "m" : "b"}`;
      if (seen.has(visit)) return;
      seen.add(visit);
      const localDecls = new Map();
      for (const st of mod.sf.statements) {
        if (ts.isFunctionDeclaration(st) && st.name)
          localDecls.set(st.name.text, st);
        else if (ts.isVariableStatement(st))
          for (const decl of st.declarationList.declarations)
            if (ts.isIdentifier(decl.name) && decl.initializer)
              localDecls.set(decl.name.text, decl.initializer);
      }
      const walkJsx = (node, target, inside) => {
        if (ts.isJsxElement(node)) {
          const tag = node.openingElement.tagName.getText(mod.sf);
          if (tag === "Messages") {
            const attr = node.openingElement.attributes.properties.find(
              (p) => ts.isJsxAttribute(p) && p.name.text === "areas",
            );
            const sub = [];
            branches.push({
              areas: attr?.initializer
                ? listAreas(attr.initializer.getText())
                : [],
              seeds: sub,
            });
            for (const ch of node.children) walkJsx(ch, sub, inside);
            return;
          }
          const imp = mod.imports.get(tag);
          if (imp && imp.remote !== "*") walk(imp.file, imp.remote, target);
          else if (localDecls.has(tag) && tag !== inside) walkDecl(tag, target);
        } else if (ts.isJsxSelfClosingElement(node)) {
          const tag = node.tagName.getText(mod.sf);
          const imp = mod.imports.get(tag);
          if (imp && imp.remote !== "*") walk(imp.file, imp.remote, target);
          else if (localDecls.has(tag) && tag !== inside) walkDecl(tag, target);
        }
        ts.forEachChild(node, (ch) => walkJsx(ch, target, inside));
      };
      const walkedDecls = new Set();
      const walkDecl = (declName, target) => {
        const key = `${declName}\0${target === main ? "m" : "b"}`;
        if (walkedDecls.has(key)) return;
        walkedDecls.add(key);
        const decl = localDecls.get(declName);
        if (!decl) return;
        walkJsx(decl, target, declName);
        const walkCalls = (node) => {
          if (ts.isCallExpression(node) && ts.isIdentifier(node.expression)) {
            const callee = node.expression.text;
            if (localDecls.has(callee)) walkDecl(callee, target);
            else if (mod.imports.has(callee)) {
              const imp = mod.imports.get(callee);
              if (imp.remote !== "*") walk(imp.file, imp.remote, target);
            }
          }
          ts.forEachChild(node, walkCalls);
        };
        walkCalls(decl);
      };
      const entries = new Set();
      if (mod.exports.has(name) && localDecls.has(mod.exports.get(name)))
        entries.add(mod.exports.get(name));
      for (const st of mod.sf.statements) {
        if (ts.isExportAssignment(st) && !st.isExportEquals) {
          if (
            ts.isIdentifier(st.expression) &&
            localDecls.has(st.expression.text)
          )
            entries.add(st.expression.text);
          else if (ts.isCallExpression(st.expression))
            for (const arg of st.expression.arguments)
              if (ts.isIdentifier(arg) && localDecls.has(arg.text))
                entries.add(arg.text);
        } else if (
          ts.isFunctionDeclaration(st) &&
          st.name &&
          ((name === "default" && hasMod(st, ts.SyntaxKind.DefaultKeyword)) ||
            st.name.text === name)
        ) {
          entries.add(st.name.text);
        }
      }
      if (entries.size) {
        for (const declName of entries) walkDecl(declName, bucket);
      } else {
        for (const st of mod.sf.statements)
          if (!ts.isFunctionDeclaration(st)) walkJsx(st, bucket, null);
      }
      for (const re of mod.reexports.values())
        if (re.remote !== "*") walk(re.file, re.remote, bucket);
    };
    walk(rootFile, "default", main);
    return { main, branches };
  };
  const layouts = globSync("**/layout.tsx", { cwd: app });
  const entryOf = (rel) => {
    const web = read(path.join(app, rel)).match(
      /@lorebay\/web\/next\/([\w/-]+)/,
    );
    return web ? `libs/ts/web/src/next/${web[1]}.tsx` : null;
  };
  const areasOf = (file) =>
    file && existsSync(file)
      ? listAreas(read(file).match(/withAreas\(\s*\[([^\]]*)\]/)?.[1] ?? "")
      : [];
  const covered = (areas, key) => {
    const [pkg, area] = key.split(".");
    return (
      baseAreas[pkg]?.includes(area) ||
      areas.includes(area) ||
      areas.includes(`${pkg}.${area}`)
    );
  };
  const seen = new Set();
  for (const page of globSync("**/{page,loading,error,not-found}.tsx", {
    cwd: app,
  })) {
    const above = layouts.filter((layout) =>
      page.startsWith(layout.slice(0, -"layout.tsx".length)),
    );
    const entry = entryOf(page);
    if (!entry) continue;
    const sig = `${above.join(",")}|${entry}`;
    if (seen.has(sig)) continue;
    seen.add(sig);
    const declared = [
      ...above.flatMap((layout) => areasOf(entryOf(layout))),
      ...areasOf(entry),
    ];
    const skipReaders = new Set(unreachableReaders[entry] ?? []);
    const { main, branches } = serverSeeds(
      entry,
      !entry.endsWith("/link-notice.tsx"),
    );
    for (const layout of above) {
      const le = entryOf(layout);
      if (le) main.push(...serverSeeds(le, true).main);
    }
    for (const [key, reader] of traceKeys(main, skipReaders))
      if (!covered(declared, key))
        problems.push(`${page}: ${reader} reads ${key} (not sent)`);
    for (const [index, branch] of branches.entries()) {
      const branchAreas = [...declared, ...branch.areas];
      for (const [key, reader] of traceKeys(branch.seeds, skipReaders))
        if (!covered(branchAreas, key))
          problems.push(`${page}#${index}: ${reader} reads ${key} (not sent)`);
    }
  }
}

function checkRequestCardMessages() {
  const pluralCategories = new Set([
    "zero",
    "one",
    "two",
    "few",
    "many",
    "other",
  ]);
  const isPlainObject = (value) =>
    Boolean(value) && typeof value === "object" && !Array.isArray(value);
  const placeholders = (text) =>
    [
      ...new Set(
        [...text.matchAll(/\{([a-zA-Z][a-zA-Z0-9_]*)\}/gu)].map((m) => m[1]),
      ),
    ]
      .sort()
      .join(" ");
  const readTable = (locale) => {
    const file = `libs/rust/mcp/messages/${locale}/request-card.json`;
    if (!existsSync(file)) {
      problems.push(`${file}: missing request card message table`);
      return null;
    }
    try {
      const parsed = JSON.parse(read(file));
      if (!isPlainObject(parsed)) {
        problems.push(`${file}: must be a JSON object`);
        return null;
      }
      return { file, table: parsed };
    } catch (error) {
      problems.push(`${file}: invalid JSON: ${String(error)}`);
      return null;
    }
  };
  const checkString = (file, key, value, expected) => {
    if (typeof value !== "string" || value.length === 0) {
      problems.push(`${file}: ${key} must be a non-empty string`);
      return;
    }
    if (namesCommand.test(value))
      problems.push(`${file}: ${key} asks a person to run a command`);
    const found = placeholders(value);
    if (found !== expected)
      problems.push(
        `${file}: ${key} takes [${found}], and English takes [${expected}]`,
      );
  };

  const english = readTable("en");
  if (!english) return;
  const englishKeys = Object.keys(english.table);
  for (const key of englishKeys) {
    const value = english.table[key];
    if (typeof value === "string") {
      if (!value.length)
        problems.push(`${english.file}: ${key} must be a non-empty string`);
      if (namesCommand.test(value))
        problems.push(`${english.file}: ${key} asks a person to run a command`);
    } else if (isPlainObject(value)) {
      if (!Object.hasOwn(value, "other"))
        problems.push(`${english.file}: ${key} must include "other"`);
    } else {
      problems.push(`${english.file}: ${key} must be a string or object`);
    }
  }

  for (const locale of [...new Set([...locales, "qaa"])]) {
    const loaded = locale === "en" ? english : readTable(locale);
    if (!loaded) continue;
    const { file, table } = loaded;
    for (const key of englishKeys)
      if (!Object.hasOwn(table, key))
        problems.push(`${file}: ${key} is missing`);
    for (const key of Object.keys(table)) {
      if (!Object.hasOwn(english.table, key)) {
        problems.push(`${file}: ${key} has no English message`);
        continue;
      }
      const value = table[key];
      const base = english.table[key];
      if (typeof base === "string") {
        checkString(file, key, value, placeholders(base));
      } else if (isPlainObject(base)) {
        if (!isPlainObject(value)) {
          problems.push(`${file}: ${key} must be a plural object`);
          continue;
        }
        const expected =
          typeof base.other === "string" ? placeholders(base.other) : "";
        const required = new Intl.PluralRules(
          locale === "qaa" ? "en" : locale,
        ).resolvedOptions().pluralCategories;
        if (!Object.hasOwn(value, "other"))
          problems.push(`${file}: ${key} must include "other"`);
        for (const cat of required)
          if (!Object.hasOwn(value, cat))
            problems.push(
              `${file}: ${key} is missing plural category "${cat}"`,
            );
        for (const [cat, form] of Object.entries(value)) {
          if (!pluralCategories.has(cat)) {
            problems.push(`${file}: ${key}.${cat} is not a plural category`);
            continue;
          }
          checkString(file, `${key}.${cat}`, form, expected);
        }
      }
    }
  }
}
