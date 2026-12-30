"use client";

import { useTranslations } from "#translator";
import {
  AgentFace,
  AgentStatus,
  type AgentStatusTone,
} from "@lorebay/ui/at-work-now";
import { BarSeries } from "@lorebay/ui/bar-series";
import { Button } from "@lorebay/ui/button";
import {
  AgentPromptCopy,
  PluginHint,
  type PluginTool,
} from "../join-prompt/join-view";
import { FactList, type Fact } from "@lorebay/ui/fact-list";
import { useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { IconButton } from "@lorebay/ui/icon-button";
import { InfoTip } from "@lorebay/ui/info-tip";
import { Link } from "@lorebay/ui/link";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverDescription,
  PopoverTitle,
  PopoverTrigger,
} from "@lorebay/ui/popover";
import { ChevronRight, Copy, Ellipsis, Hand, Info } from "lucide-react";
import type { Decide, Outcome } from "../../spaces/requests/request";
import { InlineDecision } from "../../spaces/requests/waiting-on-you/inline-decision";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { Card, CardTitle } from "@lorebay/ui/card";
import { SettingsRow } from "@lorebay/ui/settings-row";
import { TrackRecord } from "@lorebay/ui/track-record";
import { TrayHeader } from "@lorebay/ui/tray";
import { useContext, useState, type ReactNode } from "react";
import { isReleased } from "../../../capabilities";
import { FrameWebBase } from "../../../shell/app-frame";
import { reportedToolNameDetail } from "../../../shell/oauth-tool-words";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import { filled } from "../../../slots";
import layout from "../agent-view/agent-view.module.css";
import { AgentPane, type AgentPaneFocusReturn } from "./agent-pane";
import { AgentFocusedRequest, inlineAgentRequest } from "./agent-request";
import { useBlockedTaskLabel } from "./agent-status-task";
import type { AgentActions, AgentRecord, AgentStatus as Status } from "./model";
import styles from "./agent-detail.module.css";

export const statusTones: Partial<Record<Status, AgentStatusTone>> = {
  "Waiting on you": "waiting",
  "Waiting on another person": "waiting",
  Working: "working",
  Failed: "failed",
};

function personalContextLabel(t: Translate, value: boolean | undefined) {
  if (value === true) return t("web.agents.myAgents.receivesPersonalContext");
  if (value === false) return t("web.agents.myAgents.noPersonalContext");
  return undefined;
}

function signInDetail(
  t: Translate,
  detail: string,
  value: boolean | undefined,
) {
  const label = personalContextLabel(t, value);
  if (!label) return detail;
  return (
    <>
      {detail} · <span className={styles.signInLabel}>{label}</span>
      <br />
      {t("web.agents.myAgents.reconnectLine")}
    </>
  );
}

function reconnectNote(t: Translate, value: boolean | undefined) {
  return personalContextLabel(t, value) ? (
    <small>{t("web.agents.myAgents.reconnectLine")}</small>
  ) : undefined;
}

function SignInFactAction({
  note,
  children,
}: {
  note?: ReactNode;
  children?: ReactNode;
}) {
  if (!note) return <>{children}</>;
  return (
    <span className={styles.factAction}>
      {note}
      {children}
    </span>
  );
}

function AgentWorkLink({
  task,
  line,
  navigation,
  includeKey = false,
}: {
  task: AgentRecord["task"];
  line: string;
  navigation: RouteNavigation;
  includeKey?: boolean;
}) {
  const base = useContext(FrameWebBase);
  if (!task) return line;
  const href = allowedRouteHref(base, navigation, task.href, "task", {
    spaceId: task.spaceId,
    params: { key: task.key },
  });
  const label = includeKey ? `${task.title} · ${task.key}` : task.title;
  return href ? (
    <Link
      href={href}
      onClick={(event) => {
        followRouteLink(event, href, navigation.onNavigate);
      }}
    >
      {label}
    </Link>
  ) : (
    label
  );
}

function AgentWrites({
  activity,
  expanded = false,
}: {
  activity: NonNullable<AgentRecord["activity"]>;
  expanded?: boolean;
}) {
  const t = useTranslations();
  return (
    <BarSeries
      name={t("web.agents.myAgents.sharedWritesTodayByHour")}
      points={activity.points}
      max={activity.max}
      height={expanded ? 56 : 20}
      unit={(value) =>
        t("web.agents.myAgents.sharedWritesUnit", { count: value })
      }
      values="none"
      latestLabel=""
      ticks={expanded ? "all" : "ends"}
    />
  );
}

type Command = { label: string; onOpen: () => void };

