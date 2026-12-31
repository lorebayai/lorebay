"use client";

import { useTranslations } from "#translator";
import {
  ConnectorDiagrams,
  type ConnectorDiagramCopy,
} from "@lorebay/ui/connector-diagrams";
import { FocusedPage, FocusedPageLoading } from "@lorebay/ui/focused-page";
import { Link } from "@lorebay/ui/link";
import { Logo } from "@lorebay/ui/logo";
import { useContext } from "react";
import { LanguageSlotContext } from "../../account/accounts/language-slot";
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
  const t = useTranslations();
  const language = useContext(LanguageSlotContext);
  if (props.state === "loading")
    return (
      <FocusedPageLoading
        label={t("web.agentPages.connector.loading")}
        shape="connector"
      />
    );

  const { title, name, address, settings, diagrams, addressCopied } = props;
  return (
    <FocusedPage
      fullScreen
      brand={<Logo size="lg" />}
      title={<h1>{title}</h1>}
      footer={language ?? undefined}
    >
      <dl className={styles.values}>
        <dt>{diagrams.nameLabel}</dt>
        <dd>
          <CopyValue value={name} label={t("web.connectAi.join.copyName")} />
        </dd>
        {address !== undefined && (
          <>
            <dt>{diagrams.addressLabel}</dt>
            <dd>
              <CopyValue
                value={address}
                label={t("web.connectAi.join.copyAddress")}
                defaultState={addressCopied ? "copied" : "idle"}
              />
            </dd>
          </>
        )}
      </dl>
      {address !== undefined && (
        <p>
          {t.rich("web.agentPages.connector.addAddressAt", {
            settings,
            link: (chunks) => (
              <Link
                className={styles.settingsLink}
                href={`https://${settings}`}
                target="_blank"
                rel="noreferrer"
              >
                {chunks}
              </Link>
            ),
          })}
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
