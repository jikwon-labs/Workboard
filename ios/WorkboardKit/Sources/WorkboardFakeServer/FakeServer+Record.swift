// Recording a huddle into meeting notes (call_record), for the iPhone's
// tests and screens: with `recordsHuddles` (--record) call tokens offer it,
// as a real server with whisper set up does (server/src/notes.rs). There is
// no recorder in the room here: Record is noted and Stop recording makes
// the notes at once. The server's way of answering is kept: "Writing the
// meeting notes..." under the workspace's bot for the person who pressed
// Record (event writing_notes), then a doc of notes (a made-up summary and
// transcript) and that message turned into "Meeting notes: [title](link)"
// with the summary under it.

import Foundation
import WorkboardKit

extension FakeServer {
    /// call_record from `p`.
    func callRecord(_ ch: UInt64, on: Bool, lang: String, from p: Peer) {
        guard recordsHuddles else {
            // a real server without whisper answers so
            send(.error(code: ServerErrorCode.denied.rawValue, message: "This server can't write down recordings yet (whisper isn't set up on it)."), to: p)
            return
        }
        let member = p.member ?? 0
        if on {
            recordings[ch] = Recording(member: member, lang: lang.isEmpty ? "en" : lang, started: nowTs())
            log("recording the huddle in \(ch) for \(member)")
            return
        }
        guard let r = recordings.removeValue(forKey: ch) else { return }
        let ko = r.lang == "ko"
        let msg = Self.serverId()
        commit { snap in
            Edits.sendMessage(&snap, channel: ch, text: ko ? "녹음이 끝났습니다. 회의록을 만드는 중입니다. 몇 분 걸립니다." : "Recording ended. Writing the meeting notes; this takes a few minutes.",
                              me: r.member, id: msg, ts: nowTs())
            Self.editMessage(&snap, channel: ch, id: msg) { m in
                m["event"] = .string(HuddleRecord.writingEvent)
                m["workboard_bot"] = true
            }
        }
        log("writing the meeting notes for \(ch)")
        queue.asyncAfter(deadline: .now() + notesDelay) { [self] in
            let view = WorkspaceView(snapshot ?? [:])
            let name = view.channels.first { $0.id == ch }.map { $0.name.isEmpty ? "" : "#" + $0.name } ?? ""
            let when = Date(timeIntervalSince1970: TimeInterval(r.started))
            let f = DateFormatter()
            f.dateFormat = "yyyy-MM-dd HH:mm"
            let label = ko ? "회의록" : "Meeting notes"
            let title = name.isEmpty ? "\(label): \(f.string(from: when))" : "\(label): \(name), \(f.string(from: when))"
            let who = view.member(r.member)?.name ?? "Someone"
            let summary = ko ? "다음 출시 일정을 정하고 할 일을 나눴습니다." : "Agreed on the next release date and split up the work."
            let body = ko
                ? "## 요약\n\n\(summary)\n\n## 할 일\n\n- [ ] \(who): 출시 노트 쓰기\n\n## 전체 기록\n\n[00:00] \(who): 시작할게요."
                : "## Summary\n\n\(summary)\n\n## Action items\n\n- [ ] \(who): write the release notes\n\n## Transcript\n\n[00:00] \(who): Let's start."
            let doc = Self.serverId()
            let now = nowTs()
            commit { snap in
                snap["docs"] = .array((snap["docs"]?.array ?? []) + [[
                    "id": .id(doc), "space": nil, "owner": .id(r.member), "private": false, "archived": false,
                    "meeting_note": true, "ai": "notes", "parent": nil, "title": .string(title), "body": .string(body),
                    "created": .int(now), "updated": .int(now),
                    "versions": [["id": .id(Self.serverId()), "by": .id(r.member), "at": .int(now), "title": .string(title), "body": .string(body)]],
                ]])
                Self.editMessage(&snap, channel: ch, id: msg) { m in
                    m["text"] = .string("\(ko ? "회의록:" : "Meeting notes:") [\(title)](workboard://doc/\(doc))\n\n\(summary)")
                    m["event"] = nil
                }
            }
            log("meeting notes for \(ch): doc \(doc)")
        }
    }

    /// A change the server makes itself, stamped so every copy takes it.
    func commit(_ change: (inout JSON) -> Void) {
        var snap = snapshot ?? [:]
        var meta = SyncMeta(of: snap)
        change(&snap)
        Sync.stamp(snap, &meta, now: nowMs())
        snap.set("extra.sync", meta.json)
        snapshot = snap
        rev += 1
        wentWhole()
        broadcast(.update(data: snap, rev: rev))
    }

    static func editMessage(_ snap: inout JSON, channel: UInt64, id: UInt64, _ change: (inout JSON) -> Void) {
        guard var chans = snap["channels"]?.array, let i = chans.firstIndex(where: { $0["id"]?.uint == channel }),
              var msgs = chans[i]["messages"]?.array, let j = msgs.firstIndex(where: { $0["id"]?.uint == id }) else { return }
        change(&msgs[j])
        chans[i]["messages"] = .array(msgs)
        snap["channels"] = .array(chans)
    }

    static func serverId() -> UInt64 { UInt64(Date().timeIntervalSince1970 * 1000) * 1024 + UInt64.random(in: 900..<1023) }
}

/// A huddle being recorded: who pressed Record, in what language, since when.
struct Recording {
    let member: UInt64
    let lang: String
    let started: Int64
}
