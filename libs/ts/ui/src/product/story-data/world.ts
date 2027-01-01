const harnesses = [
  { id: "claude-code", name: "Claude Code", mark: "claude" },
  { id: "claude-app", name: "Claude", mark: "claude" },
  { id: "codex", name: "Codex", mark: "openai" },
  { id: "chatgpt", name: "ChatGPT", mark: "openai" },
  { id: "cursor", name: "Cursor", mark: "cursor" },
  { id: "gemini-cli", name: "Gemini CLI", mark: "gemini" },
  { id: "copilot-cli", name: "Copilot CLI", mark: "copilot" },
  { id: "devin", name: "Devin", mark: "devin" },
] as const;

type HarnessId = (typeof harnesses)[number]["id"];
type Tint = 1 | 2 | 3;

type Agent = {
  id: string;
  name: string;
  harness: HarnessId;
  vendor: (typeof harnesses)[number]["name"];
  tint: Tint;
  sponsor: string;
  sponsorId: string;
  space: string;
};

type SpaceTile = {
  id: string;
  name: string;
  icon: string;
  tint: Tint;
};

type Space = SpaceTile & { people: number; agents: number; lead?: boolean };

type ArchivedSpace = SpaceTile & {
  archived: string;
  tasks: { key: string; title: string }[];
};

type OrgRole = "Admin" | "Member";
type SignInProvider = "google" | "github" | "password";

type Person = {
  id: string;
  name: string;
  initial: string;
  email: string;
  photo?: string;
  signsInWith?: SignInProvider[];
};

type Membership = { id: string; role: OrgRole; joined: string };

type Token = {
  name: string;
  space?: string;
  scope: string;
  expires: string;
  used: string;
};

type WorstMember = Person & Membership & { agents: number; personal?: string };

const elenaPhoto = new URL("./avatars/elena.svg", import.meta.url).href;
const priyaPhoto = new URL("./avatars/priya.svg", import.meta.url).href;

const me = {
  name: "Elena Ortiz",
  photo: elenaPhoto,
  first: "Elena",
  initial: "E",
  person: "Elena Ortiz",
  email: "elena@rowanfield.example",
  personal: "elena",
};

const pricingPageLoad = {
  unit: "ms",
  direction: "at_most" as const,
  target: 120,
  baseline: 180,
  version: 2,
  readings: [
    {
      at: "2026-11-06T12:00:00Z",
      value: 172,
      unit: "ms",
      source: "Quill",
      independent: false,
      setsState: false,
      version: 1,
    },
    {
      at: "2026-11-08T12:00:00Z",
      value: 166,
      unit: "ms",
      source: "Dana",
      independent: true,
      setsState: false,
      version: 1,
    },
    {
      at: "2026-11-12T12:00:00Z",
      value: 161,
      unit: "ms",
      source: "Quill",
      independent: false,
      setsState: false,
      version: 2,
    },
    {
      at: "2026-11-14T12:00:00Z",
      value: 140,
      unit: "ms",
      source: "Dana",
      independent: true,
      setsState: false,
      version: 2,
    },
    {
      at: "2026-11-16T12:00:00Z",
      value: 118,
      unit: "ms",
      source: "Quill",
      independent: false,
      setsState: false,
      version: 2,
    },
    {
      at: "2026-11-18T12:00:00Z",
      value: 117,
      unit: "ms",
      source: "Elena",
      independent: true,
      setsState: true,
      version: 2,
    },
    {
      at: "2026-11-19T12:00:00Z",
      value: 115,
      unit: "ms",
      source: "Quill",
      independent: false,
      setsState: false,
      version: 2,
    },
  ],
};

const tidewaterPayment = { payee: "Tidewater Print", amount: 1240 };

