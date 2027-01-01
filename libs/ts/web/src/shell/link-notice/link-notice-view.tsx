"use client";

import { useTranslations } from "#translator";
import { Banner } from "@lorebay/ui/banner";
import { Button } from "@lorebay/ui/button";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { DialogFooter } from "@lorebay/ui/dialog";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { EmptyState } from "@lorebay/ui/empty-state";
import { FocusedPage } from "@lorebay/ui/focused-page";
import { Icon } from "@lorebay/ui/icon";
import { Logo } from "@lorebay/ui/logo";
import { ManualCopyHint } from "@lorebay/ui/manual-copy";
import { Notice } from "@lorebay/ui/notice";
import { PageHeader } from "@lorebay/ui/page-header";
import { Seal } from "@lorebay/ui/seal";
import { StatusLabel } from "@lorebay/ui/status-label";
import {
  BookOpen,
  Check,
  Copy,
  File,
  History,
  Layers,
  ListChecks,
  MessageSquare,
  Sparkles,
  Target,
} from "lucide-react";
import {
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useAppFrameCompact } from "../app-frame";
import { copyText } from "../copy-text";
import { AgentNoticeShellContext, SettingsHeading } from "../frame-context";
import { FrameOfflineNotice } from "../frame-offline-notice";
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

