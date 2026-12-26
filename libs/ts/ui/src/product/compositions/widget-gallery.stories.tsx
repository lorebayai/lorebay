import type { Meta, StoryObj } from "@storybook/react-vite";
import { useLayoutEffect, useRef, useState } from "react";
import {
  WidgetGallerySuggestion,
  WidgetGalleryTemplates,
} from "../../patterns/widget-gallery";
import { WidgetGrid } from "../../patterns/widget-grid";
import { useWidgetGridFeedback } from "../../patterns/widget-grid/widget-grid-feedback";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import {
  BoardGallery,
  boardSpaces,
  boardTemplates,
  homeLayout,
  knowledgeSuggestion,
  opsLayout,
  opsSpace,
  useBoardWidgets,
} from "./widget-grid.fixtures";
import styles from "./widget-gallery.stories.module.css";

const meta = {
  title: "Product/Compositions/WidgetGallery",
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;
type Context = keyof typeof boardTemplates;

function GalleryBoard({ context }: { context: Context }) {
  const home = context === "home";
  const [value, setValue] = useState(home ? homeLayout : opsLayout);
  const { widgets, groups, feedback } = useBoardWidgets(context);

  return (
    <main className={styles.board}>
      <WidgetGrid
        context={context}
        spaceName={home ? undefined : opsSpace.name}
        defaultEditing
        compactOnNarrow={false}
        value={value}
        onChange={setValue}
        widgets={widgets}
        templates={boardTemplates[context]}
        spaces={home ? boardSpaces : undefined}
        feedback={feedback}
        renderGallery={(board) => (
          <BoardGallery board={board} context={context} groups={groups} />
        )}
      />
    </main>
  );
}

function TemplateChoices({ context }: { context: Context }) {
  const home = context === "home";
  const [value, setValue] = useState(
    (home ? homeLayout : opsLayout).templateId,
  );
  const { widgets } = useBoardWidgets(context);

  return (
    <WidgetGalleryTemplates
      heading={home ? "Home" : "A space's Overview"}
      templates={boardTemplates[context]}
      value={value}
      titleFor={(id) => widgets[id]?.title ?? id}
      onSelect={(template) => {
        setValue(template.id);
      }}
    />
  );
}

function PhoneSuggestion() {
  const [value, setValue] = useState(homeLayout);
  const [dismissed, setDismissed] = useState(false);
  const [announcement, setAnnouncement] = useState("");
  const { widgets, feedback } = useBoardWidgets("home");
  const { notify } = useWidgetGridFeedback(feedback.toaster);
  const heading = useRef<HTMLHeadingElement>(null);
  const suggestion = useRef<HTMLDivElement>(null);
  const restoreSuggestionFocus = useRef(false);
  const { id, title, icon, detail } = knowledgeSuggestion;
  const shown = !dismissed && !value.items.some((item) => item.key === id);

  useLayoutEffect(() => {
    if (shown && restoreSuggestionFocus.current) {
      restoreSuggestionFocus.current = false;
      suggestion.current
        ?.querySelector("button")
        ?.focus({ preventScroll: true });
    }
  }, [shown]);

  return (
    <div className={styles.phone}>
      <PhoneStoryShell>
        <div className={styles.phoneHome}>
          <VisuallyHidden render={<h1 ref={heading} tabIndex={-1} />}>
            Home
          </VisuallyHidden>
          {shown && (
            <div ref={suggestion}>
              <WidgetGallerySuggestion
                title={title}
                icon={icon}
                detail={detail}
                onAdd={(event) => {
                  if (event.detail === 0)
                    heading.current?.focus({ preventScroll: true });
                  setValue((current) => ({
                    ...current,
                    items: [{ id, key: id, size: "M" }, ...current.items],
                  }));
                  setAnnouncement(`${title} added to Home, first`);
                  notify(`Added ${title} to Home`, () => {
                    restoreSuggestionFocus.current = true;
                    setValue((current) => ({
                      ...current,
                      items: current.items.filter((item) => item.key !== id),
                    }));
                    setAnnouncement(`${title} removed from Home`);
                  });
                }}
                onDismiss={(event) => {
                  if (event.detail === 0)
                    heading.current?.focus({ preventScroll: true });
                  setDismissed(true);
                  setAnnouncement(`${title} won't be suggested again`);
                }}
              />
            </div>
          )}
          <WidgetGrid
            variant="phone"
            value={value}
            widgets={widgets}
            feedback={feedback}
          />
          <VisuallyHidden role="status">{announcement}</VisuallyHidden>
        </div>
      </PhoneStoryShell>
    </div>
  );
}

const openGallery: NonNullable<Story["play"]> = async ({
  canvasElement,
  userEvent,
}) => {
  const trigger = canvasElement.querySelector<HTMLElement>("[data-grid-add]");
  if (!trigger) throw new Error("Expected add widget button");
  await userEvent.click(trigger);
};

export const HomePanel: Story = {
  render: () => <GalleryBoard context="home" />,
  play: openGallery,
};

export const OverviewPanel: Story = {
  render: () => <GalleryBoard context="overview" />,
  play: openGallery,
};

export const Templates: Story = {
  render: () => (
    <main className={styles.templates}>
      <TemplateChoices context="home" />
      <TemplateChoices context="overview" />
    </main>
  ),
};

export const Phone: Story = {
  render: () => <PhoneSuggestion />,
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};
