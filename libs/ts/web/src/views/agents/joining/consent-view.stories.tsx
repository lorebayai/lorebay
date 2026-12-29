import type { Meta, StoryObj } from "@storybook/react-vite";
import { action } from "storybook/actions";
import { expect } from "storybook/test";
import {
  consentFixture,
  consentNamespaces,
  consentTools,
} from "../../../sample/ways-in";
import {
  ConsentStory,
  type ConsentStoryState,
} from "../../../sample/ways-in-joining-story";
import { ConsentView } from "./consent-view";

const meta = {
  title: "Agents/Joining",
  component: ConsentStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof ConsentStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function story(state: ConsentStoryState, phone = false): Story {
  return {
    args: { state },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const Default: Story = { ...story("default"), name: "Consent" };
export const DefaultPhone: Story = {
  ...story("default", true),
  name: "Consent on a phone",
};

export const Expanded: Story = {
  ...story("expanded"),
  name: "What exactly, open",
};
export const ExpandedPhone: Story = {
  ...story("expanded", true),
  name: "What exactly, open on a phone",
};

export const Viewer: Story = { ...story("viewer"), name: "Viewer" };
export const ViewerPhone: Story = {
  ...story("viewer", true),
  name: "Viewer on a phone",
};

export const Unverified: Story = {
  ...story("unverified"),
  name: "Unverified tool",
};
export const UnverifiedPhone: Story = {
  ...story("unverified", true),
  name: "Unverified tool on a phone",
};

export const ThisComputer: Story = {
  ...story("this-computer"),
  name: "Returns to this computer",
};
export const ThisComputerPhone: Story = {
  ...story("this-computer", true),
  name: "Returns to this computer on a phone",
};

export const FromDocument: Story = {
  ...story("from-document"),
  name: "App from a document",
};
export const FromDocumentPhone: Story = {
  ...story("from-document", true),
  name: "App from a document on a phone",
};

export const FromDocumentLocal: Story = {
  ...story("from-document-local"),
  name: "App from a document on this computer",
};

export const Refused: Story = { ...story("refused"), name: "Refused app" };
export const RefusedPhone: Story = {
  ...story("refused", true),
  name: "Refused app on a phone",
};

export const UnknownTerms: Story = {
  ...story("unknown-terms"),
  name: "Unknown data terms",
};
export const UnknownTermsPhone: Story = {
  ...story("unknown-terms", true),
  name: "Unknown data terms on a phone",
};

export const AddTool: Story = { ...story("add-tool"), name: "Add a tool" };
export const AddToolPhone: Story = {
  ...story("add-tool", true),
  name: "Add a tool on a phone",
};

export const AddToolWeb: Story = {
  ...story("add-tool-web"),
  name: "Add a tool that returns to a website",
};
export const AddToolLongDomain: Story = {
  ...story("add-tool-long-domain"),
  name: "Add a tool with a long domain",
};

export const AddAgent: Story = { ...story("add-agent"), name: "Add an agent" };
export const AddAgentPhone: Story = {
  ...story("add-agent", true),
  name: "Add an agent on a phone",
};

export const Canceled: Story = { ...story("canceled"), name: "Canceled" };
export const CanceledPhone: Story = {
  ...story("canceled", true),
  name: "Canceled on a phone",
};

export const AddCanceled: Story = {
  ...story("add-canceled"),
  name: "Nothing was added",
};
export const AddCanceledPhone: Story = {
  ...story("add-canceled", true),
  name: "Nothing was added on a phone",
};

export const WrongAccount: Story = {
  ...story("wrong-account"),
  name: "Signed in to another account",
};
export const WrongAccountPhone: Story = {
  ...story("wrong-account", true),
  name: "Signed in to another account on a phone",
};

export const Lapsed: Story = { ...story("lapsed"), name: "Link lapsed" };
export const LapsedPhone: Story = {
  ...story("lapsed", true),
  name: "Link lapsed on a phone",
};

export const ExpiresOnConnect: Story = {
  ...story("expires-on-connect"),
  name: "Link lapses when connecting",
};
export const ExpiresOnConnectPhone: Story = {
  ...story("expires-on-connect", true),
  name: "Link lapses when connecting on a phone",
};

export const Connected: Story = { ...story("connected"), name: "Connected" };
export const ConnectedPhone: Story = {
  ...story("connected", true),
  name: "Connected on a phone",
};

export const ConnectedLocal: Story = {
  ...story("connected-local"),
  name: "Claude Code connected",
};
export const ConnectedLocalPhone: Story = {
  ...story("connected-local", true),
  name: "Claude Code connected on a phone",
};

export const ConnectedUnverified: Story = {
  ...story("connected-unverified"),
  name: "Unverified tool connected",
};
export const ConnectedUnverifiedPhone: Story = {
  ...story("connected-unverified", true),
  name: "Unverified tool connected on a phone",
};

export const AddedTool: Story = { ...story("added-tool"), name: "Tool added" };
export const AddedToolPhone: Story = {
  ...story("added-tool", true),
  name: "Tool added on a phone",
};

export const AddedAgent: Story = {
  ...story("added-agent"),
  name: "Agent added",
};
export const AddedAgentPhone: Story = {
  ...story("added-agent", true),
  name: "Agent added on a phone",
};

export const ChoosePosting: Story = {
  ...story("choose-posting"),
  name: "Choose where the tool posts",
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Change who reads its replies" }),
    );
    await userEvent.click(
      canvas.getByRole("radio", { name: "In a shared team channel" }),
    );
    await expect(
      canvas.getByText(/This chat gets links\. Open Lorebay to answer\./),
    ).toBeVisible();
  },
};
export const ChoosePostingPhone: Story = {
  ...story("choose-posting", true),
  name: "Choose where the tool posts on a phone",
};

export const PostsShared: Story = {
  ...story("posts-shared"),
  name: "In a shared team channel",
};
export const PostsSharedPhone: Story = {
  ...story("posts-shared", true),
  name: "In a shared team channel on a phone",
};

export const DeclaredShared: Story = {
  ...story("declared-shared"),
  name: "Shared channel declared by the tool",
};
export const DeclaredSharedPhone: Story = {
  ...story("declared-shared", true),
  name: "Shared channel declared by the tool on a phone",
};

export const DeclaredPrivate: Story = {
  ...story("declared-private"),
  name: "Verified personal tool",
};
export const DeclaredPrivatePhone: Story = {
  ...story("declared-private", true),
  name: "Verified personal tool on a phone",
};

export const Slow: Story = { ...story("slow"), name: "Slow" };
export const SlowPhone: Story = {
  ...story("slow", true),
  name: "Slow on a phone",
};

export const Offline: Story = { ...story("offline"), name: "Offline" };
export const OfflinePhone: Story = {
  ...story("offline", true),
  name: "Offline on a phone",
};

export const Loading: Story = { ...story("loading"), name: "Loading" };
export const LoadingPhone: Story = {
  ...story("loading", true),
  name: "Loading on a phone",
};

export const Short: Story = { ...story("short"), name: "Short values" };
export const ShortPhone: Story = {
  ...story("short", true),
  name: "Short values on a phone",
};

export const WorstCase: Story = { ...story("worst-case"), name: "WorstCase" };
export const WorstCasePhone: Story = {
  ...story("worst-case", true),
  name: "WorstCase on a phone",
};

export const ChooseTheOrg: Story = {
  ...story("choose-org"),
  name: "Choose the org",
  tags: ["rtl"],
};
export const ChooseTheOrgPhone: Story = {
  ...story("choose-org", true),
  name: "Choose the org on a phone",
  tags: ["rtl"],
};

const chooseWithoutScriptHref =
  "?id=agents-joining--choose-without-script&viewMode=story";

function withoutScript(
  picked?: (typeof consentNamespaces)[number],
): Story["render"] {
  return () => (
    <ConsentView
      state="prompt"
      tool={consentTools.ledger}
      org={picked && { ...picked, initial: picked.letter }}
      request={consentFixture.connect}
      namespacePick={
        picked
          ? undefined
          : {
              options: consentNamespaces,
              value: "",
              onChange: action("Choose namespace"),
              review: true,
            }
      }
      changeNamespaceHref={picked ? chooseWithoutScriptHref : undefined}
      myAgents
      posting={{
        kind: "choose",
        value: "private",
        onChange: action("Choose where it posts"),
      }}
      form={{
        id: "consent",
        action: action("Submit"),
        onSubmit: action("Submit"),
        fields: null,
        native: true,
      }}
      onConfirm={action("Connect")}
      onCancel={action("Cancel")}
    />
  );
}

export const ChooseWithoutScript: Story = {
  ...story("default"),
  name: "Choose the namespace without script",
  tags: ["rtl"],
  render: withoutScript(),
};
export const ChooseWithoutScriptPhone: Story = {
  ...ChooseWithoutScript,
  name: "Choose the namespace without script on a phone",
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const ReviewWithoutScript: Story = {
  ...story("default"),
  name: "Review permissions without script",
  tags: ["rtl"],
  render: withoutScript(consentNamespaces[0]),
  play: async ({ canvas }) => {
    await expect(
      canvas
        .getAllByRole("link")
        .find((link) => link.getAttribute("href") === chooseWithoutScriptHref),
    ).toBeVisible();
    await expect(canvas.queryByRole("combobox")).toBeNull();
  },
};
export const ReviewWithoutScriptPhone: Story = {
  ...ReviewWithoutScript,
  name: "Review permissions without script on a phone",
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
};
