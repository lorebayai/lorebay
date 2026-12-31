import { Button } from "@lorebay/ui/button";
import { useState } from "react";
import { routePath } from "../../../routes";
import { trackClipboardRefusal } from "../../../sample/story-clipboard";
import { sampleBases } from "../../../sample/ways-in";
import { CommentsStory } from "../../../sample/comments-story";
import {
  commentExamples,
  sampleSecret,
  useCommentsStory,
  type CommentHost,
  type CommentScenario,
} from "../../../sample/comments";
import { CommentsPanel } from "./comments-panel";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, userEvent, waitFor, within } from "storybook/test";

const meta = {
  title: "Shell/Comments/Record threads",
  component: CommentsStory,
  parameters: { layout: "fullscreen" },
  args: { host: "result", state: "populated" },
} satisfies Meta<typeof CommentsStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function openMentionPicker(field: HTMLTextAreaElement) {
  field.setSelectionRange(field.value.length, field.value.length);
  field.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  field.click();
}

function story(host: CommentHost, state: CommentScenario): Story {
  return {
    args: { host, state },
    globals:
      state === "phone"
        ? { viewport: { value: "phone", isRotated: false } }
        : undefined,
    async play({ canvasElement }) {
      const scope = within(canvasElement.ownerDocument.body);
      const root = canvasElement.querySelector("[data-comments-host]");
      const text = commentExamples[host].draft;
      const skip = [
        "closed",
        "unavailable",
        "hidden-link",
        "mention-inbox",
        "checkpoint",
        "passage-notes",
        "previous-entry-link",
      ].includes(state);

      async function open() {
        await canvasElement.ownerDocument.fonts.ready;
        const comments = { name: /^Comments/u };
        if (host === "entry" && state !== "phone") {
          await userEvent.click(await scope.findByRole("button", comments));
        } else if (host !== "entry") {
          const launcher = scope.queryByRole("button", comments);
          if (launcher) await userEvent.click(launcher);
          else {
            await userEvent.click(
              await scope.findByRole("button", {
                name:
                  host === "result"
                    ? "More for \u2068Crew FAQ and emails\u2069"
                    : "More file actions",
              }),
            );
            await userEvent.click(
              await waitFor(() => {
                const sheet = scope.queryByRole("dialog", { name: /^More\b/u });
                return sheet
                  ? within(sheet).getByRole("button", comments)
                  : within(scope.getByRole("menu")).getByRole(
                      "menuitem",
                      comments,
                    );
              }),
            );
          }
        } else {
          await userEvent.click(
            await scope.findByRole("button", {
              name: "More for \u2068Annual billing\u2069",
            }),
          );
          await userEvent.click(
            await waitFor(() => {
              const sheet = scope.queryByRole("dialog", { name: /^More\b/u });
              return sheet
                ? within(sheet).getByRole("button", comments)
                : within(scope.getByRole("menu")).getByRole(
                    "menuitem",
                    comments,
                  );
            }),
          );
        }
        await waitFor(() => {
          if (!canvasElement.querySelector("[data-comments-panel]"))
            throw new Error("Comments did not open");
        });
      }

      if (!skip && state !== "linked" && state !== "late-linked") await open();
      if (state === "late-linked") {
        const target = await scope.findByText("Plan sheet follow-up 35.");
        await waitFor(() => {
          if (
            target.closest("[data-comment-id]") !==
            target.ownerDocument.activeElement
          )
            throw new Error("Linked comment did not receive focus");
        });
      }
      if (
        [
          "focused",
          "mention-picker",
          "mention",
          "pending",
          "pending-rejection",
          "sent",
          "failed",
          "length",
          "sanitized",
          "draft",
          "versions",
        ].includes(state)
      ) {
        const field = await scope.findByRole<HTMLTextAreaElement>("textbox", {
          name: "Write a comment",
        });
        await userEvent.click(field);
        if (state === "mention-picker") {
          await userEvent.type(field, "@D");
          openMentionPicker(field);
          await scope.findByRole("listbox", { name: "People to tell" });
        } else if (state === "mention") {
          await userEvent.paste(`@Dana ${text}`);
          await scope.findByText(
            (_, element) =>
              element?.textContent === "Dana will be told" &&
              !Array.from(element.children).some(
                (child) => child.textContent === "Dana will be told",
              ),
          );
        } else if (state === "length") {
          const repeated = text + "\n\n";
          await userEvent.paste(
            repeated.repeat(Math.ceil(6120 / repeated.length)).slice(0, 6119) +
              ".",
          );
          await userEvent.click(
            scope.getByRole("button", { name: "Post comment" }),
          );
          await scope.findByText(
            "A comment holds up to 5,000 characters; yours has 6,120.",
            { selector: '[data-tone="danger"] *' },
          );
          if (
            field.closest('[data-comments-panel="result"]:not([data-phone])')
          ) {
            await open();
            field.focus({ preventScroll: true });
          }
        } else {
          const words =
            state === "sanitized"
              ? commentExamples[host].sanitized + sampleSecret
              : text;
          await userEvent.paste(words);
          if (
            [
              "pending",
              "pending-rejection",
              "sent",
              "failed",
              "sanitized",
            ].includes(state)
          ) {
            await userEvent.click(
              scope.getByRole("button", { name: "Post comment" }),
            );
            if (state === "pending" || state === "pending-rejection") {
              await scope.findByRole("button", { name: "Sending" });
              if (host === "result") await open();
              else {
                await userEvent.click(
                  scope.getByRole("heading", { name: /^Comments$/u }),
                );
              }
            }
            if (state === "failed")
              await scope.findByText("Couldn't send. Try again.", {
                selector: "p",
              });
            if (state === "sent" || state === "sanitized") {
              await scope.findByText(
                state === "sanitized" ? commentExamples[host].sanitized : words,
                { selector: "p" },
              );
              if (state === "sanitized")
                await scope.findByText("1 secret removed before posting.", {
                  selector: "p",
                });
              if (host === "result") await open();
              else {
                await userEvent.click(
                  scope.getByRole("heading", { name: /^Comments$/u }),
                );
              }
            }
          } else if (state === "draft" && host !== "result") {
            await userEvent.click(
              scope.getByRole("button", { name: "Close comments" }),
            );
            // A closing modal keeps the page inert until its exit completes.
            await waitFor(() => {
              if (canvasElement.querySelector("[data-comments-panel]"))
                throw new Error("Comments did not close");
            });
            await open();
          } else if (state === "draft" || state === "versions") {
            field.blur();
          }
        }
      }

      if (state === "reply") {
        const [more] = await scope.findAllByRole("button", {
          name: /More for .*’s comment/u,
        });
        if (!more) throw new Error("Comment menu missing");
        await userEvent.click(more);
        await userEvent.click(
          await within(canvasElement.ownerDocument.body).findByRole(
            "menuitem",
            { name: "Reply" },
          ),
        );
        const field = await scope.findByRole("textbox", {
          name: "Write a reply",
        });
        await userEvent.click(field);
        await userEvent.paste("That answers my question, thanks.");
      }

      if (
        state === "edit-without-posting" ||
        state === "delete-without-posting"
      ) {
        const editOnly = state === "edit-without-posting";
        await scope.findByText("Viewers can't comment.");
        const [more] = await scope.findAllByRole("button", {
          name: /More for .*’s comment/u,
        });
        if (!more) throw new Error("Comment menu unavailable");
        await userEvent.click(more);
        await within(canvasElement.ownerDocument.body).findByRole("menuitem", {
          name: editOnly ? /^Edit$/u : /^Delete$/u,
        });
        if (
          within(canvasElement.ownerDocument.body).queryByRole("menuitem", {
            name: editOnly ? /^(Delete|Reply)$/u : /^(Edit|Reply)$/u,
          }) ||
          scope.queryByRole("button", { name: /^Post comment$/u })
        )
          throw new Error("Unexpected comment actions without posting");
      }

      if (state === "editing" || state === "edited-mention") {
        const panel =
          canvasElement.ownerDocument.body.querySelector<HTMLElement>(
            "[data-comments-panel]",
          );
        const trigger =
          panel &&
          within(panel)
            .getAllByRole("button", { name: /More for .*’s comment/u })
            .find((button) => !button.closest('[aria-label="Replies"]'));
        if (!trigger) throw new Error("Edit action unavailable");
        await userEvent.click(trigger);
        await userEvent.click(
          await within(canvasElement.ownerDocument.body).findByRole(
            "menuitem",
            { name: "Edit" },
          ),
        );
        const field = await scope.findByRole<HTMLTextAreaElement>("textbox", {
          name: "Edit your comment",
        });
        if (state === "edited-mention") {
          field.setSelectionRange(field.value.length, field.value.length);
          await userEvent.paste(" @Dana Could you check this too?");
          await scope.findByText(
            (_, element) =>
              element?.textContent === "Dana will be told" &&
              !Array.from(element.children).some(
                (child) => child.textContent === "Dana will be told",
              ),
          );
          if (host === "result") {
            await open();
            await userEvent.click(field);
          }
        }
      }

      if (
        [
          "delete-confirm",
          "delete-solo-confirm",
          "deleted-root",
          "deleted-solo",
        ].includes(state)
      ) {
        const triggers = scope.getAllByRole("button", {
          name: /More for .*’s comment/u,
        });
        const trigger =
          state === "delete-solo-confirm" || state === "deleted-solo"
            ? triggers.at(-1)
            : triggers[0];
        if (!trigger) throw new Error("Delete action unavailable");
        await userEvent.click(trigger);
        await userEvent.click(
          await within(canvasElement.ownerDocument.body).findByRole(
            "menuitem",
            { name: "Delete" },
          ),
        );
        const confirm = await scope.findByRole("alertdialog", {
          name: "Delete this comment?",
        });
        if (state === "deleted-root" || state === "deleted-solo") {
          await userEvent.click(
            within(confirm).getByRole("button", { name: "Delete comment" }),
          );
          await waitFor(() => {
            if (scope.queryByRole("alertdialog"))
              throw new Error("Delete is still open");
          });
        }
      }

      if (
        state === "owner-menu" ||
        (state.endsWith("-confirm") && state.startsWith("owner")) ||
        state.endsWith("-removed")
      ) {
        const actions = scope.getAllByRole("button", {
          name: /More for \u2068Maya Chen\u2069’s comment/u,
        });
        const first = actions[0];
        if (!first) throw new Error("Owner actions unavailable");
        await userEvent.click(first);
        const remove = await scope.findByText("Remove text…");
        if (state !== "owner-menu") {
          await userEvent.click(remove);
          const confirm = await scope.findByRole("alertdialog", {
            name: "Remove this comment's text?",
          });
          if (state.endsWith("-removed")) {
            await userEvent.click(
              within(confirm).getByRole("button", { name: "Remove text" }),
            );
            await scope.findByText(
              (_, element) =>
                element?.tagName === "P" &&
                element.textContent === "removed by Dana · Nov 19",
            );
            if (host === "result") await open();
          }
        }
      }
      if (state === "offline-long") {
        const earlier = "The plan sheet already uses that wording.";
        const draft = "Reply saved through reconnection.";
        await userEvent.click(
          await scope.findByRole("button", { name: "Show 3 earlier replies" }),
        );
        await scope.findByText(earlier);
        const [more] = await scope.findAllByRole("button", {
          name: /More for .*’s comment/u,
        });
        if (!more) throw new Error("Comment menu missing");
        await userEvent.click(more);
        await userEvent.click(
          await within(canvasElement.ownerDocument.body).findByRole(
            "menuitem",
            { name: "Reply" },
          ),
        );
        const field = await scope.findByRole("textbox", {
          name: "Write a reply",
        });
        await userEvent.click(field);
        await userEvent.paste(draft);
        canvasElement.ownerDocument.defaultView?.dispatchEvent(
          new Event("offline"),
        );
        await scope.findByText("You’re offline. This is the last saved copy.");
        await scope.findByText(earlier);
        await userEvent.click(
          await scope.findByRole("button", { name: "Try again" }),
        );
        const resumed = await scope.findByRole<HTMLTextAreaElement>("textbox", {
          name: "Write a reply",
        });
        if (resumed.value !== draft)
          throw new Error("The reply draft changed after reconnecting");
        await scope.findByText(earlier);
      }
      if (state === "passage-notes") {
        await scope.findByRole("button", { name: /^Comments 3$/u });
      }
      if (state === "previous-entry-link") {
        await userEvent.click(
          await scope.findByRole("link", { name: /^Crew plan limits/u }),
        );
        await scope.findByText(
          "User limits, phone support and the wording for the Crew FAQ.",
        );
        if (
          scope.queryByRole("heading", {
            name: "We can't open this page",
          })
        )
          throw new Error("The prior entry's link hid the current entry");
      }
      root?.setAttribute("data-comments-ready", "");
    },
  };
}

