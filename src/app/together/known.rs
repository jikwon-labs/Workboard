// Keeping what the server had sent of the team's copy for the next start,
// so it asks for only what changed since (`Client::resume`) instead of the
// whole workspace.
//
// What is kept goes beside the workspace file (`Data::known_path`) under a
// new number, and the workspace remembers the number
// (`Extra::server_known`, only on this computer). It is asked for only when
// every welcome and update of the connection was taken in, so the
// workspace holds all it says the server sent; and the workspace gets the
// number only then, so a file with the number is never older than what is
// kept under it. A file and a copy whose numbers differ (one saved without
// the other) aren't used: the whole workspace comes as before. One that is
// older than the file is fine: the server sends again what came since.
//
// It is kept for the person signed in (`Data::me`): what the server sent is
// what that person may see, so signed in as someone else (or signing in
// again, which may be as someone else) it isn't used. And it stands for one
// run of the server: once the whole workspace comes instead (a new run, or
// the server didn't take it), the number is let go and the file emptied
// until the next keeping, so a copy kept from an earlier run is never asked
// for again, even when the app stops before the workspace is saved.

use super::*;

/// How often what the server sent is kept while changes come.
const KEEP_SECS: u64 = 60;
/// How soon an ask that wasn't answered is made again.
const RETRY_SECS: u64 = 2;

/// What is kept beside a workspace file.
#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    number: u64,
    addr: String,
    tag: u16,
    /// who was signed in (None in files from before it was kept: not used)
    #[serde(default)]
    member: Option<u64>,
    known: wb_net::Known,
}

impl App {
    /// Ask the connection for what the server has sent, to keep, when it
    /// has sent something since it was last kept (at most every KEEP_SECS);
    /// and keep its answer.
    pub(super) fn ask_known(&mut self) {
        if let Some((seen, known)) = self.sync_rt.net.as_ref().and_then(|n| n.take_known()) {
            self.sync_rt.known_open = None;
            self.keep_known(seen, known);
        }
        let rt = &self.sync_rt;
        let waiting = match rt.known_open {
            // asked and not answered: the connection answers only when the
            // count is all it has told, and an update may have been on its
            // way; so asked again once more has been taken in, or after
            // RETRY_SECS, not a KEEP_SECS later
            Some(seen) => {
                seen == rt.taken
                    && rt
                        .known_asked
                        .is_some_and(|t| t.elapsed().as_secs() < RETRY_SECS)
            }
            None => rt
                .known_asked
                .is_some_and(|t| t.elapsed().as_secs() < KEEP_SECS),
        };
        if !self.persist
            || rt.joining.is_some()
            || rt.taken_bad
            || rt.taken == rt.known_kept
            || waiting
        {
            return;
        }
        let Some(net) = &rt.net else { return };
        net.known(rt.taken);
        self.sync_rt.known_asked = Some(std::time::Instant::now());
        self.sync_rt.known_open = Some(self.sync_rt.taken);
    }

    /// The connection said what the server had sent when `seen` welcomes
    /// and updates had come: kept beside the workspace file, and the
    /// workspace saved with its number.
    fn keep_known(&mut self, seen: u64, known: wb_net::Known) {
        let Some(SharedCfg {
            server: Some(addr),
            tag,
            ..
        }) = self.data.extra.shared.clone()
        else {
            return;
        };
        if !self.persist || self.sync_rt.joining.is_some() || self.sync_rt.taken_bad {
            return;
        }
        let number = new_number();
        self.sync_rt.known_kept = seen;
        let kept = Kept {
            number,
            addr,
            tag,
            member: Some(self.data.me),
            known,
        };
        Data::write_beside(
            Data::known_path(&self.ws_file),
            Box::new(move || serde_json::to_vec(&kept).ok()),
        );
        self.data.extra.server_known = Some(number);
        self.save_soon();
    }

    /// What the server had sent when the workspace was last saved, if it
    /// was kept with it for this server (see the top).
    pub(in crate::app) fn saved_known(&self) -> Option<wb_net::Known> {
        let number = self.data.extra.server_known?;
        let cfg = self.data.extra.shared.as_ref()?;
        if !self.persist || self.sync_rt.joining.is_some() || self.sync_rt.resign.is_some() {
            return None;
        }
        let bytes = std::fs::read(Data::known_path(&self.ws_file)).ok()?;
        let kept: Kept = serde_json::from_slice(&bytes).ok()?;
        (kept.number == number
            && Some(&kept.addr) == cfg.server.as_ref()
            && kept.tag == cfg.tag
            && kept.member == Some(self.data.me))
        .then_some(kept.known)
    }

    /// The whole workspace came from the server: what was kept is of
    /// another run or wasn't taken, and isn't asked for again (see the
    /// top). The file is emptied after any keeping still being written.
    pub(super) fn forget_known(&mut self) {
        if self.data.extra.server_known.take().is_none() {
            return;
        }
        self.sync_rt.known_kept = 0;
        if self.persist {
            Data::write_beside(
                Data::known_path(&self.ws_file),
                Box::new(|| Some(b"{}".to_vec())),
            );
        }
        self.save_soon();
    }
}

/// A number that no earlier keeping had (in practice).
fn new_number() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    // read back exactly as a JSON number anywhere
    (h.finish() & ((1 << 53) - 1)).max(1)
}
