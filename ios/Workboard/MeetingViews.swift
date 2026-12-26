// Meetings: attendees, agenda and notes (More tab).

import SwiftUI
import WorkboardKit

struct MeetingsView: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav

    var body: some View {
        let ms = client.data.map { client.view.meetings($0) } ?? []
        let today = dayString()
        List {
            if ms.isEmpty {
                EmptyNote(title: "No meetings yet", systemImage: "person.3").listRowBackground(Color.clear)
            }
            let upcoming = ms.filter { $0.date >= today }
            let past = ms.filter { $0.date < today }.reversed()
            if !upcoming.isEmpty { Section("Upcoming") { ForEach(upcoming) { row($0) } } }
            if !past.isEmpty { Section("Past") { ForEach(Array(past)) { row($0) } } }
        }
        .navigationTitle("Meetings")
        .onAppear { client.rollMeetings() }
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                AddButton("New meeting", id: "newMeetingButton") {
                    let id = client.newId()
                    if client.edit({ d, me in Edits.addMeeting(&d, title: "New meeting", date: dayString(), me: me, id: id) }) { nav.path.append(.meeting(id)) }
                }
            }
        }
    }

    func row(_ m: MeetingView) -> some View {
        NavigationLink(value: Nav.Route.meeting(m.id)) {
            VStack(alignment: .leading, spacing: 2) {
                Text(m.title).fontWeight(.medium)
                (Text("\(Fmt.due(m.date)) \(Fmt.clock(m.time)) · ") + Text(m.attendees.count == 1 ? "1 person" : "\(m.attendees.count) people"))
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .accessibilityIdentifier("meeting-\(m.id)")
        .contextMenu { ItemMenuItems(route: .meeting(m.id)) }
        .sidebarPicked(.meeting(m.id))
    }
}

struct MeetingDetailView: View {
    @Environment(SyncClient.self) private var client
    @Environment(Nav.self) private var nav
    @Environment(CallManager.self) private var calls
    @Environment(\.openURL) private var openURL
    @Environment(\.dismiss) private var dismiss
    let meetingId: UInt64
    @State private var title = ""
    @State private var agenda = ""
    @State private var notes = ""
    @State private var choosingList = false
    @State private var choosingDoc = false
    @State private var made: String?
    @FocusState private var focus: Field?

    enum Field { case title, agenda, notes }

    var body: some View {
        let v = client.view
        if let data = client.data, let m = v.meetings(data).first(where: { $0.id == meetingId }) {
            let can = client.canEdit
            Form {
                Section {
                    TextField("Title", text: $title).font(.title3.weight(.semibold)).focused($focus, equals: .title).accessibilityIdentifier("meetingTitle")
                    DatePicker("When", selection: Binding(get: { Self.when(m) }, set: { d in
                        client.edit { data, _ in Edits.updateMeeting(&data, meeting: m.id, date: dayString(d), time: timeString(d)) }
                    }))
                    if m.recur == nil, let next = v.laterMeeting(data, than: m) {
                        // the series went on: how it repeats is set on its latest one
                        Button { nav.path.append(.meeting(next.id)) } label: { Label("Next: \(Fmt.due(next.date))", systemImage: "repeat") }
                            .accessibilityIdentifier("meetingNext")
                    } else {
                        Picker("Repeat", selection: Binding(get: { m.recur }, set: { r in
                            client.edit { d, _ in Edits.setMeetingRepeat(&d, meeting: m.id, to: r) }
                        })) {
                            ForEach(Edits.repeats, id: \.value) { Text(L($0.label)).tag($0.value) }
                        }
                        .accessibilityIdentifier("meetingRepeat")
                        if m.recur != nil {
                            Button("Skip this one") { client.edit { d, _ in Edits.skipMeeting(&d, meeting: m.id) } }
                                .accessibilityIdentifier("meetingSkip")
                        }
                    }
                } footer: {
                    if m.recur != nil { Text("The next meeting is made an hour after this one starts, with the same people and agenda.") }
                }
                .disabled(!can)
                Section("Attendees") {
                    ForEach(v.activeMembers) { p in
                        MemberToggleRow(member: p, on: m.attendees.contains(p.id)) {
                            client.edit { d, _ in Edits.toggleAttendee(&d, meeting: m.id, member: p.id) }
                        }
                        .disabled(!can)
                    }
                }
                Section("Agenda") {
                    TextField("What will you discuss?", text: $agenda, axis: .vertical).lineLimit(3...).focused($focus, equals: .agenda).disabled(!can)
                }
                leftOpen(data, m, can: can)
                huddle(m, can: can)
                docs(m, can: can)
                Section {
                    TextField("Write notes", text: $notes, axis: .vertical).lineLimit(6...).focused($focus, equals: .notes).disabled(!can)
                        .accessibilityIdentifier("meetingNotes")
                    let items = MeetingSeries.untickedLines(notes)
                    if !items.isEmpty {
                        Button(items.count == 1 ? "Create 1 task from action items" : "Create \(items.count) tasks from action items") {
                            save(m)
                            focus = nil
                            choosingList = true
                        }
                        .disabled(!can)
                        .accessibilityIdentifier("meetingMakeTasks")
                    }
                    if let made { Text(made).font(.footnote).foregroundStyle(.secondary) }
                } header: {
                    Text("Notes")
                } footer: {
                    Text("Lines starting with [ ] become action items; [ ] Name: is that person's.")
                }
            }
            .navigationTitle("Meeting")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if focus != nil {
                    ToolbarItem(placement: .topBarTrailing) { Button("Done") { focus = nil } }
                } else {
                    ToolbarItem(placement: .topBarTrailing) {
                        Menu {
                            Button(role: .destructive) {
                                if client.edit({ d, _ in Edits.deleteMeeting(&d, meeting: m.id) }) { dismiss() }
                            } label: { Label("Delete meeting", systemImage: "trash") }
                        } label: { Image(systemName: "ellipsis.circle") }
                            .disabled(!can)
                    }
                }
            }
            .sheet(isPresented: $choosingList) {
                ListPickerSheet(current: 0, moving: false) { list in
                    var n = 0
                    client.edit { d, me in n = Edits.meetingActionsToTasks(&d, meeting: m.id, list: list, me: me, ts: nowTs()) { client.newId() } }
                    // what is on screen is what was saved, now ticked off
                    if n > 0, let d = client.data, let now = client.view.meetings(d).first(where: { $0.id == m.id }) { notes = now.notes }
                    let where_ = client.view.list(list)?.name ?? String(localized: "the list")
                    made = n == 1 ? String(localized: "Made 1 task in \(where_).") : String(localized: "Made \(n) tasks in \(where_).")
                }
            }
            .sheet(isPresented: $choosingDoc) {
                MeetingDocPicker(has: m.docs) { doc in client.edit { d, _ in Edits.setMeetingDoc(&d, meeting: m.id, doc: doc, on: true) } }
            }
            .onAppear { title = m.title; agenda = m.agenda; notes = m.notes }
            .onChange(of: m.notes) { if focus != .notes { notes = m.notes } }
            .onChange(of: m.agenda) { if focus != .agenda { agenda = m.agenda } }
            .onChange(of: m.title) { if focus != .title { title = m.title } }
            .onChange(of: focus) { _, _ in save(m) }
            .onDisappear { save(m) }
            .saveOnLeavingApp(client) { save(m) }
        } else {
            EmptyNote(title: "This meeting is gone", systemImage: "person.3")
        }
    }

    /// What the series' earlier meetings left open, ticked where it stands.
    @ViewBuilder
    func leftOpen(_ data: JSON, _ m: MeetingView, can: Bool) -> some View {
        let left = client.view.left(data, before: m, me: client.me ?? 0)
        if !left.isEmpty {
            Section("Still open from earlier meetings") {
                ForEach(left, id: \.self) { x in
                    HStack {
                        Button { client.edit { d, me in Edits.finishLeft(&d, x, me: me, ts: nowTs()) } } label: { Image(systemName: "square") }
                            .buttonStyle(.borderless)
                            .accessibilityLabel("Done")
                            .disabled(!can || !mayTick(x))
                        switch x {
                        case .task(let id):
                            Button(client.view.task(id)?.name ?? "") { nav.path.append(.task(id)) }.buttonStyle(.borderless)
                        case .notesLine(_, _, let text), .docLine(_, _, let text):
                            Text(text)
                        }
                    }
                }
            }
        }
    }

    func mayTick(_ x: MeetingLeft) -> Bool {
        if case .docLine(let doc, _, _) = x { return client.level(ofDoc: doc) >= .edit }
        return true
    }

    /// The channel its huddle is in, with the way into it.
    @ViewBuilder
    func huddle(_ m: MeetingView, can: Bool) -> some View {
        let channels = client.view.visibleChannels(me: client.me ?? 0).filter { $0.kind == .channel }.sorted { $0.name.lowercased() < $1.name.lowercased() }
        let mine = channels.first { $0.id == m.channel }
        Section {
            Picker("Channel", selection: Binding(get: { m.channel }, set: { c in
                client.edit { d, _ in Edits.setMeetingChannel(&d, meeting: m.id, to: c) }
            })) {
                Text("None").tag(UInt64?.none)
                // someone else's private channel: only that there is one
                if let c = m.channel, mine == nil { Text("A private channel").tag(UInt64?.some(c)) }
                ForEach(channels) { Text(verbatim: "# \($0.name)").tag(UInt64?.some($0.id)) }
            }
            .disabled(!can)
            .accessibilityIdentifier("meetingChannel")
            if let mine {
                Button("Start huddle", systemImage: "phone") {
                    let live = !client.huddleMembers(in: mine.id).isEmpty
                    Task { if let link = await calls.start(channel: mine.id, client: client, announce: !live) { openURL(link) } }
                }
                .accessibilityIdentifier("meetingHuddle")
            }
        } header: {
            Text("Huddle")
        } footer: {
            if m.channel != nil { Text("Record the huddle on the day of the meeting and its notes are added below.") }
        }
    }

    @ViewBuilder
    func docs(_ m: MeetingView, can: Bool) -> some View {
        Section("Meeting notes and docs") {
            ForEach(client.view.docs(of: m, me: client.me ?? 0)) { doc in
                Button { nav.path.append(.doc(doc.id)) } label: {
                    Label(doc.title.isEmpty ? String(localized: "Untitled") : doc.title, systemImage: doc.isPrivate ? "lock" : "doc.text")
                }
                .swipeActions {
                    if can {
                        // the doc itself stays
                        Button("Unlink") { client.edit { d, _ in Edits.setMeetingDoc(&d, meeting: m.id, doc: doc.id, on: false) } }
                    }
                }
            }
            Button("Link a doc", systemImage: "link") { choosingDoc = true }
                .disabled(!can)
                .accessibilityIdentifier("meetingLinkDoc")
        }
    }

    @discardableResult
    func save(_ m: MeetingView) -> Bool {
        guard title != m.title || agenda != m.agenda || notes != m.notes else { return false }
        return client.edit { d, _ in
            Edits.updateMeeting(&d, meeting: m.id, title: title != m.title ? title : nil, agenda: agenda != m.agenda ? agenda : nil, notes: notes != m.notes ? notes : nil)
        }
    }

    static func when(_ m: MeetingView) -> Date {
        DayFormat.date(day: m.date, time: m.time) ?? Date()
    }
}

