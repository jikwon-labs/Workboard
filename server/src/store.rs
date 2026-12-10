// Saving to disk: the workspace and server.json, email invites, backups
// and restoring one.

use super::*;

/// Email invitations must save both snapshots before exposing a usable code.
/// Stage both files while the hub/persistence locks keep live state unchanged.
pub(crate) fn persist_email_invite(
    home: &Path,
    canon: &Value,
    saved: &Saved,
) -> Result<(), String> {
    let workspace = home.join(WORKSPACE_FILE);
    let state = home.join(STATE_FILE);
    let workspace_tmp = tmp_path(&workspace);
    let state_tmp = tmp_path(&state);
    let result = (|| -> std::io::Result<()> {
        let before = match std::fs::read(&workspace) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        // Catch known destination failures before installing either snapshot.
        match std::fs::metadata(&state) {
            Ok(meta) if !meta.is_file() => {
                return Err(std::io::Error::other("server.json is not a regular file"));
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        write_private(&workspace_tmp, &serde_json::to_vec(canon)?)?;
        write_private(&state_tmp, &serde_json::to_vec(saved)?)?;
        commit_email_invite(&workspace, &state, before.as_deref())?;
        sync_folder(&workspace);
        Ok(())
    })();
    // Never remove a directory (including a fault-injection blocker).
    let _ = std::fs::remove_file(&workspace_tmp);
    let _ = std::fs::remove_file(&state_tmp);
    result.map_err(|e| format!("Couldn't save invitation: {e}. No new code was issued."))
}

/// Two renames are not a filesystem transaction. If the second fails, restore
/// the exact old workspace (or its absence); never install live invite state.
/// Rollback is best effort: a second I/O failure requires operator recovery.
pub(crate) fn commit_email_invite(
    workspace: &Path,
    state: &Path,
    before: Option<&[u8]>,
) -> std::io::Result<()> {
    let workspace_tmp = tmp_path(workspace);
    std::fs::rename(&workspace_tmp, workspace)?;
    if let Err(e) = std::fs::rename(tmp_path(state), state) {
        let rollback = match before {
            Some(bytes) => write_private(&workspace_tmp, bytes)
                .and_then(|()| std::fs::rename(&workspace_tmp, workspace)),
            None => std::fs::remove_file(workspace),
        };
        if let Err(rollback) = rollback {
            return Err(std::io::Error::other(format!(
                "{e}; workspace rollback also failed: {rollback}; repair workspace.json before restarting"
            )));
        }
        return Err(e);
    }
    Ok(())
}

/// Replace a file whole or not at all, even across a power loss: write a
/// temp file next to it, flush that to disk, rename it over, then flush the
/// folder. Only this user may read it: the workspace holds everyone's
/// messages, server.json the sign-ins.
pub(crate) fn write_atomic(path: &Path, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    let tmp = tmp_path(path);
    write_private(&tmp, bytes.as_ref())?;
    std::fs::rename(&tmp, path)?;
    sync_folder(path);
    Ok(())
}

/// Where [`write_atomic`] stages `path`: `workspace.json.tmp` and so on.
pub(crate) fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

/// Write `bytes` to `path` readable by this user only, and flush it to disk.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        open.mode(0o600);
        // (an older file keeps its mode when opened again)
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    let mut f = open.open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// Flush the folder holding `path`, so a rename into it lasts too (not
/// supported everywhere, so failures are ignored).
pub(crate) fn sync_folder(path: &Path) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::File::open(dir).and_then(|d| d.sync_all());
    }
}

