# Message areas

The message areas used by `@lorebay/web` and `@lorebay/ui` map catalogs to the
folders and files that read them.

## Usage

The area defaults to the folder's name for
`views/{home,agents,people,account}/`,
`views/spaces/<area>/`; in `@lorebay/ui`, for
`{primitives,patterns,blocks,brand,marketing}/`,
`blocks/account/` included, and `product/<area>/`.
“By name” means files under `next/pages/`, `next/actions/`, `tables/` and
`server/`.
Where two rows match one path, the `owners` order in
[`.moon/check-messages.mjs`](../../../../.moon/check-messages.mjs) decides.

| Area | Its folders and files under `src/` |
| --- | --- |
| `account` | `next/auth/` and by name `account*`, `auth*`, `forgot-password*`, `new-password*`, `second-step*`, `use-second-step*`, `settings*`, `personal*`, `sign-*`, `setup-link*`, `unsubscribe*`, `link-notice*`, `notice-change*` |
| `accountAccess` | `views/agents/joining/consent-view.*`, `views/account/accounts/sign-in/cli-sign-in-view.*`, and by name `cli-code*`, `consent*` |
| `agentPages` | `views/agents/{agent-view,disconnect}/`, `views/agents/joining/connector-view.*`, `views/agents/my-agents/failed-recovery.*`, `tables/connector.*`, and by name `agent*`, `my-agents*`, `connector*`, `use-agent*`, `use-join*` |
| `agentWidgets` | `@lorebay/ui`: `product/widgets/{agent-spend,asked-by-you}/`, `product/agents/spend-figure/` (not `cumulative-label.ts`) |
| `agents` | `views/agents/` and by name `agent*`, `my-agents*`, `connector*`, `use-agent*`, `use-join*`; `@lorebay/ui` `product/widgets/connected-tools/` |
| `apiReference` | `shell/api-reference/` and by name `api-reference*` |
| `audit` | `views/people/audit-log/` and by name `audit*` |
| `catchUp` | `views/catch-up/` and by name `inbox*`, `feed*` |
| `charts` | `@lorebay/ui`: `patterns/{timeline-chart,line-chart,age-histogram,bar-series}/` |
| `changeSummary` | `shell/change-summary-facts.tsx` and its confirmation callers |
| `comments` | `views/spaces/comments/` and by name `comments*`, `use-record-comments*` |
| `compositions` | `@lorebay/ui`, sent to no page, so a host that draws one adds `ui.compositions`: `product/compositions/`, `primitives/{qr-code,otp-input/backup-code-input,toggle-chips}*`, `patterns/{copy-field,danger-zone,dot-strip}/`, `product/files/{storage-bar,link-card/link-card}*`, `product/requests/{anchor-chip,answer-card,face-tab,request-row,suggest-composer,waiting-on-banner}/`, `product/shared/{actor-mark,halo,not-me-action,prompt-copy,provenance-line/relayed-decision,read-only-hold,sample-rows,step-up-gate,tombstone}*` |
| `connectAi` | `views/agents/{connect-ai/,join-prompt/,joining/connector-view.*}` and by name `join-tools*`, `connect-ai*`, `use-join-control*` |
| `dataExport` | `views/export/`, and by name `exports*`, `use-export*`, `export-{client,page,read}*`, `settings-export*`, `namespace-export*` |
| `diffView` | `@lorebay/ui`: `patterns/diff-view/` |
| `fileWidgets` | `@lorebay/ui`: `product/widgets/{cant-open,evidence-for-checks,storage}/` |
| `files` | by name `file*`, `notice-files*` |
| `focusedRequest` | `views/spaces/requests/focused-request/` and `next/pages/{focused-request-client,request}.*` |
| `goalCards` | `@lorebay/ui`: `product/goals/{proposal-card,finding-form,span-strip,update-card,goal-history}/` |
| `goalCharts` | `@lorebay/ui`: `patterns/{period-grid,map-graph}/` |
| `goalChecks` | `@lorebay/ui`: `product/goals/{check-row,target-readings}/` |
| `goalLive` | `@lorebay/ui`: `product/goals/live-view/` |
| `goalOutlines` | `views/spaces/outlines/goal-live-view/` |
| `goalPages` | `views/spaces/goals/{goal-page,goals-list}/` (not `goal-page/checks-tab.tsx`) |
| `goalStepUp` | goal decision words in `views/spaces/requests/step-up/{rule-step-up,goal-step-up,approval-step-up,step-up-shell}*` and by name `request-step-up*` |
| `home` | by name `start*` |
| `homeOnlyWidgets` | `@lorebay/ui`: `product/widgets/{since-you-looked,live-now}/home-content.tsx`, `product/widgets/{this-week,done-lately,get-started}/` |
| `homeWidgets` | `@lorebay/ui`: `product/widgets/goals/home-content.tsx` |
| `knowledge` | by name `knowledge*`, and `next/{actions,handlers}/personal-context*` |
| `knowledgeParts` | `@lorebay/ui`: `product/knowledge/{byline,scan-notice}/` |
| `knowledgeReview` | `views/spaces/knowledge/review/` (with `knowledge` for `reviewActions`) |
| `knowledgeServer` | `server/knowledge{,-review}.ts` |
| `library` | `views/spaces/knowledge/{library,editor,health,personal-context}/`, `next/pages/knowledge*` |
| `markdownEditor` | `@lorebay/ui`: `patterns/markdown-editor/` |
| `pageServer` | exclusive server-only strings in `next/pages/{home,overview,overview-data,space-front,task}.*` and `next/actions/space-layout.ts` (sent to no page) |
| `people` | `core-roles.ts` and by name `member*`, `people*` |
| `requestMove` | `next/pages/request-move.ts` |
| `requestPages` | `views/spaces/requests/{waiting-on-people,hand-off}/` and by name `request*`, `focused-request*`, `review-decision*`, `answer-action*` |
| `requestProjection` | `next/pages/request-projection.ts` |
| `requestReview` | `views/spaces/requests/waiting-on-you/review-evidence.*` and shared receipt/provenance/proof-check words in `views/spaces/requests/step-up/{step-up-view,evidence}.*` |
| `requestStepUp` | Rule decision words in `views/spaces/requests/step-up/{rule-step-up,goal-step-up,approval-step-up,step-up-shell}*` and by name `request-step-up*` |
| `requests` | by name `request*`, `focused-request*`, `review-decision*`, `answer-action*`; Rule decision words in `views/spaces/requests/step-up/{rule-step-up,goal-step-up,approval-step-up,step-up-shell}*` |
| `shared` | `@lorebay/ui` `product/agents/{harness-logo/,spend-figure/cumulative-label.ts}` and the short check-state labels from `product/goals/check-pips/` |
| `shell` | `next/pages/agent-panel-error.tsx`, `views/catch-up/catch-up/feed/feed-loading.tsx`, everything else |
| `spaceManage` | `views/spaces/spaces/{space-settings,members,remove-someone}/`, and by name `space-{settings,members}*` (not `-loading`) |
| `spaceOverview` | `views/spaces/spaces/space-overview/` (not `model.ts`), by name `overview*`, `use-setup-card*`, and `@lorebay/ui` `product/widgets/{waiting-on-people,deadlines,since-you-looked,knowledge-health,live-now}/` (`home-content.tsx` is `homeOnlyWidgets`) |
| `spaceParts` | `@lorebay/ui`: `product/spaces/space-card/space-directory-parts.*` and `space-list/{loading,record-pane,rows}.*` |
| `spaces` | `widgets.ts`, `next/layouts/space*`, `next/pages/{file,task}-panel-error.tsx`, `views/spaces/{files/files-page/files-loading,tasks/task-page/task-loading,spaces/members/members-model,spaces/space-settings/space-settings-loading}.*`, rest of `views/spaces/`, and by name `space*`, `unpin*`, `join-space*`, `namespace*`, `notice-namespace*` |
| `stepUp` | shared step-up words in `views/spaces/requests/step-up/{rule-step-up,goal-step-up,approval-step-up,step-up-shell}*` and by name `request-step-up*` |
| `stepUpView` | screen words in `views/spaces/requests/step-up/{step-up-view,evidence}.*` (add `web.stepUpView` where a host draws `StepUpView` directly, through a goal live view, or by passing `approvalStepUp` to `TaskPageView`) |
| `taskBoard` | `views/spaces/tasks/tasks-board/` |
| `taskFiles` | `views/spaces/tasks/task-page/add-file.*` |
| `taskOffer` | `views/spaces/tasks/task-page/offer-*` and by name `task-offer*` |
| `tasks` | by name `task*`, `use-task*` |
| `widgetPatterns` | `@lorebay/ui`: `patterns/widget-{grid,gallery}/` |