export const world = {
  today: "Sat Nov 21",
  org: {
    id: "org-demo-1",
    name: "Rowanfield",
    initial: "R",
    slug: "rowanfield",
    people: 42,
    about: "Field-service scheduling software",
    ownPlans: ["Starter", "Crew", "Fleet"],
  },
  me,
  people: [
    {
      id: "elena",
      name: "Elena Ortiz",
      photo: elenaPhoto,
      initial: "E",
      email: me.email,
      signsInWith: ["google", "password"],
    },
    {
      id: "dana",
      name: "Dana Brooks",
      initial: "D",
      email: "dana@rowanfield.example",
    },
    {
      id: "priya",
      name: "Priya Nair",
      photo: priyaPhoto,
      initial: "P",
      email: "priya@rowanfield.example",
      signsInWith: ["github"],
    },
    {
      id: "miles",
      name: "Miles Carter",
      initial: "M",
      email: "miles@rowanfield.example",
    },
    {
      id: "alex",
      name: "Alex Novak",
      initial: "A",
      email: "alex@rowanfield.example",
    },
    {
      id: "jordan",
      name: "Jordan Ellis",
      initial: "J",
      email: "jordan@rowanfield.example",
    },
  ] satisfies Person[],
  members: [
    { id: "jordan", role: "Admin", joined: "Feb 3" },
    { id: "alex", role: "Admin", joined: "Feb 3" },
    { id: "elena", role: "Member", joined: "Mar 14" },
    { id: "miles", role: "Member", joined: "Apr 2" },
    { id: "priya", role: "Member", joined: "Apr 9" },
    { id: "dana", role: "Member", joined: "Jun 5" },
  ] satisfies Membership[],
  signIn: {
    last: "3 h ago",
    methods: { password: "Oct 2", linked: { google: me.email, github: null } },
  },
  twoStep: {
    since: "Sep 4",
    codesLeft: 8,
    backupCodes: [
      "4f7k-2m9q",
      "8d3h-7c1x",
      "b6t2-9w4e",
      "3n8r-5j6v",
      "q2x7-8p4m",
      "7h5c-1k9d",
      "m3e8-6v2t",
      "9r4w-2b7n",
      "k8j3-5x1q",
      "2p6m-7d9h",
    ],
  },
  tokens: [
    { name: "ci-export", scope: "read", expires: "Dec 18", used: "2 h ago" },
    {
      name: "ops-digest",
      space: "research",
      scope: "read",
      expires: "Jan 2",
      used: "1 d ago",
    },
  ] satisfies Token[],
  newToken: {
    name: "weekly-report",
    scope: "read",
    expires: "Dec 21",
    value: "lbt_7Kq2mX9vR4nP8wZ3sT6yB1cF5hJ0dGa2Lk",
  },
  slugs: {
    taken: [
      "rowanfield-co",
      "rowanfield-inc",
      "rowanfield-hq",
      "northwind",
      "pinecrest",
      "elena-ortiz",
    ],
    reserved: [
      "home",
      "inbox",
      "feed",
      "agents",
      "settings",
      "login",
      "api",
      "pricing",
      "account",
      "account-deleted",
      "invitations",
      "notifications",
      "sign-in",
      "sign-up",
      "forgot-password",
      "auth",
      "privacy",
      "terms",
    ],
  },
  worstCase: {
    spaceName:
      "Refunds for partner orders shipped outside the EU before the holiday cutoff",
    longNonLatinName: "Александра Вишневская-Ковальчик",
    org: {
      name: "Northwind Industries Holdings International",
      initial: "N",
      slug: "northwind-industries-holdings-international",
      members: 1284,
    },
    long: {
      id: "aleksandra",
      name: "Aleksandra Wiśniewska-Kowalczyk",
      initial: "A",
      email: "aleksandra.wisniewska-kowalczyk@northwind-industries.example.com",
      personal: "aleksandra-wisniewska-kowalczyk",
      role: "Admin",
      joined: "Nov 20",
      agents: 1,
      signsInWith: ["google", "github", "password"],
    },
    short: {
      id: "al",
      name: "Al",
      initial: "A",
      email: "al@rowanfield.example",
      role: "Admin",
      joined: "Nov 21",
      agents: 0,
    },
    nonLatin: {
      id: "xiaoming",
      name: "王小明",
      initial: "王",
      email: "xiaoming@rowanfield.example",
      role: "Member",
      joined: "Oct 30",
      agents: 41,
      signsInWith: ["password"],
    },
    agent: {
      id: "reconciler",
      name: "Accounts-Payable-Reconciler-West",
      harness: "codex",
      tint: 2,
    },
    token: {
      name: "accounts-payable-reconciler-west-nightly",
      scope: "read and write",
      value: "lbt_7Kq2mX9vR4nP8wZ3sT6yB1cF5hJ0dGa2LkQe4Wn9xTr2",
    },
  } satisfies {
    org: { name: string; initial: string; slug: string; members: number };
    long: WorstMember;
    short: WorstMember;
    nonLatin: WorstMember;
    longNonLatinName: string;
    spaceName: string;
    agent: Pick<Agent, "id" | "name" | "harness" | "tint">;
    token: { name: string; scope: string; value: string };
  },
  harnesses,
  agents: [
    {
      id: "scout",
      name: "Scout",
      harness: "cursor",
      vendor: "Cursor",
      tint: 2,
      sponsor: "Alex Novak",
      sponsorId: "alex",
      space: "ops",
    },
    {
      id: "harbor",
      name: "Harbor",
      harness: "claude-app",
      vendor: "Claude",
      tint: 2,
      sponsor: "Miles Carter",
      sponsorId: "miles",
      space: "crew",
    },
    {
      id: "quill",
      name: "Quill",
      harness: "codex",
      vendor: "Codex",
      tint: 1,
      sponsor: "Priya Nair",
      sponsorId: "priya",
      space: "crew",
    },
    {
      id: "tide",
      name: "Tide",
      harness: "claude-code",
      vendor: "Claude Code",
      tint: 3,
      sponsor: "Miles Carter",
      sponsorId: "miles",
      space: "research",
    },
    {
      id: "lark",
      name: "Lark",
      harness: "chatgpt",
      vendor: "ChatGPT",
      tint: 1,
      sponsor: "Elena Ortiz",
      sponsorId: "elena",
      space: "crew",
    },
  ] satisfies Agent[],
  spaces: [
    {
      id: "research",
      name: "Customer research",
      icon: "coins",
      tint: 2,
      people: 12,
      agents: 1,
      lead: true,
    },
    {
      id: "ops",
      name: "Ops & support",
      icon: "wrench",
      tint: 3,
      people: 6,
      agents: 1,
    },
    {
      id: "crew",
      name: "Crew launch",
      icon: "tag",
      tint: 1,
      people: 4,
      agents: 3,
      lead: true,
    },
  ] satisfies Space[],
  goals: [
    {
      id: "gid-crew-launch",
      key: "G-1",
      name: "Crew launch",
      space: "crew",
      owner: "Elena Ortiz",
      ownerId: "elena",
      agent: "Harbor",
      agentId: "harbor",
      state: "off" as const,
      passed: 0,
      says: 1,
      total: 3,
      due: "Dec 10",
      budget: { used: 235, cap: 350 },
      checks: [
        {
          key: "C-1",
          text: "Plan limits match the shipped plan sheet",
          state: "failed" as const,
          proof: "the Crew plan sheet",
          by: "Priya Nair",
          when: "Nov 20",
        },
        {
          key: "C-2",
          text: "Eight launch assets checked",
          state: "says" as const,
          proof: "the launch asset checklist",
          by: "Harbor",
          when: "Nov 19",
        },
        {
          key: "C-3",
          text: "Clear for non-technical buyers",
          state: "unchecked" as const,
          proof: "the FAQ and launch emails",
          judgment: { decider: "Elena Ortiz", evidence: [] },
        },
      ],
    },
    {
      id: "gid-ops-first",
      key: "G-6",
      name: "Vendor payments",
      space: "ops",
      owner: "Alex Novak",
      ownerId: "alex",
      agent: "Scout",
      agentId: "scout",
      state: "risk" as const,
      passed: 2,
      says: 0,
      total: 5,
      due: "Dec 5",
      budget: { used: 310, cap: 400 },
      reason: "78% of budget spent, 60% of time gone",
      update: "Update missing · due Nov 20 from Scout",
      checks: [
        {
          key: "C-1",
          text: "Vendor list is current",
          state: "passed" as const,
          proof: "Vendor list in Knowledge",
          by: "Dana Brooks",
          when: "Nov 6",
        },
        {
          key: "C-2",
          text: "October invoices matched",
          state: "passed" as const,
          proof: "the match report",
          by: "Dana Brooks",
          when: "Nov 12",
        },
        {
          key: "C-3",
          text: "November invoices matched",
          state: "unchecked" as const,
          proof: "the match report",
        },
        {
          key: "C-4",
          text: "Payment batch approved",
          state: "unchecked" as const,
          proof: "Dana's approval",
        },
        {
          key: "C-5",
          text: "Payments sent",
          state: "unchecked" as const,
          proof: "the bank export",
        },
      ],
    },
    {
      id: "gid-crew-pricing-target",
      key: "G-4",
      name: "Crew pricing page",
      space: "crew",
      owner: "Miles Carter",
      ownerId: "miles",
      agent: "Quill",
      agentId: "quill",
      state: "risk" as const,
      passed: 2,
      says: 1,
      total: 5,
      due: "Dec 10",
      budget: { used: 96, cap: 200 },
      checks: [
        {
          key: "C-1",
          text: "One discount rule per plan",
          state: "passed" as const,
          proof: "pricing-sheet.csv",
          by: "Priya Nair",
          when: "Nov 15",
        },
        {
          key: "C-2",
          text: "Old coupons retired",
          state: "says" as const,
          proof: "the coupon export",
          by: "Quill",
          when: "Nov 20",
        },
        {
          key: "C-3",
          text: "Pricing page matches the rules",
          state: "unchecked" as const,
          proof: "a page check",
        },
        {
          key: "C-4",
          text: "Pricing page load",
          state: "passed" as const,
          proof: "a page load trace",
          by: "Elena Ortiz",
          when: "Nov 18",
          target: pricingPageLoad,
        },
        {
          key: "C-5",
          text: "Pricing page copy is ready to publish",
          state: "unchecked" as const,
          proof: "the page draft",
          judgment: {
            decider: "Dana Brooks",
            evidence: [{ by: "Quill", ready: true, when: "Nov 20" }],
          },
        },
      ],
    },
    {
      id: "gid-research-customer-stories",
      key: "G-2",
      name: "Q4 customer stories",
      space: "research",
      owner: "Elena Ortiz",
      ownerId: "elena",
      agent: "Tide",
      agentId: "tide",
      state: "on" as const,
      passed: 1,
      says: 1,
      total: 3,
      due: "Dec 5",
      budget: { used: 63, cap: 150 },
      checks: [
        {
          key: "C-1",
          text: "Story customers agreed to take part",
          state: "passed" as const,
          proof: "the interview list",
          by: "Miles Carter",
          when: "Nov 14",
        },
        {
          key: "C-2",
          text: "Every quote matches the interview notes",
          state: "says" as const,
          proof: "the interview notes",
          by: "Tide",
          when: "Nov 17",
        },
        {
          key: "C-3",
          text: "Three drafts cleared by customers",
          state: "unchecked" as const,
          proof: "the approval emails",
        },
      ],
    },
    {
      id: "gid-research-done",
      key: "G-3",
      name: "Customer interview round",
      space: "research",
      owner: "Miles Carter",
      ownerId: "miles",
      agent: "Tide",
      agentId: "tide",
      state: "achieved" as const,
      achievedOn: "2026-11-19",
      passed: 3,
      says: 0,
      total: 3,
      due: "Nov 19",
      checks: [
        {
          key: "C-1",
          text: "Nine dispatch teams agreed to take part",
          state: "passed" as const,
          proof: "the interview list",
          by: "Miles Carter",
          when: "Nov 9",
        },
        {
          key: "C-2",
          text: "Nine customer interviews held",
          state: "passed" as const,
          proof: "the interview notes",
          by: "Miles Carter",
          when: "Nov 18",
        },
        {
          key: "C-3",
          text: "Findings shared with the launch team",
          state: "passed" as const,
          proof: "the interview summary",
          by: "Miles Carter",
          when: "Nov 19",
        },
      ],
    },
    {
      id: "gid-crew-webinar",
      key: "G-5",
      name: "Crew launch webinar",
      space: "crew",
      owner: "Miles Carter",
      ownerId: "miles",
      agent: "Harbor",
      agentId: "harbor",
      state: "on" as const,
      passed: 2,
      says: 1,
      total: 3,
      due: "Dec 8",
      checks: [
        {
          key: "C-1",
          text: "Speakers confirmed",
          state: "passed" as const,
          proof: "the run sheet",
          by: "Miles Carter",
          when: "Nov 12",
        },
        {
          key: "C-2",
          text: "Demo follows a dispatcher's day",
          state: "passed" as const,
          proof: "the demo outline",
          by: "Priya Nair",
          when: "Nov 16",
        },
        {
          key: "C-3",
          text: "Q&A matches the Crew plan sheet",
          state: "says" as const,
          proof: "the webinar FAQ",
          by: "Harbor",
          when: "Nov 20",
        },
      ],
    },
  ],
  tasks: [
    {
      id: "task-demo-refund-order",
      key: "T-41",
      title: "Refunds batch 3",
      agent: "Harbor",
      space: "ops",
      state: "Working" as const,
      now: "Matched 18 of 24 orders",
      age: "4 min",
    },
    {
      id: "task-demo-tidewater-invoice",
      key: "T-38",
      title: "Tidewater invoice",
      agent: "Scout",
      space: "ops",
      state: "Waiting" as const,
      now: "Waiting on Dana for approval",
      age: "2 h",
    },
    {
      id: "task-demo-merge-discount-rules",
      key: "T-44",
      title: "Merge discount rules",
      agent: "Quill",
      space: "crew",
      state: "Done" as const,
      now: "Merged into one rule",
      age: "3 h",
    },
    {
      id: "task-demo-crew-launch-preview",
      key: "T-29",
      title: "Crew launch preview",
      agent: "Harbor",
      space: "crew",
      state: "Failed" as const,
      now: "Can't open crew-launch-preview.key",
      age: "1 d",
    },
    {
      id: "task-demo-supplier-list",
      key: "T-45",
      title: "Supplier list",
      agent: "Scout",
      space: "ops",
      state: "Planned" as const,
      now: "Starts Monday",
      age: "",
    },
    {
      id: "task-demo-support-macros",
      key: "T-46",
      title: "Support macros",
      agent: "Tide",
      space: "ops",
      state: "Quiet" as const,
      now: "Quiet for 6 h",
      age: "6 h",
    },
    {
      id: "task-demo-interview-follow-up",
      key: "T-47",
      title: "Interview follow-up emails",
      agent: "Harbor",
      space: "research",
      state: "Working" as const,
      now: "Sent 9 of 14",
      age: "20 min",
      goal: "Q4 customer stories",
    },
    {
      id: "task-demo-story-review-calls",
      key: "T-48",
      title: "Book story review calls",
      agent: "Harbor",
      space: "research",
      state: "Waiting" as const,
      now: "Waiting on Miles: which customers go first?",
      age: "3 h",
      goal: "Q4 customer stories",
    },
    {
      id: "task-demo-crew-faq",
      key: "T-19",
      title: "Crew FAQ and emails",
      agent: "Harbor",
      space: "crew",
      state: "To review" as const,
      now: "The FAQ and both launch emails match the Crew plan sheet.",
      version: 2,
      files: ["Crew FAQ", "Launch email", "Fleet email"],
      age: "1 d",
      goal: "Crew launch",
    },
    {
      id: "task-demo-launch-week-summary",
      key: "T-51",
      title: "Launch week summary",
      agent: "Lark",
      space: "crew",
      state: "Delivered" as const,
      now: "Delivered to Elena · no review asked",
      age: "2 d",
      goal: "Crew launch",
    },
    {
      id: "task-demo-crew-rule-support",
      key: "T-89",
      title: "Crew Rule support example",
      agent: "Quill",
      space: "crew",
      state: "Waiting" as const,
      now: "Waiting on Elena for the FAQ’s use of the Crew Rule",
      age: "25 min",
      goal: "Crew launch",
    },
    {
      id: "task-demo-launch-schedule",
      key: "T-22",
      title: "Launch email schedule",
      agent: "Harbor",
      space: "crew",
      state: "Waiting" as const,
      now: "Waiting on Elena for the send date",
      age: "14 h",
      goal: "Crew launch",
    },
    {
      id: "task-demo-help-center-draft",
      key: "T-53",
      title: "Help center page",
      agent: "Harbor",
      space: "crew",
      state: "Working" as const,
      now: "Writing how to change plans",
      age: "1 h 25 min",
      goal: "Crew launch",
    },
  ],
  requests: [
    {
      id: "r1",
      kind: "Approval" as const,
      agent: "Scout",
      space: "ops",
      payment: tidewaterPayment,
      q: `Pay ${tidewaterPayment.payee} for October?`,
      fig: new Intl.NumberFormat("en-US", {
        style: "currency",
        currency: "USD",
        maximumFractionDigits: 0,
      }).format(tidewaterPayment.amount),
      age: "2 h",
      options: ["Approve", "Decline"],
    },
    {
      id: "r2",
      kind: "Question" as const,
      agent: "Harbor",
      space: "ops",
      q: "Refund order #4821 in full?",
      fig: "$640",
      age: "1 d",
      blocking: true,
      options: ["Refund $640", "Refund $320", "Write my own answer"],
      task: "T-41",
      why: "It's $640, over the $500 refund cap.",
      meanwhile: "Matching the other orders",
      fallback:
        "If no answer by 5:00 PM, I'll skip #4821 and list it under Open.",
    },
    {
      id: "r3",
      kind: "Review" as const,
      agent: "Quill",
      space: "crew",
      q: "Merge the two discount rules into one",
      fig: "",
      age: "3 h",
      options: ["Accept", "Send back"],
    },
    {
      id: "r4",
      kind: "Goal decision" as const,
      agent: "Harbor",
      space: "crew",
      q: "Move the Crew launch deadline to Dec 12?",
      fig: "",
      age: "5 h",
      options: ["Approve", "Keep Dec 10"],
      goal: "Crew launch",
      change: {
        due: ["Dec 10", "Dec 12"],
        adds: "C-4 Support has the launch FAQ",
      },
      why: "Support asked for two days to read the launch FAQ.",
    },
    {
      id: "r5",
      kind: "Approval" as const,
      agent: "Scout",
      space: "ops",
      q: "Pay Northwind Freight for November?",
      fig: "$380",
      age: "6 h",
      options: ["Approve", "Decline"],
    },
    {
      id: "r6",
      kind: "Question" as const,
      agent: "Quill",
      space: "crew",
      q: "Keep the student discount at 20%?",
      fig: "",
      age: "1 d",
      options: ["Keep 20%", "Lower to 15%", "Write my own answer"],
    },
    {
      id: "r7",
      kind: "Review" as const,
      agent: "Harbor",
      space: "ops",
      q: "Send the new refund macro to support?",
      fig: "",
      age: "8 h",
      options: ["Accept", "Send back"],
    },
    {
      id: "r8",
      kind: "Approval" as const,
      agent: "Tide",
      space: "research",
      q: "Schedule six dispatch teams for the next interview round?",
      fig: "",
      age: "2 d",
      options: ["Approve", "Decline"],
    },
    {
      id: "r14",
      kind: "Question" as const,
      agent: "Harbor",
      space: "crew",
      q: "Send the launch email to Starter customers on Dec 10 or Dec 12?",
      fig: "",
      age: "14 h",
      blocking: true,
      options: ["Dec 10", "Dec 12"],
      task: "T-22",
      why: "The launch email schedule needs a send date.",
      meanwhile: "Drafting the Fleet email",
      fallback: "I’ll leave the send date open until you answer.",
    },
    {
      id: "r15",
      kind: "Approval" as const,
      agent: "Quill",
      space: "crew",
      q: "Add the Rule “Crew: up to 25 users; phone support is Fleet-only”?",
      fig: "",
      age: "20 h",
      options: ["Approve", "Decline"],
    },
  ],
  knowledge: [
    {
      id: "refund-policy",
      title: "Refund policy",
      space: "ops",
      path: "policies/refunds/refund-policy",
      by: "Harbor",
      updated: "2 h",
      state: "To review" as const,
    },
    {
      id: "vendor-list",
      title: "Vendor list",
      space: "ops",
      path: "vendor-list",
      by: "Dana Brooks",
      updated: "Nov 14",
      state: "Current" as const,
    },
    {
      id: "crew-plan-limits",
      title: "Crew plan limits",
      space: "crew",
      path: "pricing/crew-plan-limits",
      by: "Quill",
      updated: "1 d",
      state: "Draft" as const,
    },
    {
      id: "interviewer-checklist",
      title: "Interviewer checklist",
      space: "research",
      path: "interviewer-checklist",
      by: "Miles Carter",
      updated: "Nov 3",
      state: "Stale" as const,
    },
  ],
  files: [
    {
      id: "tidewater-invoice",
      name: "tidewater-invoice-oct.pdf",
      space: "ops",
      directory: "files/T-38",
      kind: "PDF" as const,
      size: "184 KB",
      by: "Scout",
      age: "2 h",
    },
    {
      id: "q4-forecast",
      name: "Q4-forecast.xlsx",
      space: "ops",
      directory: "files/T-103",
      kind: "Sheet" as const,
      size: "1.2 MB",
      by: "Dana Brooks",
      age: "1 d",
    },
    {
      id: "crew-launch-preview",
      name: "crew-launch-preview.key",
      space: "crew",
      directory: "files/T-29",
      kind: "Keynote" as const,
      size: "38 MB",
      by: "Miles Carter",
      age: "3 d",
    },
    {
      id: "pricing-sheet",
      name: "pricing-sheet.csv",
      space: "crew",
      directory: "files/T-44",
      kind: "CSV" as const,
      size: "22 KB",
      by: "Quill",
      age: "3 h",
    },
    {
      id: "refund-policy",
      name: "refund-policy.md",
      space: "ops",
      directory: "knowledge/policies/refunds/refund-policy/files",
      kind: "Markdown" as const,
      size: "6 KB",
      by: "Harbor",
      age: "2 h",
    },
    {
      id: "rowanfield-logo",
      name: "rowanfield-logo.png",
      space: "crew",
      directory: "goals/G-1/checks/C-2/files",
      kind: "Image" as const,
      size: "48 KB",
      by: "Alex Novak",
      age: "Nov 2",
    },
  ],
  spend: [
    22.4, 31.2, 18.9, 27.5, 35.1, 12.3, 9.8, 29.6, 33.4, 41.2, 26.7, 30.5, 24.9,
    38.1,
  ].map((v, i) => ({ v, d: `Nov ${String(8 + i)}` })),
  storage: {
    usedGb: 200,
    limitGb: 500,
    parts: [
      { id: "current", label: "Current files here", gb: 120 },
      { id: "versions", label: "Older versions here", gb: 45 },
      { id: "evidence", label: "Evidence copies here", gb: 20 },
      { id: "other", label: "Other spaces", gb: 15 },
    ],
    longNameParts: [
      {
        id: "current",
        label: "Current files for international payment reconciliation",
        gb: 120,
      },
      {
        id: "versions",
        label: "Older versions of the consolidated vendor payment ledger",
        gb: 45,
      },
      {
        id: "evidence",
        label: "Evidence copies for regional invoice exception reviews",
        gb: 20,
      },
      { id: "other", label: "Other spaces", gb: 15 },
    ],
  } as const,
  totals: {
    spaces: 3,
    archived: 1,
    goals: 6,
    tasks: 13,
    entries: 14,
    files: 412,
    members: 42,
    agents: 5,
  },
  archivedSpaces: [
    {
      id: "fall-webinars",
      name: "Fall webinars",
      icon: "flag",
      tint: 1,
      archived: "Nov 2",
      tasks: [{ key: "T-12", title: "Launch checklist" }],
    },
  ] satisfies ArchivedSpace[],
  // T-12 occurs in both spaces so search can show duplicate keys.
  olderTasks: [
    {
      key: "T-12",
      title: "Trial customer calls",
      agent: "Scout",
      space: "research",
      state: "Done" as const,
      age: "Oct 14",
    },
  ],
  searchExamples: {
    nonLatinTask: {
      key: "T-102",
      title: "顧客インタビューの計画",
      space: "research",
    },
    forecastTask: {
      key: "T-103",
      title: "Q4 forecast",
      space: "ops",
    },
  },
  waitingOnOthers: [
    {
      id: "o1",
      kind: "Approval" as const,
      agent: "Harbor",
      who: "Dana Brooks",
      space: "ops",
      q: "Refund order #4790 for $210?",
      fig: "$210",
      age: "2 d",
      blocking: true,
    },
    {
      id: "o2",
      kind: "Approval" as const,
      agent: "Tide",
      who: "Dana Brooks",
      space: "ops",
      q: "Add two support agents for December?",
      fig: "$96",
      age: "5 h",
    },
    {
      id: "o3",
      kind: "Question" as const,
      agent: "Harbor",
      who: "Miles Carter",
      space: "research",
      q: "Which customers go first?",
      fig: "",
      age: "3 h",
      task: "T-48",
    },
    {
      id: "o4",
      recordId: "request-demo-pricing-order",
      whoId: "priya",
      kind: "Question" as const,
      agent: "Quill",
      who: "Priya Nair",
      space: "crew",
      q: "Show yearly prices first?",
      fig: "",
      age: "5 h",
    },
    {
      id: "o5",
      kind: "Review" as const,
      agent: "Tide",
      who: "Miles Carter",
      space: "ops",
      q: "Review the new support macros",
      fig: "",
      age: "1 d",
    },
  ],
  askedByElena: [
    {
      id: "s1",
      kind: "Approval" as const,
      who: "Dana Brooks",
      space: "ops",
      q: "Approve the Q4 forecast?",
      age: "2 d",
    },
    {
      id: "s2",
      kind: "Review" as const,
      who: "Miles Carter",
      space: "research",
      q: "Check the supplier list?",
      age: "6 h",
    },
  ],
  commentAuthor: {
    id: "maya",
    name: "Maya Chen",
    initial: "M",
    email: "maya@rowanfield.example",
  } satisfies Person,
  comments: [
    {
      on: "T-44",
      by: "Priya Nair",
      age: "2 h",
      text: "Does the merged rule keep the student discount?",
    },
    {
      on: "T-44",
      by: "Dana Brooks",
      age: "1 h",
      text: "Yes, line 3. @Priya see Crew launch › Discounts.",
    },
    {
      on: "T-44",
      by: "Elena Ortiz",
      age: "40 min",
      text: "Thanks, that settles it.",
    },
  ],
};

