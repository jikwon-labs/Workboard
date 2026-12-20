// The app's files. On a computer these are std::fs itself. In a browser
// (the web app) there are no files, so the same calls work on files kept in
// memory, which the browser's IndexedDB keeps between visits (web.rs).
//
// App code says `use wb_fs as fs;` and calls `fs::read`, `fs::write` and the
// rest as before. What std has as methods of a path (`exists`, `is_file`,
// `is_dir`, `metadata`) is asked through `PathFs`, as those can't be
// replaced: `path.fs_exists()`.

#[cfg(not(target_arch = "wasm32"))]
mod native {
    pub use std::fs::*;
    use std::path::Path;

    /// What std has as methods of a path, by names the web app can answer
    /// too.
    pub trait PathFs {
        fn fs_exists(&self) -> bool;
        fn fs_is_file(&self) -> bool;
        fn fs_is_dir(&self) -> bool;
        fn fs_metadata(&self) -> std::io::Result<Metadata>;
    }

    impl<P: AsRef<Path> + ?Sized> PathFs for P {
        fn fs_exists(&self) -> bool {
            self.as_ref().exists()
        }
        fn fs_is_file(&self) -> bool {
            self.as_ref().is_file()
        }
        fn fs_is_dir(&self) -> bool {
            self.as_ref().is_dir()
        }
        fn fs_metadata(&self) -> std::io::Result<Metadata> {
            self.as_ref().metadata()
        }
    }
}
#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

#[cfg(target_arch = "wasm32")]
mod mem;
#[cfg(target_arch = "wasm32")]
pub mod web;
#[cfg(target_arch = "wasm32")]
pub use mem::*;
