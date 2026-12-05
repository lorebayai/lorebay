"use client";

import {
  ConnectorDiagrams,
  type ConnectorDiagramCopy,
} from "@lorebay/ui/connector-diagrams";
import { CopyField } from "@lorebay/ui/copy-field";
import { FocusedPage, FocusedPageLoading } from "@lorebay/ui/focused-page";
import { Logo } from "@lorebay/ui/logo";
import styles from "./connector-view.module.css";

export type ConnectorViewProps =
  | { state: "loading" }
  | {
      state: "ready";
      title: string;
      name: string;
      address?: string;
      diagrams: ConnectorDiagramCopy;
      addressCopied?: boolean;
    };

export function ConnectorView(props: ConnectorViewProps) {
  if (props.state === "loading")
    return (
      <FocusedPageLoading
        label="Loading the connector page…"
        shape="connector"
      />
    );

  const { title, name, address, diagrams, addressCopied } = props;
  return (
    <FocusedPage
      fullScreen
      width="wide"
      brand={<Logo />}
      title={<h1>{title}</h1>}
    >
      <dl className={styles.values}>
        <CopyField variant="well" label={diagrams.nameLabel} value={name} />
        {address !== undefined && (
          <CopyField
            variant="well"
            label={diagrams.addressLabel}
            value={address}
            defaultState={addressCopied ? "copied" : "idle"}
            mono
            primary
          />
        )}
      </dl>
      <ConnectorDiagrams
        copy={diagrams}
        connectorName={name}
        address={address}
      />
    </FocusedPage>
  );
}
