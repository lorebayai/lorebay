import type { Meta, StoryObj } from "@storybook/react-vite";
import { PhoneCodeExample } from "../../primitives/otp-input/otp-input.examples";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import styles from "./otp-input-stories.module.css";

const meta = { title: "Product/Compositions/OtpInput" } satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneCodeExample
      renderFrame={(body, keypad) => (
        <div className={styles.phone}>
          <PhoneStoryShell
            tab="Me"
            push={{ back: "Security", title: "Two-step sign-in" }}
          >
            <div className={styles.prompt}>{body}</div>
          </PhoneStoryShell>
          <section aria-label="Numeric keypad" className={styles.keyboard}>
            {keypad}
          </section>
        </div>
      )}
    />
  ),
};
