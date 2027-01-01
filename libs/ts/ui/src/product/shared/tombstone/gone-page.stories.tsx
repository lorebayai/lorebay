import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "../../../primitives/button";
import { storyGone } from "../../story-data/decision-examples";
import { EnlargedText } from "../../story-data/enlarged-text";
import { rightToLeft } from "../../story-data/right-to-left";
import { GonePage } from "./gone-page";

const phone = { viewport: { value: "phone" } } as const;
const laptop = { viewport: { value: "laptop" } } as const;
const wide = { viewport: { value: "desktop" } } as const;
const meta = {
  title: "Product/Shared/GonePage",
  component: GonePage,
  tags: ["rtl"],
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story) => (
      <main style={{ display: "grid", minBlockSize: "100dvh" }}>
        <Story />
      </main>
    ),
  ],
  args: {
    title: storyGone.version.title,
    line: storyGone.version.line,
    action: (
      <Button variant="primary" size="answer">
        {storyGone.version.action}
      </Button>
    ),
    details: <p>{storyGone.version.detail}</p>,
  },
} satisfies Meta<typeof GonePage>;

export default meta;
type Story = StoryObj<typeof meta>;

export const DeletedVersion: Story = { globals: laptop };
export const Phone: Story = { globals: phone };
export const Wide: Story = { globals: wide };
export const Dark: Story = { globals: { ...laptop, theme: "dark" } };
export const DetailsOpen: Story = { args: { defaultDetailsOpen: true } };
export const TakenBack: Story = {
  args: {
    title: storyGone.request.title,
    line: storyGone.request.line,
    action: (
      <Button variant="primary" size="answer">
        {storyGone.request.action}
      </Button>
    ),
    note: storyGone.request.note,
    details: undefined,
  },
};
export const TakenBackPhone: Story = { ...TakenBack, globals: phone };
export const ErasedEntry: Story = {
  args: {
    title: storyGone.entry.title,
    line: storyGone.entry.line,
    action: (
      <Button variant="primary" size="answer">
        {storyGone.entry.action}
      </Button>
    ),
    details: undefined,
  },
};
export const LongName: Story = {
  args: {
    title: storyGone.long.title,
    line: storyGone.long.line,
    action: (
      <Button variant="primary" size="answer">
        {storyGone.long.action} · 1,248 entries
      </Button>
    ),
    details: undefined,
  },
  globals: phone,
};
export const Enlarged: Story = {
  ...LongName,
  decorators: [
    (Story) => (
      <EnlargedText>
        <Story />
      </EnlargedText>
    ),
  ],
};
export const Working: Story = {
  args: {
    action: (
      <Button variant="primary" size="answer" loading>
        {storyGone.version.action}
      </Button>
    ),
  },
};
export const Refusal: Story = {
  args: {
    note: <span role="status">The newest version didn't load. Try again.</span>,
  },
};
export const Arabic: Story = {
  args: {
    title: rightToLeft.titles.long,
    line: rightToLeft.paragraphs[0],
    action: (
      <Button variant="primary" size="answer">
        {rightToLeft.back}
      </Button>
    ),
    details: undefined,
  },
  tags: ["!rtl"],
  globals: { ...phone, direction: "rtl" },
};
