//! The pages of running exports. An export works from one snapshot of the deck (see
//! [`crate::export_snapshot`]): its hidden window is served that page, not the file as it is by
//! then, at the deck file's own address with `&snapshot=<token>` in the query, so the page's
//! relative `assets/…` references resolve as the deck's do. While the page is served, so are the
//! files of the folders it names (the deck's own, and the workspace it was exported from),
//! whether or not a window still has them open: closing or switching the workspace does not
//! take a running export's assets away.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

/// The query parameter that names a served snapshot.
pub(super) const PARAM: &str = "snapshot";

struct Entry {
    /// The deck file the page stands in for.
    file: PathBuf,
    page: Arc<[u8]>,
    /// The folders whose files the page may load, resolved.
    roots: Vec<PathBuf>,
}

static SERVED: LazyLock<Mutex<HashMap<String, Entry>>> = LazyLock::new(Mutex::default);

fn served() -> std::sync::MutexGuard<'static, HashMap<String, Entry>> {
    SERVED.lock().unwrap_or_else(|e| e.into_inner())
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// A page being served to an export's window; it is served until this is dropped.
pub struct Served {
    token: String,
    file: PathBuf,
}

impl Served {
    /// The address the page is at in the deck state `state` (`print` or `static&print`).
    pub fn url(&self, state: &str) -> String {
        super::file_url(&self.file, &format!("{state}&{PARAM}={}", self.token))
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        served().remove(&self.token);
    }
}

/// Serves `page` in place of the deck `file`, with the files inside `roots` for it to load.
pub fn serve(file: &Path, page: String, roots: &[PathBuf]) -> Served {
    let token = uuid::Uuid::new_v4().simple().to_string();
    let entry = Entry {
        file: canonical(file),
        page: page.into_bytes().into(),
        roots: roots.iter().map(|root| canonical(root)).collect(),
    };
    served().insert(token.clone(), entry);
    Served {
        token,
        file: file.to_path_buf(),
    }
}

/// The page served as `token` in place of `file`; None once its export has ended, or for
/// another file.
pub(super) fn page(token: &str, file: &Path) -> Option<Arc<[u8]>> {
    let served = served();
    let entry = served.get(token)?;
    (entry.file == canonical(file)).then(|| entry.page.clone())
}

/// Whether `file` exists inside a folder a served page may load from.
pub(super) fn allows(file: &Path) -> bool {
    let served = served();
    if served.is_empty() {
        return false;
    }
    let Ok(file) = file.canonicalize() else {
        return false;
    };
    served
        .values()
        .any(|entry| entry.roots.iter().any(|root| file.starts_with(root)))
}
