// The web app's requests to the server (see http.rs for the same calls on
// a socket): the browser's XMLHttpRequest, which tells how far a file is
// and can be stopped. Nothing in a browser page may wait, so each call is
// `async`; the app runs it as a task. Files are the browser's (wb-fs).
//
// The page comes from the server it talks to, so these are requests to its
// own address. A server at another address has to allow the page's (CORS).

use super::*;
use crate::server_url;
use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{ProgressEvent, XmlHttpRequest, XmlHttpRequestResponseType};

#[derive(Default)]
struct State {
    /// bytes so far and in all, as last heard and not yet told
    moved: Option<(u64, u64)>,
    /// the request is over: whether the server answered
    over: Option<bool>,
    waker: Option<Waker>,
}

enum Step {
    Moved(u64, u64),
    Over(bool),
}

/// A request on its way. Dropping it stops it.
struct Req {
    xhr: XmlHttpRequest,
    state: Rc<RefCell<State>>,
    _moved: Closure<dyn FnMut(ProgressEvent)>,
    _over: Closure<dyn FnMut()>,
    _failed: Closure<dyn FnMut()>,
}

struct Next<'a>(&'a Req);

impl Future for Next<'_> {
    type Output = Step;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Step> {
        let mut s = self.0.state.borrow_mut();
        if let Some((done, total)) = s.moved.take() {
            return Poll::Ready(Step::Moved(done, total));
        }
        if let Some(ok) = s.over {
            return Poll::Ready(Step::Over(ok));
        }
        s.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

impl Drop for Req {
    fn drop(&mut self) {
        self.xhr.set_onload(None);
        self.xhr.set_onerror(None);
        self.xhr.set_onabort(None);
        self.xhr.set_ontimeout(None);
        self.xhr.set_onprogress(None);
        if let Ok(up) = self.xhr.upload() {
            up.set_onprogress(None);
        }
        if self.state.borrow().over.is_none() {
            let _ = self.xhr.abort();
        }
    }
}

/// The server's address for `path` of the workspace `addr` points to.
fn url(addr: &str, path: &str) -> Result<String, String> {
    let (_, _, ws) = server_url(addr)?;
    let http = ws
        .strip_prefix("wss://")
        .map(|r| format!("https://{}", r))
        .or_else(|| ws.strip_prefix("ws://").map(|r| format!("http://{}", r)))
        .unwrap_or(ws);
    let start = http.find("://").map(|i| i + 3).unwrap_or(0);
    let end = http[start..]
        .find('/')
        .map(|i| start + i)
        .unwrap_or(http.len());
    Ok(format!(
        "{}{}{}",
        &http[..end],
        crate::workspace_prefix(addr),
        path
    ))
}

impl Req {
    /// Start `method` on `url`. `upload`: how far is the body sent (else
    /// the answer received).
    fn start(
        method: &str,
        url: &str,
        headers: &[(&str, String)],
        body: Option<&[u8]>,
        binary: bool,
        upload: bool,
        timeout_ms: u32,
    ) -> Result<Req, String> {
        let unreachable = || "Couldn't reach the server.".to_string();
        let xhr = XmlHttpRequest::new().map_err(|_| unreachable())?;
        xhr.open_with_async(method, url, true)
            .map_err(|_| unreachable())?;
        if binary {
            xhr.set_response_type(XmlHttpRequestResponseType::Arraybuffer);
        }
        xhr.set_timeout(timeout_ms);
        for (k, v) in headers {
            xhr.set_request_header(k, v).map_err(|_| unreachable())?;
        }
        let state = Rc::new(RefCell::new(State::default()));
        let wake = |s: &Rc<RefCell<State>>| {
            let w = s.borrow_mut().waker.take();
            if let Some(w) = w {
                w.wake();
            }
        };
        let s = state.clone();
        let moved = Closure::<dyn FnMut(ProgressEvent)>::new(move |e: ProgressEvent| {
            s.borrow_mut().moved = Some((e.loaded() as u64, e.total() as u64));
            wake(&s);
        });
        let s = state.clone();
        let over = Closure::<dyn FnMut()>::new(move || {
            s.borrow_mut().over = Some(true);
            wake(&s);
        });
        let s = state.clone();
        let failed = Closure::<dyn FnMut()>::new(move || {
            s.borrow_mut().over = Some(false);
            wake(&s);
        });
        xhr.set_onload(Some(over.as_ref().unchecked_ref()));
        xhr.set_onerror(Some(failed.as_ref().unchecked_ref()));
        xhr.set_onabort(Some(failed.as_ref().unchecked_ref()));
        xhr.set_ontimeout(Some(failed.as_ref().unchecked_ref()));
        if upload {
            if let Ok(up) = xhr.upload() {
                up.set_onprogress(Some(moved.as_ref().unchecked_ref()));
            }
        } else {
            xhr.set_onprogress(Some(moved.as_ref().unchecked_ref()));
        }
        let sent = match body {
            Some(b) => {
                // (a copy the browser owns: the request outlives `b`)
                let bytes = js_sys::Uint8Array::from(b);
                xhr.send_with_opt_js_u8_array(Some(&bytes))
            }
            None => xhr.send(),
        };
        sent.map_err(|_| unreachable())?;
        Ok(Req {
            xhr,
            state,
            _moved: moved,
            _over: over,
            _failed: failed,
        })
    }

    /// Wait for the answer, telling `progress` how far it is; false from
    /// it stops the request. Ok: the server answered (with any status).
    async fn finish(&self, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<u16, FileError> {
        loop {
            match Next(self).await {
                Step::Moved(done, total) => {
                    if !progress(done, total) {
                        return Err(FileError::Cancelled);
                    }
                }
                Step::Over(true) => return Ok(self.xhr.status().unwrap_or(0)),
                Step::Over(false) => return Err(FileError::Net("the connection broke off".into())),
            }
        }
    }

    fn text(&self) -> String {
        self.xhr.response_text().ok().flatten().unwrap_or_default()
    }

    fn bytes(&self) -> Vec<u8> {
        self.xhr
            .response()
            .ok()
            .and_then(|r| r.dyn_into::<js_sys::ArrayBuffer>().ok())
            .map(|b| js_sys::Uint8Array::new(&b).to_vec())
            .unwrap_or_default()
    }

    /// The answer's text when it came as bytes (an error's reason).
    fn bytes_text(&self) -> String {
        String::from_utf8_lossy(&self.bytes()).into_owned()
    }
}

fn bearer(auth: &Auth) -> (&'static str, String) {
    (
        "Authorization",
        format!("Bearer {}:{}", auth.device, auth.token),
    )
}

fn file_url(addr: &str, sha: &str) -> Result<String, FileError> {
    if !name_ok(sha) {
        return Err(FileError::Other(
            "That isn't a file name the server uses.".into(),
        ));
    }
    url(addr, &format!("/files/{}", sha)).map_err(FileError::Other)
}

/// The size of a file on the server, or None when it isn't there.
pub async fn remote_size(addr: &str, auth: &Auth, sha: &str) -> Result<Option<u64>, FileError> {
    let req = Req::start(
        "HEAD",
        &file_url(addr, sha)?,
        &[bearer(auth)],
        None,
        false,
        false,
        60_000,
    )
    .map_err(FileError::Net)?;
    match req.finish(&mut |_, _| true).await? {
        200 => Ok(req
            .xhr
            .get_response_header("Content-Length")
            .ok()
            .flatten()
            .and_then(|n| n.trim().parse().ok())),
        // HEAD has no body to tell a missing file from an older server
        404 => Ok(None),
        c => Err(fail(c, "")),
    }
}

/// Put a file on the server under its sha256. `progress(done, total)`
/// returns false to stop. Nothing is sent when the server already has it.
pub async fn upload(
    addr: &str,
    auth: &Auth,
    sha: &str,
    path: &Path,
    content_type: &str,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<(), FileError> {
    let target = file_url(addr, sha)?;
    let data = wb_fs::read_shared(path).map_err(|e| FileError::Other(e.to_string()))?;
    let total = data.len() as u64;
    if remote_size(addr, auth, sha).await? == Some(total) {
        progress(total, total);
        return Ok(());
    }
    let req = Req::start(
        "PUT",
        &target,
        &[bearer(auth), ("Content-Type", content_type.to_string())],
        Some(&data),
        false,
        true,
        0,
    )
    .map_err(FileError::Net)?;
    match req
        .finish(&mut |done, _| progress(done.min(total), total))
        .await?
    {
        200 | 201 => Ok(()),
        c => Err(fail(c, &req.text())),
    }
}

/// Fetch a file from the server into `dest`; the contents are checked
/// against the sha256 before the file is there.
pub async fn download(
    addr: &str,
    auth: &Auth,
    sha: &str,
    dest: &Path,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<(), FileError> {
    let req = Req::start(
        "GET",
        &file_url(addr, sha)?,
        &[bearer(auth)],
        None,
        true,
        false,
        0,
    )
    .map_err(FileError::Net)?;
    match req.finish(progress).await? {
        200 => {}
        c => return Err(fail(c, &req.bytes_text())),
    }
    let data = req.bytes();
    let hash: String = Sha256::digest(&data)
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect();
    if hash != sha {
        return Err(FileError::Other(
            "The file arrived damaged. Try again.".into(),
        ));
    }
    if let Some(dir) = dest.parent() {
        wb_fs::create_dir_all(dir).map_err(|e| FileError::Other(e.to_string()))?;
    }
    wb_fs::write(dest, &data).map_err(|e| FileError::Other(e.to_string()))
}

async fn send_json(
    method: &str,
    addr: &str,
    path: &str,
    auth: Option<&Auth>,
    payload: &serde_json::Value,
) -> Result<(u16, String), String> {
    let mut headers = vec![("Content-Type", "application/json".to_string())];
    if let Some(a) = auth {
        headers.push(bearer(a));
    }
    let payload = payload.to_string();
    let req = Req::start(
        method,
        &url(addr, path)?,
        &headers,
        Some(payload.as_bytes()),
        false,
        false,
        60_000,
    )?;
    let status = req
        .finish(&mut |_, _| true)
        .await
        .map_err(|e| e.explain())?;
    Ok((status, req.text()))
}

/// Ask the server to email a password-reset code (POST /auth/forgot).
pub async fn forgot_password(addr: &str, email: &str) -> Result<bool, String> {
    let payload = serde_json::json!({ "email": email.trim() });
    let (status, json) = send_json("POST", addr, "/auth/forgot", None, &payload).await?;
    forgot_answer(status, &json)
}

/// Make a new workspace on the server `addr` is on (POST /workspaces).
pub async fn create_workspace(addr: &str, auth: &Auth) -> Result<NewWorkspace, String> {
    let base = crate::server_part(addr);
    let (status, json) = send_json(
        "POST",
        &base,
        "/workspaces",
        Some(auth),
        &serde_json::json!({}),
    )
    .await?;
    created_answer(addr, status, &json)
}

/// Delete the workspace at `addr` from its server (DELETE /w/<id>).
pub async fn delete_workspace(addr: &str, auth: &Auth) -> Result<(), String> {
    if !addr.contains("/w/") {
        return Err("The server's first workspace can't be deleted.".into());
    }
    let (status, json) = send_json("DELETE", addr, "", Some(auth), &serde_json::json!({})).await?;
    deleted_answer(status, &json)
}

/// The workspaces an email and password sign in to on the server `addr` is
/// on (POST /auth/workspaces): (address, name).
pub async fn list_workspaces(
    addr: &str,
    email: &str,
    password: &str,
) -> Result<Vec<(String, String)>, String> {
    let base = crate::server_part(addr);
    let payload = serde_json::json!({ "email": email.trim(), "password": password });
    let (status, json) = send_json("POST", &base, "/auth/workspaces", None, &payload).await?;
    listed_answer(addr, status, &json)
}
