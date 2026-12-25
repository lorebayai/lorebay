import { interfaceText } from "@lorebay/ui/eslint";
import { defineConfig } from "eslint/config";
import reactHooks from "eslint-plugin-react-hooks";
import tseslint from "typescript-eslint";
import { restrictedImports, typescriptConfig } from "../../../eslint.base.js";

// Screens not yet read from catalogs. Delete only an entry's line: the bare lines keep
// parallel deletions from conflicting. The last one out takes the array along.
const unconverted = [
  "src/views/spaces/comments/**",
  //
  "src/views/spaces/tasks/**",
  //
  "src/next/pages/task*",
  //
  "src/views/spaces/goals/**",
  //
  "src/views/spaces/outlines/**",
  //
  "src/views/spaces/knowledge/**",
  //
  "src/views/spaces/requests/**",
  //
  "src/next/pages/{focused-request,knowledge}*",
  //
  "src/server/knowledge-review.ts",
  //
  "src/views/spaces/files/**",
  //
  "src/views/spaces/spaces/**",
  //
  "src/next/pages/{file,namespace,space}*",
  //
  "src/next/layouts/space*",
  //
  "src/views/account/**",
  //
  "src/next/pages/{auth-confirm,cli-code,consent,settings}*",
  //
  "src/next/auth/**",
  //
  "src/views/agents/{agent-view,agents-registry,connect-ai,disconnect,join-prompt,my-agents}/**",
  //
  "src/views/agents/{roster-page.tsx,joining/connector-view.tsx}",
  //
  "src/views/people/**",
  //
  "src/next/pages/{agent,audit,members,my-agents}*",
  //
  "src/views/catch-up/**",
  //
  "src/views/home/**",
  //
  "src/shell/**",
  //
  "src/next/pages/{connect-ai,feed,home,inbox,overview,use-setup-card}*",
  //
  "src/next/layouts/agent-panel.tsx",
  //
  "src/server/proxy.ts",
];

const serverReadMessage = "Views take plain props; pages read on the server.";
const noNext = { regex: "^next(?:/|$)", message: serverReadMessage };
const noNextButNavigation = {
  regex: "^next/(?!navigation$)|^next$",
  message: serverReadMessage,
};
const noServer = [
  "^server-only$",
  "^@host$",
  "^\\.{1,2}/(?:\\.\\./)*server(?:/|$)",
  "^\\.{1,2}/(?:\\.\\./)*next(?:/|$)",
].map((regex) => ({ regex, message: serverReadMessage }));
const noHost = {
  regex: "^@host$",
  message: "Only src/server and src/next read the host.",
};
const noSample = {
  regex: "^\\.{1,2}/(?:\\.\\./)*sample(?:/|$)",
  message: "Only stories import story fixtures.",
};
// `#translator` picks next-intl or use-intl by where the component renders.
const noIntl = {
  regex: "^next-intl(?:/|$)|^use-intl(?!/core$)(?:/|$)",
  message: "Import from #translator.",
};
const noWindowMessage = [
  "CallExpression[callee.object.name=/^(window|globalThis|self)$/][callee.property.name='addEventListener'][arguments.0.value='message']",
  "CallExpression[callee.type='Identifier'][callee.name='addEventListener'][arguments.0.value='message']",
  "AssignmentExpression[left.object.name=/^(window|globalThis|self)$/][left.property.name='onmessage']",
  "AssignmentExpression[left.type='Identifier'][left.name='onmessage']",
].map((selector) => ({
  selector,
  message: "The web takes no message events.",
}));
const noHandPlacedEmptySeal = [
  "JSXOpeningElement[name.name='Seal']:not(:has(> JSXAttribute[name.name='size']))",
  "JSXOpeningElement[name.name='Seal'] > JSXAttribute[name.name='size'][value.value='empty']",
  "JSXOpeningElement[name.name='Seal'] > JSXAttribute[name.name='size'] > JSXExpressionContainer > Literal[value='empty']",
].map((selector) => ({
  selector,
  message:
    'Use EmptyState with reason="seal" for an empty list or list error; a full page takes size="moment".',
}));
const discoveryImportMessage =
  "Views gate on capabilities and released surfaces; import only type Surface or type Capabilities from api or api/discovery.";
const editionDecisionMessage =
  "Views must not branch on edition; edition is a display label only.";
const comparisonOps = new Set([
  "==",
  "===",
  "!=",
  "!==",
  "<",
  "<=",
  ">",
  ">=",
  "in",
]);