export function agent(nameOrId: string) {
  return world.agents.find(
    (record) => record.name === nameOrId || record.id === nameOrId,
  );
}

export function space(nameOrId: string) {
  return world.spaces.find(
    (record) => record.name === nameOrId || record.id === nameOrId,
  );
}

/** A goal's check counts, with `failed` counted from its checks. */
export function goalChecks(goal: {
  passed: number;
  says: number;
  total: number;
  checks: readonly { state: string }[];
}) {
  return {
    passed: goal.passed,
    says: goal.says,
    failed: goal.checks.filter(({ state }) => state === "failed").length,
    total: goal.total,
  };
}

export function person(nameOrId: string): Person | undefined {
  return world.people.find(
    (record) => record.name === nameOrId || record.id === nameOrId,
  );
}

/** A person with their organization role and join date. */
export function member(id: string) {
  const membership = world.members.find((record) => record.id === id);
  const who = world.people.find((record) => record.id === id);
  if (!membership || !who) return undefined;
  const { name, initial } = who;
  return { ...membership, name, initial };
}

type PageLoadReading = (typeof pricingPageLoad.readings)[number];

const readingDay = (date: string) => `2026-${date}T12:00:00Z`;
const pageLoadReadings: readonly PageLoadReading[] = pricingPageLoad.readings;
const unsetReadings = (readings: readonly PageLoadReading[]) =>
  readings.map((reading) => ({ ...reading, setsState: false }));

