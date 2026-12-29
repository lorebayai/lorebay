import type { Meta, StoryObj } from "@storybook/react-vite";
import { member, world } from "../../story-data/public";
import { Agent, Face } from "../../spaces/space-list/rows";
import { SpaceMemberRow, SpaceMemberRowGroup } from "./space-member-row";

const meta = {
  title: "Product/People/Space member row",
  component: SpaceMemberRow,
  parameters: { layout: "padded" },
  args: {
    mark: null,
    name: "",
    onOpen: () => {},
  },
} satisfies Meta<typeof SpaceMemberRow>;

export default meta;
type Story = StoryObj<typeof meta>;

const elena = member("elena") ?? world.people[0];
const alex = member("alex") ?? world.people[1];
const miles = member("miles") ?? world.people[2];
const priya = member("priya") ?? world.people[3];
const longName =
  world.people.find((item) => item.name.length > 35)?.name ?? priya?.name ?? "";
const firstTask = world.tasks[0];
const secondTask = world.tasks[1];
const thirdTask = world.tasks[2];
const failedTask =
  world.tasks.find((item) => item.state === "Failed") ?? world.tasks[0];

export const PersonList: Story = {
  tags: ["rtl"],
  render: () => (
    <div style={{ maxWidth: 880 }}>
      <SpaceMemberRowGroup>
        {elena && (
          <SpaceMemberRow
            mark={
              <span aria-hidden="true">
                <Face name={elena.name} />
              </span>
            }
            name={elena.name}
            you
            end="Owner"
            onOpen={() => {}}
          />
        )}
        {alex && (
          <SpaceMemberRow
            mark={
              <span aria-hidden="true">
                <Face name={alex.name} />
              </span>
            }
            name={alex.name}
            end="Contributor"
            onOpen={() => {}}
          />
        )}
        {miles && (
          <SpaceMemberRow
            mark={
              <span aria-hidden="true">
                <Face name={miles.name} />
              </span>
            }
            name={miles.name}
            end="Owner"
            onOpen={() => {}}
          />
        )}
        {priya && (
          <SpaceMemberRow
            mark={
              <span aria-hidden="true">
                <Face name={priya.name} />
              </span>
            }
            name={priya.name}
            former
            end="Left in May"
            onOpen={() => {}}
          />
        )}
      </SpaceMemberRowGroup>
    </div>
  ),
};

export const AgentStates: Story = {
  tags: ["rtl"],
  render: () => (
    <div style={{ maxWidth: 880 }}>
      <SpaceMemberRowGroup>
        {secondTask && (
          <SpaceMemberRow
            mark={<Agent name={secondTask.agent} harness="Claude" tint={1} />}
            name={secondTask.agent}
            screenReaderNote="Claude"
            work={secondTask.title}
            end="Waiting on you"
            tone="attention"
            since="2 days"
            onOpen={() => {}}
          />
        )}
        {firstTask && (
          <SpaceMemberRow
            mark={<Agent name={firstTask.agent} harness="Codex" tint={2} />}
            name={firstTask.agent}
            screenReaderNote="Codex"
            work={firstTask.title}
            end="Working"
            tone="good"
            onOpen={() => {}}
          />
        )}
        {failedTask && (
          <SpaceMemberRow
            mark={<Agent name={failedTask.agent} harness="Cursor" tint={3} />}
            name={failedTask.agent}
            screenReaderNote="Cursor"
            end="Failed"
            tone="off"
            onOpen={() => {}}
          />
        )}
        {thirdTask && (
          <SpaceMemberRow
            mark={<Agent name={thirdTask.agent} harness="Claude" tint={1} />}
            name={thirdTask.agent}
            screenReaderNote="Claude"
            onOpen={() => {}}
          />
        )}
      </SpaceMemberRowGroup>
    </div>
  ),
};

export const LongNamePhone: Story = {
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <SpaceMemberRowGroup phone>
      <SpaceMemberRow
        phone
        mark={
          <span aria-hidden="true">
            <Face name={longName} />
          </span>
        }
        name={longName}
        end="Viewer"
        onOpen={() => {}}
      />
      {elena && (
        <SpaceMemberRow
          phone
          mark={
            <span aria-hidden="true">
              <Face name={elena.name} />
            </span>
          }
          name={elena.name}
          you
          end="Owner"
          onOpen={() => {}}
        />
      )}
    </SpaceMemberRowGroup>
  ),
};
