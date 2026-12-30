// SPDX-License-Identifier: BUSL-1.1
//! Answers what a taker asks for, as `design/asking.md` says: goes through what is offered, and sends it.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use contracts_behaviors::Failed;
use contracts_behaviors::typed::{Answer, Source};

use crate::address::{Address, Name};
use crate::description::Id;
use crate::files::{self, Ask, Have, Start, ask};
use crate::giver::Asked;
use crate::reading::{Read, Reader};
use crate::solver::{Folder, Next, Solver};
use crate::tree::{Entries, Found, Is, NotOpened, Tree};

/// How many bytes of what the taker has are remembered, of the folders that are yet to be gone into, and of the large files.
const REMEMBERED: usize = 64 << 20;

/// How many files that came whole are remembered.
const WHOLE: usize = 100_000;

/// How many steps the giver takes to the next message at most, unless there is an error in this library.
const STEPS: usize = 10;

/// The most bytes of a file in one message, of a reason, and of a name: `files.contract`'s sizes for them.
const DATA: usize = 8192;
const REASON: usize = 1024;
const NAME: usize = 1024;

/// One ask, and how far the answer to it has come.
pub struct Asking {
    asked: Asked,
    walk: Mutex<Option<Walk>>,
}

/// What answers each ask, given what is offered by an id.
pub(crate) fn bind(asked: impl Fn(Id) -> Asked + Send + Sync + 'static) -> ask::Giver<Asking> {
    ask::Giver::new(ask::GiverSources {
        context: move |ask: &Ask| Asking {
            asked: asked(ask.offer),
            walk: Mutex::new(Some(Walk::new(ask, REMEMBERED, WHOLE))),
        },
        answering: |asking: Arc<Asking>, _| Entered(asking),
        reading: |asking: Arc<Asking>, _| Opened(asking),
    })
    .on_start(|asking: Arc<Asking>, start: Start| async move {
        if let Some(walk) = &mut *asking.walk() {
            walk.start(start.address);
        }
    })
    .on_have(|asking: Arc<Asking>, have: Have| async move {
        if let Some(walk) = &mut *asking.walk() {
            walk.have(have);
        }
    })
    // Each is taken before the next, and all of them before the answer begins.
    .in_order()
}

impl Asking {
    fn walk(&self) -> MutexGuard<'_, Option<Walk>> {
        self.walk.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What `next` gives, where to wait for the disk holds nothing else up; none once the folder isn't offered.
    async fn next<T: Send + 'static>(
        &self,
        next: impl FnOnce(&mut Walk, &dyn Tree) -> T + Send + 'static,
    ) -> Result<Option<T>, Failed> {
        let walk = self.walk().take();
        let mut walk = walk.ok_or_else(Failed::default)?;
        let read = self.asked.read(move |tree| {
            let next = next(&mut walk, tree);
            (walk, next)
        });
        let Some(read) = read.await else {
            return Ok(None);
        };
        let (walk, next) = read?;
        *self.walk() = Some(walk);
        Ok(self.asked.is_offered().then_some(next))
    }
}

/// Sends what comes between files.
struct Entered(Arc<Asking>);

impl Source<ask::Answering> for Entered {
    fn next(&mut self) -> Answer<'_, ask::Answering> {
        Box::pin(async move {
            let ready = self
                .0
                .walk()
                .as_mut()
                .and_then(|walk| walk.ready.pop_front());
            if let Some(ready) = ready.filter(|_| self.0.asked.is_offered()) {
                return Ok(ready);
            }
            let next = self.0.next(Walk::answer).await?;
            next.map_or(Ok(ask::Answering::Unoffered), |next| {
                next.ok_or_else(Failed::default)
            })
        })
    }
}

/// Sends what is in the file that was opened.
struct Opened(Arc<Asking>);

impl Source<ask::Reading> for Opened {
    fn next(&mut self) -> Answer<'_, ask::Reading> {
        Box::pin(async move {
            let ready = self.0.walk().as_mut().and_then(Walk::data);
            if let Some(ready) = ready.filter(|_| self.0.asked.is_offered()) {
                return Ok(ready);
            }
            let next = self.0.next(|walk, _| walk.read()).await?;
            Ok(next.flatten().unwrap_or(ask::Reading::Unoffered))
        })
    }
}

/// How far the giver has gone through what was asked for.
struct Walk {
    levels: u64,
    contents: bool,
    /// How many more of each may be sent.
    entries: u64,
    bytes: u64,
    /// The etag of each file that the taker has, and how far.
    haves: HashMap<Address, (Vec<u8>, u64)>,
    /// How many bytes more of these are remembered.
    room: usize,
    solver: Solver,
    /// The number of the last entry that has one.
    number: u64,
    ready: VecDeque<ask::Answering>,
    /// The folder that is listed, and none of its entries where it couldn't be opened.
    folder: Option<(Folder, Box<dyn Entries>)>,
    file: Option<(u64, Reader)>,
    /// What was read of that and isn't sent yet.
    data: VecDeque<u8>,
    /// The files that came whole, by their etags.
    whole: HashMap<Vec<u8>, u64>,
    room_for_whole: usize,
}

