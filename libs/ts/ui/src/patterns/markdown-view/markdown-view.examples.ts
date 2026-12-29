import type { MarkdownEntryLink } from ".";

export const refundPolicy = `## When we refund

We refund an order in full when it arrives damaged, arrives more than five days late, or never arrives. The customer keeps nothing, and we pay for the return label.

We refund in part when the customer keeps an item that has a flaw. [Partial refunds](entry:partial-refunds) says how much to give back for each kind of flaw.

We don't refund gift cards, custom prints, or orders opened more than 30 days ago. Returns window has the exact cutoff for each plan.

### Before you refund

- Check the order is still inside its Returns window.
- Refund to the card or account the customer paid with.
- Write the reason in the order note, in one line.
- Ask a lead before any refund over the cap in [Refund caps](entry:refund-caps).

### Caps by plan

| Plan | Full refund within | Partial refund up to |
| --- | --- | --- |
| Starter | 14 days of delivery | 50% of the order |
| Growth | 30 days of delivery | 75% of the order |
| Business | 60 days of delivery | 100% of the order |

> When in doubt, refund the customer and tell a lead the same day. A refund costs less than a lost customer.

The order note looks like this:

\`\`\`
Refund #4702 · $85 · box arrived crushed · approved by Miles
\`\`\`

Partner orders follow [Partner refunds](entry:partner-refunds) instead.`;

export const refundCaps = `Refunds over **$500** need a lead, and every refund to a partner needs Dana.

Count the whole order, shipping included.

- Splitting a refund into parts doesn't get around the cap.
- Store credit counts toward the cap.
- A partner is any account on the partner list.
- Write the lead's name in the order note.`;

export const partnerRefundsTitle =
  "Refunds for partner orders shipped outside the EU before the holiday cutoff";

export const partnerRefunds = `## Which partner orders we refund when they ship outside the European Union before the holiday cutoff, and who signs each refund off

Partner orders listed at https://partners.rowanfield.example/orders/eu/holiday-cutoff-2026/shipped-outside-eu/refund-requested?sort=oldest go to Dana first, then to aleksandra.wisniewska-kowalczyk@northwind-industries.example.com.

| Partner | Country | Cutoff | Carrier | Refund without a lead | Refund with Dana | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| Northwind Industries Holdings International | Poland | Dec 14 | DHL Express | $0 | $9,999.99 | Ships from Gdańsk; the partner pays the label |
| Al | Norway | Dec 12 | Posten | $0 | $10,000 | — |

\`\`\`
order-note: "Refund #4821 · $640 · damaged in transit · approved by Aleksandra Wiśniewska-Kowalczyk · partner Northwind Industries Holdings International · northwind-industries-holdings-international"
\`\`\`

- 王小明 (xiaoming@rowanfield.example) checks orders shipped to Asia.
- See [Refunds for partner orders shipped outside the EU before the holiday cutoff, archived](entry:refunds-partner-orders-archived).`;

export const unclosedLinkAddress =
  "https://partners.rowanfield.example/handbook/returns(v2";

export const refundEntries = {
  "partial-refunds": {
    href: "/rowanfield/research/knowledge/policies/refunds/partial-refunds",
    title: "Policies › Refunds › Partial refunds",
  },
  "refund-caps": {
    href: "/rowanfield/research/knowledge/policies/refunds/refund-caps",
    title: "Policies › Refunds › Refund caps",
  },
} satisfies Readonly<Record<string, MarkdownEntryLink>>;
