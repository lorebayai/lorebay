import { defineConfig } from "eslint/config";
import reactHooks from "eslint-plugin-react-hooks";
import tseslint from "typescript-eslint";
import { typescriptConfig } from "../../../eslint.base.js";
import { interfaceText } from "./eslint.interface-text.js";

// TODO(#1424): each screen conversion deletes its lines; remove this list when empty.
const unconverted = [
  //
  //
  "src/patterns/{age-histogram,bar-list,bar-series,count-strip,dot-strip,figure,line-chart,map-graph,period-grid,stacked-bar,stat-figure,timeline-chart,widget-frame,widget-gallery,widget-grid}/**",
  //
  //
  //
  "src/product/widgets/{connected-tools,deadlines,done-lately,evidence-for-checks,feed,get-started,goals,knowledge-health,knowledge-to-review,latest-results,live-now,my-agents,my-goals,pinned,returned-and-failed,since-you-looked,storage,this-week,to-review,waiting-on-people,waiting-on-you}/**",
  //
  "src/product/comments/**",
  //
  "src/product/tasks/**",
  //
  "src/product/goals/live-view/{chapter-strip,chapters-road,goal-outline,goal-road-canvas,live-road-camera,now-chapter-card,overview-layout,overview-road,records,road-parts,station-art,task-road-canvas}.{ts,tsx}",
  //
  //
  //
  //
  "src/product/spaces/**",
  //
  "src/product/account/**",
  //
  "src/product/agents/**",
  //
  "src/product/people/**",
];

// `#translator` picks next-intl or use-intl by where the component renders.
const noIntl = {
  regex: "^next-intl(?:/|$)|^use-intl(?!/core$)(?:/|$)",
  message: "Import from #translator.",
};

function restrictedImports(layers = [], intl = [noIntl]) {
  return [
    "error",
    {
      patterns: [
        {
          regex: "^next(?:/|$)|^@ui-sdk/core/internal(?:/|$)",
          message: "Use framework-independent parts and public ui-sdk entries.",
        },
        ...intl,
        ...(layers.length
          ? [
              {
                regex: `(?:^|/)(?:${layers.join("|")})(?:/|$)`,
                message:
                  "Import only from this layer or a foundation above it.",
              },
            ]
          : []),
      ],
    },
  ];
}

const blockLayer = "blocks";
const productLayer = "product";

export default defineConfig([
  { ignores: ["storybook-static/**", "src/styles/tokens.ts"] },
  typescriptConfig(import.meta.dirname),
  reactHooks.configs.flat.recommended,
  {
    files: ["stylelint.config.js", "eslint.interface-text.js"],
    extends: [tseslint.configs.disableTypeChecked],
  },
  { rules: { "no-restricted-imports": restrictedImports() } },
  // The story language decorator and the catalogs' types need use-intl itself.
  {
    files: [".storybook/**", "messages/**"],
    rules: { "no-restricted-imports": restrictedImports([], []) },
  },
  ...[
    {
      files: ["src/styles/**", "src/icon/**", "src/format/**"],
      layers: [
        "brand",
        "primitives",
        "patterns",
        blockLayer,
        "marketing",
        productLayer,
      ],
    },
    {
      files: ["src/brand/**"],
      layers: ["primitives", "patterns", blockLayer, "marketing", productLayer],
    },
    {
      files: ["src/primitives/**"],
      layers: ["patterns", blockLayer, "marketing", productLayer],
    },
    {
      files: ["src/patterns/**"],
      layers: [blockLayer, "marketing", productLayer],
    },
    { files: ["src/blocks/**"], layers: ["marketing", productLayer] },
    { files: ["src/marketing/**"], layers: [productLayer] },
  ].map(({ files, layers }) => ({
    files,
    rules: { "no-restricted-imports": restrictedImports(layers) },
  })),
  ...interfaceText({ unconverted, formatModule: ["src/format/**"] }),
]);
