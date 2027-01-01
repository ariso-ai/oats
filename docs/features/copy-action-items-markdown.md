# Copy action items as a Markdown checklist (issue #586)

## Problem

After a meeting, moving its follow-ups into another tool like a tracker or a chat takes
several steps. You open the notes, select the action items by hand, and fix up the
formatting. The request is for one click on the meeting detail view that puts the
action items on the clipboard as a plain Markdown checklist (`- [ ] …`), ready to paste,
without opening the notes editor. It has to work in both cloud and offline mode.

The two modes store action items differently:

- **Cloud (Ariso):** the detail view already has structured items with an optional owner
  name (`MeetingActionItem.name`) and shows them in the "Action Items" section.
- **Offline:** the local detail view has no structured items (`actionItems: []`). The
  items exist only as tasks or bullets under `## Action Items` in the note markdown.
  `vault::note_tasks` already parses those for the Todos tab.

## What we'll build

A **Copy action items** button on the meeting detail view (`library` window). It writes a
Markdown checklist to the clipboard and briefly shows "Copied". The output is only the
items, one per line:

```
- [ ] Send pricing deck (Dana)
- [ ] Book the venue
```

- **Cloud:** the button sits in the Action Items section header. Items come from
  `detail.actionItems`, which is already loaded, so copying makes no new request. When an
  item has an owner name, it's added in parentheses at the end of the line. Items with
  no owner and "Unassigned" items get no suffix.
- **Offline:** the button sits above the rendered local note. It appears only when the
  note has open action items. Items come from the note that's already loaded, using the
  same rules as `note_tasks`, so the copied list matches the Todos tab. That includes the
  fallback for old notes made of plain bullets. Offline items have no assignee, so they
  get no suffix. Nothing leaves the device: the text goes from the note on disk to the
  system clipboard, and that's all.
- **Only open items are copied.** Items marked done (`[x]`) or cancelled in the note are
  skipped, since the point is to move work that's still open into another tool. Cloud
  detail items don't carry a completion state, so all of them are copied.
- The button is hidden when a meeting has no action items. It's disabled while the
  meeting is still recording.
- The clipboard write uses `navigator.clipboard.writeText`, as
  `ShareMeetingPopover.vue` already does. It needs no plugin and no new entry in
  `src-tauri/capabilities/`.

The main trade-off is offline parsing. It should reuse the `note_tasks` rules rather than
use a new, looser parser in the frontend, so that the copied items, the Todos tab, and
the vault all agree on what counts as an action item. Scanning the whole vault with
`list_vault_tasks` would also work, but it's too heavy for copying one meeting's items.

## Out of scope

- A title or date heading, or a link back to the meeting. The copy holds only the items.
- Copying done items as `- [x]`.
- Other formats (plain text, CSV, Slack or Jira markup) and sending items straight to a
  tracker.
- Copying from the Todos tab, the tray, or the meeting-end prompt.
- Guessing an assignee from the free text of offline bullets.

## Risks

- **Two parsers drifting apart.** If the offline list is built in TypeScript, it can
  drift from `note_tasks` in Rust, for example in how it handles fenced code, heading
  case, or placeholder items like "None". The builder should use the Rust parser or
  share test fixtures with it.
- **Clipboard permission in the packaged build.** `navigator.clipboard` works for the
  share link today, but a failed write must say so instead of showing "Copied".
- **Markdown in item text.** Items that contain newlines or start with `-`/`#` need to
  be flattened to one line so the checklist stays valid.

## Done when

- [ ] In cloud mode, a meeting with action items shows a Copy button in the Action Items
      header. Clicking it puts `- [ ] <item> (<owner>)` lines on the clipboard, with no
      suffix for items that have no owner.
- [ ] In offline mode, a meeting whose note has open action items shows the button.
      The copied lines match that meeting's open items on the Todos tab.
- [ ] Offline, done and cancelled items are left out. Old notes made of plain bullets
      still copy.
- [ ] Offline copy makes no network request.
- [ ] The button is hidden when there are no action items and disabled while recording.
- [ ] A successful copy shows brief "Copied" feedback. A failed write shows an error
      such as "Couldn't copy to clipboard", not a success message.
- [ ] Nothing new is added to `src-tauri/capabilities/`.

## Open questions

- Is it OK for the button to sit in a different place in each mode (the Action Items
  header in cloud, above the note offline)? The offline view has no separate Action
  Items section to hold it. The other option is one spot in the detail header for both
  modes.
- Should the copied items be open ones only (this brief's choice), or should done items
  be included as `- [x]`?
