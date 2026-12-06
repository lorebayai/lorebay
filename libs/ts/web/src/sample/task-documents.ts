import type { Doc, Text } from "@lorebay/ui/result-reader";

export const faq: Doc = {
  id: "faq",
  name: "crew-faq.md",
  title: "Crew FAQ",
  pages: [
    [
      { id: "title", kind: "title", text: "Crew FAQ" },
      {
        id: "lead",
        kind: "lead",
        text: "For support, and for teams choosing between Crew and Fleet. Every limit here comes from the Crew plan sheet.",
      },
      {
        id: "plans",
        kind: "table",
        head: ["Feature", "Crew", "Fleet"],
        rows: [
          [
            "Users",
            ["Up to ", { was: "20", now: "25" }],
            [{ was: "21", now: "26" }, " and more"],
          ],
          ["Support", ["Email", { was: " and phone" }], "Email and phone"],
          ["Best for", "One team, one area", "Several teams"],
        ],
      },
      { id: "choosing", kind: "heading", text: "Choosing a plan" },
      {
        id: "a1",
        kind: "answer",
        n: 1,
        ask: "Who is Crew for?",
        text: "A dispatcher and the technicians they schedule, working from one board.",
      },
      {
        id: "a2",
        kind: "answer",
        n: 2,
        ask: "What does Crew add to Starter?",
        text: "Shared schedules. Everyone sees the same day, and a change reaches the technician’s phone at once.",
      },
      {
        id: "a3",
        kind: "answer",
        n: 3,
        ask: "When is Fleet the better choice?",
        text: "When you need more users than Crew has, or want to call us.",
      },
      { id: "users", kind: "heading", text: "Users" },
      {
        id: "a4",
        kind: "answer",
        n: 4,
        ask: "How many people can use Crew?",
        text: [
          "Up to ",
          { was: "20", now: "25" },
          ". Everyone who signs in takes a seat: dispatchers, technicians and managers. A team of ",
          { was: "21", now: "26" },
          " moves to Fleet.",
        ],
      },
      {
        id: "a5",
        kind: "answer",
        n: 5,
        ask: "Can two technicians share a seat?",
        text: "No. Each person signs in as themselves, so a job always shows who did it.",
      },
    ],
    [
      {
        id: "a6",
        kind: "answer",
        n: 6,
        ask: "What if someone leaves?",
        text: "Remove them, and their seat is free the same day. Their finished jobs stay on the schedule.",
      },
      { id: "moving", kind: "heading", text: "Moving to Crew" },
      {
        id: "a7",
        kind: "answer",
        n: 7,
        ask: "Do we keep our schedules?",
        text: "Yes. Jobs, customers and notes stay where they are.",
      },
      {
        id: "a8",
        kind: "answer",
        n: 8,
        ask: "Can we switch in the middle of a week?",
        text: "Yes. Technicians keep today’s jobs and see Crew the next time they open the app.",
      },
      { id: "support", kind: "heading", text: "Support" },
      {
        id: "a9",
        kind: "answer",
        n: 9,
        ask: "Does Crew include phone support?",
        text: [
          {
            was: "Yes. Phone support comes with Crew and Fleet.",
            now: "No. Phone support comes with Fleet.",
          },
          " On Crew, ",
          {
            was: "call the number in the Help menu.",
            now: "write to us from the Help menu and we answer by email.",
          },
        ],
      },
      {
        id: "a10",
        kind: "answer",
        n: 10,
        ask: "Where can we ask something else?",
        text: "Write to support@rowanfield.example.",
      },
    ],
  ],
};

export const launchEmail: Doc = {
  id: "launch",
  name: "launch-email.md",
  title: "Launch email",
  pages: [
    [
      { id: "to", kind: "field", label: "To", text: "Teams on Starter" },
      {
        id: "subject",
        kind: "field",
        label: "Subject",
        text: "One board for your whole crew",
      },
      { id: "hello", kind: "text", text: "Hi there," },
      {
        id: "open",
        kind: "text",
        text: "Your dispatcher and your technicians can now plan the day from one board. That’s Crew.",
      },
      {
        id: "gets",
        kind: "list",
        items: [
          [
            "Up to ",
            { was: "20", now: "25" },
            " users, for everyone who signs in",
          ],
          "Schedules that reach the technician’s phone at once",
          "Help by email from the people who build Rowanfield",
        ],
      },
      {
        id: "keep",
        kind: "text",
        text: "Your jobs, customers and notes stay where they are.",
      },
      { id: "go", kind: "button", text: "See what Crew includes" },
      { id: "bye", kind: "text", text: "The Rowanfield team" },
    ],
  ],
};

