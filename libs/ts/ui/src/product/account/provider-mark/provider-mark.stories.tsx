import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ChevronLeft,
  House,
  Inbox,
  KeyRound,
  Layers,
  Newspaper,
  UserRound,
} from "lucide-react";
import { useId, useState, type ReactNode } from "react";
import { within } from "storybook/test";
import { AppShell, type AppShellItem } from "../../../blocks/shell/app-shell";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { sampleProviders } from "../../../blocks/auth/oauth-buttons/oauth-buttons.examples";
import { member, person, world } from "../../story-data/world";
import {
  ProviderMark,
  ProviderMarkChip,
  type SignInMethod,
} from "./provider-mark";
import {
  SignInMethods,
  type SignInMethodsState,
  type SignInMethodsProps,
} from "./sign-in-methods";
import appShellStage from "../../../blocks/shell/app-shell/app-shell-stories.module.css";
import { cx } from "../../../styles/cx";
import styles from "./provider-mark-stories.module.css";

const meta = {
  title: "Product/Account/ProviderMark",
  component: ProviderMark,
  args: { method: signInMethod("google") },
  tags: ["autodocs"],
  parameters: { a11y: { test: "error" } },
} satisfies Meta<typeof ProviderMark>;

export default meta;
type Story = StoryObj<typeof meta>;

const initialMethods: SignInMethodsState = world.signIn.methods;
const { long, nonLatin } = world.worstCase;

function Section({ children }: { children: ReactNode }) {
  const heading = useId();
  return (
    <Tray className={styles.tray} aria-labelledby={heading}>
      <TrayHeader
        icon={KeyRound}
        heading={<h2 id={heading}>Ways to sign in</h2>}
      />
      <Card className={styles.sheet}>
        <p className={styles.description}>Any one of these signs you in.</p>
        {children}
      </Card>
    </Tray>
  );
}

function pause(ms: number) {
  return new Promise<void>((resolve) => setTimeout(resolve, ms));
}

function Ways({
  initial = initialMethods,
  initialRecent = false,
  variant,
  presentation,
  replaceWhileVerifying = false,
  providers = sampleProviders,
}: {
  initial?: SignInMethodsState;
  initialRecent?: boolean;
  variant?: SignInMethodsProps["variant"];
  presentation?: SignInMethodsProps["presentation"];
  replaceWhileVerifying?: boolean;
  providers?: SignInMethodsProps["providers"];
}) {
  const [methods, setMethods] = useState(initial);
  const [recent, setRecent] = useState(initialRecent);
  const [passwordMessage, setPasswordMessage] = useState("");
  return (
    <Section>
      <SignInMethods
        methods={methods}
        providers={providers}
        recentSignIn={recent}
        lastSignIn={recent ? "just now" : world.signIn.last}
        variant={variant}
        presentation={presentation}
        onPassword={() => {
          setPasswordMessage(
            methods.password
              ? "Opens Change password."
              : "Opens Set a password.",
          );
        }}
        onReauthenticate={async (_method, signal) => {
          if (replaceWhileVerifying) {
            await pause(100);
            setMethods((current) => ({ ...current, password: null }));
          }
          await pause(600);
          if (signal.aborted) return false;
          setRecent(true);
          return true;
        }}
        onChange={async ({ action, provider }) => {
          if (action === "link") await pause(900);
          setMethods((current) => ({
            ...current,
            linked: {
              ...current.linked,
              [provider]: action === "link" ? world.me.email : null,
            },
          }));
          return true;
        }}
      />
      {passwordMessage && <p role="status">{passwordMessage}</p>}
    </Section>
  );
}

export const LinkedAndNotLinked: Story = { render: () => <Ways /> };
export const OnlyWayToSignIn: Story = {
  render: () => <Ways initial={{ ...initialMethods, password: null }} />,
};
export const FreshSignInFirst: Story = {
  render: () => <Ways />,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Link \u2068GitHub\u2069" }),
    );
  },
};
export const ProviderWithoutMark: Story = {
  render: () => (
    <Ways
      providers={[
        ...sampleProviders,
        { id: "staff", name: "Rowanfield staff" },
      ]}
    />
  ),
};
export const WorstCase: Story = {
  render: () => (
    <Ways
      initial={{
        ...initialMethods,
        linked: { ...initialMethods.linked, google: long.email },
      }}
    />
  ),
};
export const RecentlySignedIn: Story = {
  render: () => <Ways initialRecent />,
};
export const ThreeWaysToSignIn: Story = {
  render: () => (
    <Ways
      initial={{
        ...initialMethods,
        linked: { ...initialMethods.linked, github: world.me.email },
      }}
    />
  ),
};
export const Linking: Story = {
  render: () => <Ways initialRecent />,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Link \u2068GitHub\u2069" }),
    );
    await canvas.findByText(
      (_, element) =>
        element?.getAttribute("role") === "status" &&
        element.textContent === "Waiting for GitHub",
    );
  },
};
export const Linked: Story = {
  render: () => <Ways initialRecent />,
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Link \u2068GitHub\u2069" }),
    );
    const notifications = await within(
      canvasElement.ownerDocument.body,
    ).findByRole("region", { name: "Notifications" }, { timeout: 3000 });
    await within(notifications).findByText("\u2068GitHub\u2069 is linked.");
    await canvas.findByRole("button", { name: "Unlink \u2068GitHub\u2069" });
  },
};
export const StaleTarget: Story = {
  render: () => <Ways replaceWhileVerifying />,
};