impl Walk {
    /// To remember `room` bytes at most of what the taker has, as many of the folders to go into, and `whole` files that came
    /// whole.
    fn new(ask: &Ask, room: usize, whole: usize) -> Self {
        Self {
            levels: ask.levels,
            contents: ask.contents,
            entries: ask.entries,
            bytes: ask.bytes,
            haves: HashMap::new(),
            room,
            solver: Solver::new(room),
            number: 0,
            ready: VecDeque::new(),
            folder: None,
            file: None,
            data: VecDeque::new(),
            whole: HashMap::new(),
            room_for_whole: whole,
        }
    }

    fn start(&mut self, address: Vec<u8>) {
        if self.solver.start(Address::read(address)).is_err() {
            self.ready = [ask::Answering::TooMany].into();
        }
    }

    fn have(&mut self, have: Have) {
        if let Some(address) = Address::read(have.address)
            && let Some(room) = self.room.checked_sub(address.size() + have.etag.len())
        {
            self.room = room;
            self.haves.insert(address, (have.etag, have.from));
        }
    }

    /// The next message that isn't in a file. None is an error in this library, by which it gets no further.
    fn answer(&mut self, tree: &dyn Tree) -> Option<ask::Answering> {
        (0..STEPS).find_map(|_| self.step(tree))
    }

    /// Goes on by one step, and gives the next message if there is one by then.
    fn step(&mut self, tree: &dyn Tree) -> Option<ask::Answering> {
        if let Some(ready) = self.ready.pop_front() {
            return Some(ready);
        }
        match self.solver.next() {
            Next::Look(start) => self.look(tree, start),
            Next::Enter(folder) => self.enter(tree, folder),
            Next::List(most) => self.list(most),
            Next::Read(file, address) => return Some(self.open(tree, file, &address)),
            Next::Over => return Some(ask::Answering::Done),
        }
        None
    }

    /// Looks at a place to start at.
    fn look(&mut self, tree: &dyn Tree, start: Option<Address>) {
        let (address, (link, is)) = match start {
            Some(address) => {
                let found = tree.look(&address);
                (address, found)
            }
            None => (Address::offer(), (false, Is::Astray)),
        };
        let name = Vec::new();
        self.found(0, 0, address, Found { name, link, is });
    }

    /// Opens a folder to be listed.
    fn enter(&mut self, tree: &dyn Tree, folder: Folder) {
        let why = match tree.list(&folder.address) {
            Ok(entries) => {
                self.folder = Some((folder, entries));
                return;
            }
            Err(NotOpened::Unreadable(why)) => Some(why),
            Err(NotOpened::Absent) => None,
        };
        self.solver.listed(0, false);
        self.ready.push_back(cut(folder.entry, why.as_deref()));
    }

    /// Reads the next entries of the folder that is listed, `most` of them at most.
    fn list(&mut self, most: usize) {
        let Some((folder, mut entries)) = self.folder.take() else {
            return;
        };
        let (mut read, mut ended) = (Vec::new(), None);
        while read.len() < most {
            match entries.next() {
                Some(Ok(found)) => read.push(found),
                Some(Err(why)) => {
                    ended = Some(cut(folder.entry, Some(&why)));
                    break;
                }
                None => {
                    let folder = folder.entry;
                    ended = Some(files::Listed { folder }.into());
                    break;
                }
            }
        }
        // Looked at after they were read, so that nothing that came to it since it was moved is given.
        let gone = match entries.still_there() {
            Ok(true) => None,
            Ok(false) => Some(cut(folder.entry, None)),
            Err(why) => Some(cut(folder.entry, Some(&why))),
        };
        if gone.is_some() {
            read.clear();
            ended = gone;
        }
        self.solver.listed(read.len(), ended.is_none());
        for found in read {
            let address = match Name::new(&*found.name) {
                Ok(name) => folder.address.join(&name),
                // One that is too long to send isn't gone into.
                Err(_) => Address::offer(),
            };
            self.found(folder.entry, folder.level + 1, address, found);
        }
        match ended {
            Some(ended) => self.ready.push_back(ended),
            None => self.folder = Some((folder, entries)),
        }
    }

    /// Sends an entry, or that there are too many, after which nothing else is sent.
    fn found(&mut self, under: u64, level: u64, address: Address, found: Found) {
        let Some(entries) = self.entries.checked_sub(1) else {
            self.ready.push_back(ask::Answering::TooMany);
            return;
        };
        self.entries = entries;
        let Found {
            mut name,
            link,
            mut is,
        } = found;
        if name.len() > NAME {
            name.truncate(NAME);
            is = Is::Unread("its name is too long".to_owned());
        }
        let entry = self.number + 1;
        self.ready.push_back(match is {
            Is::Folder => {
                self.number = entry;
                if level < self.levels && (level == 0 || !link) {
                    let folder = Folder {
                        entry,
                        address,
                        level,
                    };
                    if self.solver.folder(folder).is_err() {
                        self.ready.push_back(ask::Answering::TooMany);
                        return;
                    }
                }
                let folder = files::Folder {
                    entry,
                    under,
                    name,
                    link,
                };
                folder.into()
            }
            Is::File(state) => {
                self.number = entry;
                if self.contents {
                    self.solver.file(entry, address, state.length);
                }
                let file = files::File {
                    entry,
                    under,
                    name,
                    link,
                    length: state.length,
                    changed: state.changed.cast_unsigned(),
                    etag: state.etag,
                };
                file.into()
            }
            Is::Other => files::Other { under, name, link }.into(),
            Is::Astray => files::Absent { under, name }.into(),
            Is::Unread(why) => {
                let reason = short(&why);
                let unread = files::Unread {
                    under,
                    name,
                    link,
                    reason,
                };
                unread.into()
            }
        });
    }

