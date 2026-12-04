"use client";

import {
  AgentFace,
  AgentStatus,
  type AgentStatusTone,
} from "@lorebay/ui/at-work-now";
import { BarSeries } from "@lorebay/ui/bar-series";
import { Button } from "@lorebay/ui/button";
import { AgentPromptCopy } from "../join-prompt/join-view";
import { FactList, type Fact } from "@lorebay/ui/fact-list";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { IconButton } from "@lorebay/ui/icon-button";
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
import { isReleased } from "../../../release";
import { FrameWebBase } from "../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import layout from "../agent-view/agent-view.module.css";
import { AgentPane, type AgentPaneFocusReturn } from "./agent-pane";
import { AgentFocusedRequest, inlineAgentRequest } from "./agent-request";
import type { AgentActions, AgentRecord, AgentStatus as Status } from "./model";
import styles from "./agent-detail.module.css";

export const statusTones: Partial<Record<Status, AgentStatusTone>> = {
  "Waiting on you": "waiting",
  Working: "working",
  Failed: "failed",
};

export function AgentWorkLink({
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

export function AgentWrites({
  activity,
  expanded = false,
}: {
  activity: NonNullable<AgentRecord["activity"]>;
  expanded?: boolean;
}) {
  return (
    <BarSeries
      name="Writes today by hour"
      points={activity.points}
      max={activity.max}
      height={expanded ? 56 : 20}
      unit={(value) => `${String(value)} writes`}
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
  disconnected?: boolean;
  disconnectedNote?: string;
  sponsor?: { name: string; initial: string };
  onVendor?: () => void;
  onDisconnect?: () => void;
  spaces: readonly {
    id: string;
    name: string;
    role: string;
    mark?: ReactNode;
    href?: string;
  }[];
  spaceCount: string;
  signIns: readonly {
    id: string;
    name: string;
    summary: string;
    detail: string;
    onOpen: () => void;
  }[];
  signInCount: string;
  signInHistory?: readonly { id: string; name: string; detail: string }[];
  prompts?: readonly Command[];
  options?: readonly Command[];
  retryPrompt?: string;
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
      <HarnessLogo harness={harness} presentation="nested" />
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

function AgentSignInRecord({
  name,
  harness,
  summary,
  detail,
  action,
  fact,
}: {
  name: string;
  harness?: string;
  summary: ReactNode;
  detail?: string;
  action?: ReactNode;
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
    <SettingsRow label={tool} value={summary} hint={detail} action={action} />
  );
}

function AgentRecordCards({
  record,
  phone,
  inPane,
  navigation,
}: {
  record: AgentViewRecord;
  phone: boolean;
  inPane?: boolean;
  navigation: RouteNavigation;
}) {
  const base = useContext(FrameWebBase);
  const { identity, waiting } = record;
  const request = identity.request;
  const inline = request && inlineAgentRequest(request);
  const prompt = record.retryPrompt ?? record.followUpPrompt;
  const workPromptHref =
    identity.task &&
    allowedRouteHref(base, navigation, record.workPromptLink?.href, "task", {
      spaceId: identity.task.spaceId,
      params: { key: identity.task.key },
    });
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
              asks, {request.age} ago
            </p>
            <CardTitle level={3} variant="record">
              {request.question}
            </CardTitle>
            <p>
              {request.meanwhile &&
                `Meanwhile, ${identity.name} is ${request.meanwhile.charAt(0).toLowerCase() + request.meanwhile.slice(1)}`}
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
                    `${waiting.outcome.verb} ${waiting.outcome.answer}`}
                </p>
              ) : (
                <AgentFocusedRequest
                  request={request}
                  navigation={navigation}
                />
              ))}
          </Card>
        )}
        <Card className={layout.work}>
          <CardTitle>Work</CardTitle>
          <div className={layout.spread}>
            <AgentWorkLink
              task={identity.task}
              line={identity.line}
              navigation={navigation}
            />
            <span className={layout.line}>
              <AgentStatus
                label={record.workWord}
                tone={statusTones[identity.status]}
              />{" "}
              {record.workAge}
            </span>
          </div>
          {identity.outcome && <p>{identity.outcome}</p>}
          {prompt && (
            <div className={layout.line}>
              <AgentPromptCopy
                variant="ghost"
                text={prompt}
                label={
                  record.retryPrompt
                    ? "Copy a prompt to retry"
                    : "Copy a follow-up prompt"
                }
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
      </div>
      <Card className={layout.facts}>
        <CardTitle>About {identity.name}</CardTitle>
        <FactList
          variant="detail"
          phone={phone}
          facts={[
            {
              label: "Vendor",
              value: (
                <span className={layout.line}>
                  <HarnessLogo harness={identity.harness} presentation="icon" />
                  {identity.vendor}
                </span>
              ),
              detail: identity.usage?.verified
                ? "Verified"
                : "Declared by the tool, not verified",
              figure: record.onVendor && (
                <IconButton
                  icon={ChevronRight}
                  label={`About ${identity.vendor}`}
                  onClick={record.onVendor}
                />
              ),
            },
            { label: "Joined", value: identity.usage?.joined ?? "—" },
            ...(record.sponsor
              ? [
                  {
                    label: "Sponsor",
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
          ]}
        />
        <CardTitle>
          Spaces <small>{record.spaceCount}</small>
        </CardTitle>
        {record.spaces.length ? (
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
                  href && (
                    <IconButton
                      label={`Open ${space.name}`}
                      icon={ChevronRight}
                      render={<a href={href} />}
                      onClick={(event) => {
                        followRouteLink(event, href, navigation.onNavigate);
                      }}
                    />
                  )
                }
              />
            );
          })
        ) : (
          <p>No spaces connected</p>
        )}
        {record.onAddSpace && (
          <Button
            variant="ghost"
            size="page-action"
            leadingIcon={Copy}
            onClick={record.onAddSpace}
          >
            Copy a space’s prompt
          </Button>
        )}
        <CardTitle>
          Sign-ins <small>{record.signInCount}</small>
        </CardTitle>
        {record.signIns.length ? (
          record.signIns.map((tool) => (
            <AgentSignInRecord
              key={tool.id}
              name={tool.name}
              harness={identity.harness}
              summary={tool.summary}
              detail={tool.detail}
              action={
                <IconButton
                  label={`Open ${tool.name} sign-in, ${tool.detail}`}
                  icon={ChevronRight}
                  onClick={tool.onOpen}
                />
              }
            />
          ))
        ) : (
          <p>No sign-ins connected</p>
        )}
        {record.signInHistory?.length ? (
          <details>
            <summary>Disconnected sign-ins</summary>
            {record.signInHistory.map(({ id, name, detail }) => (
              <p key={id}>
                {name} · {detail}
              </p>
            ))}
          </details>
        ) : null}
        {record.unattended && (
          <details>
            <summary>Advanced</summary>
            <Button
              variant="ghost"
              size="page-action"
              onClick={record.unattended}
            >
              Add an unattended run
            </Button>
          </details>
        )}
      </Card>
      <div className={layout.usage}>
        <Card className={layout.card}>
          <CardTitle>Today</CardTitle>
          {record.writes && <p>{record.writes}</p>}
          {identity.activity?.points.some(({ value }) => value > 0) && (
            <AgentWrites activity={identity.activity} expanded />
          )}
          <FactList
            variant="detail"
            facts={[
              {
                label: "Spend today",
                value: identity.spendToday ?? "Nothing reported yet",
                detail: identity.spendNote
                  ? `Reported ${identity.spendNote}`
                  : "Reported",
              },
            ]}
          />
          {record.onStop && (
            <Button
              variant="ghost"
              size="page-action"
              onClick={record.onStop}
              trailingIcon={ChevronRight}
            >
              How to stop {identity.name}
            </Button>
          )}
        </Card>
        {identity.trackRecord &&
          isReleased("track_record", navigation.released) && (
            <Card className={layout.card}>
              <CardTitle>Track record</CardTitle>
              <TrackRecord {...identity.trackRecord} />
            </Card>
          )}
      </div>
    </div>
  );
}

