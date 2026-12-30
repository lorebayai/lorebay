import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, waitFor, within } from "storybook/test";
import {
  offerStoryPerson,
  TaskOfferStory,
  type OfferStoryState,
} from "../../../../sample/task-offer-story";

const meta = {
  title: "Spaces/Tasks/Task page/Task offers",
  component: TaskOfferStory,
  parameters: { layout: "fullscreen" },
  args: { state: "give" },
} satisfies Meta<typeof TaskOfferStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function offerStory(state: OfferStoryState, phone = false): Story {
  return {
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
    async play({ canvasElement, userEvent }) {
      const task = within(canvasElement);
      const page = within(canvasElement.ownerDocument.body);
      if (
        state === "give" ||
        state === "lapsed" ||
        state === "empty" ||
        state === "handover"
      ) {
        await userEvent.click(
          await task.findByRole("button", { name: /^More for/u }),
        );
        await userEvent.click(
          await page.findByRole("menuitem", { name: "Give to someone…" }),
        );
        if (state === "empty") {
          await waitFor(() =>
            expect(
              page.getByText("Nobody else in this space can take it."),
            ).toBeVisible(),
          );
          return;
        }
        await userEvent.click(
          await page.findByRole("button", { name: /^Choose a person$/u }),
        );
        const person = await page.findByRole("option", {
          name: new RegExp(offerStoryPerson.name, "u"),
        });
        await userEvent.click(person);
        await expect(
          page.getByRole("button", {
            name: state === "handover" ? "Copy prompt" : "Send offer",
          }),
        ).toBeEnabled();
        if (state === "handover")
          await expect(
            page.getByText(
              new RegExp(
                `@${offerStoryPerson.username}.*${offerStoryPerson.id}`,
                "u",
              ),
            ),
          ).toBeVisible();
      } else if (state === "question") {
        await expect(
          await page.findByRole("button", { name: "Take it" }),
        ).toBeVisible();
        await expect(
          page.getByRole("button", { name: "No thanks" }),
        ).toBeVisible();
        await expect(
          page.queryByRole("button", { name: /write my own answer/iu }),
        ).not.toBeInTheDocument();
      } else if (state === "taken") {
        await expect(
          task.getByRole("button", { name: "Copy prompt" }),
        ).toBeVisible();
      } else if (state === "connect") {
        await expect(
          task.getByRole("heading", { name: /Connect your AI/u }),
        ).toBeVisible();
      } else {
        if (phone) {
          await userEvent.click(
            await task.findByRole("button", { name: "See details" }),
          );
          const links = await page.findAllByRole("link", {
            name: new RegExp(offerStoryPerson.name, "u"),
          });
          await expect(links[0]).toBeVisible();
        } else {
          await expect(
            task.getByRole("link", {
              name: new RegExp(offerStoryPerson.name, "u"),
            }),
          ).toBeVisible();
        }
      }
    },
  };
}

export const Give: Story = {
  ...offerStory("give"),
  name: "Give to someone",
};
export const GivePhone: Story = {
  ...offerStory("give", true),
  name: "Phone, Give to someone",
  tags: ["rtl"],
};
export const Lapsed: Story = {
  ...offerStory("lapsed"),
  name: "Give a task whose claim lapsed",
};
export const LapsedPhone: Story = {
  ...offerStory("lapsed", true),
  name: "Phone, Give a task whose claim lapsed",
};
export const Empty: Story = {
  ...offerStory("empty"),
  name: "Nobody else can take it",
};
export const EmptyPhone: Story = {
  ...offerStory("empty", true),
  name: "Phone, Nobody else can take it",
};
export const Handover: Story = {
  ...offerStory("handover"),
  name: "Ask your agent to hand it over",
};
export const HandoverPhone: Story = {
  ...offerStory("handover", true),
  name: "Phone, Ask your agent to hand it over",
  tags: ["rtl"],
};
export const Offered: Story = {
  ...offerStory("offered"),
  name: "Planned, offered",
};
export const OfferedPhone: Story = {
  ...offerStory("offered", true),
  name: "Phone, Planned, offered",
};
export const Question: Story = {
  ...offerStory("question"),
  name: "Offer question",
};
export const QuestionPhone: Story = {
  ...offerStory("question", true),
  name: "Phone, Offer question",
};
export const Taken: Story = {
  ...offerStory("taken"),
  name: "Offer taken",
};
export const TakenPhone: Story = {
  ...offerStory("taken", true),
  name: "Phone, Offer taken",
};
export const Connect: Story = {
  ...offerStory("connect"),
  name: "Offer taken, Connect your AI",
};
export const ConnectPhone: Story = {
  ...offerStory("connect", true),
  name: "Phone, Offer taken, Connect your AI",
};
