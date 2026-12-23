"use client";

import { Card } from "@lorebay/ui/card";
import { useContext, useState } from "react";
import { routePath, matchRoute } from "../routes";
import {
  AppFrame,
  FrameWebBase,
  type AppFrameProps,
  type FrameSpace,
} from "../shell/app-frame";
import {
  JoinFlow,
  type JoinTarget,
  type ToolConnection,
} from "../views/agents/join-prompt/join-view";
import { agentServer, joinTools } from "./people";
import { everySurface } from "./frame";
import { mountedStoryFrame } from "./frame-search";
import { SpaceStoryLinks } from "./space-story-route";
import styles from "./first-space-story.module.css";

function FirstSpaceContent({
  target,
  namespace,
  phone,
  onNavigate,
}: {
  target: JoinTarget;
  namespace: AppFrameProps["namespace"];
  phone: boolean;
  onNavigate: (href: string) => void;
}) {
  const [toolId, setToolId] = useState<string>();
  const [connections, setConnections] = useState<
    Record<string, ToolConnection>
  >({});
  const [view, setView] = useState<"prompt" | "connect">("prompt");
  const [server, setServer] = useState(agentServer);
  const tools = joinTools(server, namespace);
  const tool = tools.find(({ id }) => id === toolId);
  const connection = (toolId && connections[toolId]) || "ready";
  const slug = matchRoute(namespace.href)?.params.namespace;

  function connect(state: ToolConnection) {
    if (toolId) setConnections((prior) => ({ ...prior, [toolId]: state }));
  }

  return (
    <div className={styles.firstSpace}>
      <h1>{target.name}</h1>
      <Card className={styles.joinCard}>
        <JoinFlow
          phone={phone}
          target={target}
          targets={[target]}
          namespace={namespace.name}
          released={everySurface}
          navigation={{ namespace: slug, released: everySurface, onNavigate }}
          connected={Object.values(connections).includes("connected")}
          offline={false}
          primary
          view={view}
          tools={tools}
          tool={tool}
          connection={connection}
          server={server}
          ownServer={[agentServer, ""].includes(server.trim())}
          onServerChange={setServer}
          onTargetChange={() => undefined}
          onConnect={() => {
            setView("connect");
          }}
          onToolChange={setToolId}
          onShowMessage={(id) => {
            setToolId(id);
            setConnections((prior) => ({ ...prior, [id]: "shown" }));
          }}
          onConnectStart={() => {
            connect("waiting");
          }}
          onAdmin={() => {
            connect("admin");
            if (slug)
              onNavigate(routePath("namespace_settings", { namespace: slug }));
          }}
          onCheck={() => {
            connect("connected");
            setView("prompt");
          }}
          onViewChange={setView}
          onClose={() => {
            setView("prompt");
          }}
        />
      </Card>
    </div>
  );
}

export function FirstSpaceStory({
  space,
  target,
  frame,
  area,
  phone = false,
}: {
  space: FrameSpace;
  target: JoinTarget;
  frame: Omit<AppFrameProps, "children">;
  area: "home" | "spaces";
  phone?: boolean;
}) {
  const webBase = useContext(FrameWebBase);
  return (
    <SpaceStoryLinks navigate={frame.onNavigate}>
      <AppFrame
        {...mountedStoryFrame(
          {
            ...frame,
            spaces: [space],
            breadcrumb: {
              ancestors: [{ label: space.name, href: space.href }],
              current: "Overview",
            },
          },
          webBase,
        )}
        area={area}
        spaceId={space.id}
        section="overview"
        scrollPhoneWorkspace
        scrollDesktopNavigation
      >
        {({ compact }) => (
          <FirstSpaceContent
            target={target}
            namespace={frame.namespace}
            phone={phone || compact}
            onNavigate={frame.onNavigate}
          />
        )}
      </AppFrame>
    </SpaceStoryLinks>
  );
}
