import { space, world } from "./world";

export const checkGoal = {
  name: space("crew")?.name ?? world.org.name,
  due: "Due December 10",
  checks: [
    { id: "print", label: "Print contract is signed", mark: "done" },
    { id: "mail", label: "Launch mail is written", mark: "done" },
    { id: "faq", label: "FAQ is public", mark: "done" },
    {
      id: "page",
      label: "Refund policy is ready",
      mark: "waiting",
      question: "Is the refund policy ready?",
    },
    { id: "signup", label: "142 of 200 people signed up", mark: "open" },
    { id: "press", label: "Press note is out", mark: "open" },
  ],
  refusal: "Your answer didn't go through. Try again.",
} as const;

export const checkHelpDesk = {
  name: "Open the help desk",
  due: "Due January 15",
  checks: [
    {
      id: "greeting",
      label: "Greeting sounds like us",
      mark: "waiting",
      question: "Does it sound like us?",
    },
    {
      id: "international",
      label: "The number works from abroad",
      mark: "failed",
      state: "Failed twice",
    },
    { id: "refunds", label: "Refunds take three days at most", mark: "open" },
    { id: "cover", label: "Two people can stand in for Miles", mark: "open" },
    { id: "hours", label: "Opening hours are posted", mark: "done" },
    { id: "queue", label: "Calls reach the right person", mark: "done" },
    { id: "voicemail", label: "Voicemail accepts new messages", mark: "done" },
    { id: "email", label: "The help address receives mail", mark: "done" },
    {
      id: "handover",
      label: "People know where to send a handover",
      mark: "done",
    },
    { id: "training", label: "The team tried a practice call", mark: "done" },
    { id: "weekend", label: "The weekend rota is posted", mark: "done" },
  ],
  quote: `${world.org.name}, good morning. What can we fix for you today?`,
} as const;
