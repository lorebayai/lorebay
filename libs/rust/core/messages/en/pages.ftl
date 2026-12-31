# The refusals lorebay-core words for pages.

# What a comment is on, as the $label of the messages below; a file's name or a Knowledge key can stand there too.
comment-label-proposal = the change to { $key }
comment-label-result = { $task }'s result
comment-not-author = Comment { $number } on { $label } is { $author }'s; only { $author } can change it.
    .title = Comment author only
comment-not-offered = Comments go on files, Knowledge entries and proposals, and task results.
    .title = Comments unavailable
comment-too-long = A comment holds up to { $limit } characters; yours has { $actual }.
    .title = Comment too long
core-access-role-not-allowed-comment-viewer = Viewers in { $space } can read comments but not write them.
core-caller-person-only-feed = lorebay feed runs only as a person. Ask { $sponsor } to run it from their own CLI sign-in.
    .title = People only
core-caller-person-only-feed-generic = lorebay feed runs only as a person. Ask their person to run it from their own CLI sign-in.
    .title = People only
core-comment-text-removed = An Owner removed the text of comment { $number } on { $label }, so it can't be edited.
core-not-found-generic-comment = Not found.
core-not-found-generic-feed = The record could not be found.
core-server-feature-unsupported-comments = This server does not offer comments.
core-server-feature-unsupported-home = Home is unavailable.
core-server-feature-unsupported-knowledge-search = This Lorebay server doesn't support Knowledge search.
core-server-feature-unsupported-live-view = Live views are unavailable.
core-server-feature-unsupported-mutes = Feed mutes are unavailable.
core-server-feature-unsupported-pins = Pins are unavailable.
core-server-feature-unsupported-seen-state = Seen state is unavailable here.
core-server-feature-unsupported-space-layouts = Space layouts are unavailable.
core-server-feature-unsupported-suggestions = Suggestions are unavailable.
core-server-timeout-seen-mark = The mark did not finish in time.
core-validation-failed-comment-blank = Write a comment.
core-validation-failed-comment-confirm = Confirm that this comment's text can't be brought back.
core-validation-failed-comment-confirm-preview = The text of comment { $number } on { $label } will be removed, and can't be brought back.
core-validation-failed-comment-cursor = The comment cursor is invalid.
core-validation-failed-comment-nul = A comment cannot contain a NUL character.
core-validation-failed-cursor = Send a cursor this list returned.
core-validation-failed-feed-before-card = Give a time with the card ID.
core-validation-failed-feed-before-or-cursor = Choose either before or cursor.
core-validation-failed-feed-before-precision = Give a time to the millisecond or second.
core-validation-failed-feed-cards = Give at most { $max } card IDs.
core-validation-failed-feed-cursor = Give a Feed cursor.
core-validation-failed-feed-cursor-selection = Give a cursor from this Feed selection.
core-validation-failed-feed-goal = Give a space with the goal.
core-validation-failed-feed-kind = Choose a Feed change kind.
core-validation-failed-feed-limit = Choose a limit from 1 to { $largest }.
core-validation-failed-home-filters = This widget doesn't take those filters.
core-validation-failed-home-kind = Choose a widget.
core-validation-failed-home-open-kind = Choose a kind of item Home opens.
core-validation-failed-home-pin-kind = Home pins hold goals and Knowledge entries.
core-validation-failed-home-pins-once = Send each of Home's pins once.
core-validation-failed-home-size = This widget doesn't come in that size.
core-validation-failed-home-suggestion = Choose a suggestion Home shows.
core-validation-failed-home-widget-offered = Home doesn't offer this widget.
core-validation-failed-home-widgets-once = Send each widget once.
core-validation-failed-layout-filters = Send the widget without filters.
core-validation-failed-layout-page = Only the Overview has a layout.
core-validation-failed-layout-revision = Open the layout again and save from there.
core-validation-failed-layout-widget-offered = Choose a widget the Overview offers.
core-validation-failed-layout-widgets-held = Save widgets the layout holds.
core-validation-failed-layout-widgets-limit =
    { $count ->
        [one] A layout holds up to { $count } widget.
       *[other] A layout holds up to { $count } widgets.
    }