export type AgentViewRecord = {
  identity: AgentRecord;
  workWord: string;
  workAge?: string;
  writes?: string;
  blocked?: { title: string; detail: string };
  waitingEntries?: readonly {
    id: string;
    key: string;
    kind: string;
    shortLink?: string;
  }[];
  disconnected?: boolean;
  disconnectedNote?: string;
  sponsor?: { name: string; initial: string };
  vendorStrength?: string;
  onVendor?: () => void;
  onDisconnect?: () => void;
  relayedHref?: string;
  spaces: readonly {
    id: string;
    name: string;
    role: string;
    mark?: ReactNode;
    href?: string;
    onRemove?: () => void;
  }[];
  privateSpacesCount?: number;
  spaceCount: string;
  signIns: readonly {
    id: string;
    name: string;
    reportedName?: string;
    harness?: string;
    summary: string;
    detail: string;
    personalContext?: boolean;
    pluginRequest?: string;
    pluginTool?: PluginTool;
    unverified?: boolean;
    strength?: string;
    shared?: {
      label: string;
      description: string;
      onDisconnect?: () => void;
    };
    onOpen?: () => void;
    openLabel?: string;
  }[];
  signInCount: string;
  signInHistory?: readonly {
    id: string;
    name: string;
    detail: string;
    reportedName?: string;
  }[];
  prompts?: readonly Command[];
  options?: readonly Command[];
  followUpPrompt?: string;
  workPromptLink?: { label: string; href: string };
  onAddSpace?: () => void;
  onReturn?: () => void;
  onStop?: () => void;
  unattended?: () => void;
  waiting?: {
    label: string;
    decide?: Decide;
    outcome?: Outcome;
    onUndo?: () => void;
    open: boolean;
    onOpenChange: (open: boolean) => void;
  };
};
function AgentToolName({ tool, harness }: { tool: string; harness?: string }) {
  return (
    <span className={layout.line}>
      <HarnessLogo harness={harness} namedBy={tool} presentation="nested" />
      {tool}
    </span>
  );
}

function AgentMembership({
  name,
  role,
  mark,
  action,
  href,
  fact,
  onNavigate,
}: {
  name: string;
  role: string;
  mark?: ReactNode;
  action?: ReactNode;
  href?: string;
  fact?: boolean;
  onNavigate?: RouteNavigation["onNavigate"];
}) {
  if (fact)
    return (
      <span className={styles.factRow}>
        <span>
          {href ? (
            <Link
              href={href}
              onClick={(event) => {
                followRouteLink(event, href, onNavigate);
              }}
            >
              {name}
            </Link>
          ) : (
            name
          )}
          <small> · {role}</small>
        </span>
        {action}
      </span>
    );
  return (
    <SettingsRow
      variant="membership"
      label={name}
      leading={mark}
      value={role}
      action={action}
    />
  );
}

function strengthLabel(
  t: Translate,
  strength: string | undefined,
  verified: boolean | undefined,
): string {
  switch (strength) {
    case "verified":
      return t("web.agents.myAgents.strengthVerified");
    case "self_described":
      return t("web.agents.myAgents.strengthSelfDescribed");
    case "declared":
      return t("web.agents.myAgents.strengthDeclared");
    default:
      return verified
        ? t("web.agents.myAgents.strengthVerified")
        : t("web.agents.myAgents.strengthDeclared");
  }
}

function AgentSignInRecord({
  name,
  harness,
  summary,
  detail,
  labelExtra,
  hintExtra,
  action,
  iconAction,
  fact,
}: {
  name: string;
  harness?: string;
  summary: ReactNode;
  detail?: ReactNode;
  labelExtra?: ReactNode;
  hintExtra?: ReactNode;
  action?: ReactNode;
  iconAction?: boolean;
  fact?: boolean;
}) {
  const tool = <AgentToolName tool={name} harness={harness} />;
  return fact ? (
    <span className={styles.factRow}>
      <span>
        {tool}
        {summary}
      </span>
      {action}
    </span>
  ) : (
    <SettingsRow
      className={[styles.signIn, iconAction && styles.signInIconAction]
        .filter(Boolean)
        .join(" ")}
      variant="stacked"
      label={tool}
      value={
        <span className={styles.signInMeta}>
          <span>{summary}</span>
          {labelExtra}
          {hintExtra}
        </span>
      }
      hint={detail}
      action={action}
    />
  );
}