    /// Opens a file, and says which of its contents come.
    fn open(&mut self, tree: &dyn Tree, file: u64, address: &Address) -> ask::Answering {
        let opened = tree.read(address).and_then(|opened| {
            let state = opened.state().map_err(NotOpened::Unreadable)?;
            Ok((opened, state))
        });
        let (opened, state) = match opened {
            Ok(opened) => opened,
            Err(not) => {
                let why = match &not {
                    NotOpened::Unreadable(why) => Some(&**why),
                    NotOpened::Absent => None,
                };
                let (gone, reason) = reason(why);
                return files::Unopened { file, gone, reason }.into();
            }
        };
        let have = self.haves.get(address);
        let have = have.filter(|(etag, _)| *etag == state.etag);
        let from = have.map(|(_, from)| *from);
        // The kernel's own files say that they are empty, and when they were changed can't be gone by.
        let says_empty = state.length == 0;
        if !says_empty {
            if from.is_some_and(|from| from >= state.length) {
                self.came(file, state.etag);
                return files::Had { file }.into();
            }
            if let Some(first) = self.whole.get(&state.etag) {
                let first = *first;
                return files::Same { file, first }.into();
            }
        }
        let start = from.filter(|_| !says_empty).unwrap_or(0);
        let mut reader = Reader::new(opened, state, start);
        if says_empty && reader.length() == Some(0) && from.is_some() {
            return files::Had { file }.into();
        }
        let most = usize::try_from(self.bytes).unwrap_or(DATA).min(DATA);
        if let Some((data, altered)) = reader.whole(most) {
            self.bytes = self.bytes.saturating_sub(data.len() as u64);
            if !altered && reader.is_sure() {
                self.came(file, reader.state().etag.clone());
            }
            let brief = files::Brief {
                file,
                changed: reader.state().changed.cast_unsigned(),
                etag: reader.state().etag.clone(),
                altered,
                data,
            };
            return brief.into();
        }
        let (state, length) = (reader.state(), reader.length());
        let opened = files::Opened {
            file,
            sized: length.is_some(),
            length: length.unwrap_or(0),
            changed: state.changed.cast_unsigned(),
            etag: state.etag.clone(),
            from: start,
        };
        self.file = Some((file, reader));
        opened.into()
    }

    /// Remembers a file that the taker has whole.
    fn came(&mut self, file: u64, etag: Vec<u8>) {
        if self.whole.len() < self.room_for_whole {
            self.whole.insert(etag, file);
        }
    }

    /// The next of what was read already.
    fn data(&mut self) -> Option<ask::Reading> {
        if self.data.is_empty() {
            return None;
        }
        if self.bytes == 0 {
            return Some(ask::Reading::TooLong);
        }
        let most = usize::try_from(self.bytes).unwrap_or(DATA).min(DATA);
        let data: Vec<_> = self.data.drain(..most.min(self.data.len())).collect();
        self.bytes = self.bytes.saturating_sub(data.len() as u64);
        Some(files::Data { data }.into())
    }

    /// Reads the next of the file that is open; none if there is none.
    fn read(&mut self) -> Option<ask::Reading> {
        let (file, mut reader) = self.file.take()?;
        let next = match reader.next() {
            Read::Data(data) => {
                self.data = data.into();
                self.data()?
            }
            Read::Gap(length) => files::Gap { length }.into(),
            Read::Whole(altered) => {
                if !altered && reader.is_sure() {
                    self.came(file, reader.state().etag.clone());
                }
                return Some(files::Whole { altered }.into());
            }
            Read::Broken(why) => {
                let (gone, reason) = reason(why.as_deref());
                return Some(files::Broken { gone, reason }.into());
            }
        };
        self.file = Some((file, reader));
        Some(next)
    }
}

fn cut(folder: u64, why: Option<&str>) -> ask::Answering {
    let (gone, reason) = reason(why);
    files::Cut {
        folder,
        gone,
        reason,
    }
    .into()
}

/// Whether something is gone, and why it can't be read otherwise, as it is sent.
fn reason(why: Option<&str>) -> (bool, String) {
    match why {
        Some(why) => (false, short(why)),
        None => (true, String::new()),
    }
}

