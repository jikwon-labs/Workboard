// A new workspace made on this iPhone, as the Mac makes one: Data::blank
// (src/model/persist.rs) with its owner, and the people invite_people
// (src/app/menus.rs) adds to it. It goes up to an empty server (the sign-in
// screen's "Set up server") or to a workspace just made on the team server
// (Settings > Workspaces > Create workspace), where the iPhone signs in
// with a `claim` and becomes its owner (SyncClient.setUpServer and
// createWorkspace below). src/app/tests/new_workspace_golden.json, written
// by the Mac's own code, says what it must hold.
//
// The iPhone has no workspace of its own: unlike the Mac ("On this
// computer only"), every workspace it makes is on a server.

import Foundation

public enum NewWorkspace {
    /// The member that owns a new workspace, as Data::fresh makes it (id 1,
    /// the app's purple), with the email they sign in with.
    public static func owner(name: String, email: String) -> JSON {
        member(id: 1, name: name, color: [0x5f, 0x55, 0xee], email: email, role: "Owner", invited: false)
    }

    /// `me` in another workspace as the owner of a new one: the same
    /// person (name, picture, title...) as member 1, Owner, with the email
    /// their account has (create_workspace and making_ws_tick on the Mac).
    public static func owner(from me: JSON?, name fallback: String, email: String) -> JSON {
        guard var o = me, o.object != nil else { return owner(name: fallback, email: email) }
        o["id"] = .id(1)
        o["role"] = "Owner"
        o["email"] = .string(email)
        return o
    }

    /// Data::blank: one space with one list, and #general with the owner
    /// in it. `spaceName` and `listName` are "Main space" and "List" in the
    /// language the screen is in; `now` is when #general was last read.
    public static func blank(name: String, owner: JSON, spaceName: String, listName: String, now: Int64 = nowTs()) -> JSON {
        let me = owner["id"]?.uint ?? 1
        // Data::new_id on a workspace not shared yet: next_id + 1
        let (sid, lid, cid): (UInt64, UInt64, UInt64) = (1001, 1002, 1003)
        let space: JSON = [
            "id": .id(sid), "name": .string(spaceName), "color": [0x5f, 0x55, 0xee],
            "statuses": .array(StatusView.defaults.map(Edits.statusJSON)),
            "folders": [], "lists": [Edits.listJSON(id: lid, name: listName)],
            "expanded": true, "private_owner": nil, "archived": false, "hidden": false, "icon": "",
        ]
        let general: JSON = [
            "id": .id(cid), "name": "general", "kind": "Channel", "topic": "",
            "members": [.id(me)], "messages": [], "last_read": .int(now), "list": nil, "private": false,
        ]
        return [
            "workspace": .string(name),
            "spaces": [space],
            "tasks": [],
            "members": [owner],
            "me": .id(me),
            "next_id": .id(cid),
            "favorites": [],
            "dark": false,
            "docs": [],
            "channels": [general],
            "extra": extra,
        ]
    }

