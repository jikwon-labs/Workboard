// std::fs's calls on files kept in memory (the web app). One thread, as a
// browser page is; the lock is only what a static needs.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use web_time::SystemTime;

#[derive(Clone)]
pub(crate) enum Node {
    File { data: Arc<Vec<u8>>, at: SystemTime },
    Dir,
}

#[derive(Default)]
pub(crate) struct Disk {
    pub(crate) nodes: BTreeMap<PathBuf, Node>,
    /// files written or removed since they were last saved (web.rs)
    pub(crate) dirty: std::collections::BTreeSet<PathBuf>,
}

static DISK: Mutex<Option<Disk>> = Mutex::new(None);

pub(crate) struct Guard(MutexGuard<'static, Option<Disk>>);

impl std::ops::Deref for Guard {
    type Target = Disk;
    fn deref(&self) -> &Disk {
        self.0.as_ref().expect("disk")
    }
}

impl std::ops::DerefMut for Guard {
    fn deref_mut(&mut self) -> &mut Disk {
        self.0.as_mut().expect("disk")
    }
}

pub(crate) fn disk() -> Guard {
    let mut g = DISK.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = Some(Disk::default());
    }
    Guard(g)
}

/// A path without `.` and `..`, from the root.
pub(crate) fn clean(p: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for c in p.components() {
        match c {
            Component::Normal(n) => out.push(n),
            Component::ParentDir => {
                out.pop();
            }
            _ => {}
        }
    }
    out
}

fn not_found(p: &Path) -> io::Error {
    io::Error::new(
        ErrorKind::NotFound,
        format!("{}: no such file", p.display()),
    )
}

impl Disk {
    fn is_dir(&self, p: &Path) -> bool {
        p == Path::new("/") || matches!(self.nodes.get(p), Some(Node::Dir))
    }

    fn make_dirs(&mut self, p: &Path) -> io::Result<()> {
        let mut at = PathBuf::from("/");
        for c in p.components() {
            if let Component::Normal(n) = c {
                at.push(n);
                match self.nodes.get(&at) {
                    Some(Node::Dir) => {}
                    Some(Node::File { .. }) => {
                        return Err(io::Error::new(
                            ErrorKind::AlreadyExists,
                            format!("{}: a file is there", at.display()),
                        ))
                    }
                    None => {
                        self.nodes.insert(at.clone(), Node::Dir);
                    }
                }
            }
        }
        Ok(())
    }

    fn put(&mut self, p: PathBuf, data: Arc<Vec<u8>>) -> io::Result<()> {
        if self.is_dir(&p) {
            return Err(io::Error::new(
                ErrorKind::IsADirectory,
                format!("{}: is a folder", p.display()),
            ));
        }
        match p.parent() {
            Some(dir) if self.is_dir(dir) => {}
            _ => return Err(not_found(&p)),
        }
        self.dirty.insert(p.clone());
        self.nodes.insert(
            p,
            Node::File {
                data,
                at: SystemTime::now(),
            },
        );
        Ok(())
    }

    fn get(&self, p: &Path) -> io::Result<Arc<Vec<u8>>> {
        match self.nodes.get(p) {
            Some(Node::File { data, .. }) => Ok(data.clone()),
            Some(Node::Dir) => Err(io::Error::new(
                ErrorKind::IsADirectory,
                format!("{}: is a folder", p.display()),
            )),
            None => Err(not_found(p)),
        }
    }

    /// The paths below `p` (not `p` itself).
    fn below(&self, p: &Path) -> Vec<PathBuf> {
        self.nodes
            .keys()
            .filter(|k| k.starts_with(p) && k.as_path() != p)
            .cloned()
            .collect()
    }
}

pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let p = clean(path.as_ref());
    disk().get(&p).map(|d| (*d).clone())
}

/// A file's bytes without copying them (not in std).
pub fn read_shared(path: impl AsRef<Path>) -> io::Result<Arc<Vec<u8>>> {
    let p = clean(path.as_ref());
    disk().get(&p)
}

pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|e| io::Error::new(ErrorKind::InvalidData, e))
}

pub fn write(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> io::Result<()> {
    let p = clean(path.as_ref());
    let r = disk().put(p, Arc::new(contents.as_ref().to_vec()));
    crate::web::save_soon();
    r
}

pub fn create_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
    disk().make_dirs(&clean(path.as_ref()))
}

