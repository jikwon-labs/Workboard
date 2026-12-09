// Recording a huddle into AI meeting notes, as the Mac does (huddle_record
// and friends in src/app/huddle.rs). The team server does the work: its
// call token says it can record (`call_token.record`); Record sends
// `call_record {channel, on: true, lang}` and the server's recorder joins
// the room as `wb-recorder` (not a person: the huddle shows "Recording"
// while it is there); Stop recording (or everyone leaving) ends it. The
// server then posts "Writing the meeting notes..." (event `writing_notes`)
// in the conversation, writes the notes with its AI into a doc, and turns
// that message into the notes' summary with a link to the doc
// (server/src/notes.rs).

import Foundation

public enum HuddleRecord {
    /// wb_net::RECORDER_IDENTITY.
    public static let recorderIdentity = "wb-recorder"
    /// The `event` of the message the server posts while it writes notes.
    public static let writingEvent = "writing_notes"
    /// How long Record or Stop recording shows as pressed without the
    /// recorder coming or going (RECORD_WAIT_SECS).
    public static let waitSeconds: TimeInterval = 15

    public static func isRecorder(_ identity: String) -> Bool { identity == recorderIdentity }

    /// notes_being_written: the server's "Writing the meeting notes"
    /// message is among the conversation's last 50.
    public static func writingNotes(_ data: JSON?, channel: UInt64) -> Bool {
        guard let c = data?["channels"]?.array?.first(where: { $0["id"]?.uint == channel }) else { return false }
        return (c["messages"]?.array ?? []).suffix(50).contains { $0["event"]?.string == writingEvent }
    }

    /// Whether a message is that one (shown turning in the conversation).
    public static func isWritingNotes(_ message: JSON) -> Bool { message["event"]?.string == writingEvent }

    /// The language to write the notes in: "ko" for a phone in Korean,
    /// else "en" (the Mac sends its own language).
    public static func lang(_ preferred: [String]) -> String {
        (preferred.first ?? "").lowercased().hasPrefix("ko") ? "ko" : "en"
    }
}

extension SyncClient {
    /// Ask the server to start (`on`) or stop recording a conversation's
    /// huddle for meeting notes, written in `lang` ("ko", "en"). A server
    /// that can't turns it down with `notice`. False when not connected.
    @discardableResult
    public func recordHuddle(channel: UInt64, on: Bool, lang: String) -> Bool {
        guard state.isConnected, let ws = socket else { return false }
        sendRequest(.callRecord(channel: channel, on: on, lang: lang), on: ws)
        return true
    }
}

/// The huddle's Record button: whether it shows, whether it shows as on.
public struct RecordState: Equatable, Sendable {
    /// The server can record this huddle (its token said so).
    public var canRecord = false
    /// The server's recorder is in the call.
    public var recording = false
    /// Record (true) or Stop recording (false) was pressed, and when, and
    /// the recorder hasn't come or gone since.
    public var want: Bool?
    public var wantAt: Date?

    public init(canRecord: Bool = false) { self.canRecord = canRecord }

    /// huddle_shows_record: the server can record it, or it is being
    /// recorded (anyone in it may stop it).
    public var shows: Bool { canRecord || recording }

    /// huddle_record_on: being recorded, or just asked for.
    public var isOn: Bool { want ?? recording }

    public mutating func press(_ on: Bool, now: Date = Date()) {
        want = on
        wantAt = now
    }

    /// Who is in the call now (LiveKit identities): the recorder there or not.
    public mutating func heard(identities: [String]) {
        recording = identities.contains(where: HuddleRecord.isRecorder)
        if want == recording {
            want = nil
            wantAt = nil
        }
    }

    /// A press the server never acted on shows as it was again.
    public mutating func tick(now: Date = Date()) {
        if let at = wantAt, now.timeIntervalSince(at) >= HuddleRecord.waitSeconds {
            want = nil
            wantAt = nil
        }
    }
}
