import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useState } from "react";
import { matchesFoldedText } from "../../../format/search-text";
import { Button } from "../../../primitives/button";
import { world } from "../../story-data/world";
import {
  Agent,
  Dock,
  Face,
  Group,
  ListToolbar,
  RecordLayout,
  RecordPane,
  Row,
  SpacePageLoading,
} from "./index";

const harbor = world.agents.find(({ name }) => name === "Harbor");
const crew = world.spaces.find(({ id }) => id === "crew");
const tasks = world.tasks.filter(({ space }) => space === "crew").slice(0, 4);

function ListExample({
  phone = false,
  long = false,
  enlarged = false,
  open = false,
  loading,
}: {
  phone?: boolean;
  long?: boolean;
  enlarged?: boolean;
  open?: boolean;
  loading?: "org-spaces" | "goals" | "tasks" | "members" | "file";
}) {
  const [record, setRecord] = useState(open ? tasks[0]?.key : undefined);
  const [query, setQuery] = useState("");
  const [filters, setFilters] = useState<
    Readonly<Record<string, readonly string[]>>
  >({});
  const [sort, setSort] = useState("priority");
  useEffect(() => {
    if (!enlarged) return;
    const root = document.documentElement;
    const prior = root.style.fontSize;
    root.style.fontSize = "200%";
    return () => {
      root.style.fontSize = prior;
    };
  }, [enlarged]);
  if (loading)
    return <SpacePageLoading page={loading} release={1} phone={phone} />;
  const visible = tasks.filter((task) => matchesFoldedText(task.title, query));
  return (
    <section
      data-space-phone={phone || undefined}
      style={{ inlineSize: phone ? "min(100%, 320px)" : undefined }}
    >
      <ListToolbar
        phone={phone}
        label="Search tasks"
        query={query}
        onQueryChange={setQuery}
        fields={[
          {
            id: "agent",
            label: "Agent",
            options: [
              { value: harbor?.name ?? "Harbor", count: visible.length },
            ],
          },
        ]}
        filters={filters}
        onFiltersChange={setFilters}
        sort={sort}
        sortOptions={[
          { value: "priority", label: "Priority order" },
          { value: "newest", label: "Newest first" },
        ]}
        onSortChange={setSort}
        getResultCount={() => visible.length}
      />
      <RecordLayout
        list={
          <Group title="To review" count={visible.length}>
            {visible.map((task, index) => (
              <Row
                key={task.key}
                leading={
                  <Face
                    name={
                      long ? "Александра Вишневская-Ковальчик" : world.me.name
                    }
                  />
                }
                title={
                  index === 0 && long
                    ? "Dispatch checklist for Donaudampfschifffahrtsgesellschaft"
                    : task.title
                }
                reason={task.now}
                figure={
                  <Agent
                    name={
                      long
                        ? "Παπαδοπούλου Αλεξάνδρα"
                        : (harbor?.name ?? "Harbor")
                    }
                    harness={harbor?.harness}
                    tint={harbor?.tint}
                    label
                    small
                  />
                }
                status={task.state}
                age={task.age}
                tone={index === 0 ? "risk" : "quiet"}
                selected={task.key === record}
                onOpen={() => {
                  setRecord(task.key);
                }}
              />
            ))}
          </Group>
        }
      >
        {record && (
          <RecordPane
            phone={phone}
            pinned
            title={tasks.find(({ key }) => key === record)?.title}
            onClose={() => {
              setRecord(undefined);
            }}
            footer={
              <Button
                size={phone ? "touch" : "lg"}
                onClick={() => {
                  setRecord(undefined);
                }}
              >
                Done
              </Button>
            }
          >
            <p>
              {crew?.name ?? "Crew launch"} · {record}
            </p>
          </RecordPane>
        )}
      </RecordLayout>
      {phone && !record && (
        <Dock>
          <Button
            variant="primary"
            size="touch"
            onClick={() => {
              setRecord(tasks[0]?.key);
            }}
          >
            Open task
          </Button>
        </Dock>
      )}
    </section>
  );
}

const meta = {
  title: "Product/Spaces/Space list",
  component: ListExample,
} satisfies Meta<typeof ListExample>;
export default meta;
type Story = StoryObj<typeof meta>;
const phone = { viewport: { value: "phone", isRotated: false } };

export const Rows: Story = {};
export const LongAndNonLatin: Story = { args: { long: true } };
export const OpenRecord: Story = { args: { open: true } };
export const Phone320: Story = {
  args: { phone: true, long: true },
  globals: phone,
};
export const PhoneOpenRecord: Story = {
  args: { phone: true, open: true },
  globals: phone,
};
export const EnlargedText: Story = {
  args: { phone: true, long: true, enlarged: true },
  globals: phone,
};
export const EnlargedOpenPhoneRecord: Story = {
  ...PhoneOpenRecord,
  args: { phone: true, open: true, enlarged: true },
};
export const LoadingGoals: Story = { args: { loading: "goals" } };
export const LoadingTasks: Story = { args: { loading: "tasks" } };
export const LoadingMembers: Story = { args: { loading: "members" } };
export const LoadingFile: Story = { args: { loading: "file" } };
export const LoadingDirectory: Story = { args: { loading: "org-spaces" } };
