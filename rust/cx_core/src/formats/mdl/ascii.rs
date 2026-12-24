//! The text reader, keyword for keyword the engine's own line interpreter. Its quirks are kept: a block's end is known
//! by its first letters and in one case only, an unknown kind of node is a plain one, a turn is given as an axis and
//! an angle where a line holds four numbers (five with a time), and a field that does not read keeps what it had.

use super::lex::{self, first, is, skip, starts, Scan};
use super::list::List;
use super::{post, Anim, AnimMesh, Budget, Ctx, Event, Kind, Model, Name, Node, Stop, Track};
use crate::alloy::assets::{
    mdl_cap_elements, mdl_classify_model_type, mdl_classify_node_kind, mdl_classify_top_command, mdl_is_space,
    MDL_CMD_BEGINMODELGEOM, MDL_CMD_BEGINWALKMESHGEOM, MDL_CMD_CLASSIFICATION, MDL_CMD_IGNOREFOG, MDL_CMD_NEWANIM,
    MDL_CMD_NEWMODEL, MDL_CMD_SETANIMATIONSCALE, MDL_CMD_SETSUPERMODEL,
};
use alloc::boxed::Box;

/// Nodes one file may declare. The heaviest real model has a few hundred.
const MAX_NODES: usize = 1 << 16;

/// Steps a line takes, whatever is on it, and each of its bytes. A line is read once, and by one reader.
const LINE: u64 = 24;
const BYTE: u64 = 8;

/// What a node's `parent` lines said.
pub(super) enum Parent {
    Unsaid,
    Null,
    Named(Name),
}

/// What an animation keeps of a node, whatever else the node states.
pub(super) struct Moving {
    pub name: Name,
    pub kind: Kind,
    pub parent: Parent,
    pub tracks: List<Track>,
    pub anim_mesh: Option<Box<AnimMesh>>,
}

pub(super) struct Reader<'a, 'c, 'h> {
    d: &'a [u8],
    at: usize,
    pub ctx: &'c mut Ctx<'h>,
    pub b: &'h Budget,
    pub model: Model,
    /// The nodes in file order, and beside each what it said its parent is.
    pub file: List<Node>,
    pub parents: List<Parent>,
    /// The nodes of the animation being read, likewise.
    pub moving: List<Moving>,
    /// What the animation's nodes hold while they are read. It is handed on from one to the next: an exporter writes
    /// the whole mesh into every animation, and nothing of it is kept.
    pub spare: Node,
    pub root: Option<usize>,
    /// The file opened a walkmesh, which may hold nothing at all: a tileset's filler tiles are such files.
    pub walkmesh: bool,
    /// The engine's own node counter, one tree's at a time.
    pub counter: i32,
    events: List<Event>,
    /// The tracks of the node being read.
    pub tracks: List<Track>,
    /// Counts and depths the file states and cannot supply.
    pub clamped: i32,
    /// Nodes the walk from the root never reached, for their parent is no node of the file.
    pub orphans: i32,
}

pub(super) fn read(data: &[u8], ctx: &mut Ctx) -> Result<Model, Stop> {
    let b = ctx.budget;
    // a sum of bytes at a time, which no 255 of them pass
    let ends = |part: &[u8]| part.iter().map(|c| u8::from(matches!(c, b'\n' | b'\r'))).sum::<u8>();
    let lines: usize = data.chunks(255).map(|part| usize::from(ends(part))).sum();
    b.steps(data.len() as u64 * BYTE + lines as u64 * LINE)?;
    let mut r = Reader {
        d: data,
        at: 0,
        ctx,
        b,
        model: Model {
            bmin: [-5.0, -5.0, -1.0],
            bmax: [5.0, 5.0, 10.0],
            radius: 7.0,
            anim_scale: 1.0,
            fog: true,
            ..Model::default()
        },
        file: List::default(),
        parents: List::default(),
        moving: List::default(),
        spare: Node::default(),
        root: None,
        walkmesh: false,
        counter: 0,
        events: List::default(),
        tracks: List::default(),
        clamped: 0,
        orphans: 0,
    };
    r.commands()?;
    r.finish()?;
    Ok(r.model)
}

