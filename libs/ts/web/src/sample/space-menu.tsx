"use client";
import { routePath } from "../routes";

import { useState } from "react";
import {
  JoinFlow,
  type JoinTarget,
} from "../views/agents/join-prompt/join-view";
import type { FrameSpace } from "../shell/app-frame";
import { world } from "@lorebay/ui/story-data";
import { sampleBases } from "./ways-in";
import { crewJoinPrompt } from "./crew-join-prompt";
import { everySurface } from "./frame";
import { MembersStory } from "./members-story";
import { joinTargets, joinTools } from "./people";
import {
  initialMemberState,
  type MemberSession,
  type MemberState,
  type SpaceAccess,
} from "./space-access";
import { partnerSpace } from "./story-account";
import { useSpaceStorySession, type StorySession } from "./story-session";
import { activeCrewAgents } from "./space-story-route";
import type { TaskReviewSession } from "./task-story";
import css from "./space-menu.module.css";

export const partnerJoinPrompt = `Join Partner launch in Rowanfield. Use ${sampleBases.mcp}/${world.org.slug} with join code partner-48q. Keep Rowanfield’s material out of other organizations.`;

function spaceMemberCounts(
  state: Pick<MemberState, "rows">,
  connectedAgentIds?: readonly string[],
) {
  const people = state.rows.filter(({ left }) => !left);
  return {
    peopleCount: people.length,
    agentCount: people.flatMap(({ agents }) =>
      agents.filter(
        ({ id, join }) => !join && (connectedAgentIds?.includes(id) ?? true),
      ),
    ).length,
  };
}

function joinTarget(spaceId: string, settings: StorySession["settings"]) {
  if (spaceId === partnerSpace.id)
    return { ...partnerSpace, prompt: partnerJoinPrompt };
  const target = joinTargets().find(({ id }) => id === spaceId);
  return target?.id === "crew"
    ? settings?.archived || settings?.deleted
      ? undefined
      : {
          ...target,
          name: settings?.name ?? target.name,
          prompt: crewJoinPrompt(settings),
        }
    : target;
}

export function useSpaceMenu({
  phone,

  access,
  session,
  visible,
  spaceId = "crew",
  spaceName,
  taskReview,
  goalSnapshot,
  navigate,
  counts: shownCounts,
  routeMembers = true,
  join,
  leave = true,
}: {
  phone: boolean;

  access: SpaceAccess;
  session: MemberSession;
  visible: boolean;
  spaceId?: string;
  spaceName?: string;
  taskReview?: TaskReviewSession;
  goalSnapshot?: Pick<
    MemberState,
    "goalRecords" | "goalTerms" | "nextGoalAchievement"
  >;
  navigate?: (href: string) => void;
  counts?: { peopleCount: number; agentCount: number };
  routeMembers?: boolean;
  join?: { target: JoinTarget; namespace: { name: string; href: string } };
  leave?: boolean;
}) {
  const [selected, setSelected] = useState<"members" | "leave">();
  const [joining, setJoining] = useState(false);
  const [joinView, setJoinView] = useState<"prompt" | "connect">("prompt");
  const [toolId, setToolId] = useState<string>();
  const [shown, setShown] = useState(false);
  const [connected, setConnected] = useState(true);
  const [server, setServer] = useState("");
  const story = useSpaceStorySession();
  const target = join?.target ?? joinTarget(spaceId, story.settings);
  const tools = joinTools(server, join?.namespace);
  const connectedAgentIds =
    spaceId === "crew"
      ? activeCrewAgents(story).map(({ id }) => id)
      : undefined;
  const counts =
    shownCounts ??
    spaceMemberCounts(
      session.state ?? initialMemberState("menu-members", access, spaceId),
      connectedAgentIds,
    );
  const active = visible && target;

  function open(next: "members" | "leave") {
    if (goalSnapshot)
      session.update(
        (prior = initialMemberState("menu-members", access, spaceId)) => ({
          ...prior,
          ...goalSnapshot,
        }),
      );
    setSelected(next);
  }

  return {
    frame: (
      spaces: readonly FrameSpace[],
      onNavigate: (href: string) => void,
    ) => {
      if (!active) return {};
      const membersHref = spaces
        .find(({ id }) => id === spaceId)
        ?.href.replace(/\/$/, "")
        .concat("/members");
      return {
        spaces: spaces.map((space) =>
          space.id === spaceId ? { ...space, ...counts } : space,
        ),
        onNavigate: (href: string) => {
          if (routeMembers && href === membersHref) open("members");
          else onNavigate(href);
        },
        onOpenSpaceJoinPrompt: () => {
          setJoinView("prompt");
          setJoining(true);
        },
        onLeaveSpace: leave
          ? () => {
              open("leave");
            }
          : undefined,
      };
    },
    route: selected ? (
      <MembersStory
        state={selected === "leave" ? "leave" : "menu-members"}
        access={access}
        spaceId={spaceId}
        spaceName={spaceName}
        session={session}
        taskReview={taskReview}
        connectedAgentIds={connectedAgentIds}
        onReturn={() => {
          setSelected(undefined);
        }}

        phone={phone}
      />
    ) : undefined,
    overlay:
      joining && active ? (
        <div className={css.join} data-phone={phone || undefined}>
          <JoinFlow
            targets={[active]}
            target={active}
            namespace={join?.namespace.name ?? "Rowanfield"}
            phone={phone}
            primary
            connected={connected}
            offline={false}
            released={everySurface}

            view={joinView}
            tools={tools}
            tool={tools.find(({ id }) => id === toolId)}
            connectedToolCode={connected ? "claude-code" : undefined}
            connectedTool={connected ? "Claude Code" : undefined}
            connection={shown ? "shown" : connected ? "connected" : "ready"}
            onTargetChange={() => undefined}
            onConnect={() => {
              setJoinView("connect");
            }}
            onToolChange={(id) => {
              setToolId(id);
              setShown(false);
              setConnected(false);
            }}
            onShowMessage={(id) => {
              setToolId(id);
              setShown(true);
            }}
            onConnectStart={() => {
              setConnected(true);
              setJoinView("prompt");
            }}
            onAdmin={() => {
              setJoining(false);
              navigate?.(
                `${join?.namespace.href ?? routePath("namespace", { namespace: "rowanfield" })}/settings`,
              );
            }}
            onCheck={() => {
              setConnected(true);
            }}
            onViewChange={setJoinView}
            server={server}
            onServerChange={setServer}
            onClose={() => {
              setJoining(false);
            }}
          />
        </div>
      ) : undefined,
  };
}