type AgentRecordFactsProps = {
  record: AgentRecord;
  actions: AgentActions;
  phone: boolean;
  offline: boolean;
  navigation: RouteNavigation;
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
}: AgentRecordFactsProps) {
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
  const followUp =
    status === "Failed"
      ? actions.retryPrompt
      : status === "Quiet"
        ? actions.followUpPrompt
        : undefined;

  const facts: Fact[] = [];
  if (usage) {
    facts.push(
      {
        label: "Verified",
        value: usage.verified ? "Yes" : "No · Declared by the tool",
      },
      { label: "Joined", value: usage.joined },
    );
  }

  if (task || !readOnly) {
    facts.push({
      label: "Working on",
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
      label: "Last read",
      value: record.line || "Nothing read yet",
    });
  if (record.outcome) facts.push({ label: "Reason", value: record.outcome });
  if (followUp) {
    facts.push({
      label: "Next step",
      value: (
        <AgentPromptCopy
          text={followUp}
          label={
            status === "Failed"
              ? "Copy a prompt to retry"
              : `Copy a prompt for ${name}`
          }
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
        label: "Writes today",
        value: activity.points.some(({ value }) => value > 0) ? (
          <span className={styles.writes}>
            <AgentWrites activity={activity} />
          </span>
        ) : (
          <span
            className={styles.writesEmpty}
            aria-label={`No writes between ${first ?? ""} and ${last ?? ""}`}
          >
            <span>{first}</span>
            <span>{last}</span>
          </span>
        ),
      });
    }
    facts.push({
      label: "Spend today",
      value: (
        <span>
          {record.spendToday ?? "Nothing reported yet"}
          {record.spendNote && <small> · {record.spendNote}</small>}
        </span>
      ),
    });
  }
  facts.push(
    ...(spaces.length
      ? spaces.map((space, index) => ({
          label: index === 0 ? "Spaces" : `Space ${String(index + 1)}`,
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
                          size={phone ? "md" : "sm"}
                          label={`Actions for ${space.name}`}
                          disabled={offline}
                        />
                      }
                    />
                    <MenuContent align="end">
                      <MenuItem onSelect={actions.spaceRemovals[space.id]}>
                        Remove from this space…
                      </MenuItem>
                    </MenuContent>
                  </Menu>
                )
              }
            />
          ),
        }))
      : [{ label: "Spaces", value: "No space yet" }]),
  );
  if (signsIn.length) {
    facts.push(
      ...signsIn.map((item, index) => ({
        label:
          index === 0
            ? "Tools"
            : index === 1
              ? "Sign-in"
              : `Sign-in ${String(index + 1)}`,
        value: (
          <AgentSignInRecord
            fact
            name={item.tool}
            harness={record.harness}
            summary={
              <>
                <small> · used {item.used}</small>
                {Boolean(item.sharedWith?.length) && (
                  <small> · shared with {item.sharedWith?.join(", ")}</small>
                )}
                {usage && !usage.verified && <small> · unverified</small>}
              </>
            }
            action={
              item.sharedWith?.length ? (
                <Popover presentation={phone ? "sheet" : "popover"}>
                  <PopoverTrigger
                    render={
                      <IconButton
                        icon={Info}
                        size={phone ? "md" : "sm"}
                        label={`Details for ${item.tool}, used ${item.used}`}
                      />
                    }
                  />
                  <PopoverContent align="end">
                    <PopoverTitle>Shared sign-in</PopoverTitle>
                    <PopoverDescription>
                      {name} and {item.sharedWith.join(", ")} share this
                      connected tool. Telling them apart is a label, not a
                      boundary. Last used {item.used}.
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
                        Disconnect this tool…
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
                        size={phone ? "md" : "sm"}
                        label={`Actions for ${item.tool}, used ${item.used}`}
                        disabled={offline}
                      />
                    }
                  />
                  <MenuContent align="end">
                    <MenuItem onSelect={actions.toolDisconnects[item.id]}>
                      Disconnect this tool…
                    </MenuItem>
                  </MenuContent>
                </Menu>
              ) : null
            }
          />
        ),
      })),
    );
  }
  if (record.connection === "expired") {
    facts.push({
      label: signsIn.length ? "Connection" : "Tools",
      value: actions.reconnect ? (
        <Button size={size} disabled={offline} onClick={actions.reconnect}>
          Reconnect in {record.vendor}
        </Button>
      ) : (
        "Needs sign-in"
      ),
    });
  } else if (!signsIn.length) {
    facts.push({ label: "Tools", value: "No tools connected" });
  }
  if (disconnectedTools?.length) {
    facts.push({
      label: "Disconnected tools",
      value: (
        <details className={styles.fold}>
          <summary>
            {disconnectedTools.length}{" "}
            {disconnectedTools.length === 1 ? "sign-in" : "sign-ins"}
          </summary>
          {disconnectedTools.map((item) => (
            <p key={item.id}>
              <HarnessLogo harness={item.tool} presentation="named" /> · used{" "}
              {item.used} · {item.disconnected}
            </p>
          ))}
        </details>
      ),
    });
  }
  facts.push({
    label: "Spend today",
    value: record.spendToday ?? "Nothing reported yet",
    detail: record.spendNote ? `Reported ${record.spendNote}` : "Reported",
  });
  return (
    <FactList
      className={phone ? styles.phoneFacts : styles.facts}
      variant="detail"
      facts={facts}
    />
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
  const [promptsOpen, setPromptsOpen] = useState(false);
  const { name, status } = record;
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
              label={record.statusLabel ?? status}
              tone={statusTones[status]}
            />
            {trackRecord && (
              <TrackRecord variant="line" current={trackRecord.current} />
            )}
            {readOnly && <span>Reads only</span>}
            {record.sponsor && <span>for {record.sponsor}</span>}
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
                  label="Copy a stop prompt"
                  size={size}
                  variant="primary"
                  disabled={offline}
                />
                <small>Stopping happens in {name}’s own chat.</small>
              </>
            )}
            {actions.disconnect && (
              <Button
                size={size}
                variant="ghost"
                disabled={offline}
                onClick={actions.disconnect}
              >
                Disconnect {name}…
              </Button>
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
        <section className={styles.trackRecord} aria-label="Track record">
          <h3>Track record</h3>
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
            Copy a prompt for {name}
          </Button>
          {promptsOpen && (
            <div className={styles.actions}>
              {actions.renamePrompt && (
                <AgentPromptCopy
                  text={actions.renamePrompt}
                  label="Copy a rename prompt"
                  size={size}
                  disabled={offline}
                />
              )}
              {actions.followUpPrompt && (
                <AgentPromptCopy
                  text={actions.followUpPrompt}
                  label="Copy a follow-up prompt"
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
                  Copy a space’s prompt
                </Button>
              )}
            </div>
          )}
        </div>
      )}
    </AgentPane>
  );
}
