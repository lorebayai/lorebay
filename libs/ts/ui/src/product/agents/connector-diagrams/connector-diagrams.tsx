import { Check } from "lucide-react";
import type { ReactNode } from "react";
import { VendorMark } from "../../../brand/vendor-mark";
import { Icon } from "../../../icon";
import { cx } from "../../../styles/cx";
import styles from "./connector-diagrams.module.css";

export type ConnectorDiagramCopy = {
  app: string;
  settings?: string;
  connectors: string;
  open: string;
  dialog: string;
  nameLabel: string;
  addressLabel: string;
  dialogAddressLabel?: string;
  confirm?: string;
  add: string;
  openCaption: ReactNode;
  addCaption: ReactNode;
  addWithoutAddressCaption?: ReactNode;
  note?: ReactNode;
  openAlt: string;
  addAlt: string;
  addWithoutAddressAlt: string;
};

function Chrome({ app }: { app: string }) {
  return (
    <span className={styles.bar}>
      <span className={styles.dots}>
        <i />
        <i />
        <i />
      </span>
      <span className={styles.app}>
        <VendorMark vendor={app} kind="tool" tone="brand" />
        {app}
      </span>
    </span>
  );
}

function Menu({
  settings,
  connectors,
}: Pick<ConnectorDiagramCopy, "settings" | "connectors">) {
  return (
    <span className={styles.menu} data-compact={!settings || undefined}>
      {settings && <b>{settings}</b>}
      <span>
        <i />
      </span>
      <span>
        <i />
      </span>
      <span data-current="">{connectors}</span>
      <span>
        <i />
      </span>
    </span>
  );
}

function Caption({
  number,
  children,
}: {
  number: number;
  children: ReactNode;
}) {
  return (
    <figcaption className={styles.caption}>
      <span className={styles.number} aria-hidden="true">
        {number}
      </span>
      <span>{children}</span>
    </figcaption>
  );
}

const connectorRows = [
  { name: 58, detail: 38 },
  { name: 46, detail: 30 },
  { name: 62, detail: 34 },
];

function OpenConnectors({ copy }: { copy: ConnectorDiagramCopy }) {
  return (
    <figure className={styles.figure}>
      <div className={styles.window} role="img" aria-label={copy.openAlt}>
        <Chrome app={copy.app} />
        <span className={styles.body}>
          <Menu settings={copy.settings} connectors={copy.connectors} />
          <span className={styles.main}>
            <span className={styles.head}>
              <i className={styles.heading} />
              <span className={styles.button}>
                {copy.open}
                <span className={styles.marker}>1</span>
              </span>
            </span>
            {connectorRows.map(({ name, detail }) => (
              <span key={name} className={styles.row}>
                <i className={styles.square} />
                <span className={styles.lines}>
                  <i style={{ inlineSize: `${String(name)}%` }} />
                  <i style={{ inlineSize: `${String(detail)}%` }} />
                </span>
              </span>
            ))}
          </span>
        </span>
      </div>
      <Caption number={1}>{copy.openCaption}</Caption>
    </figure>
  );
}

function PasteAndAdd({
  copy,
  connectorName,
  address,
}: {
  copy: ConnectorDiagramCopy;
  connectorName: string;
  address?: string;
}) {
  return (
    <figure className={styles.figure}>
      <div
        className={styles.window}
        role="img"
        aria-label={
          address === undefined ? copy.addWithoutAddressAlt : copy.addAlt
        }
      >
        <Chrome app={copy.app} />
        <span className={styles.body} data-dialog="">
          <span className={styles.dialogBackground}>
            <Menu settings={copy.settings} connectors={copy.connectors} />
            <span className={styles.main} />
          </span>
          <span className={styles.scrim} />
          <span className={styles.dialog}>
            <b>{copy.dialog}</b>
            <span className={styles.fieldLabel}>{copy.nameLabel}</span>
            <span className={styles.field}>{connectorName}</span>
            <span className={styles.fieldLabel}>
              {copy.dialogAddressLabel ?? copy.addressLabel}
            </span>
            <span className={styles.field}>{address}</span>
            {copy.confirm && (
              <span className={styles.confirm}>
                <span className={styles.check} aria-hidden="true">
                  <Icon icon={Check} />
                </span>
                <span>{copy.confirm}</span>
              </span>
            )}
            <span className={styles.dialogActions}>
              <span className={styles.quiet}>
                <i />
              </span>
              <span className={styles.add}>
                {copy.add}
                <span className={styles.marker}>2</span>
              </span>
            </span>
          </span>
        </span>
      </div>
      <Caption number={2}>
        {address === undefined
          ? (copy.addWithoutAddressCaption ?? copy.addCaption)
          : copy.addCaption}
      </Caption>
    </figure>
  );
}

export function ConnectorDiagrams({
  copy,
  connectorName,
  address,
  className,
}: {
  copy: ConnectorDiagramCopy;
  connectorName: string;
  address?: string;
  className?: string;
}) {
  return (
    <div className={cx(styles.pictures, className)}>
      <div className={styles.steps}>
        <OpenConnectors copy={copy} />
        <PasteAndAdd
          copy={copy}
          connectorName={connectorName}
          address={address}
        />
      </div>
      {copy.note && <p className={styles.note}>{copy.note}</p>}
    </div>
  );
}
