import type { Meta, StoryObj } from "@storybook/react-vite";
import { Search } from "lucide-react";
import { Button } from "../button";
import { IconButton } from "../icon-button";
import { Card, CardTitle } from "./card";
import styles from "./card-stories.module.css";
const meta = {
  title: "Primitives/Card",
  component: Card,
  tags: ["autodocs"],
} satisfies Meta<typeof Card>;
export default meta;
type Story = StoryObj<typeof meta>;
export const Titles: Story = {
  args: {
    className: styles.sample,
    children: (
      <>
        <h1 className={styles.title}>Agent record</h1>
        <CardTitle>Work</CardTitle>
        <CardTitle level={3} variant="record">
          مراجعة وثائق الإطلاق الدولية · Crew launch
        </CardTitle>
      </>
    ),
  },
};
export const WidgetQuestionOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  args: {
    className: styles.sample,
    children: (
      <>
        <h1 className={styles.title}>Waiting on you</h1>
        <CardTitle variant="question">
          Can I use the partner terms as written in the launch note?
        </CardTitle>
        <CardTitle variant="question">
          هل يمكن استخدام بنود الشراكة في مذكرة الإطلاق الدولية؟
        </CardTitle>
      </>
    ),
  },
};
export const Default: Story = {
  args: {
    className: styles.sample,
    children: (
      <div className={styles.actions}>
        <Button variant="primary">Approve</Button>
        <Button>Decline</Button>
        <Button variant="ghost">Skip</Button>
        <Button variant="danger">Delete</Button>
        <IconButton icon={Search} label="Search" />
      </div>
    ),
  },
};
export const Tight: Story = {
  args: {
    className: styles.sample,
    size: "tight",
    children: (
      <>
        <p>Scout</p>
        <p>Harbor</p>
        <p>Quill</p>
      </>
    ),
  },
};
export const BoardTask: Story = {
  args: {
    className: styles.sample,
    variant: "board-task",
    render: <button type="button" />,
    children: (
      <>
        <strong>Launch email schedule</strong>
        <span>Waiting on you</span>
      </>
    ),
  },
};
export const SelectedBoardTask: Story = {
  args: { ...BoardTask.args, "aria-current": true },
};
export const AsLink: Story = {
  args: {
    render: <a href="#deploy-checklist" />,
    children: "Crew release checklist",
  },
};
export const LongContent: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  args: {
    children:
      "Miles Carter requested changes on Crew release checklist. Elena Ortiz is reviewing the release and rollback instructions for Rowanfield.",
  },
};

export const WithDescription: Story = {
  args: {
    children: (
      <div className={styles.content}>
        <h2 className={styles.title}>Crew release checklist</h2>
        <p>
          Miles Carter requested changes on the release and rollback
          instructions for Rowanfield.
        </p>
      </div>
    ),
  },
};
