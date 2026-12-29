// SPDX-License-Identifier: BUSL-1.1
//! The computer that offers its files.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use contracts_behaviors::typed::{Answer, Source};
use tokio::sync::{Semaphore, watch};

use crate::address::Address;
use crate::description::{Description, Id};
use crate::files::{self, Astray, File, Get, List, Other, Unread, Unreadable, get, list};
use crate::reading::{Opening, Reading};
use crate::tree::{Entries, Found, Is, NotOpened, State, Tree};

/// The giver's bindings for one session, which the application passes with its own.
pub type GiverBindings = files::giver::Bindings<Opening, ()>;

/// How many entries are read at a time.
const AT_ONCE: usize = 64;

/// How many reads of the disk go on at once in one session. A read that was started goes on though no one waits for it,
/// so a disk that doesn't answer would otherwise take up the application's threads.
const READS: usize = 8;

/// The most bytes of a reason, and of a name: `files.contract`'s sizes for them.
const REASON: usize = 1024;
const NAME: usize = 1024;

/// A folder on this computer, to offer. The same one can be offered in several sessions.
#[derive(Clone)]
pub struct Folder(pub(crate) Arc<dyn Tree>);

impl Folder {
    /// The folder at `path`, which can be a link to it.
    ///
    /// # Errors
    ///
    /// It can't be opened, is no folder, or is on a Linux older than 5.6, which can't keep to it.
    #[cfg(target_os = "linux")]
    pub fn at(path: impl AsRef<std::path::Path>) -> std::io::Result<Self> {
        Ok(Self(Arc::new(crate::linux::Root::open(path.as_ref())?)))
    }
}

/// Something offered, for as long as the taker may use it.
struct Offered {
    folder: Folder,
    withdrawn: watch::Sender<bool>,
}

/// What a request is for, and how it is worked on.
#[derive(Clone)]
pub(crate) struct Asked {
    offered: Option<Arc<Offered>>,
    reads: Arc<Semaphore>,
}

impl Default for Asked {
    /// For nothing that is offered.
    fn default() -> Self {
        Giver::new().asked(Id::default())
    }
}

impl Asked {
    /// What `read` gives, from the offered folder, where to wait for it holds nothing else up; none once the
    /// folder isn't offered.
    pub(crate) async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&dyn Tree) -> T + Send + 'static,
    ) -> Option<Result<T, contracts_behaviors::Failed>> {
        let offered = self.offered.clone()?;
        let mut withdrawn = offered.withdrawn.subscribe();
        let tree = offered.folder.0.clone();
        let reading = async {
            let turn = self.reads.clone().acquire_owned().await;
            let read = tokio::task::spawn_blocking(move || {
                // Until the read is over, whether or not anyone still waits for it.
                let _turn = turn;
                read(&*tree)
            });
            read.await
                .map_err(|_| contracts_behaviors::Failed::default())
        };
        tokio::select! {
            biased;
            _ = withdrawn.wait_for(|withdrawn| *withdrawn) => None,
            read = reading => Some(read),
        }
    }

    /// Whether the folder is still offered.
    pub(crate) fn is_offered(&self) -> bool {
        self.offered
            .as_ref()
            .is_some_and(|offered| !*offered.withdrawn.borrow())
    }
}

type Offers = Arc<Mutex<HashMap<Id, Arc<Offered>>>>;

fn locked(offers: &Offers) -> MutexGuard<'_, HashMap<Id, Arc<Offered>>> {
    offers.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Offers this computer's files, in one session.
#[derive(Clone)]
pub struct Giver {
    offers: Offers,
    reads: Arc<Semaphore>,
}

impl Default for Giver {
    fn default() -> Self {
        Self {
            offers: Offers::default(),
            reads: Arc::new(Semaphore::new(READS)),
        }
    }
}

impl Giver {
    /// One with no offers yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Its bindings, which the application passes with its own as it starts its side.
    #[must_use]
    pub fn bindings(&self) -> GiverBindings {
        let giver = self.clone();
        let reader = self.clone();
        files::giver::Bindings {
            get: get::Giver::new(get::GiverSources {
                context: move |asked: &Get| Opening::new(reader.asked(asked.offer), asked),
                opening: |opening: Arc<Opening>, _| opening,
                reading: |opening: Arc<Opening>, _| Reading::of(&opening),
            }),
            list: list::Giver::new(list::GiverSources {
                context: |_| (),
                listing: move |_, asked: List| Lister::new(&giver, asked),
            }),
        }
    }

    fn asked(&self, offer: Id) -> Asked {
        Asked {
            offered: locked(&self.offers).get(&offer).cloned(),
            reads: self.reads.clone(),
        }
    }

