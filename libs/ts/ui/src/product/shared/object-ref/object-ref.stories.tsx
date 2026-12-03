import type { Meta, StoryObj } from "@storybook/react-vite";
import { FileText, ListChecks } from "lucide-react";
import type { ReactNode } from "react";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { space, world } from "../../story-data/world";
import { ObjectRef, ObjectRefHeader, type ObjectRefProps } from "./object-ref";
import styles from "./object-ref-stories.module.css";

const meta = {
  title: "Product/Shared/ObjectRef",
  component: ObjectRef,
} satisfies Meta<typeof ObjectRef>;
export default meta;

type Story = StoryObj;

type Fixture = {
  label: string;
  title: string;
  href: string;
  objectKey?: string;
  spaceId: "research" | "ops";
  lang?: string;
};

const task = {
  label: "Task",
  title:
    world.tasks.find(({ key }) => key === "T-41")?.title ?? "Refunds batch 3",
  href: "#T-41",
  objectKey: "T-41",
  spaceId: "research",
} satisfies Fixture;

const goal = {
  label: "Goal",
  title:
    world.goals.find(({ key, space }) => key === "G-1" && space === "crew")
      ?.name ?? "Crew launch",
  href: "#G-1",
  objectKey: "G-1",
  spaceId: "research",
} satisfies Fixture;

const request = {
  label: "Request",
  title:
    world.requests.find(({ id }) => id === "r2")?.q ??
    "Refund order #4821 in full?",
  href: "#R-12",
  objectKey: "R-12",
  spaceId: "research",
} satisfies Fixture;

const file = {
  label: "File",
  title: "refunds-batch-3.csv",
  href: "#refunds-batch-3",
  spaceId: "research",
} satisfies Fixture;

const titled: Fixture[] = [
  task,
  goal,
  request,
  file,
  {
    label: "Knowledge page",
    title:
      world.knowledge.find(({ space }) => space === "research")?.title ??
      "Refund policy",
    href: "#refund-policy",
    spaceId: "research",
  },
];

const crossSpace: Fixture[] = [
  task,
  goal,
  file,
  {
    label: "Another space",
    title:
      world.tasks.find(({ key }) => key === "T-38")?.title ??
      "Tidewater invoice",
    href: "#T-38",
    objectKey: "T-38",
    spaceId: "ops",
  },
];

const worst: [Fixture, Fixture, Fixture] = [
  {
    label: "90 characters",
    title:
      "Reconcile each vendor invoice from October against the bank export and flag all mismatches",
    href: "#T-49",
    objectKey: "T-49",
    spaceId: "research",
  },
  {
    label: "Non-Latin",
    title: "請求書の確認",
    href: "#T-50",
    objectKey: "T-50",
    spaceId: "ops",
    lang: "ja",
  },
  {
    label: "With umlaut",
    title: "Überweisung an Müller GmbH",
    href: "#T-51",
    objectKey: "T-51",
    spaceId: "ops",
    lang: "de",
  },
];

function Sample({
  fixture: { title, href, objectKey, lang, spaceId },
  variant = "title",
}: {
  fixture: Fixture;
  variant?: ObjectRefProps["variant"];
}) {
  const context =
    variant === "space"
      ? { variant, space: space(spaceId)?.name ?? spaceId }
      : { variant };
  return (
    <ObjectRef
      title={title}
      href={href}
      objectKey={objectKey}
      lang={lang}
      {...context}
    />
  );
}

function Row({ label, children }: { label?: string; children: ReactNode }) {
  return (
    <div className={styles.row}>
      {label && <span className={styles.label}>{label}</span>}
      <div className={styles.value}>{children}</div>
    </div>
  );
}

function Examples({
  variant,
}: {
  variant: NonNullable<ObjectRefProps["variant"]>;
}) {
  return (
    <Card className={styles.examples}>
      <div>
        {(variant === "space" ? crossSpace : titled).map((fixture) => (
          <Row key={fixture.href} label={fixture.label}>
            <Sample variant={variant} fixture={fixture} />
          </Row>
        ))}
        <Row label="No access">
          {variant === "space" ? (
            <ObjectRef
              state="unavailable"
              objectKey="T-29"
              variant="space"
              space={space("ops")?.name ?? "Ops & support"}
            />
          ) : (
            <ObjectRef state="unavailable" objectKey="T-29" />
          )}
        </Row>
        {variant !== "space" && (
          <Row label="Deleted">
            <ObjectRef
              state="deleted"
              objectKey="T-33"
              title="Old supplier calls"
            />
          </Row>
        )}
      </div>
      <div className={styles.worst}>
        <p className={styles.label}>Worst case</p>
        <div>
          {worst.map((fixture) => (
            <Row key={fixture.href} label={fixture.label}>
              <Sample variant={variant} fixture={fixture} />
            </Row>
          ))}
        </div>
      </div>
      {variant === "title" && (
        <p className={styles.hint}>
          Tab to a title, or hover it, to see its key.
        </p>
      )}
    </Card>
  );
}

export const TitleOnFocus: Story = {
  render: () => <Examples variant="title" />,
};

export const DenseList: Story = {
  render: () => <Examples variant="key" />,
};

export const AcrossSpaces: Story = {
  render: () => <Examples variant="space" />,
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell tab="Inbox" push={{ back: "Inbox", title: "Task" }}>
      <div className={styles.phone}>
        <Tray>
          <TrayHeader icon={ListChecks} heading={<h2>Related</h2>} />
          <Card className={styles.phoneCard}>
            {[task, goal, request, worst[0]].map((fixture) => (
              <Row key={fixture.href}>
                <Sample fixture={fixture} />
              </Row>
            ))}
            <Row>
              <ObjectRef state="unavailable" objectKey="T-29" />
            </Row>
          </Card>
        </Tray>
        <Tray>
          <TrayHeader icon={FileText} heading={<h2>Opened task</h2>} />
          <Card className={styles.phoneCard}>
            <ObjectRefHeader
              title={task.title}
              objectKey={task.objectKey}
              render={<h3 />}
            />
          </Card>
        </Tray>
      </div>
    </PhoneStoryShell>
  ),
};