function isDecisionPosition(node) {
  let current = node;
  while (current.parent) {
    const parent = current.parent;
    if (
      parent.type === "ChainExpression" ||
      parent.type === "TSAsExpression" ||
      parent.type === "TSSatisfiesExpression" ||
      parent.type === "TSNonNullExpression" ||
      (parent.type === "LogicalExpression" && parent.right === current) ||
      (parent.type === "UnaryExpression" && parent.operator === "!")
    ) {
      current = parent;
      continue;
    }
    return (
      (parent.type === "IfStatement" && parent.test === current) ||
      (parent.type === "ConditionalExpression" && parent.test === current) ||
      (parent.type === "SwitchStatement" && parent.discriminant === current) ||
      (parent.type === "LogicalExpression" && parent.left === current) ||
      (parent.type === "BinaryExpression" &&
        comparisonOps.has(parent.operator) &&
        (parent.left === current || parent.right === current))
    );
  }
  return false;
}

const viewsGateOnCapabilities = {
  meta: {
    type: "problem",
    docs: {
      description:
        "Refuse disallowed discovery imports and decision-position edition reads in shared views.",
    },
    schema: [],
  },
  create(context) {
    return {
      ImportDeclaration(node) {
        if (!/\/api(?:\/discovery|\/index)?$/u.test(node.source.value)) return;
        for (const spec of node.specifiers) {
          const allowed =
            spec.type === "ImportSpecifier" &&
            (node.importKind === "type" || spec.importKind === "type") &&
            spec.imported.type === "Identifier" &&
            (spec.imported.name === "Surface" ||
              spec.imported.name === "Capabilities");
          if (!allowed) {
            context.report({ node: spec, message: discoveryImportMessage });
          }
        }
      },
      MemberExpression(node) {
        const isEdition =
          (!node.computed &&
            node.property.type === "Identifier" &&
            node.property.name === "edition") ||
          (node.computed &&
            node.property.type === "Literal" &&
            node.property.value === "edition");
        if (isEdition && isDecisionPosition(node)) {
          context.report({ node, message: editionDecisionMessage });
        }
      },
      "ObjectPattern > Property"(node) {
        const isEdition =
          (!node.computed &&
            node.key.type === "Identifier" &&
            node.key.name === "edition") ||
          (node.computed &&
            node.key.type === "Literal" &&
            node.key.value === "edition");
        if (!isEdition) return;
        const target =
          node.value.type === "AssignmentPattern"
            ? node.value.left
            : node.value;
        if (target.type !== "Identifier") return;
        const scope = context.sourceCode.getScope(node);
        const variable = scope.set.get(target.name);
        if (!variable) return;
        for (const ref of variable.references) {
          if (!ref.init && isDecisionPosition(ref.identifier)) {
            context.report({
              node: ref.identifier,
              message: editionDecisionMessage,
            });
          }
        }
      },
    };
  },
};

export default defineConfig([
  { ignores: ["storybook-static/**"] },
  typescriptConfig(import.meta.dirname),
  reactHooks.configs.flat.recommended,
  {
    files: ["stylelint.config.js"],
    extends: [tseslint.configs.disableTypeChecked],
  },
  ...[
    {
      files: ["src/views/**"],
      ignores: ["**/*.stories.tsx"],
      patterns: [noNext, noIntl, ...noServer, noSample],
    },
    {
      files: ["src/views/**/*.stories.tsx"],
      patterns: [noNext, noIntl, ...noServer],
    },
    {
      files: ["src/shell/**"],
      ignores: ["**/*.stories.tsx"],
      patterns: [noNextButNavigation, noIntl, ...noServer, noSample],
    },
    {
      files: ["src/shell/**/*.stories.tsx"],
      patterns: [noNextButNavigation, noIntl, ...noServer],
    },
    {
      files: [
        "src/{routes,api,live,tables}/**",
        "src/capabilities/**",
        "src/slots/**",
      ],
      patterns: [noNext, ...noServer, noSample],
    },
    {
      files: ["src/sample/**"],
      patterns: [noNext, ...noServer],
    },
    {
      files: ["src/host.ts"],
      patterns: [noNext, noHost, noSample],
    },
  ].map(({ patterns, ...scope }) => ({
    ...scope,
    rules: { "no-restricted-imports": restrictedImports(patterns) },
  })),
  {
    rules: {
      "no-restricted-properties": [
        "error",
        {
          object: "process",
          property: "env",
          message: "Read configuration through src/server/config.ts.",
        },
      ],
    },
  },
  {
    files: ["src/server/config.ts", "src/next/instrumentation.ts"],
    rules: { "no-restricted-properties": "off" },
  },
  {
    files: ["src/views/**", "src/shell/**"],
    ignores: ["**/*.stories.tsx"],
    plugins: {
      lorebay: {
        rules: { "views-gate-on-capabilities": viewsGateOnCapabilities },
      },
    },
    rules: { "lorebay/views-gate-on-capabilities": "error" },
  },
  ...interfaceText({
    unconverted,
    syntax: [...noWindowMessage, ...noHandPlacedEmptySeal],
  }),
]);
