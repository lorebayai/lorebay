import type { Meta, StoryObj } from "@storybook/react-vite";
import { TokenPage, TokenValue } from "./token-page";
import styles from "./token-pages.module.css";

const spaces = [
  "3xs",
  "2xs",
  "xs",
  "sm",
  "md",
  "lg",
  "xl",
  "2xl",
  "3xl",
  "control-sm",
  "control-md",
  "control-lg",
  "target-min",
  "target-touch",
  "row-table",
  "row-list",
  "icon-sm",
  "icon-md",
  "mascot-min",
  "sidebar",
  "sidebar-collapsed",
  "content-max",
  "reading-max",
  "dialog-max",
  "gutter-phone",
  "gutter",
  "border",
  "focus-ring",
  "focus-offset",
  "breakpoint-sm",
  "breakpoint-md",
  "breakpoint-lg",
];

function SpacingPage() {
  return (
    <TokenPage title="Spacing">
      <p>
        The bars use live lengths and fit within the available width. Values
        show the full measurement.
      </p>
      {spaces.map((name) => (
        <section className={styles.sample} key={name}>
          <h2 className={styles.name}>--space-{name}</h2>
          <TokenValue property={`--space-${name}`} />
          <div
            aria-hidden="true"
            className={styles.spacing}
            style={{ width: `min(100%, var(--space-${name}))` }}
          />
        </section>
      ))}
    </TokenPage>
  );
}
const meta = {
  title: "Foundations/Spacing",
  component: SpacingPage,
  tags: ["autodocs"],
} satisfies Meta<typeof SpacingPage>;
export default meta;
export const AllTokens: StoryObj<typeof meta> = {};
