import { money } from "../views/spaces/goals/goal-page/goal-model";
import { world } from "@lorebay/ui/story-data";
import type { SavedGoalTerms } from "./goal-findings";
import { octoberPrintGate } from "./inbox";

export type RecordedWords =
  { text: string; inferred?: true } | { quote: string; author: string };

type RecordedCheck = {
  id: string;
  wording: RecordedWords;
  evidence?: RecordedWords;
};

export type RecordedProposal = {
  id: string;
  key: string;
  title: string;
  owner: string;
  ownerId: string;
  asker: string;
  askerId: string;
  age: string;
  minutes: number;
  requestId: string;
  question: string;
  budget?: { limit: number; words: RecordedWords };
  gate?: RecordedWords;
  checks: readonly RecordedCheck[];
  due?: { date: string; inferred?: true };
  cadence?: RecordedWords;
  outcome: RecordedWords;
  constraints?: RecordedWords;
};

export function proposalWords(words: RecordedWords) {
  return "quote" in words ? words.quote : words.text;
}

export function proposalCheckProof(proposal: RecordedProposal, id: string) {
  const evidence = proposal.checks.find((check) => check.id === id)?.evidence;
  return evidence ? proposalWords(evidence) : undefined;
}

export function proposalWithDraft(
  proposal: RecordedProposal,
  draft: SavedGoalTerms,
): RecordedProposal {
  function ownerWords(text: string, previous?: RecordedWords): RecordedWords {
    return previous && proposalWords(previous) === text
      ? previous
      : { quote: text, author: proposal.owner };
  }

  return {
    ...proposal,
    title: draft.title,
    budget:
      draft.budget === null
        ? undefined
        : draft.budget === proposal.budget?.limit
          ? proposal.budget
          : { limit: draft.budget, words: { text: money("en", draft.budget) } },
    checks: draft.checks.map(({ wording, proof }, index) => {
      const id = draft.checkRecords?.[index]?.id ?? `C-${String(index + 1)}`;
      const previous = proposal.checks.find((check) => check.id === id);
      return {
        id,
        wording: ownerWords(wording, previous?.wording),
        evidence: proof ? ownerWords(proof, previous?.evidence) : undefined,
      };
    }),
    due: draft.due === proposal.due?.date ? proposal.due : { date: draft.due },
    cadence:
      !proposal.cadence && draft.cadence === "Weekly"
        ? undefined
        : ownerWords(draft.cadence, proposal.cadence),
    outcome: ownerWords(draft.outcome, proposal.outcome),
    constraints: draft.constraints
      ? ownerWords(draft.constraints, proposal.constraints)
      : undefined,
  };
}

export const launchProposal: RecordedProposal = {
  id: "gid-crew-launch-proposal",
  key: "G-1",
  title: "Crew launch",
  owner: world.me.name,
  ownerId: world.me.personal,
  asker: "Harbor",
  askerId: "harbor",
  age: "2 h",
  minutes: 120,
  requestId: "proposal",
  question: "Make this a goal?",
  budget: {
    limit: 350,
    words: { quote: "Keep it under $350", author: world.me.name },
  },
  gate: { text: octoberPrintGate, inferred: true },
  checks: [
    {
      id: "C-1",
      wording: {
        text: "Plan limits match the shipped plan sheet",
        inferred: true,
      },
      evidence: { text: "the Crew plan sheet", inferred: true },
    },
    {
      id: "C-2",
      wording: { text: "Eight launch assets checked", inferred: true },
      evidence: { text: "the launch asset checklist", inferred: true },
    },
    {
      id: "C-3",
      wording: { text: "Clear for non-technical buyers", inferred: true },
      evidence: { text: "the FAQ and launch emails", inferred: true },
    },
  ],
  due: { date: "2026-12-10", inferred: true },
  cadence: { text: "Weekly", inferred: true },
  outcome: {
    text: "Launch the Crew with a plan sheet, FAQ and emails that help buyers choose the right plan.",
    inferred: true,
  },
  constraints: { text: "Use the published Crew plan limits.", inferred: true },
};

export const crewProposals: readonly RecordedProposal[] = [
  {
    id: "gid-crew-proposal-feedback",
    key: "G-15",
    title: "Collect launch feedback",
    owner: world.me.name,
    ownerId: world.me.personal,
    asker: "Lark",
    askerId: "lark",
    age: "2 h",
    minutes: 120,
    requestId: "R-51",
    question: "Make this a goal?",
    due: { date: "2026-12-15", inferred: true },
    checks: [
      {
        id: "C-1",
        wording: { text: "Review the launch evidence", inferred: true },
        evidence: { text: "the Support feedback notes", inferred: true },
      },
      {
        id: "C-2",
        wording: { text: "Confirm the latest results", inferred: true },
        evidence: { text: "the latest feedback summary", inferred: true },
      },
      {
        id: "C-3",
        wording: { text: "Share the approved material", inferred: true },
        evidence: { text: "the shared summary's link", inferred: true },
      },
    ],
    outcome: {
      text: "Collect and share first-week launch feedback from Support.",
      inferred: true,
    },
  },
  {
    id: "gid-crew-proposal-partner-survey",
    key: "G-19",
    title: "Draft the partner launch survey",
    owner: "Priya Nair",
    ownerId: "priya",
    asker: "Quill",
    askerId: "quill",
    age: "4 h",
    minutes: 240,
    requestId: "G-19-proposal",
    question: "Make the partner launch survey a goal?",
    budget: {
      limit: 200,
      words: {
        quote: "Please keep the survey under $200",
        author: "Priya Nair",
      },
    },
    due: { date: "2026-12-14", inferred: true },
    checks: [
      {
        id: "C-1",
        wording: {
          text: "The survey covers the questions from the partner kickoff",
          inferred: true,
        },
        evidence: {
          text: "the survey draft and kickoff notes",
          inferred: true,
        },
      },
    ],
    outcome: {
      text: "Ask launch partners what was clear and what they still need.",
      inferred: true,
    },
  },
  {
    id: "gid-crew-proposal-onboarding-walkthrough",
    key: "G-319",
    title: "Prepare a Crew onboarding walkthrough",
    owner: "Miles Carter",
    ownerId: "miles",
    asker: "Lark",
    askerId: "lark",
    age: "1 d",
    minutes: 1440,
    requestId: "G-319-proposal",
    question: "Make the Crew onboarding walkthrough a goal?",
    due: { date: "2026-12-18", inferred: true },
    checks: [
      {
        id: "C-1",
        wording: {
          text: "A new customer can finish their first setup",
          inferred: true,
        },
        evidence: { text: "a recording of a new setup", inferred: true },
      },
    ],
    outcome: {
      quote: "Walk new Crew customers through their first setup.",
      author: "Miles Carter",
    },
  },
];
