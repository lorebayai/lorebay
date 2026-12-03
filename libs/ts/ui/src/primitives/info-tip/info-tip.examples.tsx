import { ChevronLeft, Code, Folder, Lock } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Icon } from "../../icon";
import { Card } from "../card";
import { Tile } from "../tile";
import { Tray, TrayHeader } from "../tray";
import { InfoTip, type InfoTipProps } from "./info-tip";
import styles from "./info-tip-examples.module.css";

export const storageTip = {
  label: "Storage limit",
  triggerLabel: "About the storage limit",
  description: "New files stop at 50 GB. Links and older versions still work.",
} satisfies InfoTipProps;

export const sharedTip = {
  label: "Shared with Tide",
  triggerLabel: "About this shared sign-in",
  description: "Tide uses your Google Drive sign-in too.",
  action: { label: "Disconnect this tool…", onClick: () => {} },
} satisfies InfoTipProps;

type ActiveTip = "storage" | "sign-in";

export function SignInRows({
  tip,
  account = "elena@rowanfield.example",
}: {
  tip: InfoTipProps;
  account?: string;
}) {
  return (
    <>
      <div className={styles.row}>
        <span className={styles.mark}>
          <Icon icon={Code} />
        </span>
        <div className={styles.tool}>
          <b>Claude Code</b>
          <span>Used 4 min ago</span>
        </div>
      </div>
      <div className={styles.row}>
        <span className={styles.mark}>
          <Icon icon={Folder} />
        </span>
        <div className={styles.tool}>
          <b>Google Drive</b>
          <span>{account}</span>
          <span>
            <InfoTip {...tip} />
          </span>
        </div>
      </div>
    </>
  );
}

export function InfoTipExample({
  tip,
  storageOpen,
  account,
  usedGb = 42,
  limitGb = 50,
  rows,
}: {
  tip: InfoTipProps;
  storageOpen?: boolean;
  account?: string;
  usedGb?: number;
  limitGb?: number;
  rows?: (tip: InfoTipProps) => ReactNode;
}) {
  const [activeTip, setActiveTip] = useState<ActiveTip | null>(
    (tip.open ?? tip.defaultOpen)
      ? storageOpen
        ? "storage"
        : "sign-in"
      : null,
  );

  function changeTip(id: ActiveTip, open: boolean) {
    setActiveTip((current) => (open ? id : current === id ? null : current));
  }

  const signInTip: InfoTipProps = {
    ...sharedTip,
    ...(!storageOpen && tip),
    presentation: tip.presentation,
    open: activeTip === "sign-in",
    onOpenChange: (open) => {
      changeTip("sign-in", open);
    },
  };

  return (
    <main className={styles.stage}>
      <section>
        <h2 className={styles.caption}>Beside a label</h2>
        <Card size="tight" className={styles.card}>
          <div className={styles.row}>
            <span>Storage</span>
            <span className={styles.value}>
              {usedGb} of {limitGb} GB
            </span>
          </div>
          <div className={styles.row}>
            <InfoTip
              {...storageTip}
              label={storageOpen ? tip.label : storageTip.label}
              disabled={tip.disabled}
              open={activeTip === "storage"}
              onOpenChange={(open) => {
                changeTip("storage", open);
              }}
              presentation={tip.presentation}
            />
            <span className={styles.value}>
              {Math.max(0, limitGb - usedGb)} GB left
            </span>
          </div>
        </Card>
      </section>
      <section>
        <h2 className={styles.caption}>With an action: Harbor's sign-ins</h2>
        <Card size="tight" className={styles.card}>
          {rows ? (
            rows(signInTip)
          ) : (
            <SignInRows tip={signInTip} account={account} />
          )}
        </Card>
      </section>
    </main>
  );
}

export function InfoTipPhoneExample({
  mark = (
    <>
      <Tile letter="H" tone="tint-3" />
      <span>Harbor</span>
    </>
  ),
  rows,
  tip = sharedTip,
  renderFrame,
}: {
  mark?: ReactNode;
  rows?: ReactNode;
  tip?: InfoTipProps;
  renderFrame?: (body: ReactNode) => ReactNode;
}) {
  const body = (
    <>
      <div className={styles.identity}>{mark}</div>
      <Tray>
        <TrayHeader icon={Lock} heading={<h2>Sign-ins</h2>} />
        <Card size="tight" className={styles.card}>
          {rows ?? <SignInRows tip={tip} />}
        </Card>
      </Tray>
    </>
  );

  return renderFrame ? (
    renderFrame(body)
  ) : (
    <main className={styles.phone}>
      <header className={styles.phoneHeader}>
        <span className={styles.back}>
          <Icon icon={ChevronLeft} />
          Agents
        </span>
        <h1>Harbor</h1>
      </header>
      <div className={styles.phoneBody}>{body}</div>
    </main>
  );
}