export const EntryPopulated: Story = {
  ...story("entry", "populated"),
  name: "Entry populated",
};
export const EntryClosed: Story = {
  ...story("entry", "closed"),
  name: "Entry closed",
};
export const EntryEmpty: Story = {
  ...story("entry", "empty"),
  name: "Entry empty",
};
export const EntryLoading: Story = {
  ...story("entry", "loading"),
  name: "Entry loading",
};
export const EntryError: Story = {
  ...story("entry", "error"),
  name: "Entry error",
};
export const EntryOffline: Story = {
  ...story("entry", "offline"),
  name: "Entry offline",
};
export const EntryViewer: Story = {
  ...story("entry", "viewer"),
  name: "Entry viewer",
};
export const EntryFocused: Story = {
  ...story("entry", "focused"),
  name: "Entry focused",
};
export const EntryMentionPicker: Story = {
  ...story("entry", "mention-picker"),
  name: "Entry mention picker",
};
export const EntryMention: Story = {
  ...story("entry", "mention"),
  name: "Entry mention",
};
export const EntryReply: Story = {
  ...story("entry", "reply"),
  name: "Entry reply",
};
export const EntryPending: Story = {
  ...story("entry", "pending"),
  name: "Entry pending",
};
export const EntrySent: Story = {
  ...story("entry", "sent"),
  name: "Entry sent",
};
export const EntryFailed: Story = {
  ...story("entry", "failed"),
  name: "Entry failed",
};
export const EntryLength: Story = {
  ...story("entry", "length"),
  name: "Entry length",
};
export const EntrySanitized: Story = {
  ...story("entry", "sanitized"),
  name: "Entry sanitized",
};
export const EntryDraft: Story = {
  ...story("entry", "draft"),
  name: "Entry draft",
};
export const EntryVersions: Story = {
  ...story("entry", "versions"),
  name: "Entry versions",
};
export const EntryEditing: Story = {
  ...story("entry", "editing"),
  name: "Entry editing",
};
export const EntryEditedMention: Story = {
  ...story("entry", "edited-mention"),
  name: "Entry edited mention",
};
export const EntryDeleteConfirm: Story = {
  ...story("entry", "delete-confirm"),
  name: "Entry delete confirm",
};
export const EntryDeleteSoloConfirm: Story = {
  ...story("entry", "delete-solo-confirm"),
  name: "Entry delete solo confirm",
};
export const EntryDeletedRoot: Story = {
  ...story("entry", "deleted-root"),
  name: "Entry deleted root",
};
export const EntryDeletedSolo: Story = {
  ...story("entry", "deleted-solo"),
  name: "Entry deleted solo",
};
export const EntryOwnerMenu: Story = {
  ...story("entry", "owner-menu"),
  name: "Entry owner menu",
};
export const EntryOwnerConfirm: Story = {
  ...story("entry", "owner-confirm"),
  name: "Entry owner confirm",
};
export const EntryOwnerRemoved: Story = {
  ...story("entry", "owner-removed"),
  name: "Entry owner removed",
};
export const EntryOwnerArchived: Story = {
  ...story("entry", "owner-archived"),
  name: "Entry owner archived",
};
export const EntryOwnerArchivedConfirm: Story = {
  ...story("entry", "owner-archived-confirm"),
  name: "Entry owner archived confirm",
};
export const EntryOwnerArchivedRemoved: Story = {
  ...story("entry", "owner-archived-removed"),
  name: "Entry owner archived removed",
};
export const EntryOwnerReadonly: Story = {
  ...story("entry", "owner-readonly"),
  name: "Entry owner readonly",
};
export const EntryOwnerReadonlyConfirm: Story = {
  ...story("entry", "owner-readonly-confirm"),
  name: "Entry owner readonly confirm",
};
export const EntryOwnerReadonlyRemoved: Story = {
  ...story("entry", "owner-readonly-removed"),
  name: "Entry owner readonly removed",
};
export const EntryUnavailable: Story = {
  ...story("entry", "unavailable"),
  name: "Entry unavailable",
};
export const EntryHiddenLink: Story = {
  ...story("entry", "hidden-link"),
  name: "Entry hidden link",
};
export const EntryLong: Story = {
  ...story("entry", "long"),
  name: "Entry long",
};
export const EntryLinked: Story = {
  ...story("entry", "linked"),
  name: "Entry linked",
};
export const EntryMentionInbox: Story = {
  ...story("entry", "mention-inbox"),
  name: "Entry mention inbox",
};
export const EntryPhone: Story = {
  ...story("entry", "phone"),
  name: "Entry phone",
};
export const EntryWorstCase: Story = {
  ...story("entry", "worst-case"),
  name: "Entry worst case",
};
export const ResultPopulated: Story = {
  ...story("result", "populated"),
  name: "Populated thread",
};
export const ResultClosed: Story = {
  ...story("result", "closed"),
  name: "Result closed",
};
export const ResultEmpty: Story = {
  ...story("result", "empty"),
  name: "Result empty",
};
export const ResultLoading: Story = {
  ...story("result", "loading"),
  name: "Result loading",
};
export const ResultError: Story = {
  ...story("result", "error"),
  name: "Result error",
};
export const ResultOffline: Story = {
  ...story("result", "offline"),
  name: "Result offline",
};
export const ResultViewer: Story = {
  ...story("result", "viewer"),
  name: "Result viewer",
};
export const ResultFocused: Story = {
  ...story("result", "focused"),
  name: "Result focused",
};
export const ResultMentionPicker: Story = {
  ...story("result", "mention-picker"),
  name: "Result mention picker",
};
export const ResultMention: Story = {
  ...story("result", "mention"),
  name: "Result mention",
};
export const ResultReply: Story = {
  ...story("result", "reply"),
  name: "Result reply",
};
export const ResultPending: Story = {
  ...story("result", "pending"),
  name: "Result pending",
};
export const ResultSent: Story = {
  ...story("result", "sent"),
  name: "Result sent",
};
export const ResultFailed: Story = {
  ...story("result", "failed"),
  name: "Result failed",
};
export const ResultLength: Story = {
  ...story("result", "length"),
  name: "Result length",
};
export const ResultSanitized: Story = {
  ...story("result", "sanitized"),
  name: "Result sanitized",
};
export const ResultDraft: Story = {
  ...story("result", "draft"),
  name: "Result draft",
};
export const ResultVersions: Story = {
  ...story("result", "versions"),
  name: "Result versions",
};
export const ResultEditing: Story = {
  ...story("result", "editing"),
  name: "Result editing",
};
export const ResultEditedMention: Story = {
  ...story("result", "edited-mention"),
  name: "Result edited mention",
};
export const ResultDeleteConfirm: Story = {
  ...story("result", "delete-confirm"),
  name: "Delete confirmation",
};
export const ResultDeleteSoloConfirm: Story = {
  ...story("result", "delete-solo-confirm"),
  name: "Result delete solo confirm",
};
export const ResultDeletedRoot: Story = {
  ...story("result", "deleted-root"),
  name: "Result deleted root",
};
export const ResultDeletedSolo: Story = {
  ...story("result", "deleted-solo"),
  name: "Result deleted solo",
};
export const ResultOwnerMenu: Story = {
  ...story("result", "owner-menu"),
  name: "Result owner menu",
};
export const ResultOwnerConfirm: Story = {
  ...story("result", "owner-confirm"),
  name: "Result owner confirm",
};
export const ResultOwnerRemoved: Story = {
  ...story("result", "owner-removed"),
  name: "Result owner removed",
};
export const ResultOwnerArchived: Story = {
  ...story("result", "owner-archived"),
  name: "Result owner archived",
};
export const ResultOwnerArchivedConfirm: Story = {
  ...story("result", "owner-archived-confirm"),
  name: "Result owner archived confirm",
};
export const ResultOwnerArchivedRemoved: Story = {
  ...story("result", "owner-archived-removed"),
  name: "Result owner archived removed",
};
export const ResultOwnerReadonly: Story = {
  ...story("result", "owner-readonly"),
  name: "Result owner readonly",
};
export const ResultOwnerReadonlyConfirm: Story = {
  ...story("result", "owner-readonly-confirm"),
  name: "Result owner readonly confirm",
};
export const ResultOwnerReadonlyRemoved: Story = {
  ...story("result", "owner-readonly-removed"),
  name: "Result owner readonly removed",
};
export const ResultUnavailable: Story = {
  ...story("result", "unavailable"),
  name: "Result unavailable",
};
export const ResultHiddenLink: Story = {
  ...story("result", "hidden-link"),
  name: "Result hidden link",
};
export const ResultLong: Story = {
  ...story("result", "long"),
  name: "Result long",
};
export const ResultLinked: Story = {
  ...story("result", "linked"),
  name: "Result linked",
};
export const ResultLateLinked: Story = {
  ...story("result", "late-linked"),
  name: "Result late linked",
};
export const ResultMentionInbox: Story = {
  ...story("result", "mention-inbox"),
  name: "Result mention inbox",
};
export const ResultPhone: Story = {
  ...story("result", "phone"),
  name: "Populated thread on a phone",
};
export const ResultWorstCase: Story = {
  ...story("result", "worst-case"),
  name: "Result worst case",
};
export const ResultCanceled: Story = {
  ...story("result", "canceled"),
  name: "Result canceled",
};
export const ResultCheckpoint: Story = {
  ...story("result", "checkpoint"),
  name: "Result checkpoint",
};
export const FilePopulated: Story = {
  ...story("file", "populated"),
  name: "File populated",
};
export const FileClosed: Story = {
  ...story("file", "closed"),
  name: "File closed",
};
export const FileEmpty: Story = {
  ...story("file", "empty"),
  name: "File empty",
};
export const FileLoading: Story = {
  ...story("file", "loading"),
  name: "File loading",
};
export const FileError: Story = {
  ...story("file", "error"),
  name: "File error",
};
export const FileOffline: Story = {
  ...story("file", "offline"),
  name: "File offline",
};
export const FileViewer: Story = {
  ...story("file", "viewer"),
  name: "File viewer",
};
export const FileFocused: Story = {
  ...story("file", "focused"),
  name: "File focused",
};
export const FileMentionPicker: Story = {
  ...story("file", "mention-picker"),
  name: "File mention picker",
};
export const FileMention: Story = {
  ...story("file", "mention"),
  name: "File mention",
};
export const FileReply: Story = {
  ...story("file", "reply"),
  name: "File reply",
};
export const FilePending: Story = {
  ...story("file", "pending"),
  name: "File pending",
};
export const FileSent: Story = { ...story("file", "sent"), name: "File sent" };
export const FileFailed: Story = {
  ...story("file", "failed"),
  name: "File failed",
};
export const FileNoAnswer: Story = {
  ...story("file", "no-answer"),
  name: "File, comment with no answer",
};
export const FileLength: Story = {
  ...story("file", "length"),
  name: "File length",
};
export const FileSanitized: Story = {
  ...story("file", "sanitized"),
  name: "File sanitized",
};
export const FileDraft: Story = {
  ...story("file", "draft"),
  name: "File draft",
};
export const FileVersions: Story = {
  ...story("file", "versions"),
  name: "File versions",
};
export const FileEditing: Story = {
  ...story("file", "editing"),
  name: "File editing",
};
export const FileEditWithoutPosting: Story = {
  ...story("file", "edit-without-posting"),
  name: "File edit without posting",
};
export const FileDeleteWithoutPosting: Story = {
  ...story("file", "delete-without-posting"),
  name: "File delete without posting",
};
export const FileEditedMention: Story = {
  ...story("file", "edited-mention"),
  name: "File edited mention",
};
export const FileDeleteConfirm: Story = {
  ...story("file", "delete-confirm"),
  name: "File delete confirm",
};
export const FileDeleteSoloConfirm: Story = {
  ...story("file", "delete-solo-confirm"),
  name: "File delete solo confirm",
};
export const FileDeletedRoot: Story = {
  ...story("file", "deleted-root"),
  name: "File deleted root",
};
export const FileDeletedSolo: Story = {
  ...story("file", "deleted-solo"),
  name: "File deleted solo",
};
export const FileOwnerMenu: Story = {
  ...story("file", "owner-menu"),
  name: "File owner menu",
};
export const FileOwnerConfirm: Story = {
  ...story("file", "owner-confirm"),
  name: "File owner confirm",
};
export const FileOwnerRemoved: Story = {
  ...story("file", "owner-removed"),
  name: "File owner removed",
};
export const FileOwnerArchived: Story = {
  ...story("file", "owner-archived"),
  name: "File owner archived",
};
export const FileOwnerArchivedConfirm: Story = {
  ...story("file", "owner-archived-confirm"),
  name: "File owner archived confirm",
};
export const FileOwnerArchivedRemoved: Story = {
  ...story("file", "owner-archived-removed"),
  name: "File owner archived removed",
};
export const FileOwnerReadonly: Story = {
  ...story("file", "owner-readonly"),
  name: "File owner readonly",
};
export const FileOwnerReadonlyConfirm: Story = {
  ...story("file", "owner-readonly-confirm"),
  name: "File owner readonly confirm",
};
export const FileOwnerReadonlyRemoved: Story = {
  ...story("file", "owner-readonly-removed"),
  name: "File owner readonly removed",
};
export const FileUnavailable: Story = {
  ...story("file", "unavailable"),
  name: "File unavailable",
};
export const FileHiddenLink: Story = {
  ...story("file", "hidden-link"),
  name: "File hidden link",
};
export const FileLong: Story = { ...story("file", "long"), name: "File long" };
export const FileLinked: Story = {
  ...story("file", "linked"),
  name: "File linked",
};
export const FileMentionInbox: Story = {
  ...story("file", "mention-inbox"),
  name: "File mention inbox",
};
export const FilePhone: Story = {
  ...story("file", "phone"),
  name: "File phone",
};
export const FileWorstCase: Story = {
  ...story("file", "worst-case"),
  name: "File worst case",
};
export const ResultPassageNotes: Story = {
  ...story("result", "passage-notes"),
  name: "Result passage notes",
};
export const EntryPreviousEntryLink: Story = {
  ...story("entry", "previous-entry-link"),
  name: "Entry previous entry link",
};
export const EntryOfflineReply: Story = {
  ...story("entry", "offline-long"),
  name: "Entry offline reply",
};
export const ResultOfflineReply: Story = {
  ...story("result", "offline-long"),
  name: "Result offline reply",
};
export const FileOfflineReply: Story = {
  ...story("file", "offline-long"),
  name: "File offline reply",
};
export const EntryPendingRejection: Story = {
  ...story("entry", "pending-rejection"),
  name: "Entry pending rejection",
};
export const FilePendingRejection: Story = {
  ...story("file", "pending-rejection"),
  name: "File pending rejection",
};