    /// Offers `folder` to the other computer, as `name`, until the [`Offer`] is dropped. The other computer knows of it
    /// once the application has sent it the [`Offer::description`].
    ///
    /// # Panics
    ///
    /// The system gives no random bytes.
    #[must_use = "it is offered until this is dropped"]
    pub fn offer(&self, folder: &Folder, name: &str) -> Offer {
        let mut id = Id::default();
        getrandom::fill(&mut id).expect("the system gives random bytes");
        let offered = Offered {
            folder: folder.clone(),
            withdrawn: watch::Sender::new(false),
        };
        locked(&self.offers).insert(id, Arc::new(offered));
        Offer {
            description: Description::new(id, name),
            offers: self.offers.clone(),
        }
    }
}

/// An offer. Dropping it ends the offer, and what the taker is doing in it.
pub struct Offer {
    description: Description,
    offers: Offers,
}

impl Offer {
    /// What to send the other computer, to tell it of this.
    #[must_use]
    pub fn description(&self) -> &Description {
        &self.description
    }
}

impl Drop for Offer {
    fn drop(&mut self) {
        if let Some(offered) = locked(&self.offers).remove(&self.description.id) {
            offered.withdrawn.send_replace(true);
        }
    }
}

/// Answers one request for what is in a folder, as fast as the taker takes it.
struct Lister {
    asked: Asked,
    /// None where what was asked for is no address.
    address: Option<Address>,
    entries: Option<Box<dyn Entries>>,
    queued: VecDeque<list::Listing>,
}

impl Lister {
    fn new(giver: &Giver, asked: List) -> Self {
        Self {
            asked: giver.asked(asked.offer),
            address: Address::read(asked.address),
            entries: None,
            queued: VecDeque::new(),
        }
    }
}

/// Reads the next entries of a folder, which is opened first if it isn't yet.
fn entries(
    tree: &dyn Tree,
    opened: Option<Box<dyn Entries>>,
    address: Option<Address>,
) -> (Option<Box<dyn Entries>>, VecDeque<list::Listing>) {
    let mut queued = VecDeque::new();
    let mut entries = match (opened, address) {
        (Some(entries), _) => entries,
        (None, None) => return (None, [list::Listing::Absent].into()),
        (None, Some(address)) => match tree.list(&address) {
            Ok(entries) => entries,
            Err(not) => return (None, [not_opened(not)].into()),
        },
    };
    while queued.len() < AT_ONCE {
        match entries.next() {
            Some(Ok(found)) => queued.push_back(message(found)),
            Some(Err(why)) => {
                queued.push_back(unreadable(&why));
                break;
            }
            None => {
                queued.push_back(list::Listing::Listed);
                break;
            }
        }
    }
    if !entries.still_there() {
        return (None, [list::Listing::Absent].into());
    }
    (Some(entries), queued)
}

pub(crate) fn cut(why: &str) -> String {
    why[..why.floor_char_boundary(REASON)].to_owned()
}

fn unreadable(why: &str) -> list::Listing {
    Unreadable { reason: cut(why) }.into()
}

fn not_opened(not: NotOpened) -> list::Listing {
    match not {
        NotOpened::Absent => list::Listing::Absent,
        NotOpened::Other => list::Listing::NotFolder,
        NotOpened::Unreadable(why) => unreadable(&why),
    }
}

fn message(found: Found) -> list::Listing {
    let Found {
        mut name,
        link,
        mut is,
    } = found;
    if name.len() > NAME {
        name.truncate(NAME);
        is = Is::Unread("its name is too long".to_owned());
    }
    match is {
        Is::Folder => files::Folder { name, link }.into(),
        Is::File(State {
            length,
            changed,
            etag,
        }) => File {
            name,
            link,
            length,
            changed: changed.cast_unsigned(),
            etag,
        }
        .into(),
        Is::Other => Other { name, link }.into(),
        Is::Astray => Astray { name }.into(),
        Is::Unread(why) => Unread {
            name,
            link,
            reason: cut(&why),
        }
        .into(),
    }
}

impl Source<list::Listing> for Lister {
    fn next(&mut self) -> Answer<'_, list::Listing> {
        Box::pin(async move {
            if self.queued.is_empty() {
                let (opened, address) = (self.entries.take(), self.address.take());
                let read = self.asked.read(|tree| entries(tree, opened, address));
                match read.await {
                    Some(read) => (self.entries, self.queued) = read?,
                    None => return Ok(list::Listing::Unoffered),
                }
            }
            if !self.asked.is_offered() {
                return Ok(list::Listing::Unoffered);
            }
            self.queued
                .pop_front()
                .ok_or_else(contracts_behaviors::Failed::default)
        })
    }
}