extension SyncClient {
    /// Makes the next meeting of each repeating series that is due one. Only
    /// with the team's copy at hand: without it the series may have gone on.
    func rollMeetings() {
        guard state.isConnected, canEdit, var d = data, Edits.rollMeetings(&d, now: nowTs()) else { return }
        edit { d, _ in Edits.rollMeetings(&d, now: nowTs()) }
    }
}

/// Picks a doc to put with a meeting: meeting notes first, then the latest.
struct MeetingDocPicker: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let has: [UInt64]
    let pick: (UInt64) -> Void
    @State private var query = ""

    var body: some View {
        let q = query.trimmingCharacters(in: .whitespaces)
        let docs = client.view.visibleDocs(me: client.me ?? 0).filter {
            !$0.archived && !has.contains($0.id) && (q.isEmpty || $0.title.localizedCaseInsensitiveContains(q))
        }
        NavigationStack {
            List(docs.filter(\.meetingNote) + docs.filter { !$0.meetingNote }) { d in
                Button {
                    pick(d.id)
                    dismiss()
                } label: {
                    Label(d.title.isEmpty ? String(localized: "Untitled") : d.title, systemImage: d.meetingNote ? "note.text" : "doc.text")
                }
                .accessibilityIdentifier("linkDoc-\(d.id)")
            }
            .searchable(text: $query)
            .navigationTitle("Link a doc")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
    }
}
