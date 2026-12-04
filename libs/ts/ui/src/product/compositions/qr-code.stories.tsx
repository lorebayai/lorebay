import type { Meta, StoryObj } from "@storybook/react-vite";
import { AppCodeExample } from "../../primitives/otp-input/otp-input.examples";
import { QrCodeSetup } from "../../primitives/qr-code";
import styles from "../../primitives/qr-code/qr-code-stories.module.css";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { world } from "../story-data/world";
import phoneStyles from "./qr-code-stories.module.css";

const meta = { title: "Product/Compositions/QrCode" } satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

const setupKey = "JBSWY3DPEHPK3PXP";
const setupValue =
  `otpauth://totp/Lorebay:${world.me.email}?secret=${setupKey}&issuer=Lorebay` as const;

export const KeyBesideCode: Story = {
  render: () => (
    <main className={styles.stage}>
      <QrCodeSetup
        value={setupValue}
        setupKey={setupKey}
        renderVerification={(labelId) => (
          <AppCodeExample aria-labelledby={labelId} />
        )}
      />
    </main>
  ),
};

function PhoneExample({ open = false }: { open?: boolean }) {
  return (
    <div className={phoneStyles.phone}>
      <PhoneStoryShell
        tab="Me"
        push={{ back: "Security", title: "Two-step sign-in" }}
      >
        <div className={phoneStyles.setup}>
          <QrCodeSetup
            variant="phone"
            defaultOpen={open}
            value={setupValue}
            setupKey={setupKey}
            renderVerification={(labelId) => (
              <AppCodeExample aria-labelledby={labelId} size="phone" />
            )}
          />
        </div>
      </PhoneStoryShell>
    </div>
  );
}

export const OnPhone: Story = {
  render: () => <PhoneExample />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const CodeRevealedOnPhone: Story = {
  ...OnPhone,
  render: () => <PhoneExample open />,
};
