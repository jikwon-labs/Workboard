// Work done away from the window's drawing: reading and decoding files,
// talking to the server. On a computer each piece runs on a thread. The web
// app is a browser page, which has one thread and may never wait, so there
// the same pieces run between frames, and what talks to the server is
// `async` (the browser calls back when the answer comes).
//
// `net!(call)` is how one piece of code does both: the plain call on a
// computer, the call awaited in the web app.

use std::future::Future;

/// A call to the server's files and account routes (wb_net): it blocks on a
/// computer and is awaited in the web app, so it sits inside `bg::task` or a
/// `bg::workers` job.
#[cfg(not(target_arch = "wasm32"))]
#[macro_export]
macro_rules! net {
    ($call:expr) => {
        $call
    };
}
#[cfg(target_arch = "wasm32")]
#[macro_export]
macro_rules! net {
    ($call:expr) => {
        $call.await
    };
}

/// Run a future to its end on this thread. On a computer nothing in the
/// app's futures really waits (`net!` is a plain call there), so this is
/// one poll; the loop is for form's sake.
#[cfg(not(target_arch = "wasm32"))]
pub fn block_on<F: Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

/// Run `job` in the background: on a thread named `name`, or in the web
/// app a moment later, after the frame being drawn.
#[cfg(not(target_arch = "wasm32"))]
pub fn spawn(name: &str, job: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name(name.into()).spawn(job);
}
#[cfg(target_arch = "wasm32")]
pub fn spawn(_name: &str, job: impl FnOnce() + 'static) {
    wasm_bindgen_futures::spawn_local(async move {
        web::pause(0).await;
        job();
    });
}

/// `spawn` for work that talks to the server (`net!` inside).
#[cfg(not(target_arch = "wasm32"))]
pub fn task<F: Future<Output = ()> + Send + 'static>(name: &str, job: F) {
    spawn(name, move || block_on(job));
}
#[cfg(target_arch = "wasm32")]
pub fn task<F: Future<Output = ()> + 'static>(_name: &str, job: F) {
    wasm_bindgen_futures::spawn_local(job);
}

#[cfg(not(target_arch = "wasm32"))]
pub use std::sync::mpsc::{channel, Receiver, Sender};

/// `threads` workers named `name` that each take jobs from `rx` and run
/// `handle` on them, until every sender is gone. In the web app: up to
/// `threads` jobs at a time, each started between frames.
#[cfg(not(target_arch = "wasm32"))]
pub fn workers<J, F, Fut>(name: &str, threads: usize, rx: Receiver<J>, handle: F)
where
    J: Send + 'static,
    F: Fn(J) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()>,
{
    let rx = std::sync::Arc::new(std::sync::Mutex::new(rx));
    let handle = std::sync::Arc::new(handle);
    for _ in 0..threads {
        let (rx, handle) = (rx.clone(), handle.clone());
        spawn(name, move || loop {
            let job = rx.lock().unwrap_or_else(|e| e.into_inner()).recv();
            match job {
                Ok(job) => block_on(handle(job)),
                Err(_) => return,
            }
        });
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::{channel, workers, Receiver, Sender};

#[cfg(target_arch = "wasm32")]
pub mod web {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::future::Future;
    use std::pin::Pin;
    use std::rc::Rc;

    /// Wait `ms` (0: until the browser has drawn and handled what was
    /// waiting).
    pub async fn pause(ms: i32) {
        let promise = js_sys::Promise::new(&mut |done, _| {
            if let Some(w) = web_sys::window() {
                let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&done, ms);
            }
        });
        let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
    }

    type Handle<J> = Rc<dyn Fn(J) -> Pin<Box<dyn Future<Output = ()>>>>;

    struct Chan<J> {
        waiting: VecDeque<J>,
        handle: Option<Handle<J>>,
        running: usize,
        most: usize,
    }

    /// Where jobs go in (std's mpsc::Sender on a computer).
    pub struct Sender<J>(Rc<RefCell<Chan<J>>>);
    /// Given to `workers`, which runs what comes in.
    pub struct Receiver<J>(Rc<RefCell<Chan<J>>>);

    // A browser page has one thread: these never cross to another. The
    // app's types that hold them say Send for the computer's threads.
    unsafe impl<J> Send for Sender<J> {}
    unsafe impl<J> Sync for Sender<J> {}
    unsafe impl<J> Send for Receiver<J> {}

    impl<J> Clone for Sender<J> {
        fn clone(&self) -> Self {
            Sender(self.0.clone())
        }
    }

    pub fn channel<J: 'static>() -> (Sender<J>, Receiver<J>) {
        let c = Rc::new(RefCell::new(Chan {
            waiting: VecDeque::new(),
            handle: None,
            running: 0,
            most: 1,
        }));
        (Sender(c.clone()), Receiver(c))
    }

    impl<J: 'static> Sender<J> {
        pub fn send(&self, job: J) -> Result<(), std::sync::mpsc::SendError<J>> {
            self.0.borrow_mut().waiting.push_back(job);
            pump(&self.0);
            Ok(())
        }
    }

    fn pump<J: 'static>(chan: &Rc<RefCell<Chan<J>>>) {
        loop {
            let (job, handle) = {
                let mut c = chan.borrow_mut();
                if c.running >= c.most {
                    return;
                }
                let Some(handle) = c.handle.clone() else {
                    return;
                };
                let Some(job) = c.waiting.pop_front() else {
                    return;
                };
                c.running += 1;
                (job, handle)
            };
            let chan = chan.clone();
            wasm_bindgen_futures::spawn_local(async move {
                // (after the frame being drawn, and one job at a time
                // between frames)
                pause(0).await;
                handle(job).await;
                chan.borrow_mut().running -= 1;
                pump(&chan);
            });
        }
    }

    pub fn workers<J, F, Fut>(_name: &str, threads: usize, rx: Receiver<J>, handle: F)
    where
        J: 'static,
        F: Fn(J) -> Fut + 'static,
        Fut: Future<Output = ()> + 'static,
    {
        {
            let mut c = rx.0.borrow_mut();
            c.most = threads.max(1);
            c.handle = Some(Rc::new(move |job| Box::pin(handle(job))));
        }
        pump(&rx.0);
    }
}
