import type { Meta, StoryObj } from "@storybook/react-vite";
import { QrCode, QrCodeSetup } from "./qr-code";
import styles from "./qr-code-stories.module.css";

const meta = {
  title: "Primitives/QrCode",
  component: QrCodeSetup,
  subcomponents: { QrCode },
  tags: ["autodocs"],
} satisfies Meta<typeof QrCodeSetup>;
export default meta;
type Story = StoryObj;

const setupKey = "JBSWY3DPEHPK3PXP";
const setupValue =
  `otpauth://totp/Lorebay:elena@rowanfield.example?secret=${setupKey}&issuer=Lorebay` as const;
const longKey = "KRSXG5DSNFXGOZLOMFRWQYLSONSXE3TBOJ4Q";
const longValue =
  `otpauth://totp/Lorebay:Müller GmbH · カスタマーサポート 🔐?secret=${longKey}&issuer=Lorebay` as const;

function VerificationPreview(labelId: string) {
  return (
    <div aria-labelledby={labelId} role="group" className={styles.verification}>
      {[1, 2, 3, 4, 5, 6].map((digit) => (
        <span key={digit} aria-hidden="true" />
      ))}
    </div>
  );
}

export const KeyBesideCode: Story = {
  render: () => (
    <main className={styles.stage}>
      <QrCodeSetup
        value={setupValue}
        setupKey={setupKey}
        renderVerification={VerificationPreview}
      />
    </main>
  ),
};

function PhoneExample({
  open = false,
  worst = false,
}: {
  open?: boolean;
  worst?: boolean;
}) {
  return (
    <main className={styles.phone}>
      <h2>Two-step sign-in</h2>
      <QrCodeSetup
        variant="phone"
        defaultOpen={open}
        value={worst ? longValue : setupValue}
        setupKey={worst ? longKey : setupKey}
        renderVerification={VerificationPreview}
      />
    </main>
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

export const LongKeyOnPhone: Story = {
  ...OnPhone,
  render: () => <PhoneExample open worst />,
};

export const UnicodeText: Story = {
  render: () => (
    <main className={styles.stage}>
      <QrCode value="Lorebay · Müller GmbH · カスタマーサポート 🔐" />
    </main>
  ),
};

export const AuthenticatorInSettings: Story = {
  render: () => (
    <main className={styles.stage}>
      <QrCode
        variant="authenticator"
        value="https://example.invalid/lorebay-authenticator-preview"
        aria-label="Preview of the authenticator setup QR code"
      />
    </main>
  ),
};
