//! A list is an offer to open one specific file, never permission to upload.
//! Keep just the existing profile paths and binding receipts across restarts.
use super::*;
use crate::sync_server::remote::digest_matches;
use zeroize::Zeroizing;

#[derive(Clone, Copy)]
pub enum Choice<'a> {
    /// Ask only if there are several matches. A single detached copy must
    /// never silently replace the normal checkout.
    Default,
    /// Always show the list in project settings.
    List,
    Existing(&'a WorkingCopy),
    Folder(Option<&'a Path>),
}

pub enum Checkout {
    Empty,
    Ready(Link),
    Copies(Vec<WorkingCopy>),
}

#[derive(Clone)]
pub struct WorkingCopy {
    link: Link,
    digest: [u8; 32],
    registry: Option<[u8; 32]>,
    bound: bool,
}

impl WorkingCopy {
    pub fn path(&self) -> &Path {
        self.link.path()
    }

    pub fn bound(&self) -> bool {
        self.bound
    }

    pub(super) fn check(
        &self,
        link: &Link,
        bytes: &[u8],
        registry: Option<[u8; 32]>,
        profile: &Profile,
    ) -> Result<()> {
        if self.registry != registry
            || self.link != *link
            || self.digest != <[u8; 32]>::from(Sha256::digest(bytes))
            || (!self.bound && profile.resolve(self.path()).is_err())
        {
            return Err(Error::Changed);
        }
        Ok(())
    }
}

impl Project {
    pub(super) fn working_copies(
        &self,
        profile: &Profile,
        index: &Manifest,
        list: &[Link],
        registry: Option<[u8; 32]>,
        list_all: bool,
    ) -> Result<Vec<WorkingCopy>> {
        let bound = list
            .iter()
            .find(|l| l.same_server(&self.access) && l.id() == self.id);
        if bound.is_some_and(|l| l.pending || l.protected_lineage.is_some()) {
            return Ok(Vec::new());
        }
        let mut copies = Vec::new();
        let occupied: HashSet<_> = list.iter().map(|l| identity(l.path())).collect();
        // Never search neighbouring folders or accept a server path. Skip
        // the extra document read entirely for a single possible match.
        let paths = profile
            .external()
            .iter()
            .map(PathBuf::as_path)
            .filter(|path| path.file_name().is_some_and(|s| s == working::MAIN))
            .filter(|path| !occupied.contains(&identity(path)));
        if !list_all && paths.clone().take(2).count() + usize::from(bound.is_some()) < 2 {
            return Ok(copies);
        }
        for path in paths {
            self.cancel.check()?;
            let Ok(receipt) = detached::previous(&self.dir, self.link(path, &index.lineage, false))
            else {
                continue;
            };
            // A missing drive or an unreadable old copy must not prevent
            // another valid folder from being offered.
            if let Ok(copy) = self.inspect_copy(profile, path, index, receipt.as_ref(), registry) {
                copies.push(copy);
            }
        }
        self.cancel.check()?;
        // The current binding comes first, even when hidden from the
        // workspace menu. The automatic single-copy path verifies it itself.
        if let Some(link) = bound
            && (list_all || !copies.is_empty())
            && let Ok(mut current) =
                self.inspect_copy(profile, link.path(), index, Some(link), registry)
        {
            current.bound = true;
            copies.insert(0, current);
        }
        self.cancel.check()?;
        Ok(copies)
    }

    fn inspect_copy(
        &self,
        profile: &Profile,
        path: &Path,
        index: &Manifest,
        known: Option<&Link>,
        registry: Option<[u8; 32]>,
    ) -> Result<WorkingCopy> {
        let path = local(profile.checked_file(path))?;
        if known.is_none() {
            // Before reading any document on an unbound drive, require a
            // local history marker for this exact lineage. An unrelated
            // cloud workspace must not be hydrated just to populate a list.
            if !valid_id(&index.lineage) {
                return Err(Error::WrongFolder);
            }
            let root = local(Directory::root(path.parent().ok_or(Error::WrongFolder)?))?;
            let history = local(root.child(working::HISTORY))?;
            let graph = local(history.child(&index.lineage))?;
            local(graph.child("revisions"))?;
        }
        working::no_pending(&path)?;
        let raw = Zeroizing::new(local(atomic_file::read(&path))?);
        let encrypted = local(Store::server_protection(&raw))?;
        let link = self.link(&path, &index.lineage, encrypted);
        if profile.was_encrypted(&path) && !encrypted {
            return Err(Error::WrongFolder);
        }
        if let Some(known) = known {
            if known.encrypted != encrypted || known.lineage != index.lineage {
                return Err(Error::WrongFolder);
            }
        } else if !digest_matches(&raw, &index.main)
            && !working::common_revision(&path, index, encrypted)?
        {
            // A copy from an earlier client may predate local receipts.
            // A name, a path or a copied lineage marker alone is insufficient.
            return Err(Error::WrongFolder);
        }
        if !encrypted && !link.matches(&local(Store::open(&path, None))?.store) {
            return Err(Error::WrongFolder);
        }
        Ok(WorkingCopy {
            link,
            digest: Sha256::digest(&raw).into(),
            registry,
            bound: false,
        })
    }
}
