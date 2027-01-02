import { readFileSync } from "node:fs";
import path from "node:path";
import type * as Preset from "@docusaurus/preset-classic";
import type { Config } from "@docusaurus/types";
import settingsData from "../../docs/reference/server-owners/settings.json";
import { firstSentence } from "./src/page-text";
import agentCopiesPlugin from "./src/plugins/agent-copies";
import prismTheme from "./src/prism-theme";
import appliesToPlugin from "./src/remark/applies-to";
import outsideLinksPlugin, {
  type OutsideLinksOptions,
} from "./src/remark/outside-links";
import tableLabelsPlugin from "./src/remark/table-labels";

// The default second CSS pass breaks `@starting-style` and drops the rules after it.
process.env.USE_SIMPLE_CSS_MINIFIER = "true";

const repoDir = path.resolve(__dirname, "../..");
const docsDir = path.resolve(repoDir, "docs");
const uiSrcDir = path.resolve(repoDir, "libs/ts/ui/src");
const settingGroupPages = new Set(
  settingsData.groups.map((group) =>
    path.resolve(docsDir, "reference/server-owners", `${group.id}.md`),
  ),
);
const outsideLinksOptions: OutsideLinksOptions = {
  docsDir,
  repoDir,
  githubBaseUrl: "https://github.com/lorebayai/lorebay/blob/main",
};
const cargoToml = readFileSync(path.resolve(repoDir, "Cargo.toml"), "utf8");
const releaseMatch =
  /^\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"/m.exec(cargoToml);
const release = releaseMatch?.[1];
if (!release) {
  throw new Error("Could not read workspace.package.version from Cargo.toml");
}

const config: Config = {
  title: "Lorebay",
  tagline: "User manual for Lorebay",
  favicon: "brand/lorebay-mark.svg",
  url: "https://docs.lorebay.ai",
  baseUrl: "/",
  trailingSlash: false,
  onBrokenLinks: "throw",
  onBrokenAnchors: "throw",
  customFields: {
    release,
  },
  i18n: {
    defaultLocale: "en",
    locales: ["en"],
  },
  markdown: {
    format: "md",
    hooks: {
      onBrokenMarkdownLinks: "throw",
      onBrokenMarkdownImages: "throw",
    },
    parseFrontMatter: async (params) => {
      const result = await params.defaultParseFrontMatter(params);
      if (settingGroupPages.has(params.filePath)) {
        result.frontMatter.displayed_sidebar = "server";
      }
      if (typeof result.frontMatter.description !== "string") {
        const description = firstSentence(result.content);
        if (description) {
          result.frontMatter.description = description;
        }
      }
      return result;
    },
  },
  plugins: [
    () => ({
      name: "docusaurus-esm-generated",
      configureWebpack(config) {
        const tsRule = config.module?.rules?.find((rule) =>
          Boolean(
            rule &&
            typeof rule === "object" &&
            "test" in rule &&
            rule.test instanceof RegExp &&
            rule.test.test("example.tsx") &&
            "use" in rule,
          ),
        );
        const tsUse =
          tsRule && typeof tsRule === "object" && "use" in tsRule
            ? tsRule.use
            : undefined;
        return {
          module: {
            rules: [
              {
                // Docusaurus emits `require.resolveWeak` in `.docusaurus/registry.js`, which Webpack ignores under `"type": "module"`.
                test: /[\\/]\.docusaurus[\\/].*\.js$/,
                type: "javascript/auto",
              },
              {
                // `@lorebay/ui` exports raw `.ts`/`.tsx` with extensionless relative imports under `"type": "module"`.
                test: /\.[jt]sx?$/,
                include: [uiSrcDir],
                type: "javascript/auto",
                resolve: {
                  fullySpecified: false,
                },
                ...(tsUse ? { use: tsUse } : {}),
              },
            ],
          },
        };
      },
    }),
    () => agentCopiesPlugin(outsideLinksOptions),
  ],
  presets: [
    [
      "classic",
      {
        docs: {
          path: "../../docs",
          routeBasePath: "/",
          sidebarPath: "./sidebars.ts",
          breadcrumbs: false,
          exclude: ["README.md", "AGENTS.md", "CLAUDE.md"],
          editUrl: ({ docPath }) =>
            `https://github.com/lorebayai/lorebay/edit/main/docs/${docPath}`,
          beforeDefaultRemarkPlugins: [
            [outsideLinksPlugin, outsideLinksOptions],
            appliesToPlugin,
            tableLabelsPlugin,
          ],
        },
        blog: false,
        theme: {
          customCss: "./src/css/custom.css",
        },
      } satisfies Preset.Options,
    ],
  ],
  themes: [
    [
      "@easyops-cn/docusaurus-search-local",
      {
        indexDocs: true,
        indexBlog: false,
        docsRouteBasePath: "/",
        docsDir: "../../docs",
        hashed: true,
        searchBarShortcutHint: false,
      },
    ],
  ],
  themeConfig: {
    docs: {
      sidebar: {
        autoCollapseCategories: true,
      },
    },
    colorMode: {
      respectPrefersColorScheme: true,
    },
    navbar: {
      logo: {
        alt: "Lorebay",
        src: "brand/lorebay-lockup-light.svg",
        srcDark: "brand/lorebay-lockup-dark.svg",
      },
      items: [
        {
          type: "docSidebar",
          sidebarId: "start",
          position: "left",
          label: "Get started",
        },
        {
          type: "docSidebar",
          sidebarId: "use",
          position: "left",
          label: "Use Lorebay",
        },
        {
          type: "docSidebar",
          sidebarId: "connect",
          position: "left",
          label: "Connect your AI",
        },
        {
          type: "docSidebar",
          sidebarId: "server",
          position: "left",
          label: "Run your own server",
        },
        {
          type: "docSidebar",
          sidebarId: "reference",
          position: "left",
          label: "For developers",
        },
        {
          type: "search",
          position: "right",
        },
      ],
    },
    prism: {
      theme: prismTheme,
      darkTheme: prismTheme,
    },
  } satisfies Preset.ThemeConfig,
};

export default config;