const dailySources = ["Quill", "Quill", "Dana", "Quill", "Elena"] as const;
const dailyDrift = [0, 5, -3, 2, -4, 1];
const claimDrift = [0, 2, -3, 1, -2, 3];
const daysBeforeNov21 = (days: number) =>
  new Date(Date.UTC(2026, 10, 21 - days, 12)).toISOString();

function dailyPageLoads(count: number) {
  const readings = Array.from({ length: count }, (_, index) => {
    const source = dailySources[index % dailySources.length] ?? "Quill";
    return {
      at: daysBeforeNov21(count - 1 - index),
      value: Math.round(
        176 -
          (index * 62) / count +
          (dailyDrift[index % dailyDrift.length] ?? 0),
      ),
      unit: "ms",
      source,
      independent: source !== "Quill",
      setsState: false,
      version: pricingPageLoad.version,
    };
  });
  const setter = readings.findLastIndex((reading) => reading.independent);
  return readings.map((reading, index) => ({
    ...reading,
    setsState: index === setter,
  }));
}

function passThenClaims(claims: number) {
  const before = [150, 141, 135, 128, 124, 122].map((value, index) => ({
    value,
    source: index % 2 === 1 ? "Dana" : "Quill",
    independent: index % 2 === 1,
  }));
  const pass = { value: 117, source: "Dana", independent: true };
  const after = Array.from({ length: claims }, (_, index) => ({
    value: 116 + (claimDrift[index % claimDrift.length] ?? 0),
    unit: "ms",
    source: "Quill",
    independent: false,
  }));
  return [...before, pass, ...after].map((reading, index, readings) => ({
    ...reading,
    unit: "ms",
    at: daysBeforeNov21(readings.length - 1 - index),
    setsState: index === before.length,
    version: pricingPageLoad.version,
  }));
}

