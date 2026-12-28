"use client";

import { useTranslations } from "#translator";
import { type FilterSelections } from "@lorebay/ui/filter-bar";
import {
  agent,
  person,
  storyLiveNowInput,
  world,
} from "@lorebay/ui/story-data";
import { formats } from "@lorebay/ui/format";
import {
  Activity,
  BookOpen,
  Folder,
  Hand,
  Hourglass,
  Newspaper,
  Pin,
  Radio,
  Tag,
  Undo2,
} from "lucide-react";
import { useState } from "react";
import { agentName } from "../agent-name";
import { routePath } from "../routes";
import type { Request } from "../views/spaces/requests/request";
import { countPeopleRequestVerbs } from "../views/spaces/requests/waiting-on-people/waiting-on-people-view";
import {
  SpaceOverviewView,
  type OverviewWidget,
} from "../views/spaces/spaces/space-overview/space-overview-view";
import { arrangeFrame, sampleNavigation, spaceReaderFrame } from "./frame";
import { SampleAppFrame } from "./frame-search";
import { stressNames } from "./people";
import { requiredFixture } from "./required-fixture";
import { names, overviewDay, widget } from "./space-overview-data";

export type SpaceDataStoryProps = {
  state?: "ready" | "loading" | "failed" | "viewer" | "archived";
  people?: "usual" | "long-names" | "same-name";
  panel?: boolean;
  phone?: boolean;
};

type Person = { id: string; name: string };

const namespace = world.org.slug;
const space = { id: "crew", name: "Crew launch" };
const someone = (id: string) => requiredFixture(person(id), id);
const elena = someone("elena");
const dana = someone("dana");
const priya = someone("priya");
const miles = someone("miles");
const tool = (id: string) => requiredFixture(agent(id), id);
const harbor = tool("harbor");
const quill = tool("quill");
const lark = tool("lark");

const longNames = [
  ...stressNames,
  ...names,
  world.worstCase.long.name,
  world.worstCase.longNonLatinName,
  world.worstCase.org.name,
  world.worstCase.agent.name,
];
const longName = (index: number) => longNames[index % longNames.length] ?? "";

const questions = world.waitingOnOthers;
const asked = (index: number) =>
  requiredFixture(questions[index % questions.length], "a waiting question");

function waitingRecords(people: SpaceDataStoryProps["people"]) {
  const usual: readonly Person[] = [elena, dana, priya, miles, dana];
  const sameName: readonly Person[] = [
    elena,
    { id: "elena-2", name: elena.name },
    dana,
    { id: "dana-2", name: dana.name },
    { id: "dana-2", name: dana.name },
  ];
  return Array.from(
    { length: people === "long-names" ? 20 : 5 },
    (_, index) => {
      const source = asked(index);
      const recipient: Person =
        people === "long-names"
          ? index
            ? { id: `person-${String(index)}`, name: longName(index) }
            : elena
          : ((people === "same-name" ? sameName : usual)[index] ?? elena);
      const asker = [harbor, quill, lark][index % 3] ?? harbor;
      const by = {
        id: asker.id,
        name: people === "long-names" ? longName((index % 3) + 1) : asker.name,
      };
      const key = `T-${String(20 + index)}`;
      const minutes = 2900 - index * 130;
      const request: Request = {
        id: `R-${String(60 + index)}`,
        kind: source.kind,
        asker: by.name,
        askerId: by.id,
        askerHarness: asker.harness,
        question: source.q,
        minutes,
        age: formats("en").age(minutes),
        blocking: index === 0,
        target: {
          spaceId: space.id,
          section: "tasks",
          objectKey: key,
          title: source.q,
          href: routePath("task", { namespace, space: space.id, key }),
        },
      };
      return { request, recipient, agent: by };
    },
  );
}