core-validation-failed-mute-cursor = Send a mute cursor this list returned.
core-validation-failed-mute-limit = Choose a limit from 1 to { $largest }.
core-validation-failed-mute-target = Choose either an agent or a goal to mute.
core-validation-failed-pin-limit = Choose a limit from 1 to { $largest }.
core-validation-failed-pin-target = Send a valid record target.
core-validation-failed-pin-target-address = Send a valid record address.
core-validation-failed-pin-target-ambiguous = More than one record matches. Use its key or ID.
core-validation-failed-pin-target-key = Send a record key or ID.
core-validation-failed-pin-version = Choose one positive file version.
core-validation-failed-seen-bars = Choose from 1 to 8 bars.
core-validation-failed-seen-ids = Give public object IDs.
core-validation-failed-seen-mark-path = Give this mark on its space's path.
core-validation-failed-seen-object = Give a supported object kind and its public ID.
core-validation-failed-seen-position = Give the position from a fresh seen-state read.
core-validation-failed-seen-read = Give the arguments for this seen-state read.
core-validation-failed-seen-records = Give public record IDs.
core-validation-failed-seen-records-count = Give 1 to 1,000 public record IDs.
core-validation-failed-template = Choose a template.
home-layout-changed = Your Home changed on another device. Look it over and save again.
    .title = Home changed
home-too-many-pins =
    { $count ->
        [one] Home holds up to { $count } pin. Unpin one to pin another.
       *[other] Home holds up to { $count } pins. Unpin one to pin another.
    }
    .title = Too many pins
home-too-many-widgets =
    { $count ->
        [one] Home holds up to { $count } widget. Remove one to add another.
       *[other] Home holds up to { $count } widgets. Remove one to add another.
    }
    .title = Too many widgets
layout-changed =
    .title = Layout changed
layout-changed-days =
    { $count ->
        [one] { $name } changed the layout { $count } day ago.
       *[other] { $name } changed the layout { $count } days ago.
    }
layout-changed-hours =
    { $count ->
        [one] { $name } changed the layout { $count } hour ago.
       *[other] { $name } changed the layout { $count } hours ago.
    }
layout-changed-just-now = { $name } changed the layout just now.
layout-changed-minutes =
    { $count ->
        [one] { $name } changed the layout { $count } minute ago.
       *[other] { $name } changed the layout { $count } minutes ago.
    }
mutes-too-many =
    { $count ->
        [one] You can mute up to { $count } agent or goal in { $namespace }. Unmute one to mute another.
       *[other] You can mute up to { $count } agents and goals in { $namespace }. Unmute one to mute another.
    }
    .title = Too many mutes
pin-not-offered = Pins hold goals, Knowledge entries, live views, files and links.
    .title = Pin not offered
pin-in-open-proposal = { $name } is in a change still waiting; pin it once the change is approved.
    .title = File is in an open proposal
pin-not-pinned = { $target } isn't pinned in { $space }.
    .title = Record not pinned
pin-place-out-of-range =
    { $count ->
        [one] { $space } has { $count } pin; choose a place from 1 to { $count }.
       *[other] { $space } has { $count } pins; choose a place from 1 to { $count }.
    }
    .title = Pin place out of range
previews-not-ready = This preview is still being prepared.
    .title = Preview not ready

token-control = Token { $name } can't change members, settings, agents or tokens, or export. Run it from your own CLI sign-in: lorebay login.
token-read-only = Token { $name } can only read. Run it from your own CLI sign-in: lorebay login.
token-space-only = Token { $name } acts only in { $space }.
token-expired = Token { $name } expired on { $at }, so this call was refused.
token-revoked = Token { $name } was revoked, so this call was refused.
token-stopped = Token { $name } stopped: { $reason }, so this call was refused.
token-off = This server does not serve tokens.

inbox-security-token = Token { $name } can't read security notices. Run it from your own CLI sign-in: lorebay login.

token-waiting = Token { $name } waits for an OK from { $whom }, so this call was refused.

token-held = Token { $name } is held: { $reason }, so this call was refused.

record-field-erased = Erased by the server's operator · { $date }