export const fleetEmail: Doc = {
  id: "fleet",
  name: "fleet-email.md",
  title: "Fleet email",
  pages: [
    [
      {
        id: "to",
        kind: "field",
        label: "To",
        text: "Teams with more than one crew",
      },
      {
        id: "subject",
        kind: "field",
        label: "Subject",
        text: "Room for every crew, and someone to call",
      },
      { id: "hello", kind: "text", text: "Hi there," },
      {
        id: "open",
        kind: "text",
        text: "When one crew becomes several, Fleet keeps them on one schedule.",
      },
      {
        id: "gets",
        kind: "list",
        items: [
          "A seat for everyone on every team",
          [{ now: "Phone support, included", was: "Support included" }],
          "One schedule across your areas",
        ],
      },
      { id: "go", kind: "button", text: "Compare Crew and Fleet" },
      { id: "bye", kind: "text", text: "The Rowanfield team" },
    ],
  ],
};

export const launchWeek: Doc = {
  id: "week",
  name: "launch-week.md",
  title: "Launch week",
  pages: [
    [
      { id: "title", kind: "title", text: "Crew launch, Nov 17 to 21" },
      {
        id: "lead",
        kind: "lead",
        text: "What moved, what is stuck, and what Elena is asked next.",
      },
      { id: "moved", kind: "heading", text: "Moved" },
      {
        id: "m",
        kind: "list",
        items: [
          "Harbor finished the launch checklist and says all eight assets pass.",
          "The webinar demo follows a dispatcher’s day. Priya checked it.",
        ],
      },
      { id: "stuck", kind: "heading", text: "Stuck" },
      {
        id: "s",
        kind: "list",
        items: [
          "The pricing page and the plan sheet disagree on users and phone support.",
          "Priya returned the FAQ. Answer 4 still said 20 users.",
        ],
      },
      { id: "next", kind: "heading", text: "Next for Elena" },
      {
        id: "n",
        kind: "list",
        items: [
          "Pick the send date for the Starter email.",
          "Review the second version of the FAQ.",
        ],
      },
    ],
  ],
};

export const planSheet = "Crew plan sheet";

export function textNow(text: Text): string {
  return typeof text === "string"
    ? text
    : text
        .map((run) => (typeof run === "string" ? run : (run.now ?? "")))
        .join("");
}

export const planCheck: Doc = {
  id: "plan-sheet-check.csv",
  name: "plan-sheet-check.csv",
  title: "Plan sheet check",
  pages: [
    [
      { id: "title", kind: "title", text: "Plan sheet check" },
      {
        id: "rows",
        kind: "table",
        head: ["Where", "Says", "Plan sheet"],
        rows: [
          ["Crew FAQ, plan table", "Up to 25 users", "Crew: 25 users"],
          ["Crew FAQ, answer 4", "Up to 25 users", "Crew: 25 users"],
          ["Crew FAQ, answer 9", "Phone with Fleet", "Phone: Fleet"],
          ["Launch email", "Up to 25 users", "Crew: 25 users"],
          ["Fleet email", "Phone included", "Phone: Fleet"],
        ],
      },
    ],
  ],
};

export const linkCheck: Doc = {
  id: "link-check.txt",
  name: "link-check.txt",
  title: "Link check",
  pages: [
    [
      { id: "title", kind: "title", text: "Link check" },
      {
        id: "rows",
        kind: "list",
        items: [
          "Crew FAQ, answer 10: support@rowanfield.example opens",
          "Launch email, See what Crew includes: opens",
          "Fleet email, Compare Crew and Fleet: opens",
          "Crew FAQ, Crew plan sheet: opens",
        ],
      },
    ],
  ],
};

export const requested = [faq, launchEmail, fleetEmail];
export const supporting = [planCheck, linkCheck];
export const docs: Record<string, Doc> = Object.fromEntries(
  [...requested, launchWeek, planCheck, linkCheck].map((doc) => [doc.id, doc]),
);