pub fn create_dir(path: impl AsRef<Path>) -> io::Result<()> {
    let p = clean(path.as_ref());
    let mut d = disk();
    if d.nodes.contains_key(&p) {
        return Err(io::Error::new(ErrorKind::AlreadyExists, "already there"));
    }
    match p.parent() {
        Some(dir) if d.is_dir(dir) => {}
        _ => return Err(not_found(&p)),
    }
    d.nodes.insert(p, Node::Dir);
    Ok(())
}

pub fn remove_file(path: impl AsRef<Path>) -> io::Result<()> {
    let p = clean(path.as_ref());
    let mut d = disk();
    match d.nodes.get(&p) {
        Some(Node::File { .. }) => {
            d.nodes.remove(&p);
            d.dirty.insert(p);
            drop(d);
            crate::web::save_soon();
            Ok(())
        }
        Some(Node::Dir) => Err(io::Error::new(ErrorKind::IsADirectory, "is a folder")),
        None => Err(not_found(&p)),
    }
}

pub fn remove_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
    let p = clean(path.as_ref());
    let mut d = disk();
    if !d.is_dir(&p) {
        return Err(not_found(&p));
    }
    for k in d.below(&p) {
        if let Some(Node::File { .. }) = d.nodes.remove(&k) {
            d.dirty.insert(k);
        }
    }
    d.nodes.remove(&p);
    drop(d);
    crate::web::save_soon();
    Ok(())
}

pub fn remove_dir(path: impl AsRef<Path>) -> io::Result<()> {
    let p = clean(path.as_ref());
    let mut d = disk();
    if !d.is_dir(&p) {
        return Err(not_found(&p));
    }
    if !d.below(&p).is_empty() {
        return Err(io::Error::new(
            ErrorKind::DirectoryNotEmpty,
            "the folder isn't empty",
        ));
    }
    d.nodes.remove(&p);
    Ok(())
}

pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    let from = clean(from.as_ref());
    let to = clean(to.as_ref());
    let mut d = disk();
    let Some(node) = d.nodes.get(&from).cloned() else {
        return Err(not_found(&from));
    };
    match to.parent() {
        Some(dir) if d.is_dir(dir) => {}
        _ => return Err(not_found(&to)),
    }
    match node {
        Node::File { .. } => {
            d.nodes.remove(&from);
            d.nodes.insert(to.clone(), node);
            d.dirty.insert(from);
            d.dirty.insert(to);
        }
        Node::Dir => {
            let kids = d.below(&from);
            d.nodes.remove(&from);
            d.nodes.insert(to.clone(), Node::Dir);
            for k in kids {
                let rest = k.strip_prefix(&from).expect("below").to_path_buf();
                if let Some(n) = d.nodes.remove(&k) {
                    let dest = to.join(rest);
                    if matches!(n, Node::File { .. }) {
                        d.dirty.insert(k);
                        d.dirty.insert(dest.clone());
                    }
                    d.nodes.insert(dest, n);
                }
            }
        }
    }
    drop(d);
    crate::web::save_soon();
    Ok(())
}

pub fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<u64> {
    let from = clean(from.as_ref());
    let to = clean(to.as_ref());
    let mut d = disk();
    let data = d.get(&from)?;
    let n = data.len() as u64;
    d.put(to, data)?;
    drop(d);
    crate::web::save_soon();
    Ok(n)
}

pub fn hard_link(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    copy(from, to).map(|_| ())
}

#[derive(Clone, Debug)]
pub struct FileType {
    dir: bool,
}

impl FileType {
    pub fn is_dir(&self) -> bool {
        self.dir
    }
    pub fn is_file(&self) -> bool {
        !self.dir
    }
    pub fn is_symlink(&self) -> bool {
        false
    }
}

#[derive(Clone, Debug)]
pub struct Metadata {
    dir: bool,
    len: u64,
    at: SystemTime,
}

