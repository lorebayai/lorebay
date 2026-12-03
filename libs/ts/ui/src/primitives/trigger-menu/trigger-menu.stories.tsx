import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useRef, useState } from "react";
import { within } from "storybook/test";
import {
  createTriggerMenuController,
  TriggerMenu,
  TriggerMenuContent,
  TriggerMenuEmpty,
  TriggerMenuInput,
  TriggerMenuItem,
  TriggerMenuLabel,
  TriggerMenuList,
  TriggerMenuStatus,
  TriggerMenuUnavailable,
  type TriggerDefinition,
} from "./index";
import { matchesPersonName } from "./trigger-menu.examples";

const meta = {
  title: "Primitives/TriggerMenu",
  component: TriggerMenu<string>,
  tags: ["autodocs"],
} satisfies Meta<typeof TriggerMenu<string>>;
export default meta;
type Story = StoryObj;

const people = [
  { value: "miles", label: "Miles Carter" },
  { value: "dana", label: "Dana Brooks" },
  { value: "priya", label: "Priya Nair" },
  { value: "alex", label: "Alex Novak" },
];
const unavailableName = "Remy Vale";
const triggers: TriggerDefinition[] = [
  {
    char: "@",
    spaces: 2,
    items: people,
    filter: (person, query) => matchesPersonName(person.label, query),
  },
];

function Example({ query = "" }: { query?: string }) {
  const [menu] = useState(createTriggerMenuController);
  const field = useRef<HTMLTextAreaElement>(null);
  const value = `@${query}`;

  useEffect(() => {
    field.current?.setSelectionRange(value.length, value.length);
    void menu.open({ trigger: "@" });
  }, [menu, value]);

  return (
    <main>
      <TriggerMenu controller={menu} triggers={triggers}>
        <TriggerMenuInput
          ref={field}
          defaultValue={value}
          aria-label="Comment on Refund policy"
          rows={3}
          placeholder="Write a comment; @ mentions a teammate"
        />
        <TriggerMenuContent>
          <TriggerMenuLabel>
            Mention someone in Customer research
          </TriggerMenuLabel>
          <TriggerMenuList aria-label="People to mention">
            {({ items, query }) => (
              <>
                {items.map((item) =>
                  typeof item !== "string" &&
                  "value" in item &&
                  typeof item.value === "string" ? (
                    <TriggerMenuItem
                      key={item.value}
                      value={item.value}
                      label={item.label}
                    >
                      {item.label}
                    </TriggerMenuItem>
                  ) : null,
                )}
                {matchesPersonName(unavailableName, query) && (
                  <TriggerMenuUnavailable>
                    {unavailableName}
                  </TriggerMenuUnavailable>
                )}
              </>
            )}
          </TriggerMenuList>
          <TriggerMenuEmpty>
            {({ query }) =>
              matchesPersonName(unavailableName, query) ? null : (
                <>No one in Ops named ‘{query}’</>
              )
            }
          </TriggerMenuEmpty>
        </TriggerMenuContent>
        <TriggerMenuStatus />
      </TriggerMenu>
    </main>
  );
}

export const Open: Story = { render: () => <Example /> };
export const Filtered: Story = { render: () => <Example query="da" /> };
export const NoMatches: Story = {
  render: () => <Example />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("option", { name: "Miles Carter" });
    const field = canvas.getByRole("textbox", {
      name: "Comment on Refund policy",
    });
    field.focus();
    // eslint-disable-next-line @typescript-eslint/no-deprecated -- The textarea adapter observes native edits.
    field.ownerDocument.execCommand("insertText", false, "zed");
  },
};