export function SpaceDataStory({
  state = "ready",
  people = "usual",
  panel = false,
  phone = false,
}: SpaceDataStoryProps) {
  const [recovered, setRecovered] = useState(false);
  const t = useTranslations();
  const [open, setOpen] = useState<"waiting" | "deadlines" | undefined>(
    panel ? "waiting" : undefined,
  );
  const [group, setGroup] = useState("Person");
  const [filters, setFilters] = useState<FilterSelections>({});
  const [, setAddress] = useState("");
  const writes = state !== "viewer" && state !== "archived";
  const lead = writes;
  const pending = !recovered && (state === "loading" || state === "failed");
  const records = pending ? [] : waitingRecords(people);
  const mine = records.filter(({ recipient }) => recipient.id === elena.id);
  const frame = {
    ...arrangeFrame,
    ...spaceReaderFrame(arrangeFrame, {
      space: space.id,
      lead,
      waiting: mine.length,
    }),
  };
  const spaceHref = routePath("space", { namespace, space: space.id });
  const loads =
    pending && state === "loading"
      ? { loading: true }
      : pending
        ? {
            retry: () => {
              setRecovered(true);
            },
          }
        : {};
  const shows = (
    title: string,
    icon: OverviewWidget["icon"],
    content: OverviewWidget["content"],
    onOpen?: () => void,
  ): OverviewWidget => ({
    title,
    icon,
    content,
    empty: false,
    open: onOpen,
    ...loads,
  });
  const actorOf = (tool: { name: string }) => ({
    name: tool.name,
    tone: "tint-1" as const,
  });
  const creditOf = ({ id }: { id: string }) => {
    const long = people === "long-names";
    const actor = long ? world.worstCase.agent : tool(id);
    const sponsor = long ? world.worstCase.long : priya;
    return {
      kind: "agent" as const,
      agent: {
        ...actorOf(actor),
        name: agentName(t, actor.name, sponsor, elena.id),
        letter: Array.from(actor.name)[0],
        harness: actor.harness,
      },
    };
  };
  const deadlineRecords = records.slice(0, 3);
  const deadlineTitle = "Deadlines";
  const seeFeed = {
    onClick: () => {
      setAddress(spaceHref);
    },
  };
  const agents = [harbor, quill, lark].map((tool, index) => ({
    id: tool.id,
    name: people === "long-names" ? longName(index + 1) : tool.name,
    harness: tool.harness,
    tone: `tint-${String(tool.tint)}` as "tint-1" | "tint-2" | "tint-3",
    sponsor: priya,
  }));
  const first = requiredFixture(agents[0], "the first agent");
  const age = (minutes: number) => ({
    minutes,
    label: formats("en").age(minutes),
  });
  const widgets: Record<string, OverviewWidget> = {
    waiting: shows(
      "Waiting on people",
      Hand,
      {
        type: "waiting",
        reader: elena.name,
        readerId: elena.id,
        waitCount: records.length,
        ownCount: mine.length,
        verbCounts: countPeopleRequestVerbs(
          records.map(({ request }) => request),
        ).map(({ verb, count }) => ({ label: "to " + verb, count })),
        blockingCount: 1,
        oldestWait: records[0]?.request.age,
        others: records.map(({ request, recipient, agent }) => ({
          id: request.id,
          preview: false,
          agent: agent.name,
          q: request.question,
          who: recipient.name,
          whoId: recipient.id,
          age: request.age,
          minutes: request.minutes,
          request,
        })),
        actors: Object.fromEntries(
          records.map(({ agent }) => [
            agent.id,
            {
              kind: "agent" as const,
              agent: {
                name: agent.name,
                letter: Array.from(agent.name)[0],
                harness: tool(agent.id).harness,
                tone: `tint-${String(tool(agent.id).tint)}` as "tint-1",
              },
            },
          ]),
        ),
        shortcuts: false,
        hasReceipt: false,
      },
      () => {
        setOpen("waiting");
      },
    ),
    agents: shows("At work now", Activity, {
      type: "agents",
      data: {
        // Only the first request blocks its task; the others wait while their tasks go on.
        records: records.slice(0, 5).map(({ request, agent }, index) => ({
          id: request.target.objectKey ?? "",
          space,
          agent: agents.find(({ id }) => id === agent.id) ?? first,
          ...(index === 0
            ? { state: "waiting" as const, waitingOn: elena }
            : {
                state:
                  request.kind === "Review"
                    ? ("review" as const)
                    : ("working" as const),
              }),
          age: age(index ? index * 40 : request.minutes),
          headline: request.question,
        })),
        viewer: elena,
        counts: pending ? undefined : { waiting: 1, working: 6, review: 1 },
        orders: ["group"],
        seeAll: seeFeed,
        seeAllLabel: "See all tasks",
      },
    }),
    live: shows("Live now", Radio, {
      type: "live",
      data: { ...storyLiveNowInput(), items: [] },
    }),
    returned: shows("Returned and failed", Undo2, {
      type: "returned",
      data: { records: [] },
    }),
    deadlines: shows(
      deadlineTitle,
      Hourglass,
      {
        type: "deadlines",
        today: overviewDay,
        viewer: elena.name,
        viewerId: elena.id,
        rows: deadlineRecords.map(({ request, agent }) => ({
          id: request.id,
          title: request.question,
          note: request.age,
          credit: creditOf(agent),
        })),
        records: deadlineRecords.map(({ request, recipient, agent }, day) => ({
          kind: "request",
          id: request.id,
          title: request.question,
          spaceId: space.id,
          asker: { kind: "agent", ...actorOf(agent) },
          recipient: recipient.name,
          recipientId: recipient.id,
          due: ["2026-11-26", "2026-11-29", "2026-12-02"][day] ?? overviewDay,
          time: "17:00",
        })),
      },
      () => {
        setOpen("deadlines");
      },
    ),
    results: shows("Latest results", Folder, {
      type: "results",
      data: {
        results: records.slice(0, 3).map(({ request, agent }, index) => ({
          id: request.id,
          taskKey: request.target.objectKey ?? "",
          title: request.question,
          href: request.target.href ?? spaceHref,
          space,
          agent: actorOf(agent),
          file: {
            name: world.tasks[index]?.title ?? "",
            kind: "PDF",
            facts: "3 pages",
          },
          review: index ? "accepted" : "to-review",
          age: request.age,
          ageMinutes: request.minutes,
          deliveredOn: "2026-11-23",
        })),
        today: overviewDay,
        arrivals: false,
        readerId: elena.id,
        spaceId: space.id,
        orders: ["newest-delivered", "for-me-first"],
        seeAll: { href: routePath("files", { namespace, space: space.id }) },
      },
    }),
    changes: shows("Since you looked", Activity, {
      type: "since",
      data: {
        space,
        changes: [
          {
            ...space,
            counts: { result: 3, answer: 2, knowledge: 1 },
            update: {
              author: actorOf(first),
              text: asked(3).q,
              age: "2 h",
            },
          },
        ],
        orders: [],
        seeAll: seeFeed,
      },
    }),
    feed: shows("Feed", Newspaper, {
      type: "rows",
      empty: "Nothing new",
      seeAll: seeFeed,
      rows: records.slice(0, 3).map(({ request, agent }) => ({
        id: request.id,
        title: request.question,
        credit: creditOf(agent),
      })),
    }),
    knowledge: shows("Knowledge health", BookOpen, { type: "knowledge" }),
    pinned: shows("Pinned", Pin, {
      type: "pinned",
      data: {
        context: { page: "space", spaceId: space.id },
        pins: [
          ...records.slice(0, 2).map(({ request, agent }) => ({
            id: request.id,
            kind: "live-view" as const,
            access: "open" as const,
            title: request.question,
            space,
            href: routePath("task_live", {
              namespace,
              space: space.id,
              key: request.target.objectKey ?? "",
            }),
            state: "waiting" as const,
            by: { kind: "agent" as const, ...actorOf(agent) },
            summary: request.question,
          })),
          {
            id: "closed",
            kind: "file" as const,
            access: "unavailable" as const,
            title: world.tasks[0]?.title ?? "",
          },
        ],
        onUnpin: () => false,
      },
    }),
  };
  const items = [
    widget("waiting", "L"),
    widget("agents", "M"),
    widget("deadlines", "M"),
    widget("results", "M"),
    widget("changes", "S"),
    widget("feed", "S"),
    widget("pinned", "M"),
    ...(state === "loading" || state === "failed"
      ? [widget("live", "M"), widget("returned", "M"), widget("knowledge", "M")]
      : []),
  ];
  return (
    <SampleAppFrame
      {...frame}
      origin={{ phone }}
      viewer={{ name: elena.name, email: elena.email, initial: elena.initial }}
      scrollPhoneWorkspace={phone}
      spacePageLayout
      singleKeyShortcuts={false}
      onNavigate={setAddress}
      onSignOut={() => {
        setAddress(routePath("sign_in"));
      }}
    >
      <SpaceOverviewView
        navigation={sampleNavigation(frame, setAddress, true)}
        namespace={namespace}
        spaceId={space.id}
        spaceSlug={space.id}
        spaceRole={writes ? "admin" : "viewer"}
        phone={phone}
        state="ready"
        title={space.name}
        mark={{ icon: Tag, tone: "tint-1" }}
        headline={state === "archived" ? "This space is archived." : undefined}
        layout={{ items }}
        widgets={widgets}
        record={
          open === "waiting"
            ? {
                title: "Waiting on people",
                widgetKind: "waiting",
                people: {
                  records: records.map(({ request, recipient }) => ({
                    request,
                    person: recipient.id === elena.id ? "You" : recipient.name,
                    personId: recipient.id,
                    canDecide: true,
                    href: request.target.href,
                  })),
                  readerId: elena.id,
                  actors: Object.fromEntries(
                    records.map(({ recipient }) => [
                      recipient.id,
                      { name: recipient.name, type: "person" as const },
                    ]),
                  ),
                  spaces: {
                    [space.id]: { name: space.name, href: spaceHref },
                  },
                  view: {
                    group,
                    filters,
                    onGroup: setGroup,
                    onFilters: setFilters,
                  },
                },
              }
            : open === "deadlines"
              ? { title: deadlineTitle, widgetKind: "deadlines" }
              : undefined
        }
        onCloseRecord={() => {
          setOpen(undefined);
        }}
      />
    </SampleAppFrame>
  );
}
