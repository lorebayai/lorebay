import type { ReactNode } from "react";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { MarkdownEditor } from "../../patterns/markdown-editor";
import styles from "../../patterns/markdown-editor/markdown-editor-stories.module.css";
import { EntryEditorStory } from "../../patterns/markdown-editor/markdown-editor.story-fixture";
import { BackOnlyPhoneStoryShell } from "./markdown-view-phone-shell";

const meta = {
  title: "Product/Compositions/MarkdownEditor",
  component: MarkdownEditor,
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj;

function EditorPhoneFrame({
  children,
  onBack,
}: {
  children: ReactNode;
  onBack: () => void;
}) {
  return (
    <div className={styles.phone}>
      <BackOnlyPhoneStoryShell back="Partial refunds" onBack={onBack}>
        {children}
      </BackOnlyPhoneStoryShell>
    </div>
  );
}

export const Phone = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <EntryEditorStory phone phoneFrame={EditorPhoneFrame} />,
} satisfies Story;