type NoticeObject = {
  space?: string;
  /** What a person attached the file to; `proposed` while the change waits. */
  attachedTo?: { title: string; proposed: boolean };
} & (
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

function AgentSentence({
  address,
  kind,
  compact,
  back,
  frame,
  recordKey,
  metadata,
  kindIcon,
}: {
  address: string;
  kind?: string;
  compact: boolean;
  back?: NoticeWayBack;
  frame: "shell" | "standalone";
  recordKey?: string;
  metadata?: ReactNode;
  kindIcon?: ReactNode;
}) {
  const t = useTranslations();
  const promptRef = useRef<HTMLParagraphElement>(null);
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  const [detailsOpen, setDetailsOpen] = useState(false);
  const [refusals, setRefusals] = useState(0);
  const recordNotice = kind === "space" || kind === "task";
  const selectedRefusal = useRef(0);
  const prompt = t("web.shell.linkNotice.show", {
    address: address.replace(/^https?:\/\//u, ""),
  });

  // A closed panel holds no prompt, so a refused copy selects it once it opens.
  useLayoutEffect(() => {
    const node = promptRef.current;
    if (!detailsOpen || !node || selectedRefusal.current === refusals) return;
    selectedRefusal.current = refusals;
    node.ownerDocument.getSelection()?.selectAllChildren(node);
  }, [detailsOpen, refusals]);

  async function handleCopy() {
    try {
      await copyText(prompt);
      setState("copied");
    } catch {
      setState("failed");
      setDetailsOpen(true);
      setRefusals((count) => count + 1);
    }
  }

  const actions = (
    <>
      <Button
        variant="primary"
        size={
          recordNotice
            ? undefined
            : frame === "standalone"
              ? "lg"
              : "page-action"
        }
        leadingIcon={state === "copied" ? Check : Copy}
        data-copy-state={state}
        onClick={() => {
          void handleCopy();
        }}
      >
        {state === "copied"
          ? t("web.shell.linkNotice.copied")
          : t("web.shell.linkNotice.copyPrompt")}
      </Button>
      {back && (
        <Button
          className={recordNotice ? undefined : styles.action}
          variant={recordNotice ? "secondary" : "ghost"}
          size={
            recordNotice
              ? undefined
              : frame === "standalone"
                ? "lg"
                : "page-action"
          }
          render={<a href={back.href} />}
        >
          {back.label ?? t("web.shell.linkNotice.goBack")}
        </Button>
      )}
    </>
  );
  return (
    <div
      className={styles.ask}
      data-ends-as-dialog={recordNotice ? "" : undefined}
    >
      <p className={styles.sentence}>
        {compact
          ? t("web.shell.linkNotice.opensInAgentPhone")
          : t("web.shell.linkNotice.opensInAgent", { kind: kind ?? "other" })}
      </p>
      {!recordNotice && <div className={styles.actions}>{actions}</div>}
      {state === "failed" && <ManualCopyHint />}
      <Disclosure
        open={detailsOpen}
        onOpenChange={setDetailsOpen}
        className={styles.details}
      >
        <DisclosureTrigger variant="detail">
          {t("web.shell.linkNotice.details")}
        </DisclosureTrigger>
        <DisclosurePanel>
          <p ref={promptRef} className={styles.promptText}>
            {prompt}
          </p>
          {metadata && (
            <p className={styles.detailRow}>
              <span className={styles.metadata}>
                {kindIcon}
                {metadata}
              </span>
            </p>
          )}
          {recordKey && (
            <p className={styles.detailRow}>
              <span>{t("web.shell.linkNotice.keyLabel")}</span>
              <span className={styles.key}>{recordKey}</span>
            </p>
          )}
        </DisclosurePanel>
      </Disclosure>
      {recordNotice && (
        <DialogFooter
          className={styles.recordActions}
          data-sheet={compact || undefined}
        >
          {actions}
        </DialogFooter>
      )}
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
  const compact = useAppFrameCompact();
  const settingsHeading = useContext(SettingsHeading);
  const setAgentNoticeShell = useContext(AgentNoticeShellContext);
  const record = object?.kind === "namespace" ? undefined : object;
  const kind = record && kinds[record.kind];
  const keyed = record?.title !== undefined && record.kind !== "space";
  const waitsOn = record?.kind === "request" ? record.waitsOn : undefined;
  const showsAgentPrompt = !membershipRequired && Boolean(object);
  const recordNotice = record?.kind === "space" || record?.kind === "task";

  useLayoutEffect(() => {
    if (frame !== "shell" || !showsAgentPrompt || settings) return;
    setAgentNoticeShell?.(true);
    return () => {
      setAgentNoticeShell?.(false);
    };
  }, [frame, settings, showsAgentPrompt, setAgentNoticeShell]);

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
  const attached =
    record?.attachedTo &&
    record.space &&
    t("web.shell.linkNotice.attached", {
      on: record.attachedTo.proposed ? "proposal" : "record",
      target: record.attachedTo.title,
      space: record.space,
    });
  const metadata =
    attached ||
    (object?.kind === "namespace"
      ? t("web.shell.linkNotice.onHost", { host: object.host })
      : kind &&
        (record.space
          ? t("web.shell.linkNotice.inSpace", {
              kind: record.kind,
              space: record.space,
            })
          : t(kind.label)));
  const metadataLine = metadata && (
    <span className={styles.metadata}>
      {kindIcon}
      {metadata}
    </span>
  );
  const body = membershipRequired ? (
    <Notice>{t("web.shell.linkNotice.notInSpace")}</Notice>
  ) : object ? (
    <AgentSentence
      key={address}
      address={address}
      kind={object.kind}
      compact={compact}
      back={back}
      frame={frame}
      recordKey={recordKey}
      metadata={attached || recordNotice ? undefined : metadata}
      kindIcon={kindIcon}
    />
  ) : (
    settings &&
    settingsHeading !== title && (
      <CapabilityLine cause="unsupported">
        {t("web.shell.linkNotice.pageUnsupported")}
      </CapabilityLine>
    )
  );
  const action =
    !showsAgentPrompt && back ? (
      <Button
        className={recordNotice ? undefined : styles.action}
        variant="primary"
        size={
          recordNotice
            ? undefined
            : frame === "standalone"
              ? "lg"
              : "page-action"
        }
        render={<a href={back.href} />}
      >
        {back.label ?? t("web.shell.linkNotice.goBack")}
      </Button>
    ) : undefined;
  const recordAction = recordNotice && action && (
    <DialogFooter
      className={styles.recordActions}
      data-sheet={compact || undefined}
    >
      {action}
    </DialogFooter>
  );

  if (frame === "standalone") {
    return (
      <FocusedPage
        fullScreen
        align={!object || recordNotice ? "center" : undefined}
        data-ends-as-dialog={recordNotice ? "" : undefined}
        brand={<Logo size="lg" />}
        titleSize={object ? "section" : "headline"}
        trust={
          object ? (
            (banner ?? status) && (
              <div className={styles.record}>
                {banner}
                {status && <div className={styles.identity}>{status}</div>}
              </div>
            )
          ) : (
            <Seal pose="not-found" size="moment" />
          )
        }
        title={<h1>{title}</h1>}
        description={
          attached || !showsAgentPrompt || recordNotice
            ? metadataLine
            : undefined
        }
        primaryAction={recordNotice ? undefined : action}
        actionLayout="stack"
      >
        {body}
        {recordAction}
      </FocusedPage>
    );
  }

  return (
    <section
      className={styles.notice}
      data-settings={settings || undefined}
      data-centered={showsAgentPrompt || recordNotice || undefined}
      data-ends-as-dialog={recordNotice ? "" : undefined}
    >
      {banner}
      <FrameOfflineNotice />
      {!settings && recordNotice ? (
        <EmptyState
          className={styles.recordNotice}
          placement="inline"
          headingLevel={2}
          title={title}
          description={metadataLine}
        >
          {body}
        </EmptyState>
      ) : !settings && showsAgentPrompt ? (
        <EmptyState
          className={styles.empty}
          reason="seal"
          sealPose="not-found"
          headingLevel={2}
          title={title}
          description={attached ? metadataLine : status}
        >
          {body}
        </EmptyState>
      ) : (
        <>
          {!settings && (
            <PageHeader
              variant="record"
              status={status}
              title={title}
              metadataLeading={kindIcon}
              metadata={metadata}
            />
          )}
          {body}
        </>
      )}
      {recordNotice ? recordAction : action}
    </section>
  );
}
