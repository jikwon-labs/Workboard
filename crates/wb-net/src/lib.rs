// Talking to workboard-server: the messages both sides send (JSON text over a
// WebSocket) and the app's side of the connection, which runs on its own
// thread so the window never waits for the network.
//
// Order of a connection: the app sends `hello` (with its device token, an
// invite code, an email and password, a password-reset code, or a claim on
// an empty server), the server answers `welcome` with the team's copy (and a
// new token when it issued one), then the app
// sends `push` with its shared copy whenever it changes and the server
// sends `update` to everyone when the team's copy changed. Both sides answer
// `ping` with `pong`. Owners and admins also send the access requests
// (`create_invite`, `set_role`, `revoke`, `access_list`). Anyone signed in
// may send `set_password` to set up or change their account.
//
// Deltas: when both sides say `deltas` (in hello and welcome), only what
// changed travels after the first whole copy. The app pushes the part of
// its copy that differs from what the server has (`wb_sync::delta`; merging
// it is the same as merging the whole copy, since a missing item never
// counts as deleted), and the server sends `delta` messages with the part
// of the team's copy that changed since the revision `base`. An app that
// missed a revision asks for the whole copy again (`resync`). Apps and
// servers from before deltas keep sending and getting whole copies.
//
// Accounts: an email and a password that sign a person in on any computer
// or phone. Someone joining with an invite code chooses the password then;
// the owner chooses one when setting up an empty server. A forgotten
// password is reset with a code the server emails (POST /auth/forgot).

mod addr;
mod away;
#[cfg(not(target_arch = "wasm32"))]
mod bell;
mod client;
#[cfg(not(target_arch = "wasm32"))]
mod conn;
pub mod crash;
mod http;
// the web app: the browser's WebSocket (web.rs)
pub mod notice;
mod protocol;
mod watch;
#[cfg(target_arch = "wasm32")]
mod web;
pub use addr::*;
pub use away::{is_away, set_away};
pub use client::*;
#[cfg(not(target_arch = "wasm32"))]
pub use conn::{trust_certificate, Conn};
pub use crash::{CrashGroup, CrashReport};
pub use http::{
    create_workspace, delete_workspace, download, forgot_password, list_workspaces, name_ok,
    remote_size, sha256_file, upload, Auth, FileError, NewWorkspace,
};
// the app's own updates: not in a browser, which loads the newest page
#[cfg(not(target_arch = "wasm32"))]
pub use http::{download_update, update_text};
pub use protocol::*;
pub use watch::{Caught, Watch, Watcher};

#[cfg(test)]
mod tests;
