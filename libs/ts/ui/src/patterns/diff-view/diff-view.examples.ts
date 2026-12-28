import {
  refundCaps,
  refundPolicy,
} from "../markdown-view/markdown-view.examples";

const capsBefore =
  "Refunds over **$250** need a lead.\n\n- Splitting a refund into parts doesn't get around the cap.\n- Write the lead's name in the order note.";
const capsIntermediate =
  "Refunds over **$250** need a lead.\n\nCount the whole order, shipping included.\n\n- Splitting a refund into parts doesn't get around the cap.\n- Store credit counts toward the cap.\n- Write the lead's name in the order note.";

export const capsEdits = [
  {
    version: { before: "v1", after: "v2" },
    body: { before: capsBefore, after: capsIntermediate },
  },
  {
    version: { before: "v2", after: "v3" },
    body: { before: capsIntermediate, after: refundCaps },
  },
] as const;

export const policyEdit = {
  before: refundPolicy,
  after: refundPolicy
    .replace(
      "[Refund caps](entry:refund-caps).",
      "[Refund caps](entry:refund-caps), and Dana before any refund to a partner.",
    )
    .replace(
      "\n\nPartner orders follow [Partner refunds](entry:partner-refunds) instead.",
      "",
    ),
};

export const discountsEdit = {
  before: "caps by plan",
  after: "caps by plan and payment period",
};

export const worstName = "Aleksandra Wiśniewska-Kowalczyk";
export const worstAgent = "Accounts-Payable-Reconciler-West";
const email =
  "aleksandra.wisniewska-kowalczyk@northwind-industries.example.com";
const number = new Intl.NumberFormat("en-US");
const orders = Array.from(
  { length: 1284 },
  (_, index) =>
    `- Partner order #${number.format(10001 + index)} · refund up to $9,999.99`,
).join("\n");
const longUrl =
  "https://partners.rowanfield.example/orders/eu/holiday-cutoff-2026/shipped-outside-eu/refund-requested";
const longHeading =
  "Which partner orders we refund when they ship outside the European Union before the holiday cutoff";

export const worstEdit = {
  before: `## ${longHeading}\n\n${orders}\n\nPartner orders listed at ${longUrl} go to Dana first.`,
  after: `## ${longHeading}, and who signs each refund off\n\n${orders}\n\nPartner orders listed at ${longUrl}?sort=oldest go to Dana first, then to ${email}.`,
};

const handbook = "https://partners.rowanfield.example/handbook";
export const reviewAddresses = {
  old: `${handbook}/returns`,
  next: `${handbook}/refunds`,
  image: `${handbook}/refund-flow.png`,
  long: `${longUrl}/${encodeURIComponent(longHeading)}?owner=${email}`,
  rtl: `${handbook}/مراجعة\u202E.pdf`,
  parenthesized: `${handbook}/returns(v2)/policy`,
  literalCode: `${handbook}/refunds[U+200E]`,
  hiddenCode: `${handbook}/refunds\u200E\u2800`,
  reference: `${handbook}/אב/גד`,
  unclosed: `${handbook}/returns(v2`,
  unclosedNext: `${handbook}/returns(v3`,
};

const columns = [
  "Partner",
  "Country",
  "Carrier",
  "Cutoff",
  "Pending",
  "Currency",
  "Lead",
  "Notes",
];
const refundRow = [
  "Northwind Industries Holdings International",
  "Poland",
  "DHL Express",
  "Dec 14",
  "Yes",
  "EUR",
  worstName,
  longHeading,
];
const tableRow = (values: readonly string[]) => `| ${values.join(" | ")} |`;
const refundTable = [
  tableRow(columns),
  tableRow(columns.map(() => "---")),
  tableRow(refundRow),
].join("\n");
const longLine =
  `    refund-record --support-note="${longHeading} / ${longHeading} / ${longHeading}" --owner=${email}`
    .slice(0, 299)
    .padEnd(299, " ") + "1";
export const longChanges = {
  before: `\`\`\`\n${longLine}\n\`\`\`\n\n${refundTable}`,
  after: `\`\`\`\n${longLine.slice(0, -1)}2\n\`\`\`\n\n${refundTable.replace("Dec 14", "Dec 18")}`,
};

export const reviewTextExamples = {
  comment: "<!-- Finance reviews this at month end. -->",
  instruction: "Check the status of the refund.",
  reference: `[Refund handbook]: ${reviewAddresses.reference}`,
  codeBefore: "```python\nrefund = pending\n```",
  codeAfter: "```python\nrefund = posted\u200E\n``` keep backups",
  order: `#${"4821".repeat(20)}`,
  table: "|Item|Window|\n|---|---|\n|Refund|30 days|",
  paddedTable: "|Item|Window|\n|---|---|\n| Refund | 30 days |",
  escapedPipe: "| Flags | Meaning |\n|---|---|\n| `a \\| b` | Combine flags |",
  // An emoji joiner, a Persian non-joiner and a no-break space, all part of ordinary writing.
  joined: "👩\u200D💻 می\u200Cشود 30\u00A0€",
  joiner: "pay\u200Cpal",
  hiddenInBold: "**\u00AD**",
  // Two blank fillers, which the server keeps, each in bold italics.
  hiddenInBoldPairs: "**_\u2800_****_\u2800_**",
  uppercaseBefore: "Check HTTPS://example.org/א/ב today.",
  uppercaseAfter: "Check HTTPS://example.org/א/ג today.",
  // An apostrophe and nested parentheses, both legal in an entry path.
  quotedPathBefore: "<!-- rates -->\n[Guide](entry:Help '26/א (b (c))/ב)",
  quotedPathAfter: "<!-- rates -->\n[Guide](entry:Help '26/א (b (c))/ג)",
  // Right-to-left cells, a spaced entry path, an uppercase scheme and a literal code.
  sourceTable:
    "| אבג | דהו |\n|---|---|\n| [Guide](entry:Help א/ב) | HTTPS://example.org/[U+200E] \\| |",
};

const pendingTable = [
  tableRow(
    Array.from(
      { length: 37 },
      (_, index) => `Refund ${number.format(index + 1)}`,
    ).concat(columns.slice(-3)),
  ),
  tableRow(Array.from({ length: 40 }, () => "---")),
  tableRow(
    Array.from({ length: 39 }, () => "Pending").concat("Awaiting approval."),
  ),
].join("\n");

const approval = "Finance approved the final order";
export const wideTable = {
  before: pendingTable,
  after: pendingTable.replace("Awaiting approval", approval),
  approval,
};
