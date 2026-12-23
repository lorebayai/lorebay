"use client";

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
import {
  useState,
  type Dispatch,
  type ReactNode,
  type SetStateAction,
} from "react";
import { quoteCliArgument } from "../../tables/request-commands";
import styles from "./link-notice-view.module.css";

const kinds = {
  space: { label: "A space", icon: Layers },
  goal: { label: "A goal", icon: Target },
  task: { label: "A task", icon: ListChecks },
  request: { label: "A request", icon: MessageSquare },
  knowledge: { label: "A Knowledge entry", icon: BookOpen },
  file: { label: "A file", icon: File },
  suggestion: { label: "A suggestion", icon: Sparkles },
};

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
  decide?: { verb?: string; commands: readonly string[] };
  change?: NoticeChange;
  join?: string;
  joinSpace?: string;
  membershipRequired?: boolean;
  settings?: boolean;
} & (
  | { frame: "shell"; back?: never }
  | { frame: "standalone"; back?: NoticeWayBack }
);

function NoticeCommand({
  command,
  refused,
  setRefused,
}: {
  command: string;
  refused: symbol | undefined;
  setRefused: Dispatch<SetStateAction<symbol | undefined>>;
}) {
  // A restored command mounts with an idle button and needs its own hint identity.
  const [occurrence] = useState(() => Symbol());

  return (
    <div className={styles.command}>
      <CodeBlock
        variant="command"
        text={command}
        onCopyResult={(result) => {
          if (result === "failed") {
            setRefused(occurrence);
          } else {
            setRefused((current) =>
              current === occurrence ? undefined : current,
            );
          }
        }}
      />
      {refused === occurrence && <ManualCopyHint />}
    </div>
  );
}

export function LinkNoticeView({
  object,
  address,
  decide,
  change,
  join,
  joinSpace,
  membershipRequired = false,
  frame,
  back,
  settings = false,
}: LinkNoticeViewProps) {
  const [refused, setRefused] = useState<symbol>();
  const record = object?.kind === "namespace" ? undefined : object;
  const kind = record && kinds[record.kind];
  const keyed = record?.title !== undefined && record.kind !== "space";
  const waitsOn = record?.kind === "request" ? record.waitsOn : undefined;
  const verb = decide?.verb?.trim() || "decide";
  const groups: {
    id: "read" | "decide" | "join";
    sentence: string;
    commands: readonly string[];
  }[] = [];
  if (!membershipRequired && (object || settings)) {
    groups.push({
      id: "read",
      sentence:
        object?.kind === "namespace"
          ? "Read its spaces through your agent, or with the Lorebay CLI:"
          : "Read it through your agent, or with the Lorebay CLI:",
      commands: [`lorebay open ${quoteCliArgument(address)}`],
    });
  }
  if (object?.kind === "request" && decide && decide.commands.length > 0) {
    groups.push({
      id: "decide",
      sentence: `${verb.charAt(0).toUpperCase()}${verb.slice(1)} it with the Lorebay CLI:`,
      commands: decide.commands,
    });
  }
  if (object?.kind === "space" && joinSpace) {
    groups.push({
      id: "join",
      sentence: "To join it, use the Lorebay CLI:",
      commands: [`lorebay space join ${quoteCliArgument(joinSpace)}`],
    });
  } else if (object?.kind === "space" && join) {
    groups.push({
      id: "join",
      sentence:
        "To bring an agent in, get its join prompt with the Lorebay CLI:",
      commands: [`lorebay space join-prompt ${quoteCliArgument(join)}`],
    });
  }

  const title = object
    ? (object.title ?? object.key)
    : "This page isn’t available here";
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
      ? `On ${object.host}`
      : kind &&
        (record.space ? `${kind.label} in ${record.space}` : kind.label);
  const body = (
    <>
      {membershipRequired ? (
        <Notice>You&apos;re not in this space yet.</Notice>
      ) : (
        <CapabilityLine
          cause="unsupported"
          className={
            frame === "standalone" && !object ? styles.lead : undefined
          }
        >
          This server's web doesn't show this page.
        </CapabilityLine>
      )}
      {groups.map(({ id, sentence, commands }) => (
        <div className={styles.group} key={id}>
          <p>{sentence}</p>
          {commands.map((command, index) => (
            <NoticeCommand
              key={`${id}:${String(index)}:${command}`}
              command={command}
              refused={refused}
              setRefused={setRefused}
            />
          ))}
        </div>
      ))}
    </>
  );

  if (frame === "standalone") {
    return (
      <FocusedPage
        fullScreen
        brand={<Logo />}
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
        primaryAction={
          back && (
            <Button variant="primary" size="lg" render={<a href={back.href} />}>
              {back.label ?? "Go back"}
            </Button>
          )
        }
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
      {body}
    </section>
  );
}
