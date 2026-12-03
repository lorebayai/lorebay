import type { Meta, StoryObj } from "@storybook/react-vite";
import { TokenPage, TokenValue } from "./token-page";
import styles from "./token-pages.module.css";

function RadiiPage() {
  return (
    <TokenPage title="Radii">
      <div className={styles.grid}>
        {["sm", "md", "lg", "xl", "full"].map((name) => (
          <section className={styles.sample} key={name}>
            <h2 className={styles.name}>--radius-{name}</h2>
            <div
              aria-hidden="true"
              className={styles.shape}
              style={{ borderRadius: `var(--radius-${name})` }}
            />
            <TokenValue property={`--radius-${name}`} />
          </section>
        ))}
      </div>
    </TokenPage>
  );
}
const meta = {
  title: "Foundations/Radii",
  component: RadiiPage,
  tags: ["autodocs"],
} satisfies Meta<typeof RadiiPage>;
export default meta;
export const AllTokens: StoryObj<typeof meta> = {};
