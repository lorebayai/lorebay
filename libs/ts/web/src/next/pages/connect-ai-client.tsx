"use client";

import { useTranslations } from "#translator";
import { Spinner } from "@lorebay/ui/spinner";
import { useContext, useEffect, useState, type ReactNode } from "react";

import {
  toolConnectAnswer,
  type JoinPromptTool,
  type ToolConnectAnswer,
} from "../../api/space-settings";
import { isReleased } from "../../capabilities";
import { routePath, type RouteId } from "../../routes";
import { FrameOfflineRetry } from "../../shell/offline-retry";
import { useAppRefresh } from "../../shell/navigation";
import {
  basedRouteHref,
  connectToolAddress,
  namespacedHref,
  routeIsVisible,
} from "../../shell/route-navigation";
import { useAppNavigate } from "../../shell/navigation";
import {
  AgentsAtWork,
  ConnectAiCard,
  ConnectAiFailed,
  ConnectAiSteps,
  ConnectedNextStep,
} from "../../views/agents/connect-ai/connect-ai";
import { ConnectMessage } from "../../views/agents/join-prompt/connect-message";
import {
  AddressStep,
  ClaudeConnect,
  type PluginTool,
} from "../../views/agents/join-prompt/join-view";
import type { Connect } from "./connect-ai-data";
import { joinTool, joinToolCatalog, joinToolLabel } from "./join-tools";
import { useReadOnReturn } from "./use-read-on-return";

type Read = {
  tool: JoinPromptTool;
  answer?: ToolConnectAnswer;
  failed?: true;
};

export type ConnectAiProps = {
  data: Connect;
  webBase: string;
  released: ReadonlySet<string>;
  restrictedTo?: readonly string[] | null;
  phone: boolean;
  /** The page a phone's person opens on their computer. */
  route: Extract<RouteId, "home" | "inbox" | "my_agents">;
  computerAddress?: string;
  emptyTitle?: ReactNode;
  line?: ReactNode;
  solo?: boolean;
  headingLevel?: 1 | 2;
  title?: ReactNode;
  description?: ReactNode;
  /** A banner above holds the page's primary action. */
  secondary?: boolean;
  onSteps?: (open: boolean) => void;
  refreshOnReturn?: boolean;
};

