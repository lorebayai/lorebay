import type { Meta, StoryObj } from "@storybook/react-vite";
import { MarkdownEditor } from "./markdown-editor";
import {
  EntryEditorStory,
  longTitle,
  worstDraft,
} from "./markdown-editor.story-fixture";

const meta = {
  title: "Patterns/MarkdownEditor",
  component: MarkdownEditor,
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj;

export const Formatted = {
  render: () => <EntryEditorStory />,
} satisfies Story;

export const Markdown = {
  render: () => <EntryEditorStory mode="markdown" />,
} satisfies Story;

export const Empty = {
  render: () => (
    <EntryEditorStory initial="" title="New entry in Refunds" required />
  ),
} satisfies Story;

export const EmptyMarkdown = {
  render: () => (
    <EntryEditorStory initial="" title="New entry in Refunds" mode="markdown" />
  ),
} satisfies Story;

const tableDraft = `## Refund bands

| Reason | Share back |
| --- | --- |
| Small flaw | 20% |
| Missing part | 30% |
| Wrong size or color | 50% |

Anything over the cap in [Refund caps](entry:refund-caps) needs a lead.`;

export const UnsupportedMarkdown = {
  render: () => <EntryEditorStory initial={tableDraft} />,
} satisfies Story;

export const AsALead = {
  render: () => <EntryEditorStory lead />,
} satisfies Story;

export const Saving = {
  render: () => <EntryEditorStory lead pending />,
} satisfies Story;

export const Submitting = {
  render: () => <EntryEditorStory pending />,
} satisfies Story;

export const ReadOnly = {
  render: () => <EntryEditorStory readOnly />,
} satisfies Story;

export const WorstCase = {
  render: () => (
    <EntryEditorStory title={`Edit ${longTitle}`} initial={worstDraft} worst />
  ),
} satisfies Story;

export const Phone = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <EntryEditorStory phone />,
} satisfies Story;

export const WorstCaseOnPhone = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <EntryEditorStory
      title={`Edit ${longTitle}`}
      initial={worstDraft}
      worst
      phone
    />
  ),
} satisfies Story;

const mixedDraft = `## مراجعة سياسة الاسترداد

راجعت ليلى الطلب #4821 وأعادت $640 إلى العميل.
Dana approved the refund.

- راجع المهمة T-41.
- Check the returns terms.`;

export const RightToLeft = {
  tags: ["rtl"],
  render: () => <EntryEditorStory initial={mixedDraft} />,
} satisfies Story;

export const RightToLeftPhone = {
  ...RightToLeft,
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <EntryEditorStory initial={mixedDraft} phone />,
} satisfies Story;