impl<'a> Reader<'a, '_, '_> {
    /// The next line without its end; a run of returns and a newline after them is one end.
    pub fn next_line(&mut self) -> Option<&'a [u8]> {
        let rest = self.d.get(self.at..).filter(|r| !r.is_empty())?;
        let len = rest.iter().position(|c| matches!(c, b'\n' | b'\r')).unwrap_or(rest.len());
        let (line, after) = rest.split_at_checked(len)?;
        let returns = after.iter().take_while(|c| **c == b'\r').count();
        let newline = usize::from(after.get(returns) == Some(&b'\n'));
        self.at += len + returns + newline;
        Some(line)
    }

    /// The next line an array takes: one of no bytes is passed over, one of spaces is not.
    pub fn array_line(&mut self) -> Option<&'a [u8]> {
        loop {
            match self.next_line()? {
                [] => {}
                line => return Some(line),
            }
        }
    }

    /// The next `bytes` bytes as they are.
    pub fn blob(&mut self, bytes: usize) -> &'a [u8] {
        match self.d.get(self.at..).and_then(|r| r.get(..bytes)) {
            Some(b) => {
                self.at += bytes;
                b
            }
            None => {
                self.at = self.d.len();
                self.clamped += 1;
                &[]
            }
        }
    }

    /// As many of the `declared` elements as the rest of the file could hold.
    pub fn cap(&mut self, declared: i32, stride: i32, blob: bool) -> usize {
        let r = mdl_cap_elements(declared, self.d.len().saturating_sub(self.at), stride, blob);
        self.clamped += i32::from(r.clamped != 0);
        usize::try_from(r.count).unwrap_or(0)
    }

    fn commands(&mut self) -> Result<(), Stop> {
        while let Some(raw) = self.next_line() {
            let line = trim(raw);
            if matches!(line, [] | [b'#', ..]) {
                continue;
            }
            let ends = |c: &u8| matches!(c, b' ' | b'=');
            let (cmd, rest) = line.split_at(line.iter().position(ends).unwrap_or(line.len()));
            let args = lex::from(rest, rest.iter().take_while(|c| ends(c)).count());
            self.command(cmd, args)?;
        }
        Ok(())
    }

    fn command(&mut self, cmd: &[u8], args: &[u8]) -> Result<(), Stop> {
        let (m, b) = (&mut self.model, self.b);
        match mdl_classify_top_command(cmd) {
            MDL_CMD_NEWMODEL => m.stated_name = lex::verbatim(Scan::new(args).word(), b)?,
            MDL_CMD_SETSUPERMODEL => {
                let mut sc = Scan::new(args);
                sc.word();
                let name = sc.word();
                m.super_name = if lex::is_null(name) { Name::default() } else { lex::lower(name, b)? };
            }
            MDL_CMD_CLASSIFICATION => {
                // the whole rest of the line is the word, so one more behind it is no class
                let class = mdl_classify_model_type(args);
                if class != 0 {
                    m.classification = class;
                }
            }
            MDL_CMD_SETANIMATIONSCALE => m.anim_scale = lex::float(args, 1.0),
            MDL_CMD_IGNOREFOG => m.fog &= lex::int(args, 0) != 1,
            MDL_CMD_BEGINMODELGEOM => self.tree(None)?,
            MDL_CMD_BEGINWALKMESHGEOM => {
                self.walkmesh = true;
                self.tree(None)?;
            }
            MDL_CMD_NEWANIM => {
                let mut anim = Anim { name: lex::string(args, b)?, length: 1.0, trans_time: 0.25, ..Anim::default() };
                // an animation is a tree of its own, with its own numbers and root
                let outer = (core::mem::take(&mut self.counter), self.root.take());
                self.tree(Some(&mut anim))?;
                self.close_anim(anim)?;
                (self.counter, self.root) = outer;
            }
            _ => {}
        }
        Ok(())
    }

    /// The nodes and fields of one tree, up to a line that starts `end` or `done`.
    fn tree(&mut self, mut anim: Option<&mut Anim>) -> Result<(), Stop> {
        while let Some(raw) = self.next_line() {
            let line = skip(raw);
            if starts(line, "done") || starts(line, "end") {
                return Ok(());
            }
            if starts(line, "node") {
                self.node(lex::from(line, 4), anim.is_some())?;
            } else if let Some(a) = anim.as_deref_mut() {
                self.anim_field(a, line)?;
            } else {
                self.model_field(line);
            }
        }
        Ok(())
    }

    fn model_field(&mut self, line: &[u8]) {
        let (w, m) = (first(line), &mut self.model);
        let args = lex::from(line, w.len());
        if is(w, "radius") {
            m.radius = lex::float(args, m.radius);
        } else if is(w, "bmin") {
            m.bmin = lex::vec3(args, m.bmin);
        } else if is(w, "bmax") {
            m.bmax = lex::vec3(args, m.bmax);
        }
    }

    fn anim_field(&mut self, a: &mut Anim, line: &[u8]) -> Result<(), Stop> {
        let w = first(line);
        let args = lex::from(line, w.len());
        if starts(line, "animlength") {
            // the engine passes over one word first, so `animlength 1.5` says nothing
            let mut sc = Scan::new(lex::from(line, 10));
            sc.word();
            a.length = sc.float(a.length);
        } else if starts(line, "event") {
            let mut sc = Scan::new(lex::from(line, 5));
            let time = sc.float(0.0);
            let name = lex::lower(sc.word(), self.b)?;
            // in order of time, and before the events of an equal one
            let before = self.events.all(self.b)?.iter().position(|e| !(e.time < time));
            self.events.insert(before.unwrap_or(self.events.len()), Event { time, name }, self.b)?;
        } else if is(w, "length") {
            a.length = lex::float(args, a.length);
        } else if is(w, "transtime") {
            a.trans_time = lex::float(args, a.trans_time);
        } else if is(w, "animroot") {
            a.root = lex::verbatim(lex::word(args, 0), self.b)?;
        }
        Ok(())
    }

    /// The events read so far, for the animation that closes.
    pub fn take_events(&mut self) -> List<Event> {
        core::mem::take(&mut self.events)
    }

    fn node(&mut self, args: &[u8], moving: bool) -> Result<(), Stop> {
        let me = if moving { self.moving.len() } else { self.file.len() };
        if self.file.len() + self.moving.len() >= MAX_NODES {
            self.clamped += 1;
            while self.next_line().is_some_and(|l| !starts(skip(l), "endnode")) {}
            return Ok(());
        }
        let kind = KINDS.get(usize::from(mdl_classify_node_kind(lex::word(args, 0)))).copied().unwrap_or_default();
        let mut n = Node {
            name: lex::verbatim(lex::word(args, 1), self.b)?,
            kind,
            content_flags: kind.flags(),
            file_index: me as i32,
            ..Node::default()
        };
        n.payload(&mut self.spare, self.b)?;
        let mut parent = Parent::Unsaid;
        while let Some(raw) = self.next_line() {
            let line = skip(raw);
            if starts(line, "endnode") {
                break;
            }
            self.node_field(&mut n, me, &mut parent, line)?;
        }
        let tracks = core::mem::take(&mut self.tracks);
        if moving {
            post::anim_frames(&mut n, self.ctx)?;
            let kept = Moving { name: core::mem::take(&mut n.name), kind, parent, tracks, anim_mesh: n.anim_mesh.take() };
            self.spare.keep_payload(n);
            return self.moving.push(kept, self.b);
        }
        n.tracks = tracks;
        n.part_number = self.counter;
        self.counter = self.counter.wrapping_add(1);
        self.file.push(n, self.b)?;
        self.parents.push(parent, self.b)
    }
}

/// The kinds by the number the keyword classifier gives them.
const KINDS: [Kind; 10] = [
    Kind::Dummy, Kind::Light, Kind::Emitter, Kind::Camera, Kind::Reference, Kind::TriMesh, Kind::Skin, Kind::AnimMesh,
    Kind::Dangly, Kind::Aabb,
];

/// A command line loses spaces and tabs in front and any white space behind.
fn trim(s: &[u8]) -> &[u8] {
    let s = skip(s);
    let end = s.iter().rposition(|c| !mdl_is_space(*c)).map_or(0, |i| i + 1);
    s.get(..end).unwrap_or_default()
}
