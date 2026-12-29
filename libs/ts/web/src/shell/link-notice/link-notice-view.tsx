"use client";

import { useTranslations } from "#translator";
import { Banner } from "@lorebay/ui/banner";
import { Button } from "@lorebay/ui/button";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { CodeBlock } from "@lorebay/ui/code-block";
import { FocusedPage } from "@lorebay/ui/focused-page";
import { Icon } from "@lorebay/ui/icon";
import { Logo } from "@lorebay/ui/logo";
import { ManualCopyHint } from "@lorebay/ui/manual-copy";
import { Notice } from "@lorebay/ui/notice";
import { PageHeader } from "@lorebay/ui/page-header";
import { FrameOfflineNotice } from "../frame-offline-notice";
import { Seal } from "@lorebay/ui/seal";
import { StatusLabel } from "@lorebay/ui/status-label";
import {
  BookOpen,
  File,
  History,
  Layers,
  ListChecks,
  MessageSquare,
  Sparkles,
  Target,
} from "lucide-react";
import { useContext, useState, type ReactNode } from "react";
import { SettingsHeading } from "../frame-context";
import styles from "./link-notice-view.module.css";

const kinds = {
  space: { label: "web.shell.linkNotice.space", icon: Layers },
  goal: { label: "web.shell.linkNotice.goal", icon: Target },
  task: { label: "web.shell.linkNotice.task", icon: ListChecks },
  request: { label: "web.shell.linkNotice.request", icon: MessageSquare },
  knowledge: { label: "web.shell.linkNotice.knowledge", icon: BookOpen },
  file: { label: "web.shell.linkNotice.file", icon: File },
  suggestion: { label: "web.shell.linkNotice.suggestion", icon: Sparkles },
} as const;

type NoticeObject = { space?: string } & (
  | {
      kind: Exclude<keyof typeof kinds, "request" | "suggestion">;
      key: string;
      title: string;
    }
  | {
      kind: "request";
      key?: string;
      title: string;
      waitsOn?: { name: string; you: boolean };
    }
  | { kind: "suggestion"; key: string; title?: string }
  | { kind: "namespace"; key: string; title: string; host: string }
);

export type NoticeChange = {
  kind: "removed" | "version" | "server";
  title: string;
  detail?: string;
};

export type NoticeWayBack = { href: string; label?: ReactNode };

export type LinkNoticeViewProps = {
  object?: NoticeObject;
  address: string;
  change?: NoticeChange;
  membershipRequired?: boolean;
  settings?: boolean;
  frame: "shell" | "standalone";
  /** The one way on from the notice; without a label it reads "Go back". */
  back?: NoticeWayBack;
};

function AgentSentence({ address }: { address: string }) {
  const t = useTranslations();
  const [refused, setRefused] = useState(false);

  return (
    <div className={styles.ask}>
      <CodeBlock
        variant="prompt"
        label={t("web.shell.linkNotice.ask")}
        copyLabel={t("web.shell.linkNotice.copy")}
        text={t("web.shell.linkNotice.show", {
          address: address.replace(/^https?:\/\//u, ""),
        })}
        onCopyResult={(result) => {
          setRefused(result === "failed");
        }}
      />
      {refused && <ManualCopyHint />}
    </div>
  );
}

export function LinkNoticeView({
  object,
  address,
  change,
  membershipRequired = false,
  frame,
  back,
  settings = false,
}: LinkNoticeViewProps) {
  const t = useTranslations();
  const settingsHeading = useContext(SettingsHeading);
  const record = object?.kind === "namespace" ? undefined : object;
  const kind = record && kinds[record.kind];
  const keyed = record?.title !== undefined && record.kind !== "space";
  const waitsOn = record?.kind === "request" ? record.waitsOn : undefined;

  const title = object
    ? (object.title ?? object.key)
    : t("web.shell.linkNotice.unavailable");
  const recordKey = keyed && record.key ? record.key : undefined;
  const banner = change && (
    <Banner
      tone="neutral"
      titleElement="span"
      icon={change.kind === "version" ? History : undefined}
      title={change.title}
    >
      {change.detail}
    </Banner>
  );
  const status = waitsOn && (
    <StatusLabel
      object="request"
      state="waiting"
      who={waitsOn.name}
      viewer={waitsOn.you ? waitsOn.name : undefined}
    />
  );
  const kindIcon = kind && (
    <Icon icon={kind.icon} size="sm" className={styles.kindIcon} />
  );
  const metadata =
    object?.kind === "namespace"
      ? t("web.shell.linkNotice.onHost", { host: object.host })
      : kind &&
        (record.space
          ? t("web.shell.linkNotice.inSpace", {
              kind: record.kind,
              space: record.space,
            })
          : t(kind.label));
  // With no object the title says it all; Settings draws its own, so say it below any other one.
  const body = membershipRequired ? (
    <Notice>{t("web.shell.linkNotice.notInSpace")}</Notice>
  ) : object ? (
    <>
      <CapabilityLine cause="unsupported">
        {t("web.shell.linkNotice.unsupported")}
      </CapabilityLine>
      <AgentSentence key={address} address={address} />
    </>
  ) : (
    settings &&
    settingsHeading !== title && (
      <CapabilityLine cause="unsupported">
        {t("web.shell.linkNotice.pageUnsupported")}
      </CapabilityLine>
    )
  );
  const action = back && (
    <Button
      className={styles.action}
      variant="primary"
      size={frame === "standalone" ? "lg" : "page-action"}
      render={<a href={back.href} />}
    >
      {back.label ?? t("web.shell.linkNotice.goBack")}
    </Button>
  );

  if (frame === "standalone") {
    return (
      <FocusedPage
        fullScreen
        align={object ? undefined : "center"}
        brand={<Logo size="lg" />}
        titleSize={object ? "section" : "headline"}
        trust={
          object ? (
            (banner ?? recordKey ?? status) && (
              <div className={styles.record}>
                {banner}
                {(recordKey ?? status) && (
                  <div className={styles.identity}>
                    {recordKey && (
                      <span className={styles.key}>{recordKey}</span>
                    )}
                    {status}
                  </div>
                )}
              </div>
            )
          ) : (
            <Seal pose="not-found" size="moment" />
          )
        }
        title={<h1>{title}</h1>}
        description={
          metadata && (
            <span className={styles.metadata}>
              {kindIcon}
              {metadata}
            </span>
          )
        }
        primaryAction={action}
        actionLayout="stack"
      >
        {body}
      </FocusedPage>
    );
  }

  return (
    <section className={styles.notice} data-settings={settings || undefined}>
      {banner}
      {!settings && (
        <PageHeader
          variant="record"
          recordKey={recordKey}
          status={status}
          title={title}
          metadataLeading={kindIcon}
          metadata={metadata}
        />
      )}
      <FrameOfflineNotice />
      {body}
      {action}
    </section>
  );
}
