import type { Meta, StoryObj } from "@storybook/react-vite";
import { Seal, type SealProps } from "./seal";
import styles from "./seal-stories.module.css";

const meta = {
  title: "Brand/Seal",
  component: Seal,
  tags: ["autodocs"],
  args: { pose: "welcome" },
} satisfies Meta<typeof Seal>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Welcome: Story = { args: { pose: "welcome", size: "empty" } };
export const Empty: Story = { args: { pose: "empty", size: "empty" } };
export const Loading: Story = { args: { pose: "loading", size: "empty" } };
export const Review: Story = { args: { pose: "review", size: "empty" } };
export const Approved: Story = { args: { pose: "approved", size: "empty" } };
export const Offline: Story = { args: { pose: "offline", size: "empty" } };
export const Moment: Story = { args: { pose: "welcome", size: "moment" } };

function inContext(title: string, body: string, frame: "page" | "card") {
  return (args: SealProps) => {
    return (
      <div className={styles[frame]}>
        <div className={styles.moment}>
          <Seal {...args} />
          <div className={styles.message}>
            <h2 className={styles.title}>{title}</h2>
            <p className={styles.body}>{body}</p>
          </div>
        </div>
      </div>
    );
  };
}

export const NotFoundPage: Story = {
  args: { pose: "not-found", size: "moment" },
  render: inContext(
    "Page not found",
    "This page may have moved or been deleted.",
    "page",
  ),
  parameters: {
    layout: "fullscreen",
    docs: {
      description: {
        story:
          "Check that the search pose sits above the centered message in both themes.",
      },
    },
  },
};

export const ErrorPage: Story = {
  args: { pose: "error", size: "moment" },
  render: inContext(
    "This page didn't load",
    "Lorebay ran into a problem on its side.",
    "page",
  ),
  parameters: {
    layout: "fullscreen",
    docs: {
      description: {
        story: "Check that the rope reads at full-page size in both themes.",
      },
    },
  },
};

export const NoAccessPage: Story = {
  args: { pose: "no-access", size: "moment" },
  render: inContext(
    "You don't have access to this page",
    "Your role in Rowanfield doesn't include Crew release checklist.",
    "page",
  ),
  parameters: {
    layout: "fullscreen",
    docs: {
      description: {
        story:
          "Check how the longer title and access message wrap under the seal in both themes.",
      },
    },
  },
};

export const EmailSentCard: Story = {
  args: { pose: "email-sent", size: "empty" },
  render: inContext(
    "Check your email",
    "We sent a sign-in link to elena@rowanfield.example.",
    "card",
  ),
  parameters: {
    docs: {
      description: {
        story:
          "Check that the smaller seal fits above the sign-in message inside the card in both themes.",
      },
    },
  },
};
