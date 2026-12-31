import type { Meta, StoryObj } from "@storybook/react-vite";
import { Undo2 } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import { Icon } from "../../icon";
import {
  WidgetGallerySuggestion,
  WidgetGalleryTemplates,
} from "../../patterns/widget-gallery";
import { CardGrid, CardGridItem } from "../../patterns/widget-grid";
import {
  createToaster,
  Toast,
  ToastAction,
  ToastProgress,
  ToastRegion,
  ToastTitle,
} from "../../primitives/toast";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import {
  BoardGallery,
  boardTemplates,
  homeLayout,
  knowledgeSuggestion,
  opsLayout,
  useGalleryWidgets,
} from "./widget-gallery.fixtures";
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
  const { widgets, groups } = useGalleryWidgets(context);

  return (
    <main className={styles.board}>
      <BoardGallery
        context={context}
        groups={groups}
        board={{
          value,
          add: (item) => {
            setValue((current) => ({
              ...current,
              items: [...current.items, { ...item, key: item.id }],
            }));
            return item.id;
          },
          remove: (key) => {
            setValue((current) => ({
              ...current,
              items: current.items.filter((item) => item.key !== key),
            }));
          },
          applyTemplate: (id) => {
            const template = boardTemplates[context].find(
              (option) => option.id === id,
            );
            if (template)
              setValue({
                templateId: template.id,
                items: template.items.map((item) => ({
                  ...item,
                  key: item.id,
                })),
              });
          },
          close: () => {},
        }}
      />
      <CardGrid count={value.items.length}>
        {value.items.map((item) => {
          const widget = widgets[item.id];
          if (!widget) return null;
          return (
            <CardGridItem key={item.key}>
              <div data-widget-card={item.id}>
                {widget.render(item, {
                  title: widget.title,
                  icon: widget.icon,
                  size: "M",
                  headingLevel: 2,
                })}
              </div>
            </CardGridItem>
          );
        })}
      </CardGrid>
    </main>
  );
}

function TemplateChoices({ context }: { context: Context }) {
  const home = context === "home";
  const [value, setValue] = useState(
    (home ? homeLayout : opsLayout).templateId,
  );
  const { widgets } = useGalleryWidgets(context);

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
  const [toaster] = useState(() => createToaster());
  const { widgets } = useGalleryWidgets("home");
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
                  toaster(`Added ${title} to Home`, {
                    duration: 10000,
                    action: {
                      label: "Undo",
                      onAction: () => {
                        restoreSuggestionFocus.current = true;
                        setValue((current) => ({
                          ...current,
                          items: current.items.filter(
                            (item) => item.key !== id,
                          ),
                        }));
                        setAnnouncement(`${title} removed from Home`);
                      },
                    },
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
          <CardGrid count={value.items.length} phone>
            {value.items.map((item) => {
              const widget = widgets[item.id];
              if (!widget) return null;
              return (
                <CardGridItem key={item.key}>
                  <div data-widget-card={item.id}>
                    {widget.render(item, {
                      title: widget.title,
                      icon: widget.icon,
                      size: "phone",
                      headingLevel: 2,
                    })}
                  </div>
                </CardGridItem>
              );
            })}
          </CardGrid>
          <VisuallyHidden role="status">{announcement}</VisuallyHidden>
          <ToastRegion toaster={toaster} align="center">
            {() => (
              <Toast>
                <ToastTitle />
                <ToastAction>
                  <span className={styles.undo}>
                    <Icon icon={Undo2} />
                    Undo
                  </span>
                </ToastAction>
                <ToastProgress />
              </Toast>
            )}
          </ToastRegion>
        </div>
      </PhoneStoryShell>
    </div>
  );
}

export const HomePanel: Story = {
  render: () => <GalleryBoard context="home" />,
};

export const OverviewPanel: Story = {
  render: () => <GalleryBoard context="overview" />,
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
