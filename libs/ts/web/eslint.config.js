import { defineConfig } from "eslint/config";
import reactHooks from "eslint-plugin-react-hooks";
import tseslint from "typescript-eslint";
import { restrictedImports, typescriptConfig } from "../../../eslint.base.js";

const serverReadMessage = "Views take plain props; pages read on the server.";
const noCloud = {
  regex: "^@lorebay/ui/(?:cloud)(?:/|$)",
  message: "Shared code draws no host's content.",
};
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
const noWindowMessage = [
  "CallExpression[callee.object.name=/^(window|globalThis|self)$/][callee.property.name='addEventListener'][arguments.0.value='message']",
  "CallExpression[callee.type='Identifier'][callee.name='addEventListener'][arguments.0.value='message']",
  "AssignmentExpression[left.object.name=/^(window|globalThis|self)$/][left.property.name='onmessage']",
  "AssignmentExpression[left.type='Identifier'][left.name='onmessage']",
].map((selector) => ({
  selector,
  message: "The web takes no message events.",
}));

export default defineConfig([
  { ignores: ["storybook-static/**"] },
  typescriptConfig(import.meta.dirname),
  reactHooks.configs.flat.recommended,
  {
    files: ["stylelint.config.js"],
    extends: [tseslint.configs.disableTypeChecked],
  },
  ...[
    { files: ["src/**"], patterns: [noCloud] },
    {
      files: ["src/views/**"],
      ignores: ["**/*.stories.tsx"],
      patterns: [noCloud, noNext, ...noServer, noSample],
    },
    {
      files: ["src/views/**/*.stories.tsx"],
      patterns: [noCloud, noNext, ...noServer],
    },
    {
      files: ["src/shell/**"],
      ignores: ["**/*.stories.tsx"],
      patterns: [noCloud, noNextButNavigation, ...noServer, noSample],
    },
    {
      files: ["src/shell/**/*.stories.tsx"],
      patterns: [noCloud, noNextButNavigation, ...noServer],
    },
    {
      files: ["src/{routes,api,live,tables}/**", "src/release.ts"],
      patterns: [noCloud, noNext, ...noServer, noSample],
    },
    {
      files: ["src/sample/**"],
      patterns: [noCloud, noNext, ...noServer],
    },
    {
      files: ["src/host.ts"],
      patterns: [noCloud, noNext, noHost, noSample],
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
      "no-restricted-syntax": ["error", ...noWindowMessage],
    },
  },
  {
    files: ["src/server/config.ts", "src/next/instrumentation.ts"],
    rules: { "no-restricted-properties": "off" },
  },
]);