const hundredTwelve = dailyPageLoads(112);
const passedEarly = passThenClaims(104);
const earlyPass = passedEarly.filter((reading) => reading.setsState);

/** Crew pricing page's C-4 readings, arranged for each state its figure shows. */
export const pageLoadReadingSets = {
  all: pageLoadReadings,
  independent: pageLoadReadings.filter((reading) => reading.independent),
  claimed: pageLoadReadings
    .filter(
      (reading) => !reading.independent && reading.at !== readingDay("11-12"),
    )
    .map((reading) => ({
      ...reading,
      setsState: reading.at === readingDay("11-19"),
    })),
  met: pageLoadReadings.filter((reading) => reading.at !== readingDay("11-19")),
  regression: [
    ...unsetReadings(pageLoadReadings),
    {
      at: readingDay("11-20"),
      value: 131,
      unit: "ms",
      source: "Dana",
      independent: true,
      setsState: true,
      version: 2,
    },
  ],
  single: [
    {
      at: readingDay("11-14"),
      value: 140,
      unit: "ms",
      source: "Dana",
      independent: true,
      setsState: true,
      version: 2,
    },
  ],
  /** Quill's claim recorded at the same time as Elena's check that sets the state. */
  sameTime: [
    ...pageLoadReadings,
    {
      at: readingDay("11-18"),
      value: 117,
      unit: "ms",
      source: "Quill",
      independent: false,
      setsState: false,
      version: 2,
    },
  ],
  /** Quill's claim recorded 40 seconds after Elena's check that sets the state. */
  nearTime: [
    ...pageLoadReadings,
    {
      at: "2026-11-18T12:00:40Z",
      value: 117,
      unit: "ms",
      source: "Quill",
      independent: false,
      setsState: false,
      version: 2,
    },
  ],
  /** Version 1 recorded in ms; the current version 2 records in s. */
  otherUnit: {
    unit: "s",
    target: 0.12,
    baseline: 0.18,
    readings: [
      ...pageLoadReadings
        .filter((reading) => reading.version === 1)
        .map((reading) => ({ ...reading, setsState: false })),
      {
        at: readingDay("11-14"),
        value: 0.14,
        unit: "s",
        source: "Dana",
        independent: true,
        setsState: false,
        version: 2,
      },
      {
        at: readingDay("11-16"),
        value: 0.118,
        unit: "s",
        source: "Quill",
        independent: false,
        setsState: false,
        version: 2,
      },
      {
        at: readingDay("11-18"),
        value: 0.117,
        unit: "s",
        source: "Elena",
        independent: true,
        setsState: true,
        version: 2,
      },
    ],
  },
  forty: dailyPageLoads(40),
  /** The latest 100 of 112 readings, as a figure carries them, with the 12 older ones left out. */
  latestHundred: {
    readings: hundredTwelve.slice(-100),
    leftOut: hundredTwelve.length - 100,
  },
  /** An independent pass before 104 claimed readings: the figure keeps the pass beside the latest 100 and counts the other 10. */
  passBeforeLatestHundred: {
    readings: [...earlyPass, ...passedEarly.slice(-100)],
    leftOut: passedEarly.length - 100 - earlyPass.length,
  },
};

/** A target check with a long unit, read at least as high as its target. */
export const pricingThroughput = {
  name: "Pricing API throughput",
  unit: "requests per minute",
  direction: "at_least" as const,
  target: 1200,
  baseline: 800,
  version: 1,
  readings: [
    { date: "11-10", value: 860, source: "Quill", independent: false },
    { date: "11-12", value: 940, source: "Dana", independent: true },
    { date: "11-16", value: 1150, source: "Quill", independent: false },
    { date: "11-18", value: 1240, source: "Elena", independent: true },
    { date: "11-19", value: 1260, source: "Quill", independent: false },
  ].map(({ date, ...reading }) => ({
    ...reading,
    unit: "requests per minute",
    at: readingDay(date),
    setsState: date === "11-18",
    version: 1,
  })),
};

export { taskFileMedia } from "./task-file-media";
export {
  brokenStoryLogo,
  storyLogos as orgLogos,
} from "../../primitives/tile/story-logos";