    /// Extra::default() with what Data::blank sets: demo_removed, and only
    /// "create_task" among the top bar tools. The personal parts (rail
    /// items, tools, notification choices...) stay on this iPhone like the
    /// Mac's (Sync.personalExtra); they're here so the copy is the Mac's.
    static let extra: JSON = {
        let text = #"""
        {
          "accent": "black", "ai_chats": [], "ai_pages_shown": true, "ai_skills": [],
          "apps": {"custom_fields": true, "multiple_assignees": true, "priorities": true, "tags": true,
                   "time_estimates": true, "time_tracking": true},
          "auto_theme": false, "automations": [], "bookmarks": [], "bookmarks_shared": true,
          "bot_icon": null, "bot_name": "", "channel_groups": [], "chat_header_views": ["pinned", "files"],
          "closed_dms": [], "dashboards": [], "demo_removed": true, "doc_folders": [], "fields": [],
          "folded_nav": [], "forms": [], "goals": [], "goals_view": "", "hidden_cards": [], "hidden_nav": [],
          "hidden_views": [], "hide_tray": false, "inbox_cleared": [], "inbox_later": [], "labs": [],
          "meetings": [], "muted_until": 0, "notepad": "",
          "notify": {"assigned": true, "channel_default": "mentions", "channel_modes": [], "chat": true,
                     "comments": true, "connection": true, "desktop": true, "direct": true, "dock_badge": true,
                     "due": true, "due_time": "09:00", "fired": [], "forms": true, "goal_milestones": true,
                     "goal_risk": true, "goals": true, "huddles": true, "keywords": "", "meeting_minutes": 10,
                     "meetings": true, "mentions": true, "quiet": false, "quiet_days": 31, "quiet_from": "09:00",
                     "quiet_to": "18:00", "reactions": false, "reminders": true, "replies": true, "scheduled": [],
                     "sound": true, "task_changes": true, "team": true},
          "pinned_tools": ["create_task"], "rail_items": ["Planner", "AI", "Teams"], "recent": [],
          "reminders": [], "replies_read": [], "replies_seen": 0, "shared": null, "sheet_rows": [],
          "starred": [],
          "sync": {"hashes": {}, "revived": {}, "stamps": {}, "tombs": {}, "v": 0, "value_hashes": {}, "values": {}},
          "teams": [], "templates": [], "trash": [], "welcome": false, "whiteboards": [],
          "workspace_color": [48, 164, 108]
        }
        """#
        return try! JSON(parsing: Data(text.utf8))
    }()

    /// The addresses typed into "Invite people": split at commas and
    /// spaces, only what looks like an email (emails_in on the Mac).
    public static func emails(in text: String) -> [String] {
        text.split(whereSeparator: { $0 == "," || $0.isWhitespace }).map(String.init)
            .filter { $0.contains("@") && $0.contains(".") }
    }

    /// The name an invited person starts with: their email's name part,
    /// with dots and underscores as spaces and each word capitalized
    /// ("dana.cho@..." is "Dana Cho").
    public static func inviteName(_ email: String) -> String {
        let local = email.split(separator: "@", maxSplits: 1, omittingEmptySubsequences: false).first.map(String.init) ?? email
        return local.replacingOccurrences(of: ".", with: " ").replacingOccurrences(of: "_", with: " ")
            .split(whereSeparator: \.isWhitespace)
            .map { w in w.prefix(1).uppercased() + w.dropFirst() }
            .joined(separator: " ")
    }

    /// invite_people: a member for each email not in the workspace yet
    /// (invited, with `role`), in #general. Their ids, in order; they ask
    /// for invite codes once the server has them.
    @discardableResult
    public static func invite(_ data: inout JSON, emails: [String], role: String) -> [UInt64] {
        var members = data["members"]?.array ?? []
        var next = data["next_id"]?.uint ?? 1000
        var added: [UInt64] = []
        for raw in emails {
            let e = raw.trimmed
            guard e.contains("@"), e.contains("."),
                  !members.contains(where: { ($0["email"]?.string ?? "").lowercased() == e.lowercased() }) else { continue }
            next += 1
            let color = Edits.statusPalette[1 + Int(next % 13)]
            members.append(member(id: next, name: inviteName(e), color: color, email: e, role: role, invited: true))
            added.append(next)
        }
        guard !added.isEmpty else { return [] }
        data["members"] = .array(members)
        data["next_id"] = .id(next)
        var channels = data["channels"]?.array ?? []
        if let i = channels.firstIndex(where: { $0["kind"]?.string == "Channel" && $0["name"]?.string == "general" }) {
            channels[i]["members"] = .array((channels[i]["members"]?.array ?? []) + added.map { .id($0) })
            data["channels"] = .array(channels)
        }
        return added
    }

    static func member(id: UInt64, name: String, color: [Int], email: String, role: String, invited: Bool) -> JSON {
        [
            "id": .id(id), "name": .string(name), "color": .array(color.map { .int(Int64($0)) }),
            "display_name": "", "title": "", "photo": nil, "email": .string(email),
            "role": .string(role), "invited": .bool(invited), "status_text": "",
        ]
    }
}

/// Why Settings > Workspaces > Create workspace didn't go ahead.
public enum CreateWorkspaceProblem: Error, Equatable, Sendable {
    /// This iPhone isn't signed in there with an account as an owner or
    /// admin (any more): sign in again first.
    case signInAgain
    /// The server said no, in its own words.
    case server(String)
}

extension SyncClient {
    /// Whether a workspace can be made on this team server from here (the
    /// Mac's server_for_new_workspace): signed in with an account to the
    /// server's first workspace, as its owner or an admin. The server
    /// checks the same (registry.rs `requester`).
    public var mayCreateWorkspace: Bool {
        settings.meFromServer && settings.accountEmail != nil && myRole?.manages == true
            && !settings.server.isEmpty && ServerAddress.workspaceID(settings.server) == nil
    }

    /// The sign-in screen's "Set up server", for a server with no workspace
    /// yet (AuthAPI.hasWorkspace): a new workspace called `workspace` goes
    /// up with `ownerName` as its owner, who signs in with `email` and
    /// `password` from now on (the Mac's How::Claim from its sign-in
    /// screen). The sign-in screen stays until the server welcomes it.
    /// What is wrong before asking the server, or nil.
    @discardableResult
    public func setUpServer(workspace: String, ownerName: String, email: String, password: String,
                            spaceName: String, listName: String) -> String? {
        let request = SignInRequest.claim(member: 1, email: email, newPassword: password).cleaned
        if let why = request.problem { return why }
        guard Self.url(from: settings.server) != nil else { return "Type the server's address first." }
        let owner = NewWorkspace.owner(name: ownerName.trimmed, email: email.trimmed)
        openNew(NewWorkspace.blank(name: workspace, owner: owner, spaceName: spaceName, listName: listName), openNow: false)
        return signIn(request)
    }

    /// Settings > Workspaces > Create workspace: make it on this team
    /// server (POST /workspaces), keep the workspace open now on this
    /// iPhone, and open the new one at once with me as its owner (signing
    /// in with my account there: a claim with my email, no password).
    /// `invite` join as `role`; the server emails each their invite code
    /// once the workspace is up (make_workspace_on_server and
    /// making_ws_tick on the Mac).
    public func createWorkspace(name: String, invite: [String], role: Role, spaceName: String, listName: String,
                                session: URLSession = .shared) async -> CreateWorkspaceProblem? {
        guard mayCreateWorkspace, let email = settings.accountEmail,
              let token = tokens.token(for: settings.server), !token.isEmpty else { return .signInAgain }
        let here = settings.server
        let address: String
        do {
            address = try await WorkspaceAPI.create(server: here, device: settings.device, token: token, session: session)
        } catch AuthError.failed(let why) {
            return .server(why)
        } catch {
            return .server("That server address doesn't look right.")
        }
        // moved elsewhere meanwhile: the new one waits on the server
        guard settings.server == here else { return nil }
        let mine = me.flatMap { id in data?["members"]?.array?.first { $0["id"]?.uint == id } }
        let owner = NewWorkspace.owner(from: mine, name: me.flatMap { view.member($0)?.name } ?? "", email: email)
        var made = NewWorkspace.blank(name: name.trimmed, owner: owner, spaceName: spaceName, listName: listName)
        let invited = NewWorkspace.invite(&made, emails: invite, role: role == .admin ? "Admin" : "Member")
        setServer(address, freshCopy: true)
        openNew(made, openNow: true)
        // my picture goes up to the new workspace from this iPhone's files
        if let photo = owner["photo"]?.string, !photo.isEmpty {
            settings.reuploads = [photo]
            storage.save(settings)
        }
        autoInvites = invited.map { (member: $0, role: role) }
        claimingNew = true
        signIn(.claim(member: 1, email: email, newPassword: nil))
        return nil
    }
}