const copy = trackClipboardRefusal();

export const EntryCommentsCopyRefused: Story = {
  ...story("entry", "closed"),
  name: "Entry link copy refused from Comments",
  beforeEach: copy.beforeEach,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      canvas.getByRole("button", {
        name: "More for \u2068Annual billing\u2069",
      }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: "Copy link" }),
    );
    const manual = await page.findByLabelText("Text to copy");
    const expected = new URL(
      routePath("knowledge_link", { token: "9wx5hs3b" }),
      sampleBases.web,
    ).href;
    await expect(copy.writes).toEqual([expected]);
    await expect(manual.ownerDocument.getSelection()?.toString()).toBe(
      expected,
    );
  },
};

function WriteEndedPanelStory({ mode }: { mode: "composer" | "edit" }) {
  const { record } = useCommentsStory("entry", "populated", 2, 2);
  const [locked, setLocked] = useState(false);
  const scopedRecord = {
    ...record,
    recordId: `${record.recordId}:write-ended-${mode}`,
    onSend: locked ? undefined : record.onSend,
    onEdit: locked ? undefined : record.onEdit,
    onDelete: locked ? undefined : record.onDelete,
    readOnlyReason: locked
      ? "This space is archived. You can read along."
      : undefined,
  };
  return (
    <CommentsPanel
      record={scopedRecord}
      layout="entry"
      phone={false}
      footer={
        <Button
          type="button"
          onClick={() => {
            setLocked((current) => !current);
          }}
        >
          {locked ? "Restore writing" : "Archive space"}
        </Button>
      }
    />
  );
}