type Member = {
  id: string;
  name: string;
  initial: string;
  role: string;
  methods: readonly SignInMethod[];
};

function signInMethod(id: string): SignInMethod {
  if (id === "password") return { kind: "password" };
  const provider = sampleProviders.find((provider) => provider.id === id);
  if (!provider)
    throw new Error("Sign-in chips require a provider from the sample list");
  return { kind: "provider", provider };
}

function chip(
  { id, name, initial, role }: Pick<Member, "id" | "name" | "initial" | "role">,
  signsInWith: readonly string[] = [],
): Member {
  return { id, name, initial, role, methods: signsInWith.map(signInMethod) };
}

function castChip(id: string) {
  const record = member(id);
  if (!record)
    throw new Error(
      "Sign-in chips require an organization membership in the sample cast",
    );
  return chip(record, person(id)?.signsInWith);
}

const members = [castChip("elena"), castChip("priya")];
const worstCaseMembers = [
  chip(long, long.signsInWith),
  chip(nonLatin, nonLatin.signsInWith),
];

function MemberChips({ people }: { people: readonly Member[] }) {
  return (
    <div className={styles.members}>
      {people.map(({ id, name, initial, role, methods }) => (
        <Card key={id} className={styles.member} render={<article />}>
          <div className={styles.memberIdentity}>
            <Avatar size="lg" aria-hidden="true">
              <AvatarFallback>{initial}</AvatarFallback>
            </Avatar>
            <div>
              <h2>{name}</h2>
              <p>{role}</p>
            </div>
          </div>
          <div className={styles.memberMethods}>
            <p>Signs in with</p>
            <div className={styles.chips}>
              {methods.map((method) => (
                <ProviderMarkChip
                  key={
                    method.kind === "password" ? "password" : method.provider.id
                  }
                  method={method}
                />
              ))}
            </div>
          </div>
        </Card>
      ))}
    </div>
  );
}

export const MarkChips: Story = {
  render: () => <MemberChips people={members} />,
};
export const WorstCaseMarkChips: Story = {
  render: () => <MemberChips people={worstCaseMembers} />,
};

function PhoneExample() {
  const [current, setCurrent] = useState("Me");
  const [detail, setDetail] = useState(true);
  const title = "Sign-in & security";
  const nav = [
    { id: "home", label: "Home", icon: House },
    { id: "inbox", label: "Inbox", icon: Inbox, count: 3 },
    { id: "feed", label: "Feed", icon: Newspaper },
    { id: "spaces", label: "Spaces", icon: Layers },
    { id: "me", label: "Me", icon: UserRound },
  ].map((tab): AppShellItem => ({
    ...tab,
    current: current === tab.label,
    onClick: () => {
      setCurrent(tab.label);
      setDetail(false);
    },
  }));

  return (
    <AppShell
      className={cx(appShellStage.stage, styles.phone)}
      areas={nav}
      phoneTabs={nav}
      breadcrumb={detail ? title : current}
      phoneIdentity={() => (
        <h1 className={detail ? styles.phoneTitle : undefined}>
          {detail ? title : current}
        </h1>
      )}
      search={() => null}
      back={
        detail && (
          <Button
            variant="ghost"
            leadingIcon={ChevronLeft}
            className={styles.back}
            onClick={() => {
              setDetail(false);
            }}
          >
            Me
          </Button>
        )
      }
    >
      {detail ? (
        <Ways variant="stacked" presentation="dialog" />
      ) : (
        current === "Me" && (
          <Button
            onClick={() => {
              setDetail(true);
            }}
          >
            {title}
          </Button>
        )
      )}
    </AppShell>
  );
}

export const OnAPhone: Story = {
  render: () => <PhoneExample />,
  globals: { viewport: { value: "phone" } },
};