function AgentRecordCards({
  record,
  phone,
  inPane,
  navigation,
  agentViewLines,
}: {
  record: AgentViewRecord;
  phone: boolean;
  inPane?: boolean;
  navigation: RouteNavigation;
  agentViewLines?: ReactNode;
}) {
  const t = useTranslations();
  const base = useContext(FrameWebBase);
  const { identity, waiting } = record;
  const blocked = useBlockedTaskLabel(identity.blockingTask, navigation);
  const request = identity.request;
  const inline = request && inlineAgentRequest(request);
  const prompt = record.followUpPrompt;
  const workPromptHref =
    identity.task &&
    allowedRouteHref(base, navigation, record.workPromptLink?.href, "task", {
      spaceId: identity.task.spaceId,
      params: { key: identity.task.key },
    });
  const showToday =
    isReleased("figures", navigation.released) &&
    Boolean(record.writes || identity.activity || identity.spendToday);
  const relayedHref = allowedRouteHref(
    base,
    navigation,
    record.relayedHref,
    "inbox",
    { selectNamespace: true },
  );
  const showTrackRecord = Boolean(
    identity.trackRecord && isReleased("track_record", navigation.released),
  );
  const hasUsage =
    showToday ||
    showTrackRecord ||
    filled(agentViewLines) ||
    Boolean(record.onStop);
  return (
    <div className={layout.columns} data-in-pane={inPane || undefined}>
      <div className={layout.column}>
        {record.blocked && (
          <Card>
            <p>
              <strong>{record.blocked.title}</strong>
            </p>
            <p>{record.blocked.detail}</p>
          </Card>
        )}
        {record.waitingEntries && record.waitingEntries.length > 0 && (
          <Card className={layout.waiting}>
            <CardTitle>
              {t("web.agents.myAgents.waiting")}{" "}
              <small>{record.waitingEntries.length}</small>
            </CardTitle>
            <ul className={styles.waitingList}>
              {record.waitingEntries.map((entry) => (
                <li key={entry.id} className={styles.waitingItem}>
                  <span className={layout.line}>
                    <span>{entry.kind}</span>
                    <span>{entry.key}</span>
                  </span>
                  {entry.shortLink && (
                    <Link
                      href={entry.shortLink}
                      onClick={(event) => {
                        if (entry.shortLink) {
                          followRouteLink(
                            event,
                            entry.shortLink,
                            navigation.onNavigate,
                          );
                        }
                      }}
                    >
                      {t("web.agents.myAgents.openLink")}
                    </Link>
                  )}
                </li>
              ))}
            </ul>
          </Card>
        )}
        {request && waiting && (
          <Card className={layout.waiting}>
            <TrayHeader render={<h2 />} heading={waiting.label} icon={Hand} />
            <p className={layout.line}>
              <AgentMark
                name={identity.name}
                harness={identity.harness}
                tone={identity.tone}
                nested
              />{" "}
              {t.rich("web.agents.myAgents.asksAgeAgo", {
                age: request.age,
                v: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </p>
            <CardTitle level={3} variant="record">
              {request.question}
            </CardTitle>
            <p>
              {request.meanwhile &&
                t.rich("web.agents.myAgents.meanwhileLine", {
                  name: identity.name,
                  activity:
                    request.meanwhile.charAt(0).toLowerCase() +
                    request.meanwhile.slice(1),
                  v: (chunks) => <bdi>{chunks}</bdi>,
                })}
            </p>
            {inline && (!phone || waiting.onUndo) && waiting.decide && (
              <InlineDecision
                request={inline}
                phone={phone}
                shortcuts={false}
                onDecision={waiting.decide}
                navigation={navigation}
                held={waiting.outcome}
                onUndo={
                  request.kind === "Question" ? waiting.onUndo : undefined
                }
              />
            )}
            {!inline &&
              (waiting.outcome ? (
                <p role="status">
                  {waiting.outcome.message ??
                    t("web.agents.myAgents.outcomeSpace", {
                      verb: waiting.outcome.verb.replaceAll(" ", "_"),
                      fallback: waiting.outcome.verb,
                      answer: waiting.outcome.answer,
                    })}
                </p>
              ) : (
                <AgentFocusedRequest
                  request={request}
                  navigation={navigation}
                  phone={phone}
                />
              ))}
          </Card>
        )}
        {!record.disconnected && (
          <Card className={layout.work}>
            <CardTitle>{t("web.agents.myAgents.work")}</CardTitle>
            <div className={layout.spread}>
              <AgentWorkLink
                task={identity.task}
                line={identity.line}
                navigation={navigation}
              />
              <span className={layout.line}>
                <AgentStatus
                  label={blocked ?? record.workWord}
                  tone={statusTones[identity.status]}
                />{" "}
                <bdi>{record.workAge}</bdi>
              </span>
            </div>
            {identity.outcome && <p dir="auto">{identity.outcome}</p>}
            {prompt && (
              <div className={layout.line}>
                <AgentPromptCopy
                  variant="ghost"
                  text={prompt}
                  label={t("web.agents.myAgents.copyFollowUpPrompt")}
                />
                {record.workPromptLink && workPromptHref && (
                  <Button
                    variant="ghost"
                    trailingIcon={ChevronRight}
                    render={<a href={workPromptHref} />}
                    onClick={(event) => {
                      followRouteLink(
                        event,
                        workPromptHref,
                        navigation.onNavigate,
                      );
                    }}
                  >
                    {record.workPromptLink.label}
                  </Button>
                )}
              </div>
            )}
          </Card>
        )}
      </div>
      <Card className={layout.facts}>
        {!record.disconnected && (
          <>
            <CardTitle>
              {t("web.agents.myAgents.spaces")}{" "}
              <small>{record.spaceCount}</small>
            </CardTitle>
            {record.spaces.length > 0 ? (
              record.spaces.map((space) => {
                const href = allowedRouteHref(
                  base,
                  navigation,
                  space.href,
                  "space",
                  { spaceId: space.id },
                );
                return (
                  <AgentMembership
                    key={space.id}
                    name={space.name}
                    mark={space.mark}
                    role={space.role}
                    action={
                      (href || space.onRemove) && (
                        <>
                          {space.onRemove && (
                            <Menu presentation={phone ? "sheet" : "popover"}>
                              <MenuTrigger
                                render={
                                  <IconButton
                                    icon={Ellipsis}
                                    size={phone ? "touch" : "md"}
                                    label={t("web.agents.myAgents.actionsFor", {
                                      name: `\u2068${space.name}\u2069`,
                                    })}
                                  />
                                }
                              />
                              <MenuContent align="end">
                                <MenuItem onSelect={space.onRemove}>
                                  {t("web.agents.myAgents.removeFromSpace")}
                                </MenuItem>
                              </MenuContent>
                            </Menu>
                          )}
                          {href && (
                            <IconButton
                              label={t("web.agents.myAgents.openSpace", {
                                name: `\u2068${space.name}\u2069`,
                              })}
                              icon={ChevronRight}
                              size={phone ? "touch" : "md"}
                              render={<a href={href} />}
                              onClick={(event) => {
                                followRouteLink(
                                  event,
                                  href,
                                  navigation.onNavigate,
                                );
                              }}
                            />
                          )}
                        </>
                      )
                    }
                  />
                );
              })
            ) : !record.privateSpacesCount ? (
              <p>{t("web.agents.myAgents.noSpacesConnected")}</p>
            ) : null}
            {record.privateSpacesCount ? (
              <p className={styles.note}>
                {t("web.agents.myAgents.privateSpaces", {
                  count: record.privateSpacesCount,
                })}
              </p>
            ) : null}
            {record.onAddSpace && (
              <Button
                variant="ghost"
                size="page-action"
                leadingIcon={Copy}
                onClick={record.onAddSpace}
              >
                {t("web.agents.myAgents.copySpacePrompt")}
              </Button>
            )}
            <CardTitle>
              {t("web.agents.myAgents.signIns")}{" "}
              <small>{record.signInCount}</small>
            </CardTitle>
            {record.signIns.length ? (
              record.signIns.map((tool) => (
                <AgentSignInRecord
                  key={tool.id}
                  name={tool.name}
                  harness={tool.harness ?? identity.harness}
                  summary={tool.summary}
                  detail={
                    <>
                      {signInDetail(t, tool.detail, tool.personalContext)}
                      {tool.reportedName && (
                        <span>
                          <br />
                          {reportedToolNameDetail(tool.reportedName, t)}
                        </span>
                      )}
                      {tool.pluginRequest && (
                        <span className={styles.signInPlugin}>
                          <PluginHint
                            request={tool.pluginRequest}
                            tool={tool.pluginTool}
                            phone={phone}
                          />
                        </span>
                      )}
                    </>
                  }
                  labelExtra={
                    tool.unverified ? (
                      <span className={styles.signInTag}>
                        <InfoTip
                          label={t("web.agents.myAgents.unverified")}
                          hideLabel={Boolean(tool.reportedName)}
                          triggerLabel={t(
                            "web.agents.myAgents.aboutUnverifiedFor",
                            { name: `\u2068${tool.name}\u2069` },
                          )}
                          description={
                            tool.strength === "self_described"
                              ? t(
                                  "web.agents.myAgents.unverifiedSelfDescribedDetail",
                                  { brand: t("brand") },
                                )
                              : t(
                                  "web.agents.myAgents.unverifiedDeclaredDetail",
                                  { brand: t("brand") },
                                )
                          }
                          presentation={phone ? "sheet" : "popover"}
                        />
                      </span>
                    ) : undefined
                  }
                  hintExtra={
                    tool.shared ? (
                      <span className={styles.signInTag}>
                        <InfoTip
                          label={tool.shared.label}
                          triggerLabel={t(
                            "web.agents.myAgents.aboutSharedSignInFor",
                            { name: `\u2068${tool.name}\u2069` },
                          )}
                          description={tool.shared.description}
                          action={
                            tool.shared.onDisconnect
                              ? {
                                  label: t(
                                    "web.agents.myAgents.disconnectThisTool",
                                  ),
                                  onClick: tool.shared.onDisconnect,
                                }
                              : undefined
                          }
                          presentation={phone ? "sheet" : "popover"}
                        />
                      </span>
                    ) : undefined
                  }
                  iconAction={Boolean(tool.onOpen && !tool.openLabel)}
                  action={
                    tool.onOpen ? (
                      tool.openLabel ? (
                        <Button
                          size={phone ? "touch" : "md"}
                          variant="secondary"
                          onClick={tool.onOpen}
                        >
                          {tool.openLabel}
                        </Button>
                      ) : (
                        <IconButton
                          label={t("web.agents.myAgents.openSignInLabel", {
                            name: `\u2068${tool.name}\u2069`,
                            detail: tool.detail,
                          })}
                          icon={ChevronRight}
                          size={phone ? "touch" : "md"}
                          onClick={tool.onOpen}
                        />
                      )
                    ) : undefined
                  }
                />
              ))
            ) : (
              <p>{t("web.agents.myAgents.noSignInsConnected")}</p>
            )}
            {record.signInHistory?.length ? (
              <details className={styles.fold}>
                <summary>
                  {t("web.agents.myAgents.disconnectedSignIns")}
                </summary>
                {record.signInHistory.map(
                  ({ id, name, detail, reportedName }) => (
                    <p key={id}>
                      {name} · {detail}
                      {reportedName && (
                        <>
                          {" · "}
                          {reportedToolNameDetail(reportedName, t)}
                        </>
                      )}
                    </p>
                  ),
                )}
              </details>
            ) : null}
            {record.unattended && (
              <details className={styles.fold}>
                <summary>{t("web.agents.myAgents.advanced")}</summary>
                <Button
                  variant="ghost"
                  size="page-action"
                  onClick={record.unattended}
                >
                  {t("web.agents.myAgents.addUnattendedRun")}
                </Button>
              </details>
            )}
          </>
        )}
        <CardTitle>
          {t.rich("web.agents.myAgents.aboutName", {
            name: identity.name,
            v: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </CardTitle>
        <FactList
          variant="detail"
          phone={phone}
          facts={[
            {
              label: t("web.agents.myAgents.joined"),
              value: identity.usage?.joined ?? "—",
            },
            {
              label: t("web.agents.myAgents.vendor"),
              value: (
                <span className={layout.line}>
                  <HarnessLogo
                    harness={identity.harness}
                    namedBy={identity.vendor}
                    presentation="icon"
                  />
                  {identity.vendor}
                </span>
              ),
              detail: record.disconnected
                ? identity.usage?.verified
                  ? undefined
                  : t("web.agents.myAgents.unverified")
                : strengthLabel(
                    t,
                    record.vendorStrength,
                    identity.usage?.verified,
                  ),
              figure: record.onVendor && !record.disconnected && (
                <IconButton
                  icon={ChevronRight}
                  label={t("web.agents.myAgents.aboutVendor", {
                    vendor: `\u2068${identity.vendor}\u2069`,
                  })}
                  size={phone ? "touch" : "md"}
                  onClick={record.onVendor}
                />
              ),
            },
            ...(record.sponsor
              ? [
                  {
                    label: t("web.agents.myAgents.sponsor"),
                    value: (
                      <span className={layout.line}>
                        <Avatar size="sm" aria-hidden="true">
                          <AvatarFallback>
                            {record.sponsor.initial}
                          </AvatarFallback>
                        </Avatar>
                        {record.sponsor.name}
                      </span>
                    ),
                  },
                ]
              : []),
            ...(relayedHref
              ? [
                  {
                    label: t("web.agents.myAgents.decisions"),
                    value: (
                      <Link
                        href={relayedHref}
                        onClick={(event) => {
                          followRouteLink(
                            event,
                            relayedHref,
                            navigation.onNavigate,
                          );
                        }}
                      >
                        {t.rich("web.agents.myAgents.recordedBy", {
                          name: identity.name,
                          v: (chunks) => <bdi>{chunks}</bdi>,
                        })}
                      </Link>
                    ),
                  },
                ]
              : []),
          ]}
        />
      </Card>
      {hasUsage && (
        <div className={layout.usage}>
          {showToday && (
            <Card className={layout.card}>
              <CardTitle>{t("web.agents.myAgents.today")}</CardTitle>
              {record.writes && <p>{record.writes}</p>}
              {identity.activity?.points.some(({ value }) => value > 0) && (
                <AgentWrites activity={identity.activity} expanded />
              )}
              <FactList
                variant="detail"
                facts={[
                  {
                    label: t("web.agents.myAgents.spendToday"),
                    value:
                      identity.spendToday ??
                      t("web.agents.myAgents.nothingReportedYet"),
                    detail: identity.spendNote
                      ? t("web.agents.myAgents.reportedAt", {
                          note: identity.spendNote,
                        })
                      : t("web.agents.myAgents.reported"),
                  },
                ]}
              />
              {agentViewLines}
              {record.onStop && (
                <Button
                  variant="ghost"
                  size="page-action"
                  onClick={record.onStop}
                  trailingIcon={ChevronRight}
                >
                  {t.rich("web.agents.myAgents.howToStop", {
                    name: identity.name,
                    v: (chunks) => <bdi>{chunks}</bdi>,
                  })}
                </Button>
              )}
            </Card>
          )}
          {!showToday && (filled(agentViewLines) || record.onStop) && (
            <div className={layout.usageStack}>
              {agentViewLines}
              {record.onStop && (
                <Button
                  className={layout.stop}
                  variant="ghost"
                  size="page-action"
                  onClick={record.onStop}
                  trailingIcon={ChevronRight}
                >
                  {t.rich("web.agents.myAgents.howToStop", {
                    name: identity.name,
                    v: (chunks) => <bdi>{chunks}</bdi>,
                  })}
                </Button>
              )}
            </div>
          )}
          {showTrackRecord && identity.trackRecord && (
            <Card className={layout.card}>
              <CardTitle>{t("web.agents.myAgents.trackRecord")}</CardTitle>
              <TrackRecord {...identity.trackRecord} />
            </Card>
          )}
        </div>
      )}
    </div>
  );
}

type AgentRecordFactsProps = {
  record: AgentRecord;
  actions: AgentActions;
  phone: boolean;
  offline: boolean;
  navigation: RouteNavigation;
  agentViewLines?: ReactNode;
};

export function AgentRecordContent(
  props:
    | ({ presentation: "facts" } & AgentRecordFactsProps)
    | ({ presentation?: "cards" } & Parameters<typeof AgentRecordCards>[0]),
) {
  return props.presentation === "facts" ? (
    <AgentRecordFacts {...props} />
  ) : (
    <AgentRecordCards {...props} />
  );
}

function AgentRecordFacts({
  record,
  actions,
  phone,
  offline,
  navigation,
  agentViewLines,
}: AgentRecordFactsProps) {
  const t = useTranslations();
  const format = useFormats();
  const base = useContext(FrameWebBase);
  const {
    name,
    status,
    task,
    spaces,
    activity,
    usage,
    signsIn,
    disconnectedTools,
  } = record;
  const readOnly = record.connection === "read-only";
  const size = phone ? "touch" : "lg";
  const followUp = status === "Quiet" ? actions.followUpPrompt : undefined;
  const relayedHref = allowedRouteHref(
    base,
    navigation,
    actions.relayedHref,
    "inbox",
    { selectNamespace: true },
  );

  const facts: Fact[] = [];
  if (usage) {
    facts.push(
      {
        label: t("web.agents.myAgents.verified"),
        value: usage.verified
          ? t("web.agents.myAgents.verifiedYes")
          : t("web.agents.myAgents.verifiedNoDeclared"),
      },
      { label: t("web.agents.myAgents.joined"), value: usage.joined },
    );
  }

  if (task || !readOnly) {
    facts.push({
      label: t("web.agents.myAgents.workingOn"),
      value: (
        <AgentWorkLink
          task={task}
          line={record.line}
          includeKey
          navigation={navigation}
        />
      ),
    });
  }
  if (readOnly)
    facts.push({
      label: t("web.agents.myAgents.lastReadLabel"),
      value: record.line || t("web.agents.myAgents.nothingReadYet"),
    });
  if (record.outcome)
    facts.push({
      label: t("web.agents.myAgents.reason"),
      value: record.outcome,
    });
  if (relayedHref) {
    facts.push({
      label: t("web.agents.myAgents.decisions"),
      value: (
        <Link
          href={relayedHref}
          onClick={(event) => {
            followRouteLink(event, relayedHref, navigation.onNavigate);
          }}
        >
          {t.rich("web.agents.myAgents.recordedBy", {
            name,
            v: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </Link>
      ),
    });
  }
  if (followUp) {
    facts.push({
      label: t("web.agents.myAgents.nextStep"),
      value: (
        <AgentPromptCopy
          text={followUp}
          label={t("web.agents.myAgents.copyPromptFor", {
            name: `\u2068${name}\u2069`,
          })}
          size={size}
          variant="ghost"
          disabled={offline}
        />
      ),
    });
  }
  if (!readOnly) {
    if (activity?.points.length) {
      const first = activity.points[0]?.label;
      const last = activity.points.at(-1)?.label;
      facts.push({
        label: t("web.agents.myAgents.sharedWritesToday"),
        value: activity.points.some(({ value }) => value > 0) ? (
          <span className={styles.writes}>
            <AgentWrites activity={activity} />
          </span>
        ) : (
          <span
            className={styles.writesEmpty}
            aria-label={t("web.agents.myAgents.noWritesBetween", {
              first: first ?? "",
              last: last ?? "",
            })}
          >
            <span>{first}</span>
            <span>{last}</span>
          </span>
        ),
      });
    }
  }
  facts.push({
    label: t("web.agents.myAgents.spendToday"),
    value: record.spendToday ?? t("web.agents.myAgents.nothingReportedYet"),
    detail: record.spendNote
      ? t("web.agents.myAgents.reportedAt", { note: record.spendNote })
      : t("web.agents.myAgents.reported"),
  });
  facts.push(
    ...(spaces.length
      ? spaces.map((space, index) => ({
          label:
            index === 0
              ? t("web.agents.myAgents.spaces")
              : t("web.agents.myAgents.spaceNumber", { number: index + 1 }),
          value: (
            <AgentMembership
              name={space.name}
              role={space.role}
              fact
              href={allowedRouteHref(base, navigation, space.href, "space", {
                spaceId: space.id,
              })}
              onNavigate={navigation.onNavigate}
              action={
                actions.spaceRemovals?.[space.id] && (
                  <Menu presentation={phone ? "sheet" : "popover"}>
                    <MenuTrigger
                      render={
                        <IconButton
                          icon={Ellipsis}
                          size={phone ? "touch" : "sm"}
                          label={t("web.agents.myAgents.actionsFor", {
                            name: `\u2068${space.name}\u2069`,
                          })}
                          disabled={offline}
                        />
                      }
                    />
                    <MenuContent align="end">
                      <MenuItem onSelect={actions.spaceRemovals[space.id]}>
                        {t("web.agents.myAgents.removeFromSpace")}
                      </MenuItem>
                    </MenuContent>
                  </Menu>
                )
              }
            />
          ),
        }))
      : [
          {
            label: t("web.agents.myAgents.spaces"),
            value: t("web.agents.myAgents.noSpaceYet"),
          },
        ]),
  );
  if (signsIn.length) {
    facts.push(
      ...signsIn.map((item, index) => ({
        label:
          index === 0
            ? t("web.agents.myAgents.tools")
            : index === 1
              ? t("web.agents.myAgents.signIn")
              : t("web.agents.myAgents.signInNumber", { number: index + 1 }),
        value: (
          <AgentSignInRecord
            fact
            name={item.tool}
            harness={record.harness}
            summary={
              <>
                <small>
                  {t("web.agents.myAgents.usedLabel", { used: item.used })}
                </small>
                {item.reportedName && (
                  <small>
                    {" · "}
                    {reportedToolNameDetail(item.reportedName, t)}
                  </small>
                )}
                {personalContextLabel(t, item.personalContext) && (
                  <small>
                    {" · "}
                    <span className={styles.signInLabel}>
                      {personalContextLabel(t, item.personalContext)}
                    </span>
                  </small>
                )}
                {Boolean(item.sharedWith?.length) && (
                  <small>
                    {t("web.agents.myAgents.sharedWithLabel", {
                      names: format.list(
                        (item.sharedWith ?? []).map(
                          (person) => `\u2068${person}\u2069`,
                        ),
                        "comma",
                      ),
                    })}
                  </small>
                )}
                {usage && !usage.verified && (
                  <small> · {t("web.agents.myAgents.unverified")}</small>
                )}
              </>
            }
            action={
              <SignInFactAction note={reconnectNote(t, item.personalContext)}>
                {item.sharedWith?.length ? (
                  <Popover presentation={phone ? "sheet" : "popover"}>
                    <PopoverTrigger
                      render={
                        <IconButton
                          icon={Info}
                          size={phone ? "touch" : "sm"}
                          label={t("web.agents.myAgents.detailsForToolUsed", {
                            tool: `\u2068${item.tool}\u2069`,
                            used: item.used,
                          })}
                        />
                      }
                    />
                    <PopoverContent align="end">
                      <PopoverTitle>
                        {t("web.agents.myAgents.sharedSignIn")}
                      </PopoverTitle>
                      <PopoverDescription>
                        {t.rich("web.agents.myAgents.sharedSignInBody", {
                          name,
                          others: format.list(item.sharedWith, "comma"),
                          used: item.used,
                          v: (chunks) => <bdi>{chunks}</bdi>,
                        })}
                      </PopoverDescription>
                      {actions.toolDisconnects?.[item.id] && (
                        <PopoverClose
                          render={
                            <Button
                              size={size}
                              variant="ghost"
                              disabled={offline}
                            />
                          }
                          onClick={actions.toolDisconnects[item.id]}
                        >
                          {t("web.agents.myAgents.disconnectThisTool")}
                        </PopoverClose>
                      )}
                    </PopoverContent>
                  </Popover>
                ) : actions.toolDisconnects?.[item.id] ? (
                  <Menu presentation={phone ? "sheet" : "popover"}>
                    <MenuTrigger
                      render={
                        <IconButton
                          icon={Ellipsis}
                          size={phone ? "touch" : "sm"}
                          label={t("web.agents.myAgents.actionsForToolUsed", {
                            tool: `\u2068${item.tool}\u2069`,
                            used: item.used,
                          })}
                          disabled={offline}
                        />
                      }
                    />
                    <MenuContent align="end">
                      <MenuItem onSelect={actions.toolDisconnects[item.id]}>
                        {t("web.agents.myAgents.disconnectThisTool")}
                      </MenuItem>
                    </MenuContent>
                  </Menu>
                ) : null}
              </SignInFactAction>
            }
          />
        ),
      })),
    );
  }
  if (record.connection === "expired") {
    facts.push({
      label: signsIn.length
        ? t("web.agents.myAgents.connection")
        : t("web.agents.myAgents.tools"),
      value: actions.reconnect ? (
        <Button size={size} disabled={offline} onClick={actions.reconnect}>
          {t.rich("web.agents.myAgents.reconnectIn", {
            vendor: record.vendor,
            v: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </Button>
      ) : (
        t("web.agents.myAgents.needsSignIn")
      ),
    });
  } else if (!signsIn.length) {
    facts.push({
      label: t("web.agents.myAgents.tools"),
      value: t("web.agents.myAgents.noToolsConnected"),
    });
  }
  if (disconnectedTools?.length) {
    facts.push({
      label: t("web.agents.myAgents.disconnectedTools"),
      value: (
        <details className={styles.fold}>
          <summary>
            {t("web.agents.myAgents.signInCount", {
              count: disconnectedTools.length,
            })}
          </summary>
          {disconnectedTools.map((item) => (
            <p key={item.id}>
              <HarnessLogo harness={item.tool} presentation="named" />
              {t("web.agents.myAgents.disconnectedToolDetail", {
                used: item.used,
                when: item.disconnected,
              })}
            </p>
          ))}
        </details>
      ),
    });
  }
  return (
    <>
      <FactList
        className={phone ? styles.phoneFacts : styles.facts}
        variant="detail"
        facts={facts}
      />
      {agentViewLines}
    </>
  );
}

export function AgentDetail({
  record,
  actions = {},
  navigation,
  phone,
  viewerNote,
  offline,
  focusReturn,
  onClose,
}: {
  record: AgentRecord;
  actions?: AgentActions;
  navigation: RouteNavigation;
  phone: boolean;
  viewerNote?: string;
  offline: boolean;
  focusReturn?: AgentPaneFocusReturn;
  onClose: () => void;
}) {
  const t = useTranslations();
  const [promptsOpen, setPromptsOpen] = useState(false);
  const { name, status, signsIn } = record;
  const blocked = useBlockedTaskLabel(record.blockingTask, navigation);
  const singleSignInLabel =
    signsIn.length === 1
      ? personalContextLabel(t, signsIn[0]?.personalContext)
      : undefined;
  const readOnly = record.connection === "read-only";
  const size = phone ? "touch" : "lg";
  const trackRecord = isReleased("track_record", navigation.released)
    ? record.trackRecord
    : undefined;
  const hasPrompts = Boolean(
    actions.renamePrompt || actions.followUpPrompt || actions.addSpace,
  );
  return (
    <AgentPane
      title={name}
      variant="record"
      phone={phone}
      focusReturn={focusReturn}
      identity={{
        face: <AgentFace agent={record} />,
        meta: (
          <>
            <span>{record.vendor}</span>
            <AgentStatus
              label={blocked ?? record.statusLabel ?? status}
              tone={statusTones[status]}
            />
            {trackRecord && (
              <TrackRecord variant="line" current={trackRecord.current} />
            )}
            {readOnly && <span>{t("web.agents.myAgents.readsOnly")}</span>}
            {record.sponsor && (
              <span>
                {t.rich("web.agents.myAgents.forSponsor", {
                  sponsor: record.sponsor,
                  v: (chunks) => <bdi>{chunks}</bdi>,
                })}
              </span>
            )}
          </>
        ),
      }}
      onClose={onClose}
      actions={
        (actions.stopPrompt || actions.disconnect) && (
          <div className={styles.actions}>
            {actions.stopPrompt && (
              <>
                <AgentPromptCopy
                  text={actions.stopPrompt}
                  label={t("web.agents.myAgents.copyStopPrompt")}
                  size={size}
                  variant="primary"
                  disabled={offline}
                />
                <small>
                  {t.rich("web.agents.myAgents.stoppingInOwnChat", {
                    name,
                    v: (chunks) => <bdi>{chunks}</bdi>,
                  })}
                </small>
              </>
            )}
            {actions.disconnect && (
              <>
                <Button
                  size={size}
                  variant="ghost"
                  disabled={offline}
                  onClick={actions.disconnect}
                >
                  {t.rich("web.agents.myAgents.disconnectAction", {
                    name,
                    v: (chunks) => <bdi>{chunks}</bdi>,
                  })}
                </Button>
                {singleSignInLabel && (
                  <small>{t("web.agents.myAgents.reconnectLine")}</small>
                )}
              </>
            )}
          </div>
        )
      }
    >
      {viewerNote && phone && <p className={styles.viewerNote}>{viewerNote}</p>}
      <AgentRecordContent
        presentation="facts"
        record={record}
        actions={actions}
        phone={phone}
        offline={offline}
        navigation={navigation}
      />
      {trackRecord && (
        <section
          className={styles.trackRecord}
          aria-label={t("web.agents.myAgents.trackRecord")}
        >
          <h3>{t("web.agents.myAgents.trackRecord")}</h3>
          <TrackRecord {...trackRecord} />
        </section>
      )}
      {hasPrompts && (
        <div className={styles.morePrompts}>
          <Button
            variant="ghost"
            size={size}
            trailingIcon={ChevronRight}
            aria-expanded={promptsOpen}
            onClick={() => {
              setPromptsOpen(!promptsOpen);
            }}
          >
            {t("web.agents.myAgents.copyPromptFor", {
              name: `\u2068${name}\u2069`,
            })}
          </Button>
          {promptsOpen && (
            <div className={styles.actions}>
              {actions.renamePrompt && (
                <AgentPromptCopy
                  text={actions.renamePrompt}
                  label={t("web.agents.myAgents.copyRenamePrompt")}
                  size={size}
                  disabled={offline}
                />
              )}
              {actions.followUpPrompt && (
                <AgentPromptCopy
                  text={actions.followUpPrompt}
                  label={t("web.agents.myAgents.copyFollowUpPrompt")}
                  size={size}
                  disabled={offline}
                />
              )}
              {actions.addSpace && (
                <Button
                  size={size}
                  variant="ghost"
                  disabled={offline}
                  onClick={actions.addSpace}
                >
                  {t("web.agents.myAgents.copySpacePrompt")}
                </Button>
              )}
            </div>
          )}
        </div>
      )}
    </AgentPane>
  );
}
