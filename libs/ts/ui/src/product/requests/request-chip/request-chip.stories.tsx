import type { Meta, StoryObj } from "@storybook/react-vite";
import type { ReactNode } from "react";
import { Badge } from "../../../primitives/badge";
import { Card } from "../../../primitives/card";
import { Tile, type TileProps } from "../../../primitives/tile";
import { Tray } from "../../../primitives/tray";
import { HarnessLogo } from "../../agents/harness-logo";
import { ObjectRef } from "../../shared/object-ref";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { agent, space, world } from "../../story-data/world";
import { RequestExamples } from "../request-row/request-row.examples";
import { RequestChip, RequestVerbCounts, type RequestKind } from "./index";
import styles from "./request-chip-stories.module.css";

const meta = {
  title: "Product/Requests/RequestChip",
  component: RequestChip,
} satisfies Meta<typeof RequestChip>;

export default meta;
type Story = StoryObj;

type Request = {
  id: string;
  kind: RequestKind;
  agent: string;
  space: string;
  q: string;
  fig: string;
  age: string;
  blocking?: boolean;
};

const targets = {
  r2: ["T-41", "Refunds batch 3"],
  r1: ["G-6", "Vendor payments"],
  r3: ["T-44", "Merge discount rules"],
  r4: ["G-1", "Crew launch"],
  r6: ["G-4", "Crew pricing page"],
  worst: [
    "T-49",
    "Reconcile each vendor invoice from October against the bank export and flag all mismatches",
  ],
} as const;

const requests = (["r2", "r1", "r3", "r4", "r6"] as const).map((id) => {
  const request = world.requests.find((record) => record.id === id);
  if (!request)
    throw new Error(
      "A request chip needs a shared request to show its question and state.",
    );
  return { request, target: targets[id] };
});

const worst = {
  id: "worst",
  kind: "Approval",
  agent: "Reconciliation helper for EMEA",
  space: "ops",
  q: "Überweisung an Müller GmbH",
  fig: "$1,240,000.00",
  age: "4 h",
  blocking: true,
} satisfies Request;

const tints = {
  1: "tint-1",
  2: "tint-2",
  3: "tint-3",
} satisfies Record<number, TileProps["tone"]>;

const initialCounts = { answer: 2, approve: 1, review: 1, decide: 1 };

function Stage({ children }: { children: ReactNode }) {
  return (
    <Tray className={styles.stage}>
      <Card>{children}</Card>
    </Tray>
  );
}

function WorstCase({ children }: { children: ReactNode }) {
  return (
    <div className={styles.worst}>
      <p className={styles.caption}>Worst case</p>
      {children}
    </div>
  );
}

function MetaLine({ request }: { request: Request }) {
  const asker = agent(request.agent);
  return (
    <li className={styles.metaRow}>
      <Tile
        letter={request.agent.charAt(0)}
        tone={asker && tints[asker.tint]}
        size="phone"
        className={styles.agentTile}
      />
      <div className={styles.metaBody}>
        <div className={styles.meta}>
          <b>{request.agent}</b>
          {asker && (
            <>
              {" "}
              <HarnessLogo
                harness={asker.harness}
                namedBy={asker.name}
                size="row"
              />
            </>
          )}{" "}
          <RequestChip
            kind={request.kind}
            blocking={request.blocking}
            variant="meta"
          />
          <span> · {request.age.replace(" ", "")}</span>
        </div>
        <p className={styles.question}>{request.q}</p>
      </div>
      <span className={styles.amount}>{request.fig}</span>
    </li>
  );
}

function KindLine({
  request,
  target: [key, title],
}: {
  request: Request;
  target: readonly [key: string, title: string];
}) {
  return (
    <li className={styles.kindRow}>
      <div className={styles.kindTop}>
        <RequestChip kind={request.kind} blocking={request.blocking} />
        <span className={styles.age}>{request.age}</span>
      </div>
      <p>
        {space(request.space)?.name} ·{" "}
        <ObjectRef
          className={styles.target}
          variant="key"
          objectKey={key}
          title={title}
          href={`#${key}`}
        />
      </p>
      <p>“{request.q}”</p>
    </li>
  );
}

export const VerbInMetaLine: Story = {
  render: () => (
    <Stage>
      <ul className={styles.rows} role="list">
        {requests.slice(0, 4).map(({ request }) => (
          <MetaLine key={request.id} request={request} />
        ))}
      </ul>
      <WorstCase>
        <ul className={styles.rows} role="list">
          <MetaLine request={{ ...worst, blocking: false }} />
        </ul>
      </WorstCase>
    </Stage>
  ),
};

export const KindTag: Story = {
  render: () => (
    <Stage>
      <ul className={styles.rows} role="list">
        {requests.slice(0, 4).map(({ request, target }) => (
          <KindLine key={request.id} request={request} target={target} />
        ))}
      </ul>
      <WorstCase>
        <ul className={styles.rows} role="list">
          <KindLine request={worst} target={targets.worst} />
        </ul>
      </WorstCase>
    </Stage>
  ),
};

export const VerbCounts: Story = {
  render: () => (
    <Stage>
      <RequestExamples placement="count" />
    </Stage>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell tab="Inbox" inbox={5}>
      <div className={styles.phoneBody}>
        <div className={styles.phoneTabs}>
          <strong>
            Waiting on you <Badge count={requests.length} variant="total" />
          </strong>
          <span>All</span>
        </div>
        <p className={styles.summary}>1 blocking · oldest 1 d</p>
        <RequestVerbCounts counts={initialCounts} variant="grid" />
        <div>
          <p className={styles.group}>Blocking · 1</p>
          <Card size="tight">
            <ul className={styles.rows} role="list">
              {requests.slice(0, 1).map(({ request, target }) => (
                <KindLine key={request.id} request={request} target={target} />
              ))}
            </ul>
          </Card>
        </div>
        <div>
          <p className={styles.group}>Other requests · 4</p>
          <Card size="tight">
            <ul className={styles.rows} role="list">
              {requests.slice(1).map(({ request, target }) => (
                <KindLine key={request.id} request={request} target={target} />
              ))}
            </ul>
          </Card>
        </div>
      </div>
    </PhoneStoryShell>
  ),
};
