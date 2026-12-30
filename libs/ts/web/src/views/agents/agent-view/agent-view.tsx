"use client";

import { useTranslations } from "#translator";
import { isReleased } from "../../../capabilities";
import { FrameWebBase } from "../../../shell/app-frame";
import { ActionDialog } from "../../../shell/dialog-parts";
import {
  allowedRouteHref,
  basedRouteHref,
  followRouteLink,
  routeIsVisible,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import { InlineDecision } from "../../spaces/requests/waiting-on-you/inline-decision";
import { OfflineNotice } from "../../../shell/state-view";
import { AddressStateView } from "../../../shell/not-found/address-state-view";
import { matchesFoldedText } from "@lorebay/ui/format";
import { AgentFace, AgentRow } from "@lorebay/ui/at-work-now";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { Dock } from "@lorebay/ui/dock";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { PageHeader } from "@lorebay/ui/page-header";
import { FrameOfflineNotice } from "../../../shell/frame-offline-notice";
import { SearchField } from "@lorebay/ui/search-field";
import { Separator } from "@lorebay/ui/separator";
import { TrackRecord } from "@lorebay/ui/track-record";
import { SidePanel, SidePanelActions } from "@lorebay/ui/side-panel";
import { Skeleton } from "@lorebay/ui/skeleton";
import {
  createToaster,
  Toast,
  ToastClose,
  ToastProgress,
  ToastRegion,
  ToastTitle,
} from "@lorebay/ui/toast";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { ArrowLeft, ChevronDown, Ellipsis } from "lucide-react";
import { useContext, useEffect, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import {
  DisconnectDialog,
  type DisconnectSelection,
} from "../disconnect/disconnect-dialog";
import {
  AgentRecordContent,
  statusTones,
  type AgentViewRecord,
} from "../my-agents/agent-detail";
import type { AgentRecord } from "../my-agents/model";
import { inlineAgentRequest } from "../my-agents/agent-request";
import css from "./agent-view.module.css";

export type { AgentViewRecord } from "../my-agents/agent-detail";
export type AgentViewProps = {
  phone: boolean;
  layout?: "page" | "panel";
  released: ReadonlySet<string>;
  state: "ready" | "loading" | "unknown" | "no-access";
  record?: AgentViewRecord;
  roster?: {
    label: string;
    entries: readonly AgentRecord[];
    query: string;
    onQueryChange: (value: string) => void;
    onSelect: (id: string) => void;
    onClose: () => void;
  };
  navigation: RouteNavigation;
  backHref?: string;
  offline?: () => void;
  readOnlyNote?: string;
  disconnect?: DisconnectSelection;
  modal?: {
    title: string;
    description?: ReactNode;
    body: ReactNode;
    actions?: ReactNode;
    onClose: () => void;
  };
  receipt?: string;
  receiptId?: number;
  phoneFooter?: HTMLElement | null;
  agentViewLines?: ReactNode;
};

function MenuButton({
  actions,
  prompt,
  quiet,
  label,
}: {
  actions: readonly { label: string; onOpen: () => void }[];
  prompt?: boolean;
  quiet?: boolean;
  label: string;
}) {
  return (
    <Menu>
      <MenuTrigger
        render={
          prompt ? (
            <Button
              size="page-action"
              variant={quiet ? "ghost" : "primary"}
              trailingIcon={ChevronDown}
            >
              {label}
            </Button>
          ) : (
            <IconButton icon={Ellipsis} label={label} size="page-action" />
          )
        }
      />
      <MenuContent>
        {actions.map(({ label, onOpen }) => (
          <MenuItem key={label} onSelect={onOpen}>
            {label}
          </MenuItem>
        ))}
      </MenuContent>
    </Menu>
  );
}

export function AgentView({
  phone,
  layout = "page",
  released,
  record,
  roster,
  modal,
  disconnect,
  state,
  navigation: navigationInput,
  backHref: suppliedBackHref,
  offline,
  readOnlyNote,
  receipt,
  receiptId,
  phoneFooter,
  agentViewLines,
}: AgentViewProps) {
  const t = useTranslations();
  const panel = layout === "panel";
  const webBase = useContext(FrameWebBase);
  const [toaster] = useState(() => createToaster({ duration: 5000 }));
  useEffect(() => {
    if (!receipt) return;
    const id = toaster(receipt);
    return () => {
      toaster.dismiss(id);
    };
  }, [receipt, receiptId, toaster]);
  const navigation = { ...navigationInput, released };
  const { namespace, onNavigate } = navigation;
  const backHref = namespace
    ? allowedRouteHref(
        webBase,
        navigation,
        suppliedBackHref ?? basedRouteHref(webBase, "my_agents"),
        "my_agents",
        { selectNamespace: true },
      )
    : undefined;
  if (state === "unknown" || state === "no-access")
    return (
      <AddressStateView
        state={state}
        headingLevel={panel ? 2 : undefined}
        backLabel={t("web.agentPages.agent.backToMyAgents")}
        backHref={backHref}
        onNavigate={onNavigate}
        phone={phone}
      />
    );
  if (state === "loading")
    return (
      <div
        className={css.loading}
        data-panel={panel || undefined}
        role="status"
        aria-label={t("web.agentPages.agent.loading")}
      >
        {!panel && (
          <VisuallyHidden render={<h1 />}>
            {t("web.agentPages.agent.title")}
          </VisuallyHidden>
        )}
        {!panel && <Skeleton className={css.loadingTitle} />}
        <div className={css.loadingGroups} data-in-pane={panel || undefined}>
          {[1, 2].map((group) => (
            <div key={group} className={css.loadingGroup}>
              <Skeleton className={css.loadingSection} />
              {[1, 2, 3].map((row) => (
                <div key={row} className={css.loadingRow}>
                  <Separator className={css.loadingRule} aria-hidden="true" />
                  <Skeleton shape="circle" />
                  <Skeleton className={css.loadingLine} />
                </div>
              ))}
            </div>
          ))}
        </div>
      </div>
    );
  const identity = record?.identity;
  const trackRecord = isReleased("track_record", navigation.released)
    ? identity?.trackRecord
    : undefined;
  const request = identity?.request;
  const inline = request && inlineAgentRequest(request);
  const waiting = record?.waiting;
  const answer = inline && waiting?.decide && !waiting.outcome;
  const opensRequest =
    phone &&
    request &&
    !inline &&
    waiting &&
    !waiting.outcome &&
    isReleased("focused_view", navigation.released);
  const promptLabel = identity
    ? t("web.agentPages.agent.copyPromptFor", {
        name: `\u2068${identity.name}\u2069`,
      })
    : t("web.agentPages.agent.copyPrompt");
  const shortLabel = phone ? t("web.agentPages.agent.copyPrompt") : promptLabel;
  const prompt = record?.onReturn ? (
    <Button size="page-action" variant="primary" onClick={record.onReturn}>
      {t("web.agentPages.agent.reconnect")}
    </Button>
  ) : record?.prompts?.length ? (
    <MenuButton
      prompt
      quiet={!!(answer || opensRequest)}
      actions={record.prompts}
      label={shortLabel}
    />
  ) : undefined;
  const options = [
    ...(record?.options ?? []),
    ...(answer && phone ? (record?.prompts ?? []) : []),
  ];
  const optionButton = options.length ? (
    <MenuButton actions={options} label={t("web.agentPages.agent.actions")} />
  ) : undefined;
  const back = backHref && (
    <Button
      size="page-action"
      variant="ghost"
      leadingIcon={ArrowLeft}
      render={<a href={backHref} />}
      onClick={(event) => {
        followRouteLink(event, backHref, onNavigate);
      }}
    >
      {t("web.agentPages.agent.myAgents")}
    </Button>
  );
  const action =
    phone && answer ? (
      <Button
        variant="primary"
        size="page-action"
        onClick={() => {
          waiting.onOpenChange(true);
        }}
      >
        {inline.kind === "Question"
          ? t("web.agentPages.agent.answer")
          : t("web.agentPages.agent.review")}
      </Button>
    ) : (
      prompt
    );
  const title = identity && (
    <span className={css.identity}>
      <AgentFace agent={identity} size="roster" />
      <span className={css.name}>{identity.name}</span>
      {trackRecord && (
        <TrackRecord variant="line" current={trackRecord.current} />
      )}
    </span>
  );
  const cards = record && (
    <AgentRecordContent
      record={record}
      phone={phone}
      inPane={Boolean(roster) || panel}
      navigation={navigation}
      agentViewLines={agentViewLines}
    />
  );
  const dock = !panel && phone && action && (
    <Dock variant="workspace" label={t("web.agentPages.agent.actions")}>
      {action}
    </Dock>
  );
  const rosterContent = roster && (
    <div className={css.roster}>
      <PageHeader
        variant="list"
        title={t("web.agentPages.agent.myAgents")}
        metadata={roster.label}
      />
      <SearchField
        data-section-search=""
        label={t("web.agentPages.agent.findAgent")}
        value={roster.query}
        onValueChange={roster.onQueryChange}
      />
      <Card className={css.rosterCards}>
        <ul>
          {roster.entries
            .filter(({ name }) => matchesFoldedText(name, roster.query))
            .map((entry) => (
              <li key={entry.id}>
                <AgentRow
                  variant="roster"
                  agent={entry}
                  phone={phone}
                  status={{
                    label: entry.statusLabel ?? entry.status,
                    tone: statusTones[entry.status],
                  }}
                  selected={identity?.id === entry.id}
                  onOpen={
                    routeIsVisible(navigation, "agent")
                      ? () => {
                          roster.onSelect(entry.id);
                        }
                      : undefined
                  }
                />
              </li>
            ))}
        </ul>
      </Card>
    </div>
  );
  const pane = {
    open: !!record,
    label: identity?.name ?? t("web.agentPages.agent.myAgents"),
    onOpenChange: (open: boolean) => {
      if (!open) roster?.onClose();
    },
    footer: phone ? (
      action
    ) : (
      <>
        {record?.onDisconnect && (
          <Button variant="ghost" onClick={record.onDisconnect}>
            {t.rich("web.agentPages.agent.disconnectAction", {
              name: identity?.name ?? "",
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </Button>
        )}
        {action}
      </>
    ),
  };
  const panelOther =
    panel && !phone && (record?.onDisconnect || optionButton) ? (
      <>
        {record?.onDisconnect && (
          <Button
            variant="secondary"
            size="page-action"
            onClick={record.onDisconnect}
          >
            {t.rich("web.agentPages.agent.disconnectAction", {
              name: identity?.name ?? "",
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </Button>
        )}
        {!record?.onDisconnect && optionButton}
      </>
    ) : undefined;
  return (
    <div
      className={css.page}
      data-phone={phone || undefined}
      data-panel={panel || undefined}
    >
      {roster && phone ? (
        <>
          {rosterContent}
          {record && (
            <SidePanel
              {...pane}
              variant="record"
              closeLabel={t("web.agentPages.agent.closeAgent")}
              recordHeader={{ title, actions: optionButton }}
            >
              {cards}
            </SidePanel>
          )}
        </>
      ) : roster ? (
        <SidePanel
          {...pane}
          variant="record"
          list={rosterContent}
          recordHeader={{ title, actions: optionButton }}
        >
          {cards}
        </SidePanel>
      ) : panel ? (
        <>
          {record &&
            (identity ||
              record.disconnectedNote ||
              (phone && optionButton)) && (
              <div className={css.panelMeta}>
                {identity && <AgentFace agent={identity} size="roster" />}
                <div className={css.panelMetaText}>
                  {identity?.vendor && (
                    <span className={css.note}>{identity.vendor}</span>
                  )}
                  {trackRecord && (
                    <TrackRecord variant="line" current={trackRecord.current} />
                  )}
                  {record.disconnectedNote && (
                    <p className={css.note}>{record.disconnectedNote}</p>
                  )}
                </div>
                {(phone || !record.onDisconnect) && optionButton}
              </div>
            )}
          {offline && (
            <OfflineNotice onRetry={offline}>
              {t("web.agentPages.agent.offlineNotice")}
            </OfflineNotice>
          )}
          {readOnlyNote && (
            <p className={css.note} role="status">
              {readOnlyNote}
            </p>
          )}
          {cards}
          {(action || panelOther) && (
            <SidePanelActions main={action} other={panelOther} />
          )}
        </>
      ) : (
        <>
          {phone && back && <div className={css.back}>{back}</div>}
          {record && (
            <PageHeader
              className={css.pageHeader}
              variant={phone ? undefined : "list"}
              title={title}
              description={record.disconnectedNote}
              actions={
                <>
                  {!phone && action}
                  {optionButton}
                </>
              }
            />
          )}
          {offline ? (
            <OfflineNotice onRetry={offline}>
              {t("web.agentPages.agent.offlineNotice")}
            </OfflineNotice>
          ) : (
            <FrameOfflineNotice />
          )}
          {readOnlyNote && (
            <p className={css.note} role="status">
              {readOnlyNote}
            </p>
          )}
          {cards}
          {dock &&
            (phoneFooter ? (
              createPortal(dock, phoneFooter)
            ) : (
              <div className={css.pinnedDock}>{dock}</div>
            ))}
        </>
      )}
      <DisconnectDialog
        selection={disconnect}
        phone={phone}
        offline={!!offline}
        navigation={navigation}
      />
      {modal && (
        <ActionDialog
          title={modal.title}
          backLabel={t("web.agentPages.agent.backToAgent")}
          description={modal.description}
          phone={phone}
          actions={modal.actions}
          onClose={modal.onClose}
        >
          <div className={css.modalBody}>{modal.body}</div>
        </ActionDialog>
      )}
      {waiting?.open && inline && waiting.decide && (
        <ActionDialog
          title={t("web.agentPages.agent.waitingOnYou")}
          backLabel={t("web.agentPages.agent.backToAgent")}
          phone={phone}
          onClose={() => {
            waiting.onOpenChange(false);
          }}
        >
          <p dir="auto">{inline.question}</p>
          <InlineDecision
            request={inline}
            phone={phone}
            shortcuts={false}
            dialog
            onDecision={waiting.decide}
            navigation={navigation}
            held={waiting.outcome}
            onUndo={inline.kind === "Question" ? waiting.onUndo : undefined}
          />
        </ActionDialog>
      )}
      <ToastRegion
        toaster={toaster}
        variant={phone ? "phone" : undefined}
        className={css.toastRegion}
        aria-label={t("web.agentPages.agent.updates")}
      >
        {() => (
          <Toast>
            <ToastTitle />
            <ToastClose aria-label={t("web.agentPages.agent.dismiss")} />
            <ToastProgress />
          </Toast>
        )}
      </ToastRegion>
    </div>
  );
}