impl Metadata {
    pub fn len(&self) -> u64 {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn is_dir(&self) -> bool {
        self.dir
    }
    pub fn is_file(&self) -> bool {
        !self.dir
    }
    pub fn file_type(&self) -> FileType {
        FileType { dir: self.dir }
    }
    pub fn modified(&self) -> io::Result<SystemTime> {
        Ok(self.at)
    }
    pub fn created(&self) -> io::Result<SystemTime> {
        Ok(self.at)
    }
    pub fn accessed(&self) -> io::Result<SystemTime> {
        Ok(self.at)
    }
}

pub fn metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    let p = clean(path.as_ref());
    let d = disk();
    if d.is_dir(&p) {
        return Ok(Metadata {
            dir: true,
            len: 0,
            at: SystemTime::UNIX_EPOCH,
        });
    }
    match d.nodes.get(&p) {
        Some(Node::File { data, at }) => Ok(Metadata {
            dir: false,
            len: data.len() as u64,
            at: *at,
        }),
        _ => Err(not_found(&p)),
    }
}

pub fn symlink_metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    metadata(path)
}

pub fn canonicalize(path: impl AsRef<Path>) -> io::Result<PathBuf> {
    let p = clean(path.as_ref());
    metadata(&p).map(|_| p)
}

/// Nothing to set in a browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permissions;

impl Permissions {
    pub fn readonly(&self) -> bool {
        false
    }
    pub fn set_readonly(&mut self, _: bool) {}
}

pub fn set_permissions(_: impl AsRef<Path>, _: Permissions) -> io::Result<()> {
    Ok(())
}

#[derive(Debug)]
pub struct DirEntry {
    path: PathBuf,
}

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.path.clone()
    }
    pub fn file_name(&self) -> OsString {
        self.path
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_default()
    }
    pub fn metadata(&self) -> io::Result<Metadata> {
        metadata(&self.path)
    }
    pub fn file_type(&self) -> io::Result<FileType> {
        self.metadata().map(|m| m.file_type())
    }
}

pub struct ReadDir(std::vec::IntoIter<PathBuf>);

impl Iterator for ReadDir {
    type Item = io::Result<DirEntry>;
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|path| Ok(DirEntry { path }))
    }
}

pub fn read_dir(path: impl AsRef<Path>) -> io::Result<ReadDir> {
    let p = clean(path.as_ref());
    let d = disk();
    if !d.is_dir(&p) {
        return Err(not_found(&p));
    }
    let kids: Vec<PathBuf> = d
        .nodes
        .keys()
        .filter(|k| k.parent() == Some(p.as_path()))
        .cloned()
        .collect();
    Ok(ReadDir(kids.into_iter()))
}

#[derive(Clone, Debug, Default)]
pub struct OpenOptions {
    read: bool,
    write: bool,
    append: bool,
    truncate: bool,
    create: bool,
    create_new: bool,
}

impl OpenOptions {
    pub fn new() -> OpenOptions {
        OpenOptions::default()
    }
    pub fn read(&mut self, on: bool) -> &mut Self {
        self.read = on;
        self
    }
    pub fn write(&mut self, on: bool) -> &mut Self {
        self.write = on;
        self
    }
    pub fn append(&mut self, on: bool) -> &mut Self {
        self.append = on;
        self
    }
    pub fn truncate(&mut self, on: bool) -> &mut Self {
        self.truncate = on;
        self
    }
    pub fn create(&mut self, on: bool) -> &mut Self {
        self.create = on;
        self
    }
    pub fn create_new(&mut self, on: bool) -> &mut Self {
        self.create_new = on;
        self
    }
    pub fn open(&self, path: impl AsRef<Path>) -> io::Result<File> {
        let p = clean(path.as_ref());
        let writes = self.write || self.append;
        let had = disk().get(&p);
        let data = match had {
            Ok(_) if self.create_new => {
                return Err(io::Error::new(ErrorKind::AlreadyExists, "already there"))
            }
            Ok(d) if self.truncate && writes => {
                drop(d);
                Vec::new()
            }
            Ok(d) => (*d).clone(),
            Err(e) if e.kind() == ErrorKind::NotFound && (self.create || self.create_new) => {
                if !writes {
                    return Err(io::Error::new(
                        ErrorKind::InvalidInput,
                        "create needs write",
                    ));
                }
                disk().put(p.clone(), Arc::new(Vec::new()))?;
                Vec::new()
            }
            Err(e) => return Err(e),
        };
        let pos = if self.append { data.len() as u64 } else { 0 };
        Ok(File {
            path: p,
            data,
            pos,
            writes,
            append: self.append,
            changed: self.truncate && writes,
        })
    }
}

