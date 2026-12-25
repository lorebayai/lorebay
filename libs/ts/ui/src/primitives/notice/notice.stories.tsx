import type { Meta, StoryObj } from "@storybook/react-vite";
import { ChevronDown, Copy } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
import { Button } from "../button";
import { Card } from "../card";
import { Input } from "../input";
import { Tray } from "../tray";
import { Notice } from "./notice";
import styles from "./notice-stories.module.css";

const meta = {
  title: "Primitives/Notice",
  component: Notice,
  tags: ["autodocs"],
} satisfies Meta<typeof Notice>;

export default meta;
type Story = StoryObj<typeof meta>;

function EmailChange() {
  const id = useId();
  return (
    <>
      <label className={styles.label} htmlFor={id}>
        New email address
      </label>
      <Input
        className={styles.email}
        id={id}
        type="email"
        defaultValue="remy@rowanfield.example"
        aria-describedby={`${id}-notice`}
      />
      <Notice id={`${id}-notice`}>
        Remy confirms it from a link sent to that address.
      </Notice>
    </>
  );
}

function WorkHours({ phone = false }: { phone?: boolean }) {
  const id = useId();
  return (
    <>
      <div className={styles.row}>
        <div>
          <b>Work hours</b>
          <small>When Harbor runs</small>
        </div>
        <Button
          aria-describedby={id}
          className={phone ? styles.phoneButton : undefined}
          size={phone ? "lg" : "sm"}
          trailingIcon={phone ? undefined : ChevronDown}
        >
          Weekdays, 9 to 5
        </Button>
      </div>
      <Notice id={id} tone="warning">
        Harbor&apos;s runs pause while you change this.
      </Notice>
    </>
  );
}

function PoliciesSync() {
  return (
    <>
      <div className={styles.row}>
        <div>
          <b>Policies sync</b>
          <small>Every 6 hours</small>
        </div>
        <span className={styles.time}>Nov 3, 9:12 AM</span>
      </div>
      <Notice tone="stale">Last checked Nov 3.</Notice>
    </>
  );
}

function EraseVersion({ phone = false }: { phone?: boolean }) {
  const id = useId();
  return (
    <>
      <h2 className={styles.dialogTitle}>Erase v2 of Refund policy?</h2>
      <Notice id={id} tone="danger">
        This happens now and cannot be undone.
      </Notice>
      {phone ? null : (
        <div className={styles.actions}>
          <Button>Keep v2</Button>
          <Button aria-describedby={id} variant="danger">
            Erase v2
          </Button>
        </div>
      )}
    </>
  );
}

export const Inline: Story = {
  render: () => (
    <div className={styles.grid}>
      <Tray>
        <Card className={styles.form}>
          <EmailChange />
        </Card>
      </Tray>
      <Tray>
        <Card className={styles.form}>
          <WorkHours />
        </Card>
      </Tray>
      <Tray>
        <Card className={styles.form}>
          <PoliciesSync />
        </Card>
      </Tray>
      <Card className={styles.dialog}>
        <EraseVersion />
      </Card>
    </div>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.phone}>
      <div className={styles.phoneSection}>
        <EmailChange />
      </div>
      <div className={styles.phoneSection}>
        <WorkHours phone />
      </div>
      <div className={styles.phoneSection}>
        <PoliciesSync />
      </div>
      <div className={styles.phoneSection}>
        <EraseVersion phone />
      </div>
    </div>
  ),
};

const fixtureToken = "lb_pat_7Hq2mW4cR9xT";

function NewToken() {
  const id = useId();
  const activeCopy = useRef<{ reset?: number } | null>(null);
  const [status, setStatus] = useState("");
  const copied = status === "Token copied";

  useEffect(
    () => () => {
      window.clearTimeout(activeCopy.current?.reset);
      activeCopy.current = null;
    },
    [],
  );

  async function copyToken() {
    if (activeCopy.current) return;

    const operation: { reset?: number } = {};
    activeCopy.current = operation;
    try {
      await navigator.clipboard.writeText(fixtureToken);
    } catch {
      if (activeCopy.current === operation) {
        activeCopy.current = null;
        setStatus(
          "Could not copy the token. Select and copy it from the field.",
        );
      }
      return;
    }

    if (activeCopy.current !== operation) return;

    setStatus("Token copied");
    operation.reset = window.setTimeout(() => {
      activeCopy.current = null;
      setStatus("");
    }, 1600);
  }

  return (
    <Tray className={styles.boxedTray}>
      <Card className={styles.form}>
        <label className={styles.label} htmlFor={id}>
          New token
        </label>
        <div className={styles.tokenRow}>
          <Input
            className={styles.token}
            id={id}
            value={fixtureToken}
            readOnly
            aria-describedby={`${id}-notice`}
          />
          <Button
            leadingIcon={Copy}
            successful={copied}
            successLabel="Copied"
            onClick={copyToken}
          >
            Copy
          </Button>
        </div>
        <Notice id={`${id}-notice`} variant="boxed">
          Copy this token now. Lorebay won&apos;t show it again.
        </Notice>
        <div
          className={copied || !status ? styles.visuallyHidden : undefined}
          role="status"
        >
          {status}
        </div>
      </Card>
    </Tray>
  );
}

export const Boxed: Story = {
  render: () => <NewToken />,
};

export const Success: Story = {
  args: {
    tone: "success",
    title: "Page approved",
    children: "Crew release checklist is ready for Rowanfield.",
  },
};

export const LongContent: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  args: {
    tone: "warning",
    title: "Changes requested on Incident review: dispatch outage",
    children:
      "Aleksandra Wiśniewska-Kowalczyk asked bartholomew.fitzgerald@northwind-industries-holdings.example.com to include the customer impact, recovery steps and follow-up owners before Rowanfield approves this page.",
  },
};
