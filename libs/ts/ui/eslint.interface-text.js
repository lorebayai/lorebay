import { defineConfig } from "eslint/config";
import formatjs from "eslint-plugin-formatjs";

// Stories and their sample data stay English.
const stories = [
  "**/*.stories.tsx",
  "**/sample/**",
  "**/story-data/**",
  "src/product/compositions/**",
  "**/story-logos.ts",
  "**/*.{example,examples,fixtures,story-fixture,story-harness}.{ts,tsx}",
  "**/*-{story,story-data,story-layout,story-frame,examples,fixtures}.{ts,tsx}",
];

const textProps = [
  [
    "[A-Z]*",
    "{label,title,description,placeholder,heading,message,detail,error,note,hint,line,summary,caption,text,words,word,alt}",
  ],
  [
    "[A-Z]*",
    "?*{Label,Title,Description,Placeholder,Heading,Message,Detail,Reason,Error,Note,Line,Summary,Caption,Announcement,Column,Subject,Suffix}",
  ],
  [
    "[A-Z]*",
    "{takeaway,continuation,comparison,consequence,eyebrow,subtitle,action,legend,lead,suffix,prompt,question,footnote,tagline,refusal,unavailable,what,about,subject,submit,sentence,first,receipt,headline}",
  ],
  // Words on these components, a code on others.
  ["{Row,StatusLine}", "reason"],
  ["{MeterGauge,PhoneSheetContent}", "context"],
  ["{Row,RegistryAgentStatus,AccountFocused}", "status"],
  ["{WithdrawnOutcome,Agent}", "prefix"],
  ["Choice", "{search,empty}"],
  ["LatestFilesShelf", "empty"],
  ["{SettingsRow,SettingsPhoneRow}", "value"],
  ["{ReceiptRow,SuggestionEditor}", "anchor"],
  ["DigestItemCard", "wait"],
  ["Status", "age"],
  ["RequestRowHeld", "verb"],
  ["LiveRoadCamera", "kind"],
  ["StaticRow", "meta"],
  ["*", "aria-{roledescription,valuetext,placeholder}"],
];

const rule = formatjs.rules["no-literal-string-in-jsx"];

/** The reported literal's own text, without a template's expressions. */
function literal(node) {
  if (node.type === "JSXAttribute") return node.value.value;
  if (node.type === "TemplateLiteral")
    return node.quasis.map((quasi) => quasi.value.cooked).join("");
  return node.value;
}

// A literal with no letter is layout (`{" "}`, which Prettier writes, `·`, `—`), not words.
const wordsOnly = {
  meta: rule.meta,
  create: (context) => {
    const visitor = rule.create(
      Object.create(context, {
        report: {
          value: (found) => {
            if (/\p{L}/u.test(literal(found.node))) context.report(found);
          },
        },
      }),
    );
    return {
      ...visitor,
      "JSXFragment > JSXExpressionContainer":
        visitor["JSXElement > JSXExpressionContainer"],
    };
  },
};

const nameOf =
  "JSXOpeningElement:matches([name.name=/^[A-Z]/], [name.type='JSXMemberExpression']) > JSXAttribute[name.name='name']";
// A capital or a space marks words; `name="deadline"` is a field's ID.
const words = "/^(?=.*[A-Za-z])(?:[A-Z]|.* )/";
const nameSelectors = [
  "",
  " > JSXExpressionContainer",
  " > JSXExpressionContainer :matches(ConditionalExpression, LogicalExpression)",
]
  .flatMap((at) => [
    `${nameOf}${at} > Literal[value=${words}]`,
    `${nameOf}${at} > TemplateLiteral > TemplateElement[value.cooked=${words}]`,
  ])
  .map((selector) => ({
    selector,
    message: "A name people read comes from a message catalog.",
  }));

const formatsCall =
  "CallExpression:matches([callee.name='formats'], [callee.property.name='formats'])";
const formattingSelectors = [
  "MemberExpression[object.name='Intl'][property.name=/^(Collator|DateTimeFormat|DisplayNames|DurationFormat|ListFormat|NumberFormat|PluralRules|RelativeTimeFormat)$/]",
  "MemberExpression[property.name=/^toLocale/]",
  "MemberExpression[property.name='localeCompare']",
  `${formatsCall} > Literal.arguments[value=/^en(-us)?$/i]`,
  `${formatsCall} > TemplateLiteral.arguments > TemplateElement[value.cooked=/^en(-us)?$/i]`,
].map((selector) => ({
  selector,
  message: "Format and sort through @lorebay/ui/format.",
}));

/**
 * Refuses literal text and ad hoc formatting in `src/`. Put it last; pass
 * folder-wide `no-restricted-syntax` entries as `syntax`.
 */
export function interfaceText({
  unconverted = [],
  formatModule = [],
  syntax = [],
} = {}) {
  const files = ["src/**/*.{ts,tsx}"];
  const ignores = [...stories, ...unconverted];
  return defineConfig([
    ...(syntax.length
      ? [{ rules: { "no-restricted-syntax": ["error", ...syntax] } }]
      : []),
    {
      files,
      ignores,
      plugins: {
        formatjs: { rules: { "no-literal-string-in-jsx": wordsOnly } },
      },
      rules: {
        "formatjs/no-literal-string-in-jsx": [
          "error",
          {
            props: {
              include: textProps,
              exclude: [["*", "aria-{details,errormessage}"]],
            },
          },
        ],
      },
    },
    {
      files,
      ignores: [...ignores, ...formatModule],
      rules: {
        "no-restricted-syntax": [
          "error",
          ...syntax,
          ...nameSelectors,
          ...formattingSelectors,
        ],
      },
    },
  ]);
}
