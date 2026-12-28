import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { useState } from "react";

import { JoinSpaceView } from "../views/spaces/spaces/join-space/join-space-view";
import { sharedFrame } from "./frame";
import { SampleAppFrame } from "./frame-search";
import { requiredFixture } from "./required-fixture";
import { directoryHref, initialSpaces } from "./spaces";

const handbook = {
  ...requiredFixture(
    initialSpaces("no-memberships", false)[0],
    "Company handbook",
  ),
  href: directoryHref("company-handbook"),
};

const outcomes: Readonly<Partial<Record<string, WriteOutcome>>> = {
  joining: { kind: "pending" },
  unknown: {
    kind: "unknown",
    message: "Lorebay couldn’t get the result of this change. Try again.",
  },
  refused: {
    kind: "refused",
    message:
      "Company handbook is archived. Ask an Owner to restore it in the space's Settings.",
  },
};

const variants = {
  "long-name": {
    name: "Operations, Procurement and Partnerships · Müller GmbH",
    about:
      "Keep procurement, field operations and partner rollout aligned across regions, with the notes each team needs before it starts.",
  },
  "no-about": { about: undefined },
  "no-agents": { agents: 0 },
};

export function JoinSpaceStory({
  state,
  phone = false,
}: {
  state: string;
  phone?: boolean;
}) {
  const [outcome, setOutcome] = useState(outcomes[state]);
  const space = {
    ...handbook,
    ...(Object.hasOwn(variants, state) &&
      variants[state as keyof typeof variants]),
  };
  if (state === "request-link") {
    return (
      <JoinSpaceView
        space={space}
        linked
        frame="standalone"
        outcome={outcome}
        phone={phone}
        onJoin={() => {
          setOutcome({ kind: "pending" });
        }}
      />
    );
  }
  return (
    <SampleAppFrame
      {...sharedFrame}
      spaceId={undefined}
      section={undefined}
      breadcrumb={undefined}
      hideDesktopHeader
      scrollPhoneWorkspace
      onNavigate={() => {}}
      onSignOut={() => {}}
      singleKeyShortcuts
      onSingleKeyShortcutsChange={() => {}}
      onSearchSelect={() => {}}
    >
      <JoinSpaceView
        space={space}
        linked={state === "linked"}
        outcome={outcome}
        phone={phone}
        onJoin={() => {
          setOutcome({ kind: "pending" });
        }}
      />
    </SampleAppFrame>
  );
}