export function ConnectAi({
  data: { namespace, state, onlyNamespace },
  webBase,
  released,
  restrictedTo,
  phone,
  route,
  computerAddress,
  emptyTitle,
  line,
  solo,
  headingLevel,
  title,
  description,
  secondary,
  onSteps,
  refreshOnReturn = true,
}: ConnectAiProps) {
  const t = useTranslations();
  const offline = useContext(FrameOfflineRetry) !== null;
  const tools = joinToolCatalog.map(({ code }) => ({
    id: code,
    label: joinToolLabel(code, t),
  }));
  const refresh = useAppRefresh();
  const navigate = useAppNavigate();
  const [chosen, setChosen] = useState<Read>();
  const [admin, setAdmin] = useState(false);
  const [pluginDismissed, setPluginDismissed] = useState<
    Partial<Record<PluginTool, boolean>>
  >({});
  const connecting = state.kind === "card" || state.kind === "next";
  useReadOnReturn(connecting && refreshOnReturn, refresh);
  const open = chosen !== undefined;
  useEffect(() => {
    onSteps?.(open);
  }, [onSteps, open]);
  // The steps close themselves when the card goes; a later card must not reopen them.
  if (!connecting && chosen) setChosen(undefined);
  const space =
    state.kind === "card" || state.kind === "next" ? state.space : undefined;
  const [connectedAtChoice, setConnectedAtChoice] = useState<string>();
  const choose = (id: string) => {
    if (
      routeIsVisible({ released, restrictedTo }, "my_agents") &&
      (state.kind === "card" || state.kind === "next")
    ) {
      const agentsHref = basedRouteHref(webBase, "my_agents");
      if (agentsHref) {
        if (space) {
          navigate(
            connectToolAddress(agentsHref, namespace.slug, space.id, id),
          );
          return;
        }
        const url = new URL(agentsHref, window.location.origin);
        url.searchParams.set("namespace", namespace.slug);
        url.searchParams.set("connect", "1");
        url.searchParams.set("tool", id);
        navigate(url.href);
        return;
      }
    }
    setConnectedAtChoice(state.kind === "next" ? state.tool : undefined);
    void read(id as JoinPromptTool);
  };
  const next =
    state.kind === "next"
      ? {
          ...state,
          label: joinToolLabel(state.tool, t),
          phone,
          offline,
          secondary,
          tools,
          onChoose: choose,
          plugin:
            state.pluginRequest &&
            (state.tool === "claude-code" || state.tool === "codex") &&
            !pluginDismissed[state.tool]
              ? {
                  request: state.pluginRequest,
                  tool: state.tool,
                  onDismiss: () => {
                    const dismissedTool = state.tool;
                    if (
                      dismissedTool === "claude-code" ||
                      dismissedTool === "codex"
                    ) {
                      setPluginDismissed((current) => ({
                        ...current,
                        [dismissedTool]: true,
                      }));
                    }
                  },
                }
              : undefined,
        }
      : undefined;

  async function read(tool: JoinPromptTool) {
    if (offline) return;
    setChosen({ tool });
    setAdmin(false);
    const url = new URL(webBase.replace(/\/+$/u, "") + "/web/join-prompt");
    url.searchParams.set("namespace", namespace.id);
    if (space) url.searchParams.set("space", space.id);
    url.searchParams.set("tool", tool);
    url.searchParams.set("connect_step", "true");
    url.searchParams.set("keep", "true");
    try {
      const response = await fetch(url, { cache: "no-store" });
      if (response.status === 401) {
        window.location.reload();
        return;
      }
      if (!response.ok) {
        settle({ tool, failed: true });
        return;
      }
      const answer = toolConnectAnswer.parse(await response.json());
      const answered = space
        ? answer.space?.id === space.id
        : answer.namespace?.id === namespace.id;
      // The right to create a space can end after the card is drawn, which leaves no words to give.
      const empty =
        tool === "claude-code" || tool === "codex" || tool === "antigravity"
          ? !answer.connect_message
          : tool === "claude-app" && !answer.prompt;
      if (!answered || empty) {
        settle({ tool, failed: true });
        refresh();
        return;
      }
      settle({ tool, answer });
      if (answer.connected_tool === tool) refresh();
    } catch {
      settle({ tool, failed: true });
    }
  }

  // A slower read for a tool chosen earlier must not replace the one chosen since.
  function settle(next: Read) {
    setChosen((now) => (now?.tool === next.tool ? next : now));
  }

  function close() {
    setChosen(undefined);
    refresh();
  }

  function steps({ tool, answer, failed }: Read) {
    // A tool chosen again once connected shows its steps; the card behind has the rest.
    if (next?.tool === tool && connectedAtChoice !== tool)
      return <ConnectedNextStep {...next} />;
    if (failed)
      return (
        <ConnectAiFailed
          offline={offline}
          phone={phone}
          onRetry={() => void read(tool)}
        />
      );
    if (!answer)
      return <Spinner size="md" label={t("web.connectAi.loading")} />;
    const shown = joinTool(tool, answer, {
      namespaceSlug: namespace.slug,
      webBase,
      t,
    });
    if (shown.kind === "message")
      return (
        <ConnectMessage
          tool={shown.id}
          space={space?.name}
          message={shown.message}
          byHand={shown.byHand}
          phone={phone}
          offline={offline}
        />
      );
    const navigation = { namespace: namespace.slug, released };
    if (shown.kind === "chat")
      return (
        <ClaudeConnect
          tool={shown}
          prompt={answer.prompt ?? ""}
          server=""
          connection={admin ? "admin" : "ready"}
          phone={phone}
          offline={offline}
          navigation={navigation}
          onConnectStart={() => undefined}
          onAdmin={() => {
            setAdmin(true);
          }}
          onCheck={refresh}
        />
      );
    return (
      <AddressStep
        tool={shown}
        phone={phone}
        offline={offline}
        navigation={navigation}
        onConnectStart={() => undefined}
      />
    );
  }

  // `/` opens Home where released, else the Inbox, and a Host may still hide that page.
  const rootRoute = routeIsVisible({ released }, "home") ? "home" : "inbox";
  // A personal Home without personal spaces lists Inbox updates, with no place for the card.
  const rootShowsCard =
    routeIsVisible({ released, restrictedTo }, rootRoute) &&
    (rootRoute === "inbox" ||
      namespace.kind === "org" ||
      space !== undefined ||
      isReleased("personal_spaces", released));
  const address =
    computerAddress ??
    (onlyNamespace && rootShowsCard
      ? webBase.replace(/\/+$/u, "")
      : `${basedRouteHref(webBase, route) ?? webBase}?namespace=${namespace.slug}`);
  const goals =
    space && routeIsVisible({ released, restrictedTo }, "goals")
      ? basedRouteHref(webBase, "goals", {
          namespace: namespace.slug,
          space: space.slug,
        })
      : undefined;
  return (
    <>
      {connecting && (
        <ConnectAiCard
          organization={namespace.kind === "org" ? namespace.name : undefined}
          tools={tools}
          phone={phone}
          address={address.replace(/^https:\/\//u, "")}
          onChoose={choose}
          line={line}
          title={title}
          description={description}
          solo={solo}
          headingLevel={headingLevel ?? 2}
          offline={offline}
          prompt={state.kind === "card" ? state.prompt : undefined}
          space={space?.name}
          next={next}
          goalHref={goals && `${goals}?new=1`}
        />
      )}
      {state.kind === "works" && (
        <AgentsAtWork
          title={emptyTitle}
          agent={state.agent}
          space={state.space.name}
          href={
            isReleased("space_pages", released)
              ? basedRouteHref(webBase, "space", {
                  namespace: namespace.slug,
                  space: state.space.slug,
                })
              : undefined
          }
        />
      )}
      {state.kind === "agents" && (
        <AgentsAtWork
          title={emptyTitle}
          href={
            isReleased("my_agents", released)
              ? namespacedHref(
                  webBase,
                  basedRouteHref(webBase, "my_agents") ??
                    routePath("my_agents"),
                  namespace.slug,
                )
              : undefined
          }
        />
      )}
      {chosen && (
        <ConnectAiSteps
          label={joinToolLabel(chosen.tool, t)}
          phone={phone}
          open
          onClose={close}
        >
          {steps(chosen)}
        </ConnectAiSteps>
      )}
    </>
  );
}
