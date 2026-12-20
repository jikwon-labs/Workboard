// Sharing a screen from the web app: the browser asks which screen, window
// or tab itself, so there is one thing to pick here, and no permission to
// ask for ahead of time.

/// What to share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Share {
    /// A whole display.
    Display(u32),
    /// One window.
    Window(u32),
    /// A solid color with a moving bar; tests use it.
    Pattern([u8; 3]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Display,
    Window,
}

/// A display or window that can be shared.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub kind: SourceKind,
    pub id: u32,
    pub name: String,
    pub main: bool,
}

impl Source {
    pub fn share(&self) -> Share {
        match self.kind {
            SourceKind::Display => Share::Display(self.id),
            SourceKind::Window => Share::Window(self.id),
        }
    }
}

/// Why sharing stopped (or couldn't start).
#[derive(Clone, Debug, PartialEq)]
pub enum ScreenTrouble {
    /// The person said no to the browser's question.
    NotAllowed,
    /// The display was unplugged or the window closed.
    Gone,
    Failed(String),
}

/// Whether the screen may be shared (the browser asks each time).
pub fn allowed() -> bool {
    true
}

/// Nothing to ask ahead of time in a browser.
pub fn ask() -> bool {
    true
}

/// No such setting in a browser.
pub fn open_settings() {}

/// What can be shared: the browser shows its own list when sharing starts.
pub fn sources() -> Result<Vec<Source>, ScreenTrouble> {
    Ok(vec![Source {
        kind: SourceKind::Display,
        id: 0,
        name: "Screen".to_string(),
        main: true,
    }])
}
