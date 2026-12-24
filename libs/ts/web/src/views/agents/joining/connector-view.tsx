"use client";

import {
  ConnectorDiagrams,
  type ConnectorDiagramCopy,
} from "@lorebay/ui/connector-diagrams";
import { FocusedPage, FocusedPageLoading } from "@lorebay/ui/focused-page";
import { Link } from "@lorebay/ui/link";
import { Logo } from "@lorebay/ui/logo";
import { CopyValue } from "../join-prompt/copy-value";
import styles from "./connector-view.module.css";

export type ConnectorViewProps =
  | { state: "loading" }
  | {
      state: "ready";
      title: string;
      name: string;
      address?: string;
      settings: string;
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

  const { title, name, address, settings, diagrams, addressCopied } = props;
  return (
    <FocusedPage
      fullScreen
      width="wide"
      brand={<Logo />}
      title={<h1>{title}</h1>}
    >
      <dl className={styles.values}>
        <dt>{diagrams.nameLabel}</dt>
        <dd>
          <CopyValue value={name} label="Copy name" />
        </dd>
        {address !== undefined && (
          <>
            <dt>{diagrams.addressLabel}</dt>
            <dd>
              <CopyValue
                value={address}
                label="Copy address"
                defaultState={addressCopied ? "copied" : "idle"}
              />
            </dd>
          </>
        )}
      </dl>
      {address !== undefined && (
        <p>
          Add this address at{" "}
          <Link href={`https://${settings}`} target="_blank" rel="noreferrer">
            {settings}
          </Link>
          .
        </p>
      )}
      <ConnectorDiagrams
        copy={diagrams}
        connectorName={name}
        address={address}
      />
    </FocusedPage>
  );
}