fn short(why: &str) -> String {
    why[..why.floor_char_boundary(REASON)].to_owned()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::tree::{Contents, State};

    /// What is at each address, and what is in it if it is a file. A link has the address that it leads to.
    #[derive(Clone, Default)]
    struct Made(BTreeMap<&'static str, What>);

    #[derive(Clone)]
    enum What {
        Folder,
        File(Vec<u8>, u8),
        /// It breaks after so many bytes.
        Breaking(Vec<u8>, usize),
        /// It is written to as it is read.
        Altering(Vec<u8>),
        Link(&'static str),
        Unread,
        Locked,
    }

    use What::{Altering, Breaking, File, Folder, Link, Locked, Unread};

    impl Made {
        fn at(&self, address: &str) -> Option<(bool, &'static str, &What)> {
            match self.0.get_key_value(address)? {
                (_, Link(to)) => self.at(to).map(|(_, at, what)| (true, at, what)),
                (at, what) => Some((false, at, what)),
            }
        }

        fn is(&self, address: &str) -> Is {
            match self.at(address) {
                None => Is::Astray,
                Some((_, _, Folder)) => Is::Folder,
                Some((_, _, Unread)) => Is::Unread("a bad sector".into()),
                Some((_, at, what)) => Is::File(state(at, what)),
            }
        }
    }

    /// The etag is the first byte of the address, the length and the time: `h/a` and `h/b` are one file.
    fn state(at: &str, what: &What) -> State {
        let (length, time) = match what {
            File(data, time) => (data.len(), *time),
            Breaking(data, _) | Altering(data) => (data.len(), 0),
            _ => (1, 0),
        };
        let number = if at.starts_with('h') { "h" } else { at };
        State {
            length: length as u64,
            changed: 0,
            etag: format!("{number}:{length}:{time}").into_bytes(),
        }
    }

    fn text(address: &Address) -> String {
        String::from_utf8(address.asked().unwrap()).unwrap()
    }

    impl Tree for Made {
        fn look(&self, address: &Address) -> (bool, Is) {
            let address = text(address);
            let link = matches!(self.0.get(&*address), Some(Link(_)));
            (link, self.is(&address))
        }

        fn list(&self, address: &Address) -> Result<Box<dyn Entries>, NotOpened> {
            let address = text(address);
            match self.at(&address) {
                Some((_, at, Folder)) => {
                    let below = if at.is_empty() {
                        String::new()
                    } else {
                        format!("{at}/")
                    };
                    let names = self.0.keys().filter_map(|key| {
                        let name = key.strip_prefix(&below)?;
                        (!name.is_empty() && !name.contains('/')).then(|| Found {
                            name: name.into(),
                            link: matches!(self.0[key], Link(_)),
                            is: self.is(key),
                        })
                    });
                    Ok(Box::new(Listing(names.collect(), address)))
                }
                _ => Err(NotOpened::Absent),
            }
        }

        fn read(&self, address: &Address) -> Result<Box<dyn Contents>, NotOpened> {
            match self.at(&text(address)) {
                None | Some((_, _, Folder | Unread | Link(_))) => Err(NotOpened::Absent),
                Some((_, _, Locked)) => Err(NotOpened::Unreadable("no".into())),
                Some((_, at, what)) => Ok(Box::new(Reading(at, what.clone(), Mutex::new(0)))),
            }
        }
    }

    struct Listing(VecDeque<Found>, String);

    impl Entries for Listing {
        fn next(&mut self) -> Option<Result<Found, String>> {
            let found = self.0.pop_front()?;
            if found.name == b"bad" {
                return Some(Err("a bad sector".into()));
            }
            Some(Ok(found))
        }

        fn still_there(&self) -> Result<bool, String> {
            if self.1.ends_with("unsure") {
                return Err("too many open files".into());
            }
            Ok(!self.1.ends_with("moved"))
        }
    }

    struct Reading(&'static str, What, Mutex<u64>);

    impl Contents for Reading {
        fn state(&self) -> Result<State, String> {
            let mut state = state(self.0, &self.1);
            let mut asked = self.2.lock().unwrap();
            if matches!(self.1, Altering(_)) {
                state.changed = i64::try_from(*asked).unwrap();
                *asked += 1;
            }
            Ok(state)
        }

        fn read_at(&self, into: &mut [u8], at: u64) -> Result<usize, String> {
            let (data, end) = match &self.1 {
                File(data, _) | Altering(data) => (data, data.len()),
                Breaking(data, end) => (data, *end),
                _ => panic!("it isn't opened"),
            };
            let at = usize::try_from(at).unwrap();
            if (end..data.len()).contains(&at) {
                return Err("a bad sector".into());
            }
            let read = into.len().min(end.saturating_sub(at));
            into[..read].copy_from_slice(&data[at..at + read]);
            Ok(read)
        }

        fn still_there(&self) -> Result<bool, String> {
            Ok(true)
        }
    }

    fn made(all: &[(&'static str, What)]) -> Made {
        Made(all.iter().cloned().collect())
    }

    fn file(data: &str) -> What {
        File(data.into(), 0)
    }

    /// Some of each: links up and across, one file with two names, and what can't be looked at, opened or read to its end.
    fn some() -> Made {
        // It is taken for broken once so much in a row can't be read.
        let broken = Breaking(vec![b'x'; 40 << 20], 4096);
        made(&[
            ("", Folder),
            ("a", Folder),
            ("a/deep", Folder),
            ("a/deep/one", file("one")),
            ("a/two", file("two")),
            ("a/up", Link("")),
            ("breaks", broken),
            ("empty", file("")),
            ("h", Folder),
            ("h/a", file("both")),
            ("h/b", file("both")),
            ("locked", Locked),
            ("nowhere", Link("gone")),
            ("to-a", Link("a")),
            ("to-two", Link("a/two")),
            ("unread", Unread),
        ])
    }

    fn ask(levels: u64, contents: bool) -> Ask {
        Ask {
            offer: Id::default(),
            levels,
            contents,
            entries: u64::MAX,
            bytes: u64::MAX,
        }
    }

    enum Said {
        Answering(ask::Answering),
        Reading(ask::Reading),
    }

    /// Each message of the answer, to its end.
    fn answer(tree: &Made, mut walk: Walk) -> Vec<Said> {
        let mut all = Vec::new();
        loop {
            let said = walk.answer(tree).expect("it goes on");
            let opened = matches!(said, ask::Answering::Opened(_));
            let last = matches!(
                said,
                ask::Answering::Done | ask::Answering::TooMany | ask::Answering::TooLong
            );
            all.push(Said::Answering(said));
            if last {
                return all;
            }
            if !opened {
                continue;
            }
            loop {
                let read = walk.data().or_else(|| walk.read()).expect("open");
                let more = matches!(read, ask::Reading::Data(_) | ask::Reading::Gap(_));
                let last = matches!(read, ask::Reading::TooLong);
                all.push(Said::Reading(read));
                if last {
                    return all;
                }
                if !more {
                    break;
                }
            }
        }
    }

    fn walk(ask: &Ask, starts: &[&str], haves: &[(&str, &str, u64)], room: usize) -> Walk {
        let mut walk = Walk::new(ask, room, WHOLE);
        for start in starts {
            walk.start((*start).into());
        }
        for (address, etag, from) in haves {
            walk.have(Have {
                address: (*address).into(),
                etag: (*etag).into(),
                from: *from,
            });
        }
        walk
    }

    /// The answer in short, without gaps and with what comes of a file put together.
    fn told(answer: &[Said]) -> Vec<String> {
        let mut told: Vec<String> = Vec::new();
        let name = |name: &[u8]| String::from_utf8(name.into()).unwrap();
        let link = |link: bool| if link { " by a link" } else { "" };
        for said in answer {
            use ask::{Answering as A, Reading as R};
            let line = match said {
                Said::Answering(A::Folder(it)) => {
                    let link = link(it.link);
                    format!(
                        "folder {} in {}: {}{link}",
                        it.entry,
                        it.under,
                        name(&it.name)
                    )
                }
                Said::Answering(A::File(it)) => {
                    let link = link(it.link);
                    format!(
                        "file {} in {}: {}{link}",
                        it.entry,
                        it.under,
                        name(&it.name)
                    )
                }
                Said::Answering(A::Other(it)) => format!("other in {}", it.under),
                Said::Answering(A::Absent(it)) => {
                    format!("absent in {}: {}", it.under, name(&it.name))
                }
                Said::Answering(A::Unread(it)) => {
                    format!("unread in {}: {}, {}", it.under, name(&it.name), it.reason)
                }
                Said::Answering(A::Listed(it)) => format!("listed {}", it.folder),
                Said::Answering(A::Cut(it)) => {
                    format!("cut {}: {} {}", it.folder, it.gone, it.reason)
                }
                Said::Answering(A::Opened(it)) => format!("{} from {}: ", it.file, it.from),
                Said::Answering(A::Brief(it)) => {
                    told.push(format!("{} from 0: {}", it.file, name(&it.data)));
                    if !it.altered {
                        continue;
                    }
                    "altered".to_owned()
                }
                Said::Answering(A::Had(it)) => format!("had {}", it.file),
                Said::Answering(A::Same(it)) => format!("{} is {}", it.file, it.first),
                Said::Answering(A::Unopened(it)) => {
                    format!("unopened {}: {} {}", it.file, it.gone, it.reason)
                }
                Said::Answering(A::Done) => "done".to_owned(),
                Said::Answering(A::TooMany) => "too many".to_owned(),
                Said::Answering(A::TooLong) | Said::Reading(R::TooLong) => "too long".to_owned(),
                Said::Answering(A::Unoffered) | Said::Reading(R::Unoffered) => {
                    "unoffered".to_owned()
                }
                Said::Reading(R::Data(it)) => {
                    let last = told.last_mut().unwrap();
                    last.push_str(&name(&it.data));
                    continue;
                }
                Said::Reading(R::Gap(_)) => continue,
                Said::Reading(R::Whole(it)) if it.altered => "altered".to_owned(),
                Said::Reading(R::Whole(_)) => continue,
                Said::Reading(R::Broken(it)) => {
                    let last = told.last_mut().unwrap();
                    *last = format!("broken: {} {}", it.gone, it.reason);
                    continue;
                }
            };
            told.push(line);
        }
        told
    }

    fn asked(tree: &Made, levels: u64, contents: bool, starts: &[&str]) -> Vec<String> {
        let walk = walk(&ask(levels, contents), starts, &[], REMEMBERED);
        told(&answer(tree, walk))
    }

    #[test]
    fn it_goes_as_far_down_as_was_asked_and_not_by_links() {
        let tree = some();
        assert_eq!(asked(&tree, 0, false, &["a"]), ["folder 1 in 0: ", "done"]);
        let one = [
            "folder 1 in 0: ",
            "folder 2 in 1: deep",
            "file 3 in 1: two",
            "folder 4 in 1: up by a link",
            "listed 1",
        ];
        assert_eq!(asked(&tree, 1, false, &["a"])[..5], one);
        assert_eq!(asked(&tree, 1, false, &["a"]).len(), 6);
        for levels in [2, 3, u64::MAX] {
            let more = asked(&tree, levels, false, &["a"]);
            assert_eq!(more[..5], one);
            assert_eq!(more[5..], ["file 5 in 2: one", "listed 2", "done"]);
        }
        // A start is followed, though it is a link.
        let by_link = asked(&tree, 1, false, &["to-a"]);
        assert_eq!(by_link[0], "folder 1 in 0:  by a link");
        assert_eq!(by_link[1..5], one[1..]);
        let none: [&str; 0] = [];
        assert_eq!(asked(&tree, 1, true, &none), ["done"]);
    }

    #[test]
    fn each_start_has_one_answer_whatever_is_there() {
        let starts = ["a", "gone", "a/../a", "unread", "a/two", "a"];
        let all = asked(&some(), 1, true, &starts);
        assert_eq!(
            all[..7],
            [
                "folder 1 in 0: ",
                "absent in 0: ",
                "absent in 0: ",
                "unread in 0: , a bad sector",
                "file 2 in 0: ",
                "folder 3 in 0: ",
                "2 from 0: two",
            ]
        );
        // The folder comes for each time that it was asked for, and what is in the file once.
        let same = all.iter().filter(|said| said.ends_with(" is 2")).count();
        assert_eq!((same, all.len()), (2, 7 + 2 * 5 + 1));
    }

    #[test]
    fn all_of_a_folder_comes_and_what_is_in_one_file_comes_once() {
        let all = asked(&some(), u64::MAX, true, &[""]);
        let root = [
            "folder 1 in 0: ",
            "folder 2 in 1: a",
            "file 3 in 1: breaks",
            "file 4 in 1: empty",
            "folder 5 in 1: h",
            "file 6 in 1: locked",
            "absent in 1: nowhere",
            "folder 7 in 1: to-a by a link",
            "file 8 in 1: to-two by a link",
            "unread in 1: unread, a bad sector",
            "listed 1",
            "4 from 0: ",
            "unopened 6: false no",
            "8 from 0: two",
        ];
        assert_eq!(all[..14], root);
        let below = [
            "file 9 in 5: a",
            "file 10 in 5: b",
            "listed 5",
            "9 from 0: both",
            "10 is 9",
            "folder 11 in 2: deep",
            "file 12 in 2: two",
            "folder 13 in 2: up by a link",
            "listed 2",
            "12 is 8",
            "file 14 in 11: one",
            "listed 11",
            "14 from 0: one",
            // It is large.
            "broken: false a bad sector",
            "done",
        ];
        assert_eq!(all[14..], below);
    }

    #[test]
    fn a_folder_that_cant_be_read_to_its_end_is_cut() {
        let tree = made(&[
            ("", Folder),
            ("cut", Folder),
            ("cut/a", file("a")),
            ("cut/bad", Folder),
            ("cut/c", file("c")),
            ("moved", Folder),
            ("moved/secret", file("secret")),
            ("unsure", Folder),
            ("unsure/secret", file("secret")),
        ]);
        let all = asked(&tree, 9, true, &["cut", "moved", "unsure"]);
        let cut = ["file 4 in 1: a", "cut 1: false a bad sector", "4 from 0: a"];
        assert_eq!(all[all.len() - 4..all.len() - 1], cut);
        assert!(all.contains(&"cut 2: true ".to_owned()));
        // What can't be told isn't said to be gone.
        assert!(all.contains(&"cut 3: false too many open files".to_owned()));
        assert!(!all.iter().any(|said| said.contains("secret")), "{all:?}");
    }

    #[test]
    fn what_the_taker_has_isnt_sent_unless_it_has_changed() {
        let tree = made(&[
            ("", Folder),
            ("a", file("abcdef")),
            ("h", Folder),
            ("h/a", file("both")),
            ("h/b", file("both")),
            ("none", file("")),
        ]);
        let told = |haves: &[(&str, &str, u64)], starts: &[&str]| {
            told(&answer(
                &tree,
                walk(&ask(0, true), starts, haves, REMEMBERED),
            ))
        };
        let a = |etag, from| told(&[("a", etag, from)], &["a"])[1].clone();
        assert_eq!(a("a:6:0", 2), "1 from 2: cdef");
        assert_eq!(a("a:6:0", 5), "1 from 5: f");
        for all in [6, 7, u64::MAX] {
            assert_eq!(a("a:6:0", all), "had 1");
        }
        assert_eq!(a("a:6:1", 2), "1 from 0: abcdef");
        // It is known by its address and its etag.
        let elsewhere = told(&[("b", "a:6:0", 6)], &["a"]);
        assert_eq!(elsewhere[1], "1 from 0: abcdef");
        // Nothing is all of an empty file.
        let none = |from| told(&[("none", "none:0:0", from)], &["none"])[1].clone();
        assert_eq!((none(0), none(u64::MAX)), ("had 1".into(), "had 1".into()));
        // One that the taker has is one that it needn't get by another name, though it has some of that.
        let both = ["h/a", "h/b"];
        let had = told(&[("h/a", "h:4:0", 4), ("h/b", "h:4:0", 1)], &both);
        assert_eq!(had[2..], ["had 1", "2 is 1", "done"]);
        let some = told(&[("h/b", "h:4:0", 1)], &both);
        assert_eq!(some[2..], ["1 from 0: both", "2 is 1", "done"]);
    }

    #[test]
    fn a_file_that_was_altered_as_it_came_comes_again_by_another_name() {
        // In one message, and in more.
        for length in [4, 10_000] {
            let data = "b".repeat(length);
            let altering = Altering(data.clone().into());
            let tree = made(&[
                ("h/a", altering),
                ("h/b", file(&data)),
                ("h/c", file(&data)),
            ]);
            let all = asked(&tree, 0, true, &["h/a", "h/b", "h/c"]);
            let (one, two) = (format!("1 from 0: {data}"), format!("2 from 0: {data}"));
            assert!(all[3..] == [&*one, "altered", &*two, "3 is 2", "done"]);
        }
    }

    #[test]
    fn a_file_comes_in_one_message_if_it_fits() {
        for (length, from, brief) in [(8192, 0, true), (8193, 0, false), (8192, 1, false)] {
            let tree = made(&[("a", File(vec![b'a'; length], 0))]);
            let etag = format!("a:{length}:0");
            let haves = [("a", &*etag, from)];
            let all = answer(&tree, walk(&ask(0, true), &["a"], &haves, REMEMBERED));
            let came = matches!(all[1], Said::Answering(ask::Answering::Brief(_)));
            assert_eq!(came, brief, "{length} {from}");
            let from = usize::try_from(from).unwrap();
            let data = format!("1 from {from}: {}", "a".repeat(length - from));
            assert_eq!(told(&all)[1], data);
        }
    }

    #[test]
    fn no_more_comes_than_was_asked_for() {
        let tree = made(&[
            ("", Folder),
            ("a", file("aaaaaa")),
            ("b", file("bb")),
            ("c", file("")),
        ]);
        let limited = |entries, bytes, haves: &[_]| {
            let ask = Ask {
                entries,
                bytes,
                ..ask(1, true)
            };
            told(&answer(&tree, walk(&ask, &[""], haves, REMEMBERED)))
        };
        let all = limited(4, 8, &[]);
        assert_eq!(all[4], "listed 1");
        let after = |all: Vec<String>| all[5..].to_vec();
        assert_eq!(
            after(all),
            ["2 from 0: aaaaaa", "3 from 0: bb", "4 from 0: ", "done"]
        );
        assert_eq!(limited(3, 8, &[])[3..], ["too many"]);
        assert_eq!(limited(0, 8, &[]), ["too many"]);
        assert_eq!(after(limited(4, 4, &[])), ["2 from 0: aaaa", "too long"]);
        // It goes on from there.
        let rest = limited(4, 4, &[("a", "a:6:0", 4)]);
        assert_eq!(
            after(rest),
            ["2 from 4: aa", "3 from 0: bb", "4 from 0: ", "done"]
        );
        assert_eq!(after(limited(4, 7, &[]))[1..], ["3 from 0: b", "too long"]);
        assert_eq!(after(limited(4, 6, &[]))[1..], ["3 from 0: ", "too long"]);
    }

    #[test]
    fn what_is_remembered_is_bounded() {
        let tree = made(&[
            ("", Folder),
            ("a", file("a")),
            ("b", file("b")),
            ("folder", Folder),
            ("other", Folder),
        ]);
        let address = Address::read("a".into()).unwrap().size();
        let one = address + "a:1:0".len();
        let haves = [("a", "a:1:0", 1), ("b", "b:1:0", 1)];
        for (room, last) in [(2 * one, "had 2"), (2 * one - 1, "2 from 0: b")] {
            let starts = ["a", "b"];
            let mut walk = walk(&ask(0, true), &starts, &[], REMEMBERED);
            walk.room = room;
            for (address, etag, from) in haves {
                let (address, etag) = (address.into(), etag.into());
                walk.have(Have {
                    address,
                    etag,
                    from,
                });
            }
            assert_eq!(told(&answer(&tree, walk))[2..], ["had 1", last, "done"]);
        }
        for (room, starts, last) in [
            (2 * address, &["a", "b"][..], "done"),
            (2 * address - 1, &["a", "b"], "too many"),
        ] {
            let all = told(&answer(&tree, walk(&ask(9, false), starts, &[], room)));
            assert_eq!(all.last().unwrap(), last, "{room} {starts:?}");
        }
    }

    #[test]
    fn a_file_with_gaps_comes_again_by_another_name() {
        let gappy = || Breaking(b"0123456789".into(), 4);
        let tree = made(&[("h/a", gappy()), ("h/b", gappy())]);
        let walk = walk(&ask(0, true), &["h/a", "h/b"], &[], REMEMBERED);
        let all = answer(&tree, walk);
        let gaps = all.iter().filter_map(|said| match said {
            Said::Reading(ask::Reading::Gap(it)) => Some(it.length),
            _ => None,
        });
        assert_eq!(gaps.collect::<Vec<_>>(), [6, 6]);
        assert_eq!(
            told(&all)[2..],
            ["1 from 0: 0123", "2 from 0: 0123", "done"]
        );
    }

    #[test]
    fn a_file_that_came_whole_and_is_forgotten_comes_again() {
        let tree = made(&[("a", file("a")), ("h/a", file("h")), ("h/b", file("h"))]);
        for (whole, last) in [(2, "3 is 2"), (1, "3 from 0: h"), (0, "3 from 0: h")] {
            let mut walk = Walk::new(&ask(0, true), REMEMBERED, whole);
            for start in ["a", "h/a", "h/b"] {
                walk.start(start.into());
            }
            assert_eq!(told(&answer(&tree, walk))[5..], [last, "done"], "{whole}");
        }
    }

    /// `length` files in one folder.
    struct Wide(usize);

    impl Tree for Wide {
        fn look(&self, _: &Address) -> (bool, Is) {
            (false, Is::Folder)
        }

        fn list(&self, _: &Address) -> Result<Box<dyn Entries>, NotOpened> {
            let found = |n: usize| Found {
                name: n.to_string().into(),
                link: false,
                is: Is::File(state("w", &file("w"))),
            };
            Ok(Box::new(Listing(
                (0..self.0).map(found).collect(),
                String::new(),
            )))
        }

        fn read(&self, _: &Address) -> Result<Box<dyn Contents>, NotOpened> {
            Err(NotOpened::Absent)
        }
    }

    #[test]
    fn a_thousand_entries_come_before_what_is_in_the_files_among_them() {
        let mut walk = walk(&ask(1, true), &[""], &[], REMEMBERED);
        let tree = Wide(2500);
        let kind = |said: Option<ask::Answering>| match said {
            Some(ask::Answering::Folder(_)) => "folder",
            Some(ask::Answering::File(_)) => "file",
            Some(ask::Answering::Unopened(_)) => "unopened",
            Some(ask::Answering::Listed(_)) => "listed",
            Some(ask::Answering::Done) => "done",
            said => panic!("{said:?}"),
        };
        let mut came: Vec<(&str, usize)> = Vec::new();
        while came.last().is_none_or(|last| last.0 != "done") {
            let said = kind(walk.answer(&tree));
            match came.last_mut() {
                Some((last, many)) if *last == said => *many += 1,
                _ => came.push((said, 1)),
            }
        }
        let batch = |many| [("file", many), ("unopened", many)];
        let mut all = vec![("folder", 1)];
        all.extend([batch(1000), batch(1000)].concat());
        all.extend([("file", 500), ("listed", 1), ("unopened", 500), ("done", 1)]);
        assert_eq!(came, all);
    }

    /// What a taker has of each file: its etag, and what came.
    type Has = BTreeMap<String, (String, Vec<u8>)>;

    /// Takes the first `most` messages of an answer, and gives how many bytes came.
    fn take(answer: Vec<Said>, most: usize, has: &mut Has) -> usize {
        let mut names: BTreeMap<u64, String> = BTreeMap::new();
        let (mut open, mut came) = (String::new(), 0);
        for said in answer.into_iter().take(most) {
            let below = |names: &BTreeMap<u64, String>, under: u64, name: &[u8]| {
                let name = String::from_utf8(name.into()).unwrap();
                match names.get(&under).map_or("", String::as_str) {
                    "" => name,
                    under => format!("{under}/{name}"),
                }
            };
            match said {
                Said::Answering(ask::Answering::Folder(it)) => {
                    let name = below(&names, it.under, &it.name);
                    names.insert(it.entry, name);
                }
                Said::Answering(ask::Answering::File(it)) => {
                    let name = below(&names, it.under, &it.name);
                    names.insert(it.entry, name);
                }
                Said::Answering(ask::Answering::Opened(it)) => {
                    open.clone_from(&names[&it.file]);
                    let etag = String::from_utf8(it.etag).unwrap();
                    let of = has.entry(open.clone()).or_default();
                    assert_eq!(of.1.len() as u64, it.from);
                    of.0 = etag;
                }
                Said::Answering(ask::Answering::Brief(it)) => {
                    came += it.data.len();
                    let etag = String::from_utf8(it.etag).unwrap();
                    has.insert(names[&it.file].clone(), (etag, it.data));
                }
                Said::Answering(ask::Answering::Same(it)) => {
                    let first = has[&names[&it.first]].clone();
                    has.insert(names[&it.file].clone(), first);
                }
                Said::Reading(ask::Reading::Data(it)) => {
                    came += it.data.len();
                    has.get_mut(&open).unwrap().1.extend(it.data);
                }
                _ => {}
            }
        }
        came
    }

    #[test]
    fn it_goes_on_from_any_message_and_sends_nothing_again() {
        let mut tree = some();
        tree.0.remove("breaks");
        tree.0.insert("long", File(vec![b'l'; 40_000], 0));
        let asked = |has: &Has| {
            let haves: Vec<_> = has
                .iter()
                .map(|(address, (etag, came))| (&**address, &**etag, came.len() as u64))
                .collect();
            let walk = walk(&ask(u64::MAX, true), &[""], &haves, REMEMBERED);
            answer(&tree, walk)
        };
        let mut whole = Has::new();
        let messages = asked(&whole).len();
        assert_eq!(messages, 35);
        let bytes = take(asked(&whole), messages, &mut whole);
        assert_eq!(bytes, "one".len() + "two".len() + "both".len() + 40_000);
        for first in 0..=messages {
            for second in 0..=messages {
                let mut has = Has::new();
                let mut came = take(asked(&has), first, &mut has);
                came += take(asked(&has), second, &mut has);
                came += take(asked(&has), usize::MAX, &mut has);
                assert_eq!((came, &has), (bytes, &whole), "{first} {second}");
            }
        }
    }
}