/// An open file: its bytes, written back when it is flushed or dropped.
#[derive(Debug)]
pub struct File {
    path: PathBuf,
    data: Vec<u8>,
    pos: u64,
    writes: bool,
    append: bool,
    changed: bool,
}

impl File {
    pub fn open(path: impl AsRef<Path>) -> io::Result<File> {
        OpenOptions::new().read(true).open(path)
    }
    pub fn create(path: impl AsRef<Path>) -> io::Result<File> {
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
    }
    pub fn options() -> OpenOptions {
        OpenOptions::new()
    }
    pub fn metadata(&self) -> io::Result<Metadata> {
        Ok(Metadata {
            dir: false,
            len: self.data.len() as u64,
            at: SystemTime::now(),
        })
    }
    pub fn set_len(&mut self, len: u64) -> io::Result<()> {
        self.data.resize(len as usize, 0);
        self.changed = true;
        Ok(())
    }
    pub fn set_modified(&self, at: SystemTime) -> io::Result<()> {
        if let Some(Node::File { at: was, .. }) = disk().nodes.get_mut(&self.path) {
            *was = at;
        }
        Ok(())
    }
    pub fn sync_all(&self) -> io::Result<()> {
        self.store()
    }
    pub fn sync_data(&self) -> io::Result<()> {
        self.store()
    }
    /// One page, one app: nobody else to lock out.
    pub fn try_lock(&self) -> Result<(), TryLockError> {
        Ok(())
    }
    pub fn lock(&self) -> io::Result<()> {
        Ok(())
    }
    pub fn unlock(&self) -> io::Result<()> {
        Ok(())
    }

    fn store(&self) -> io::Result<()> {
        if !self.writes || !self.changed {
            return Ok(());
        }
        let r = disk().put(self.path.clone(), Arc::new(self.data.clone()));
        crate::web::save_soon();
        r
    }
}

#[derive(Debug)]
pub enum TryLockError {
    Error(io::Error),
    WouldBlock,
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = self.store();
    }
}

impl Read for File {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let at = (self.pos as usize).min(self.data.len());
        let n = buf.len().min(self.data.len() - at);
        buf[..n].copy_from_slice(&self.data[at..at + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Write for File {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !self.writes {
            return Err(io::Error::new(
                ErrorKind::PermissionDenied,
                "opened to read",
            ));
        }
        if self.append {
            self.pos = self.data.len() as u64;
        }
        let at = self.pos as usize;
        if at > self.data.len() {
            self.data.resize(at, 0);
        }
        let over = buf.len().min(self.data.len() - at);
        self.data[at..at + over].copy_from_slice(&buf[..over]);
        self.data.extend_from_slice(&buf[over..]);
        self.pos += buf.len() as u64;
        self.changed = true;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.store()
    }
}

impl Seek for File {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let next = match to {
            SeekFrom::Start(n) => n as i64,
            SeekFrom::End(n) => self.data.len() as i64 + n,
            SeekFrom::Current(n) => self.pos as i64 + n,
        };
        if next < 0 {
            return Err(io::Error::new(ErrorKind::InvalidInput, "before the start"));
        }
        self.pos = next as u64;
        Ok(self.pos)
    }
}

/// What std has as methods of a path.
pub trait PathFs {
    fn fs_exists(&self) -> bool;
    fn fs_is_file(&self) -> bool;
    fn fs_is_dir(&self) -> bool;
    fn fs_metadata(&self) -> io::Result<Metadata>;
}

impl<P: AsRef<Path> + ?Sized> PathFs for P {
    fn fs_exists(&self) -> bool {
        metadata(self.as_ref()).is_ok()
    }
    fn fs_is_file(&self) -> bool {
        metadata(self.as_ref()).is_ok_and(|m| m.is_file())
    }
    fn fs_is_dir(&self) -> bool {
        metadata(self.as_ref()).is_ok_and(|m| m.is_dir())
    }
    fn fs_metadata(&self) -> io::Result<Metadata> {
        metadata(self.as_ref())
    }
}

pub fn exists(path: impl AsRef<Path>) -> io::Result<bool> {
    Ok(path.as_ref().fs_exists())
}
