import type { Meta, StoryObj } from "@storybook/react-vite";
import { TokenPage, TokenValue } from "./token-page";
import styles from "./token-pages.module.css";

const levels = [
  {
    name: "display-lg",
    use: "Welcome and empty-workspace screens",
    copy: "Welcome to Rowanfield",
    tracking: true,
    variation: true,
  },
  {
    name: "headline-lg",
    use: "Page titles",
    copy: "Crew release checklist",
    tracking: true,
    variation: true,
  },
  {
    name: "headline-md",
    use: "Dialog, section and empty-state titles",
    copy: "Crew setup for dispatchers",
    variation: true,
  },
  {
    name: "headline-sm",
    use: "Card, panel and prose headings",
    copy: "Incident review: dispatch outage",
  },
  {
    name: "body-lg",
    use: "Long-form reading",
    copy: "Elena Ortiz keeps the crew release checklist ready for the next release. Miles Carter reviews each change before the team approves the page.",
  },
  {
    name: "body-md",
    use: "Interface text",
    copy: "Miles Carter requested changes on Crew release checklist",
  },
  {
    name: "body-sm",
    use: "Secondary lines, captions and timestamps",
    copy: "Last reviewed by Priya Nair",
  },
  {
    name: "body-xs",
    use: "Meta lines under a row's title",
    copy: "Scout asks you to approve · Ops & support · 2 h",
  },
  {
    name: "lead",
    use: "The one-line summary that opens a sheet",
    copy: "3 wait on you. Two are approvals.",
  },
  {
    name: "number-xl",
    use: "The big number of a stat or figure",
    copy: "$38.10",
    tracking: true,
  },
  {
    name: "number-lg",
    use: "A figure's second number",
    copy: "1 of 2",
    tracking: true,
  },
  {
    name: "label-md",
    use: "Buttons, form labels and navigation",
    copy: "Approve page",
  },
  {
    name: "label-sm",
    use: "Badges, table headers and tooltips",
    copy: "Changes requested",
  },
  {
    name: "label-provider",
    use: "Sign-in button labels",
    copy: "Continue with Google",
  },
  { name: "mono-md", use: "Code and IDs", copy: "deploy-checklist.md" },
  { name: "mono-sm", use: "Data in rows", copy: "$1,240 · 3 of 4 · 2 h" },
  {
    name: "mono-xs",
    use: "Axis labels in figures",
    copy: "Nov 8  Nov 15  Today",
  },
  {
    name: "mono-label",
    use: "Breadcrumbs and eyebrows",
    copy: "ROWANFIELD / CREW RELEASE CHECKLIST",
    tracking: true,
  },
];

function TypographyPage() {
  return (
    <TokenPage title="Typography">
      {levels.map(({ name, use, copy, tracking, variation }) => (
        <section className={styles.sample} key={name}>
          <h2 className={styles.name}>--type-{name}</h2>
          <p>{use}</p>
          <p
            className={styles.typeSample}
            style={{
              font: `var(--type-${name})`,
              letterSpacing: tracking
                ? `var(--type-${name}-tracking)`
                : undefined,
              fontVariationSettings: variation
                ? `var(--type-${name}-variation)`
                : undefined,
            }}
          >
            {copy}
          </p>
          <TokenValue property={`--type-${name}`} />
          {tracking && (
            <p>
              <code>--type-{name}-tracking</code>{" "}
              <TokenValue property={`--type-${name}-tracking`} />
            </p>
          )}
          {variation && (
            <p>
              <code>--type-{name}-variation</code>{" "}
              <TokenValue property={`--type-${name}-variation`} />
            </p>
          )}
        </section>
      ))}
      <h2 className={styles.sectionTitle}>Font families</h2>
      {["fraunces", "instrument-sans", "ibm-plex-mono", "google-sans"].map(
        (name) => (
          <section className={styles.sample} key={name}>
            <h3 className={styles.name}>--font-{name}</h3>
            <p style={{ fontFamily: `var(--font-${name})` }}>
              Crew setup for dispatchers
            </p>
            <TokenValue property={`--font-${name}`} />
          </section>
        ),
      )}
    </TokenPage>
  );
}

const meta = {
  title: "Foundations/Typography",
  component: TypographyPage,
  tags: ["autodocs"],
} satisfies Meta<typeof TypographyPage>;
export default meta;
export const AllTokens: StoryObj<typeof meta> = {};
