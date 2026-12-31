import type { PrismTheme } from "prism-react-renderer";

const prismTheme: PrismTheme = {
  plain: {
    color: "var(--color-on-surface)",
    backgroundColor: "var(--color-surface-sunken)",
  },
  styles: [
    {
      types: ["comment", "prolog", "doctype", "cdata"],
      style: {
        color: "var(--color-on-surface-muted)",
        fontStyle: "italic",
      },
    },
    {
      types: ["punctuation"],
      style: {
        color: "var(--color-on-surface-muted)",
      },
    },
    {
      types: [
        "property",
        "tag",
        "boolean",
        "number",
        "constant",
        "symbol",
        "attr-name",
      ],
      style: {
        color: "var(--color-accent)",
      },
    },
    {
      types: ["string", "char", "attr-value", "inserted"],
      style: {
        color: "var(--color-success)",
      },
    },
    {
      types: ["deleted"],
      style: {
        color: "var(--color-danger)",
      },
    },
    {
      types: ["operator", "entity", "url", "variable", "regex", "important"],
      style: {
        color: "var(--color-warning)",
      },
    },
    {
      types: [
        "keyword",
        "atrule",
        "selector",
        "function",
        "class-name",
        "builtin",
      ],
      style: {
        color: "var(--color-primary)",
      },
    },
  ],
};

export default prismTheme;
