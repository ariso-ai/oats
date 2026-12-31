# Workspace switching for the Ariso backend

Issue #537. Ariso backend only; Local mode makes no workspace request.

## Why

Someone who belongs to several Ariso workspaces (organizations) can't tell which
one oats records into, and can't change it. Meetings can land in the wrong one
unnoticed.

## What it does

**Settings → Account → Workspace** (signed in on ariso.ai)

- Several workspaces: a menu showing the current one. One: just its name.
- Loading, "Couldn't load workspaces" with Retry, and "No workspaces available".
- Guest workspaces the account can't enter are left out, as in the web app.
- Disabled while recording. The backend also refuses during an upload.
- A failed switch leaves the old workspace selected and says so.

After a switch the Library closes the open meeting and reloads meetings, todos,
and branding. The tray and notifications reconnect.

Meetings, search, the tray's events, todos, and the meetings a recording can
attach to are limited to the current workspace. Two things still cover all of
them: prep reminders, and the check that stops oats recording a call Ari joins.

Signing in starts in the account's default workspace, which the server picks.
The switched workspace lasts until sign-out.

**Pending uploads** remember their workspace. A recording from another workspace
can't be uploaded until the user switches back; it can still be played, located,
and discarded. Recordings buffered before this change carry no workspace and
upload to the current one, as before.

## Approaches

1. **Switch the server session (chosen).** The server ties a session to one
   workspace and already has the endpoints.
2. Store the workspace in oats and send it with each request: the server ignores
   it, so every endpoint would have to change.

For pending uploads, tagging was chosen over refusing to switch until the queue is
empty, because an upload that keeps failing would leave the user stuck.

## How it works

- `GET /users/organizations` lists the workspaces and marks the current one.
- `POST /users/switch-organization` returns a new session token, only as a
  `Set-Cookie`. The `switch_workspace` command reads it natively, so the token
  never reaches a webview, and stores it only once the switch has succeeded.
- `session.json` keeps the session's organization id beside the token. It is
  learned from `/auth/me` and from a switch, dropped when the token changes, and
  only accepted for the token that was used to ask.
- `buffer_pending_audio` stamps that id on the recording's metadata, which works
  offline.
- A retry spans several requests. `begin_pending_upload` takes a lease that blocks
  a switch and returns the session's organization; `end_pending_upload` releases
  it. A lease held by a closed window is ignored.
- `GET /meetings` merges all the user's workspaces unless `current_org_only=true`
  is sent. `/meeting-notes/action-items` always merges them, so oats filters its
  groups by `org_id`.
- `workspace://changed` tells the Library to drop the old workspace's data.

## Not included

Creating workspaces, changing the default workspace, and per-meeting workspaces.