export const EntryWriteEndedComposer: Story = {
  name: "Entry composer kept when writing ends",
  render: () => <WriteEndedPanelStory mode="composer" />,
  play: async ({ canvasElement, userEvent }) => {
    const scope = within(canvasElement.ownerDocument.body);
    const draft = "Reply kept in storage while archived.";
    const field = await scope.findByRole<HTMLTextAreaElement>("textbox", {
      name: "Write a comment",
    });
    await userEvent.click(field);
    await userEvent.paste(draft);
    await userEvent.click(scope.getByRole("button", { name: "Archive space" }));
    const locked = await scope.findByRole<HTMLTextAreaElement>("textbox", {
      name: "Write a comment",
    });
    await expect(locked).toHaveValue(draft);
    await expect(
      scope.getByText("This space is archived. You can read along."),
    ).toBeVisible();
    await expect(
      scope.getByRole("button", { name: "Post comment" }),
    ).toHaveAttribute("aria-disabled", "true");
    await userEvent.click(
      scope.getByRole("button", { name: "Restore writing" }),
    );
    await userEvent.click(scope.getByRole("button", { name: "Post comment" }));
    await expect(await scope.findByText(draft)).toBeVisible();
  },
};

export const EntryWriteEndedEdit: Story = {
  name: "Entry edit kept when writing ends",
  render: () => <WriteEndedPanelStory mode="edit" />,
  play: async ({ canvasElement, userEvent }) => {
    const scope = within(canvasElement.ownerDocument.body);
    const draft = "Edited comment kept while archived.";
    const triggers = await scope.findAllByRole("button", {
      name: /More for .*’s comment/u,
    });
    const more = triggers.at(-1);
    if (!more) throw new Error("Comment menu missing");
    await userEvent.click(more);
    await userEvent.click(
      await scope.findByRole("menuitem", { name: /^Edit$/u }),
    );
    const field = await scope.findByRole<HTMLTextAreaElement>("textbox", {
      name: "Edit your comment",
    });
    await userEvent.clear(field);
    await userEvent.paste(draft);
    await userEvent.click(scope.getByRole("button", { name: "Archive space" }));
    const locked = await scope.findByRole<HTMLTextAreaElement>("textbox", {
      name: "Edit your comment",
    });
    await expect(locked).toHaveValue(draft);
    const form = locked.closest("form");
    if (!form) throw new Error("Comment edit form missing");
    await expect(
      within(form).getByText("This space is archived. You can read along."),
    ).toBeVisible();
    await expect(
      within(form).getByRole("button", { name: "Save" }),
    ).toHaveAttribute("aria-disabled", "true");
    await userEvent.click(
      scope.getByRole("button", { name: "Restore writing" }),
    );
    await userEvent.click(scope.getByRole("button", { name: "Save" }));
    await expect(await scope.findByText(draft)).toBeVisible();
  },
};

function ManualCopyLinkStory({ phone }: { phone: boolean }) {
  const { record } = useCommentsStory("file", "long", 2, 2);
  const url = new URL(
    routePath("knowledge_link", { token: "9wx5hs3b" }),
    sampleBases.web,
  );
  url.searchParams.set("comment", "1");
  return (
    <CommentsPanel
      record={{
        ...record,
        manualCopyLink: { url: url.href, attempt: 1 },
      }}
      layout="file"
      phone={phone}
    />
  );
}

export const FileManualCopyLink: Story = {
  name: "File manual copy link",
  render: () => <ManualCopyLinkStory phone={false} />,
};

export const FileManualCopyLinkPhone: Story = {
  name: "File manual copy link phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <ManualCopyLinkStory phone />,
};
