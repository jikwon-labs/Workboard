# Workboard

![A List in Workboard: tasks grouped by status, with assignees, due dates and priorities](docs/readme/list-view.png)

A desktop work hub for small teams: spaces, lists and tasks (list, board,
calendar, Gantt, timeline and table views), chat channels and direct messages, docs,
whiteboards, forms, goals, dashboards, timesheets, meetings, reminders and
more. Built with Rust and egui for the Mac, with a Windows build and the
same app on iPad ("Workboard Desk"). Your data lives on your own
computer, and a team server of your own (or a shared folder) lets the team
work on it together. An iPhone app (`ios/`) connects to the same team server.

Workboard was built by reverse engineering the ClickUp desktop app: the
installed app was run with its debugging port open, its screens were
measured and its cached code was read, and the layout and rules were rebuilt
from scratch in Rust. `MECHANICS.md` records what was measured and which
rules were taken from it. No ClickUp code or online service is used.

In a workspace on a team server whose owner has added an Anthropic API key
(Settings > AI, see `deploy/README.md` "AI"), AI tools show up: the AI page answers
questions about the workspace with links to the tasks, docs and messages it
cites; conversations and threads can be summed up; doc pages and task
descriptions can be improved, fixed, shortened, translated or drafted; and a
task can get suggested subtasks. The AI reads only what the asker may see.

The interface is in English or Korean (Settings > Language; by default it
follows the system). Notifications for messages, mentions, assignments,
due tasks and meetings show as banners and a Dock badge (Settings >
Notifications).

On the Mac, the installed app also reaches outside its window: a menu bar
icon with the unread count, tasks due today and the huddle you are in;
Spotlight finds tasks, docs, channels and whiteboards; widgets on the
desktop and in Notification Center; Shortcuts actions; a keyboard shortcut
that adds a task from any app; and Share from other apps sends links, text
and files to Workboard.

## Screens

These were taken in a sample workspace: the team, tasks, messages and
documents in them are made up.

**Board, Calendar and Gantt views** of the same List (Timeline and Table
are views of it too):

![Board view](docs/readme/board-view.png)

![Calendar view](docs/readme/calendar-view.png)

![Gantt view](docs/readme/gantt-view.png)

**A task**, with its fields, description, subtasks and comments:

![Task window](docs/readme/task.png)

**Chat**: a channel with an attached picture, reactions, a thread and a
mention:

![Chat channel](docs/readme/chat.png)

**Docs**, with pages and the headings of the page open:

![Docs](docs/readme/docs.png)

**Whiteboards**, with sticky notes, shapes and connectors:

![Whiteboard](docs/readme/whiteboard.png)

**Dashboards**: the built-in Workspace overview:

![Dashboard](docs/readme/dashboard.png)

**Settings**:

![Settings](docs/readme/settings.png)

## Tech stack

- **Desktop app** (`src/`): Rust, egui and eframe (wgpu on Windows and
  iPad, OpenGL on the Mac), AccessKit for VoiceOver, Sparkle for Mac
  updates.
- **Team server** (`server/`, `workboard-server`): Rust, tokio and axum,
  JSON over WebSocket, workspaces saved as JSON files, lettre for invite
  mail, Apple push notifications for iPhones, whisper.cpp for huddle
  meeting notes.
- **Sync** (`crates/wb-sync`): every copy is merged item by item and field
  by field, the latest change winning, the same way with a server or a
  shared folder. `crates/wb-net` is the app's side of the server
  connection.
- **Huddles** (`crates/wb-voice`): LiveKit (WebRTC) for voice, video and
  screen sharing.
- **iPhone app** (`ios/`): Swift and SwiftUI, with the rules in the
  `WorkboardKit` package.
- **AI**: Claude through the Anthropic API, with the workspace owner's key.
- **Tests**: Rust unit, click-through and real-server integration tests,
  XCTest and XCUITest for iPhone, GitHub Actions for the Windows build.

## Run

    cargo run --release

## Working together

Workspace menu > Work together offers two ways:

- **A team server** (for example a Mac mini behind Cloudflare Tunnel at an
  https address), under
  "Or connect to your team's server":
  - **New server**: the first person types the server address, their email
    and a password. Their workspace goes up and they become the owner.
  - **Invite code**: teammates are added with Invite (their email). When the
    server has email set up it mails them a one-time code and a link;
    otherwise the code is copied from Work together > People. Joining with
    the code also sets their password.
  - **QR code**: on a computer that is signed in, Work together > Sign in on
    your phone shows a QR code. The iPhone app scans it and is signed in as
    the same person, without a password. Show code gives six letters and
    digits to type instead; the code works once, for 5 minutes.
  - **Email and password**: signs in on another computer or phone without a
    new code. "Forgot password?" mails a reset code. When the account is in
    several workspaces on that server, you choose which to open.

  One server keeps several workspaces: with a workspace on the server open,
  Create Workspace puts the new one on the same server (or, if you choose,
  on this computer only). Each has its own people, backups and files, and
  its address is the server's address plus `/w/<id>`.

  Tasks, chat and docs show up for everyone within a second or two, and
  Huddle starts a voice and video call, with screen sharing, inside the app. The server also keeps
  backups, hands out app updates and, once Apple's push service is set up,
  sends push notifications to iPhones.
  Running it: `deploy/README.md`.
- **A shared folder** that a sync app (iCloud Drive, Dropbox, Google Drive,
  OneDrive, Syncthing) shares with your teammates, without a server. Tasks,
  chat and docs merge within a few seconds; calls open in the browser (Jitsi
  Meet or your own meeting link) with a Join button posted in chat.

Archived docs are also saved as Markdown in the shared folder's `Docs archive`.

## Tests

    cargo test --workspace                       # Mac app, sync, server
    swift test --package-path ios/WorkboardKit   # iPhone app package

Logic tests, click-through tests that drive the real interface with pointer,
scroll, drag and keyboard events, and integration tests that run the real
server (voice and video tests also start `livekit-server` when it is
installed). More, including the iPhone simulator tests and testing on another
Mac: `docs/testing.md`.

## Documents

- `docs/server-design.md`: the team server's design, current state, what is
  left, and how each stage was built
- `docs/ios-design.md`: the iPhone app's design, build and tests
- `docs/ipad.md`: the desktop app on iPad (Workboard Desk)
- `docs/web.md`: the web app (the same app built for a browser, served by
  the team server at `/app/`)
- `docs/mcp.md`: connecting Claude Code or Codex to a workspace over MCP
- `docs/app-control.md`: AI tools reading and pressing the open Mac app's window (`workboard mcp`, `workboard ctl`)
- `docs/github.md`: posting GitHub pull requests and issues in channels
  that subscribe to a repository
- `docs/crashes.md`: how the apps' crashes reach the team server, and reading
  one
- `docs/cloudflare-tunnel.md`: reaching the team server through Cloudflare
  Tunnel
- `deploy/README.md`: running the server on the Mac mini (auto start, power,
  voice, email, push, admin commands, checking after a restart)
- `docs/release/README.md`: building, notarizing and publishing app updates
- `docs/testing.md`: automated tests, hands-on checks, testing on another Mac
- `docs/macbook/README.md`, `docs/macmini/README.md`: what is left to do by
  hand on the development MacBook and on the server Mac mini
  (`docs/macmini/accounts-and-mail.md`: turning on accounts and invite mail)
- `MECHANICS.md`: what was measured from the original app the interface is
  modelled on, and the rules taken from it
- `CLAUDE.md`: how changes are made in this repository (worktrees, checks,
  pushing to main)
