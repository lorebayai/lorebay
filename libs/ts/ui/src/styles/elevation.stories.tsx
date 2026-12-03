import type { Meta, StoryObj } from "@storybook/react-vite";
import { TokenPage, TokenValue } from "./token-page";
import styles from "./token-pages.module.css";

function ElevationPage() {
  return (
    <TokenPage title="Elevation">
      <div className={styles.grid}>
        {[
          { name: "sheet", use: "Sheets on a tray" },
          { name: "card", use: "The content panel of the app shell" },
          { name: "control", use: "Raised knobs and selected segments" },
          { name: "float", use: "Menus, popovers, tooltips and toasts" },
          { name: "modal", use: "Dialogs" },
        ].map(({ name, use }) => (
          <section
            className={styles.elevation}
            key={name}
            style={{ boxShadow: `var(--shadow-${name})` }}
          >
            <h2 className={styles.name}>--shadow-{name}</h2>
            <p>{use}</p>
            <p>Deploy checklist</p>
            <TokenValue property={`--shadow-${name}`} />
          </section>
        ))}
      </div>
    </TokenPage>
  );
}
const meta = {
  title: "Foundations/Elevation",
  component: ElevationPage,
  tags: ["autodocs"],
} satisfies Meta<typeof ElevationPage>;
export default meta;
export const AllTokens: StoryObj<typeof meta> = {};