pub(crate) fn read_json(path: &Path) -> std::io::Result<Option<Value>> {
    match std::fs::read_to_string(path) {
        Ok(s) => serde_json::from_str(&s).map(Some).map_err(|e| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("{}: {}", path.display(), e),
            )
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Load server.json; one from stage 1 (devices without tokens) keeps only its
/// revision, so those computers have to be invited again. Any other one
/// that can't be read (written by a newer server, or damaged) is an error:
/// its accounts, roles and keys must not be dropped and then saved over,
/// so the workspace isn't opened, and a copy of it is kept beside it
/// (`keep_unreadable`) to look at or put back.
///
/// Reading state comes from mine.json; one older servers kept in
/// server.json is merged in (`wb_sync::mine::merge`, newest wins per
/// entry), so nothing is lost moving from an older server, or back to one
/// and forward again. (An older server doesn't read mine.json: there apps
/// send their own state again when they connect.)
pub fn load_saved(home: &Path) -> std::io::Result<Saved> {
    let path = home.join(STATE_FILE);
    let mut saved = match read_json(&path).map_err(|e| keep_unreadable(&path, e))? {
        None => Saved::default(),
        Some(v) => match serde_json::from_value(v.clone()) {
            Ok(s) => s,
            Err(_) if stage_one(&v) => Saved {
                rev: v.get("rev").and_then(|r| r.as_u64()).unwrap_or(0),
                ..Default::default()
            },
            Err(e) => {
                return Err(keep_unreadable(
                    &path,
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("{}: {}", path.display(), e),
                    ),
                ))
            }
        },
    };
    let mine_path = home.join(MINE_FILE);
    if let Some(Value::Object(m)) =
        read_json(&mine_path).map_err(|e| keep_unreadable(&mine_path, e))?
    {
        for (k, v) in m {
            let Ok(member) = k.parse::<u64>() else {
                continue;
            };
            match saved.mine.get_mut(&member) {
                Some(old) => {
                    wb_sync::mine::merge(Arc::make_mut(old), &v);
                }
                None => {
                    saved.mine.insert(member, Arc::new(v));
                }
            }
        }
    }
    Ok(saved)
}

/// Whether server.json `v` is one from stage 1: the revision and each
/// device's tag, with no token (`{"rev": 9, "devices": {"aaaa": 3}}`).
fn stage_one(v: &Value) -> bool {
    let Some(o) = v.as_object() else {
        return false;
    };
    o.keys().all(|k| k == "rev" || k == "devices")
        && o.get("rev").is_none_or(|r| r.is_u64())
        && o.get("devices").is_none_or(|d| {
            d.as_object()
                .is_some_and(|d| d.values().all(|t| t.is_u64()))
        })
}

/// `path` couldn't be read (`why`): a copy of it is kept beside it, as
/// `<name>-unreadable-<fingerprint>.json` (the same file again, as each
/// start tries it, makes no second copy), and the error says where. The
/// file itself stays as it is: whoever can't read it doesn't write it.
pub(crate) fn keep_unreadable(path: &Path, why: std::io::Error) -> std::io::Error {
    let copy = std::fs::read(path).ok().and_then(|bytes| {
        let stem = path.file_stem()?.to_string_lossy().to_string();
        let copy = path.with_file_name(format!(
            "{}-unreadable-{:016x}.json",
            stem,
            wb_sync::fnv(&bytes)
        ));
        (copy.exists() || write_private(&copy, &bytes).is_ok()).then_some(copy)
    });
    let kept = match &copy {
        Some(c) => format!("a copy is kept at {}", c.display()),
        None => "no copy of it could be made".to_string(),
    };
    eprintln!(
        "couldn't read {} ({}); {}. It is left as it is and nothing is saved over it: fix it (or put a backup in its place) and start again.",
        path.display(),
        why,
        kept
    );
    std::io::Error::new(why.kind(), format!("{} ({})", why, kept))
}

/// mine.json for `mine` (see `Saved::mine`).
pub(crate) fn mine_file_json(mine: &BTreeMap<u64, Arc<Value>>) -> String {
    let plain: BTreeMap<u64, &Value> = mine.iter().map(|(k, v)| (*k, &**v)).collect();
    serde_json::to_string(&plain).unwrap_or_default()
}

// ------------------------------------------------------------------ backups

/// Copy the team's copy into backups/ once an hour and once a day (only when
/// it differs from the newest copy of that kind), keeping the newest
/// KEEP_HOURLY and KEEP_DAILY. Returns the files written.
pub fn backup(
    home: &Path,
    canon_json: &str,
    now: chrono::NaiveDateTime,
) -> std::io::Result<Vec<PathBuf>> {
    let dir = home.join(BACKUP_DIR);
    std::fs::create_dir_all(&dir)?;
    let mut written = vec![];
    for (kind, name, keep) in backup_names(now) {
        let mut files = backup_files(&dir, kind);
        let path = dir.join(&name);
        // (the newest is read only when this hour's or day's isn't there yet)
        let same_as_newest = || {
            files
                .last()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .is_some_and(|s| s == canon_json)
        };
        if !path.exists() && !same_as_newest() {
            write_atomic(&path, canon_json)?;
            written.push(path.clone());
            files.push(path);
            files.sort();
        }
        while files.len() > keep {
            let _ = std::fs::remove_file(files.remove(0));
        }
    }
    Ok(written)
}

/// The backups made at `now`: (kind, file name, how many of that kind are kept).
fn backup_names(now: chrono::NaiveDateTime) -> [(&'static str, String, usize); 2] {
    [
        (
            "hourly",
            now.format("hourly-%Y%m%d-%H.json").to_string(),
            KEEP_HOURLY,
        ),
        (
            "daily",
            now.format("daily-%Y%m%d.json").to_string(),
            KEEP_DAILY,
        ),
    ]
}

/// This hour's and this day's backups are there already: `backup` would
/// write nothing (so the copy needn't be written out for it).
pub fn backed_up_at(home: &Path, now: chrono::NaiveDateTime) -> bool {
    let dir = home.join(BACKUP_DIR);
    backup_names(now)
        .iter()
        .all(|(_, name, _)| dir.join(name).exists())
}

/// Backups of one kind ("hourly", "daily"), oldest first.
pub fn backup_files(dir: &Path, kind: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                        n.starts_with(&format!("{}-", kind)) && n.ends_with(".json")
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

impl Hub {
    /// Every backup, newest first.
    pub(crate) fn list_backups(&self) -> Vec<Backup> {
        let dir = self.home.join(BACKUP_DIR);
        let mut all: Vec<(std::time::SystemTime, Backup)> = ["hourly", "daily", "before-restore"]
            .iter()
            .flat_map(|k| backup_files(&dir, k))
            .filter_map(|p| {
                let meta = std::fs::metadata(&p).ok()?;
                Some((
                    meta.modified().ok()?,
                    Backup {
                        name: p.file_name()?.to_string_lossy().to_string(),
                        bytes: meta.len(),
                    },
                ))
            })
            .collect();
        all.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.name.cmp(&a.1.name)));
        all.into_iter().map(|(_, b)| b).collect()
    }

    /// A backup by its file name, only from the backups folder.
    pub(crate) fn backup_path(&self, name: &str) -> Result<PathBuf, String> {
        let ok_name = !name.contains('/')
            && !name.contains('\\')
            && !name.contains("..")
            && name.ends_with(".json")
            && ["hourly-", "daily-", "before-restore-"]
                .iter()
                .any(|p| name.starts_with(p));
        let path = self.home.join(BACKUP_DIR).join(name);
        if !ok_name || !path.is_file() {
            return Err("That backup isn't on the server.".into());
        }
        Ok(path)
    }

    /// Go back to a backup: its items win and deleted ones come back; things
    /// made after it stay. The copy from before goes to backups/ first.
    pub(crate) fn restore(&self, path: &Path) -> Result<(), String> {
        let mut data = match read_json(path) {
            Ok(Some(v)) => v,
            Ok(None) => return Err(format!("{} doesn't exist", path.display())),
            Err(e) => return Err(e.to_string()),
        };
        if !copy_shape_ok(&data) {
            return Err(format!("{} isn't a Workboard workspace", path.display()));
        }
        {
            mark_restored(&mut data, now_ms());
            let data = wb_sync::shareable(&data);
            let mut g = self.state();
            if let Some(cur) = &g.canon {
                let keep = self.home.join(BACKUP_DIR).join(format!(
                    "before-restore-{}.json",
                    chrono::Local::now().format("%Y%m%d-%H%M%S")
                ));
                let _ = std::fs::create_dir_all(self.home.join(BACKUP_DIR));
                let _ = write_atomic(&keep, &serde_json::to_string(&**cur).unwrap_or_default());
                let mut kept = backup_files(&self.home.join(BACKUP_DIR), "before-restore");
                while kept.len() > KEEP_BEFORE_RESTORE {
                    let _ = std::fs::remove_file(kept.remove(0));
                }
            }
            match g.canon.as_mut().map(Arc::make_mut) {
                Some(c) => {
                    // the restored items win; things made after the backup stay
                    let mut restored = data;
                    wb_sync::merge(&mut restored, &[c.clone()]);
                    *c = wb_sync::shareable(&restored);
                }
                None => g.canon = Some(Arc::new(data)),
            }
            self.broadcast_canon(&mut g, true);
        }
        Ok(())
    }
}
