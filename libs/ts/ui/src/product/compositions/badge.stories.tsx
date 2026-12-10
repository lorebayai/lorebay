import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  Bot,
  House,
  Inbox,
  Layers,
  Newspaper,
  Search,
  User,
} from "lucide-react";
import { useState } from "react";
import { AppShell } from "../../blocks/shell/app-shell";
import { NamespaceMenuStory } from "../../blocks/shell/app-shell/namespace-menu-story";
import { Icon } from "../../icon";
import { Badge } from "../../primitives/badge";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { IconButton } from "../../primitives/icon-button";
import {
  Tabs,
  TabsIndicator,
  TabsList,
  TabsPanel,
  TabsTab,
} from "../../primitives/tabs";
import { RequestRow } from "../requests/request-row";
import { storyRequest } from "../requests/request-row/request-row.fixtures";
import { world } from "../story-data/world";
import appShellStage from "../../blocks/shell/app-shell/app-shell-stories.module.css";
import styles from "./badge-stories.module.css";

const meta = {
  title: "Product/Compositions/Badge",
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const home = { id: "home", label: "Home", icon: House };
const feed = { id: "feed", label: "Feed", icon: Newspaper };
const spaces = { id: "spaces", label: "Spaces", icon: Layers, changed: true };
const requests = world.requests.slice(0, 3).map(({ id }) => storyRequest(id));
const waitingOnPeople = world.waitingOnOthers.map(({ id }) => storyRequest(id));
const presets = [0, 3, 12, 98];

function Legend() {
  const entries = [
    { count: 3, label: "Waiting on you", note: "a count in accent" },
    { count: 12, label: "Two digits", note: "the pill grows" },
    { count: 100, label: "From 100", note: "it stops at 99+" },
    { count: 0, label: "Nothing waits", note: "no badge, never a 0" },
    {
      count: null,
      label: "A space changed",
      note: "a teal dot, nothing to count",
    },
  ];
  return (
    <Card size="tight">
      <ul className={styles.legend}>
        {entries.map(({ count, label, note }) => (
          <li key={label}>
            <span className={styles.well} aria-hidden="true">
              <Icon icon={count === null ? Layers : Inbox} size="md" />
              {count === null ? (
                <Badge variant="dot" placement="rail" />
              ) : (
                <Badge count={count} placement="rail" />
              )}
            </span>
            <span>
              <b>{label}</b>
              <small>{note}</small>
            </span>
          </li>
        ))}
      </ul>
    </Card>
  );
}

function InboxExample() {
  const [count, setCount] = useState(requests.length);
  const description = `${String(count)} waiting on you`;
  const inbox = {
    id: "inbox",
    label: "Inbox",
    icon: Inbox,
    current: true,
    count,
    description: count > 0 ? "Waiting on you" : undefined,
  };

  return (
    <div className={styles.stage}>
      <div className={styles.controls} role="group" aria-label="Inbox count">
        {presets.map((preset) => (
          <Button
            key={preset}
            size="sm"
            aria-pressed={count === preset}
            onClick={() => {
              setCount(preset);
            }}
          >
            {preset}
          </Button>
        ))}
        <Button
          size="sm"
          aria-label="+1, one more waits on you"
          onClick={() => {
            setCount((current) => current + 1);
          }}
        >
          +1
        </Button>
        <p role="status">Inbox, {description}</p>
      </div>
      <AppShell
        className={appShellStage.stage}
        areas={[
          home,
          { id: "search", label: "Search", icon: Search },
          inbox,
          feed,
          spaces,
          { id: "agents", label: "Agents", icon: Bot },
        ]}
        phoneTabs={[
          home,
          inbox,
          feed,
          spaces,
          { id: "me", label: "Me", icon: User },
        ]}
        namespaceMenu={
          <NamespaceMenuStory
            name={world.org.name}
            initial={world.org.initial}
          />
        }
        phoneIdentity={() => (
          <NamespaceMenuStory
            name={world.org.name}
            initial={world.org.initial}
            presentation="sheet"
          />
        )}
        breadcrumb={<span>Inbox</span>}
        search={() => (
          <div inert>
            <IconButton icon={Search} label="Search" />
          </div>
        )}
      >
        {({ compact }) => (
          <div className={styles.body} data-compact={compact || undefined}>
            <Tabs defaultValue="you">
              <TabsList aria-label="Inbox">
                <TabsTab value="you" aria-description={description}>
                  Waiting on you
                  <Badge size="sm" count={count} aria-hidden="true" />
                </TabsTab>
                <TabsTab value="people">
                  Waiting on people
                  <Badge variant="total" count={waitingOnPeople.length} />
                </TabsTab>
                <TabsIndicator />
              </TabsList>
              <TabsPanel value="you" className={styles.rows}>
                {requests.map(({ id, data }) => (
                  <RequestRow
                    key={id}
                    request={{ ...data, target: undefined }}
                    variant={compact ? "phone" : "inbox"}
                  />
                ))}
              </TabsPanel>
              <TabsPanel value="people" className={styles.rows}>
                {waitingOnPeople.map(({ id, data }) => (
                  <RequestRow
                    key={id}
                    request={{ ...data, target: undefined }}
                    variant={compact ? "phone" : "inbox"}
                  />
                ))}
              </TabsPanel>
            </Tabs>
            {!compact && <Legend />}
          </div>
        )}
      </AppShell>
    </div>
  );
}

export const InTheInbox: Story = { render: () => <InboxExample /> };
