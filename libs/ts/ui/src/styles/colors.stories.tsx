import type { Meta, StoryObj } from "@storybook/react-vite";
import { TokenPage, TokenValue } from "./token-page";
import styles from "./token-pages.module.css";

const colorRoles = [
  "surface",
  "surface-raised",
  "surface-sunken",
  "surface-tray",
  "surface-hover",
  "surface-overlay",
  "outline-subtle",
  "outline",
  "outline-strong",
  "on-surface",
  "on-surface-muted",
  "on-surface-disabled",
  "on-surface-placeholder",
  "on-surface-subtle",
  "primary",
  "primary-hover",
  "primary-pressed",
  "on-primary",
  "primary-subtle",
  "on-primary-subtle",
  "bar-soft",
  "accent",
  "on-accent",
  "success",
  "success-subtle",
  "warning",
  "warning-subtle",
  "danger",
  "danger-subtle",
  "on-danger",
  "dot-success",
  "dot-warning",
  "dot-danger",
  "agent-tint-1",
  "agent-tint-2",
  "agent-tint-3",
  "danger-fill",
  "on-danger-fill",
  "inverse-surface",
  "inverse-on-surface",
  "inverse-on-surface-muted",
  "scrim",
  "provider-button",
  "provider-button-outline",
  "on-provider-button",
];
const illustrationColors = [
  "seal",
  "seal-shade",
  "seal-light",
  "seal-spot",
  "seal-muted",
  "eye",
  "blush",
  "water",
  "water-light",
  "prop",
  "object",
  "object-shade",
];
const pairs: Record<string, string> = {
  surface: "on-surface",
  "surface-raised": "on-surface",
  "surface-sunken": "on-surface",
  "surface-tray": "on-surface",
  "surface-hover": "on-surface",
  "surface-overlay": "on-surface",
  primary: "on-primary",
  "primary-hover": "on-primary",
  "primary-pressed": "on-primary",
  "primary-subtle": "on-primary-subtle",
  accent: "on-accent",
  "agent-tint-1": "on-surface",
  "agent-tint-2": "on-surface",
  "agent-tint-3": "on-surface",
  "success-subtle": "success",
  "warning-subtle": "warning",
  danger: "on-danger",
  "danger-fill": "on-danger-fill",
  "danger-subtle": "danger",
  "inverse-surface": "inverse-on-surface",
  "provider-button": "on-provider-button",
};

function ColorsPage() {
  return (
    <TokenPage title="Colors">
      <p>
        Color roles follow the selected theme. Each paired sample names its text
        role.
      </p>
      <div className={styles.grid}>
        {colorRoles.map((name) => (
          <section className={styles.sample} key={name}>
            <h2 className={styles.name}>--color-{name}</h2>
            <div
              className={styles.swatch}
              style={{
                backgroundColor: `var(--color-${name})`,
                color: pairs[name] ? `var(--color-${pairs[name]})` : undefined,
              }}
            >
              {pairs[name] && (
                <span>
                  Deploy checklist
                  <br />
                  <code>--color-{pairs[name]}</code>
                </span>
              )}
            </div>
            <TokenValue property={`--color-${name}`} />
          </section>
        ))}
      </div>
      <h2 className={styles.sectionTitle}>Illustration colors</h2>
      <p>Illustrations keep their brand colors in both themes.</p>
      <div className={styles.grid}>
        {illustrationColors.map((name) => (
          <section className={styles.sample} key={name}>
            <h3 className={styles.name}>--illustration-{name}</h3>
            <div
              aria-hidden="true"
              className={styles.swatch}
              style={{ backgroundColor: `var(--illustration-${name})` }}
            />
            <TokenValue property={`--illustration-${name}`} />
          </section>
        ))}
      </div>
    </TokenPage>
  );
}

const meta = {
  title: "Foundations/Colors",
  component: ColorsPage,
  tags: ["autodocs"],
} satisfies Meta<typeof ColorsPage>;
export default meta;
export const AllTokens: StoryObj<typeof meta> = {};
