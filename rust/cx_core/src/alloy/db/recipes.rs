//! The recipe table: what a part of a model draws, worked out once for each node and material and shared by every part that draws
//! it. C# reads the columns in place; what moves them is here, with every list that has to agree with them: which recipe a node
//! has, which recipes a texture or a material that lands reaches, and which wait for a texture or for room in the mesh arena.
//!
//! A slot's life (held, retired, two frames out of use, free) is [`RecipeSlots`]'. What a recipe holds elsewhere, its textures, its
//! range and its content row, C# takes and gives back: [`Recipes::release`] says what that was.
//!
//! All but the names of materials is one size from the start, so nothing here can fail for want of memory later on; a name there
//! is no memory for is refused with its recipe, as by a full table.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicI32, AtomicU8, AtomicU16, AtomicU32, Ordering};

use crate::alloy::db::chains::{Chains, bucket};
use crate::alloy::db::content_rows::upper;
use crate::alloy::db::draw_recipe::{MAX_RECIPES, RETIRE_NOW, RETIRE_ORPHANED, RecipeSlots};
use crate::alloy::db::glass;
use crate::alloy::db::recipe_class::{BLENDED, Diffuse, LIT, Routes, Stated, covers, look};
use crate::graphics::tex_slots::shared::Cell;
use crate::graphics::tex_slots::slot_of;
use crate::graphics::tex_table::MAX_SLOTS;

/// Texture slots of a recipe: the diffuse, seven maps and the four palettes of a content pair.
pub const TEXTURES: usize = 12;
/// Floats of `ParamRow`.
pub const PARAMS: usize = 46;
/// The one of them that makes a material glass.
const TRANSMISSION: usize = 22;
/// Recipes whose look moved that a reclassification names; past them it says only that there were more.
pub const MOVED: usize = 256;
/// `ShaderFeature.Content0`.
const CONTENT: i32 = 2;

/// A column, and a line behind it. Every column is a power of two long, so without that line row `r` of all columns of one width
/// would lie in one cache set, and a walk that reads a dozen columns of a row has them push each other out.
#[repr(C)]
pub struct Column<T> {
    rows: [T; MAX_RECIPES],
    _line: [AtomicU32; 16],
}

impl<T> core::ops::Deref for Column<T> {
    type Target = [T; MAX_RECIPES];
    fn deref(&self) -> &Self::Target {
        &self.rows
    }
}

macro_rules! columns {
    ($($(#[$doc:meta])* $name:ident: $cell:ty,)*) => {
        /// The memory C# reads: a column per field. Zeroed when made, and never moved.
        #[repr(C)]
        pub struct Shared {
            pub head: Head,
            $($(#[$doc])* pub $name: Column<$cell>,)*
        }

        /// Where C# finds each column.
        #[repr(C)]
        pub struct SharedView {
            pub head: *const Head,
            $(pub $name: *const $cell,)*
        }

        impl Shared {
            pub fn view(&self) -> SharedView {
                SharedView { head: &raw const self.head, $($name: self.$name.as_ptr(),)* }
            }
        }
    };
}

/// The table's numbers, read in place.
#[repr(C)]
pub struct Head {
    pub count: AtomicI32,
    pub high: AtomicI32,
    pub cap: AtomicI32,
    pub spilled: AtomicI32,
    pub retired: AtomicI32,
    pub retired_in_use: AtomicI32,
    pub double_retire: AtomicI32,
    /// Recipes whose class moved once their diffuse or material had landed.
    pub reclassified: AtomicI32,
    /// Moves when a content recipe is filled or its look does.
    pub content_serial: AtomicI32,
    pub tex_waits: AtomicI32,
    pub range_waits: AtomicI32,
    pub refused: AtomicI32,
    /// Content pairs in the list of those wanted ([`Recipes::take_want`]).
    pub wants: AtomicI32,
    /// Nodes that have a recipe, without a material of their own and with one.
    pub nodes: AtomicI32,
    pub nodes_with_material: AtomicI32,
    /// What the last reclassification moved: how many are named in `moved`, and whether there were more.
    pub moved_named: AtomicI32,
    pub moved_more: AtomicI32,
    pub moved: [AtomicI32; MOVED],
}

columns! {
    /// Times the slot was handed out.
    slot_gen: AtomicU32,
    held: AtomicU8,
    /// The full registry refused it a texture.
    awaits: AtomicU8,
    class: AtomicU8,
    src: AtomicU8,
    dst: AtomicU8,
    /// [`DYNAMIC`] and the terms of [`Stated`].
    said: AtomicU8,
    faces: AtomicU8,
    flags: AtomicU16,
    /// The node of its model.
    node: AtomicI32,
    feat: AtomicI32,
    /// The mask of the texture slots it binds.
    slots: AtomicI32,
    /// The key of the GUI's own program for its material, 0 for none.
    content: AtomicI32,
    /// Its row in the content table, -1 for none.
    row: AtomicI32,
    /// The mesh arena's range it draws, -1 for none.
    range: AtomicI32,
    radius: AtomicU32,
    feat_f: [AtomicU32; 4],
    textures: [AtomicU32; TEXTURES],
    params: [AtomicU32; PARAMS],
    ambient: [AtomicU32; 4],
    diffuse: [AtomicU32; 4],
    centre: [AtomicU32; 3],
    /// Its box, the low corner first.
    bounds: [AtomicU32; 6],
}

/// Bits of `said`.
pub const ADDITIVE: u8 = 1 << 0;
pub const WATER: u8 = 1 << 1;
pub const COVERAGE: u8 = 1 << 2;
pub const STAGE_BLENDS: u8 = 1 << 3;
pub const HINTED: u8 = 1 << 4;
/// It draws a mesh of its model; a merged proxy does not, and its look is never asked again.
pub const MESHED: u8 = 1 << 5;
/// One part's own: nobody else is handed it.
pub const DYNAMIC: u8 = 1 << 6;
/// Its material is the part's, not the model's.
pub const OVERRIDDEN: u8 = 1 << 7;
/// What stays as it is while the material is filled again.
const TENANCY: u8 = DYNAMIC | OVERRIDDEN;

/// A recipe's material as C# worked it out.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Terms {
    pub ambient: [f32; 4],
    pub diffuse: [f32; 4],
    pub feat_f: [f32; 4],
    pub params: [f32; PARAMS],
    pub feat: i32,
    pub content: i32,
    pub row: i32,
    pub slots: i32,
    pub textures: [u32; TEXTURES],
    /// The texture slots that wait for their image, a bit each.
    pub waits: u16,
    /// The flags the look does not decide.
    pub flags: u16,
    pub said: u8,
    pub faces: u8,
    /// The full registry refused one of the textures.
    pub refused: u8,
    pub src: u8,
}

impl Default for Terms {
    fn default() -> Self {
        Terms {
            ambient: [0.0; 4],
            diffuse: [0.0; 4],
            feat_f: [0.0; 4],
            params: [0.0; PARAMS],
            feat: 0,
            content: 0,
            row: 0,
            slots: 0,
            textures: [0; TEXTURES],
            waits: 0,
            flags: 0,
            said: 0,
            faces: 0,
            refused: 0,
            src: 0,
        }
    }
}

/// Where a mesh lies in its model.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Place {
    pub centre: [f32; 3],
    pub radius: f32,
    /// Its box, the low corner first.
    pub bounds: [f32; 6],
}

/// The terms a material that came late moves.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Late {
    pub content: i32,
    pub said: u8,
    pub faces: u8,
    pub pad: u16,
}

/// What a recipe's look came to.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Looked {
    pub moved: bool,
    /// Its content pair is wanted blended, or under alpha to coverage.
    pub blended: bool,
    pub covered: bool,
}

/// What a recipe that went held elsewhere.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gone {
    pub row: i32,
    pub range: i32,
    pub textures: [u32; TEXTURES],
}

/// Whose a new recipe is.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Key {
    /// C#'s number for the model, 0 for none.
    pub model: u32,
    /// The node, its complement for a part of a merge plan.
    pub node_key: i32,
}

impl Key {
    fn node(self) -> i32 {
        match self {
            Key { model: 0, .. } => -1,
            Key { node_key, .. } if node_key < 0 => !node_key,
            Key { node_key, .. } => node_key,
        }
    }
}

/// A material's name, one for every spelling of it.
struct Name {
    /// As it was first spelt.
    text: Vec<u16>,
    hash: u32,
    refs: u32,
    /// The next name of the bucket, or the next free one.
    next: i32,
    /// The recipes drawn under it, through `by_name`.
    head: i32,
}

const NONE: u32 = u32::MAX;

/// Names by their text whatever its case, each for as long as a recipe has it.
struct Names {
    all: Vec<Name>,
    heads: Vec<i32>,
    free: i32,
}

fn hash(text: &[u16]) -> u32 {
    text.iter().fold(0x811c_9dc5, |h: u32, &c| (h ^ upper(c) as u32).wrapping_mul(0x0100_0193))
}

fn same(a: &[u16], b: &[u16]) -> bool {
    a == b || a.len() == b.len() && a.iter().zip(b).all(|(&a, &b)| a == b || upper(a) == upper(b))
}

impl Names {
    fn find(&self, text: &[u16]) -> Option<u32> {
        let h = hash(text);
        let mut at = self.heads[bucket(h as u64, self.heads.len())];
        while let Ok(i) = usize::try_from(at) {
            let n = &self.all[i];
            if n.hash == h && same(&n.text, text) {
                return Some(i as u32);
            }
            at = n.next;
        }
        None
    }

    /// The name, held once more; None when there is no memory for it.
    fn hold(&mut self, text: &[u16]) -> Option<u32> {
        if let Some(i) = self.find(text) {
            self.all[i as usize].refs += 1;
            return Some(i);
        }
        let mut own = Vec::new();
        own.try_reserve_exact(text.len()).ok()?;
        own.extend_from_slice(text);
        let i = match usize::try_from(self.free) {
            Ok(i) => {
                self.free = self.all[i].next;
                i
            }
            Err(_) => {
                self.all.try_reserve(1).ok()?;
                self.all.push(Name { text: Vec::new(), hash: 0, refs: 0, next: -1, head: -1 });
                self.all.len() - 1
            }
        };
        let hash = hash(text);
        let b = bucket(hash as u64, self.heads.len());
        self.all[i] = Name { text: own, hash, refs: 1, next: self.heads[b], head: -1 };
        self.heads[b] = i as i32;
        Some(i as u32)
    }

    fn let_go(&mut self, name: u32) {
        let i = name as usize;
        self.all[i].refs -= 1;
        if self.all[i].refs != 0 {
            return;
        }
        let b = bucket(self.all[i].hash as u64, self.heads.len());
        let next = self.all[i].next;
        if self.heads[b] == name as i32 {
            self.heads[b] = next;
        } else {
            let mut at = self.heads[b] as usize;
            while self.all[at].next != name as i32 {
                at = self.all[at].next as usize;
            }
            self.all[at].next = next;
        }
        self.all[i].text = Vec::new();
        self.all[i].next = self.free;
        self.free = name as i32;
    }
}

/// A list of small numbers in which each stands at most once and is found at once.
struct Places {
    list: Vec<u32>,
    /// One past each number's place in the list, 0 for one that is not in it.
    at: Vec<u32>,
}

impl Places {
    fn new(n: usize) -> Self {
        Places { list: Vec::with_capacity(n), at: alloc::vec![0; n] }
    }

    fn put(&mut self, x: usize) -> bool {
        if self.at[x] != 0 {
            return false;
        }
        self.list.push(x as u32);
        self.at[x] = self.list.len() as u32;
        true
    }

    /// Takes `x` out; the last one takes its place.
    fn take(&mut self, x: usize) -> bool {
        let at = core::mem::take(&mut self.at[x]) as usize;
        if at == 0 {
            return false;
        }
        self.list.swap_remove(at - 1);
        if let Some(&moved) = self.list.get(at - 1) {
            self.at[moved as usize] = at as u32;
        }
        true
    }
}

pub struct Recipes {
    slots: RecipeSlots,
    /// Raw and not a box: C# reads through its own copy of the address, which a box's unique claim would deny.
    lent: core::ptr::NonNull<Shared>,
    /// Whose each recipe is, 0 for a proxy's and one that is to go. Nodes are answered with those that are not dynamic.
    key: Vec<Key>,
    /// The part's own material a recipe was asked for with, and the material it is drawn under; [`NONE`] for none.
    asked: Vec<u32>,
    under: Vec<u32>,
    names: Names,
    by_node: Chains,
    by_diffuse: Chains,
    /// The registry's slot of the diffuse a recipe is linked under, 0 for none.
    linked: Vec<u32>,
    by_name: Chains,
    /// Texture slots of recipes whose image has not come: `recipe * TEXTURES + slot`.
    tex_waits: Places,
    /// Recipes the full registry refused a texture, and the generation each was refused under.
    refused: Places,
    refused_gen: Vec<u32>,
    /// Content pairs a look wants built blended (1) or covered (2), each once.
    wants: Vec<(i32, u8)>,
}

// SAFETY: it owns all it points at, and the memory it lends is of atomics alone.
unsafe impl Send for Recipes {}

impl Default for Recipes {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Recipes {
    fn drop(&mut self) {
        // SAFETY: made by `new` with this layout, and nobody else gives it back.
        unsafe { alloc::alloc::dealloc(self.lent.as_ptr().cast(), core::alloc::Layout::new::<Shared>()) }
    }
}

fn set<const N: usize>(to: &[AtomicU32; N], from: &[f32; N]) {
    to.iter().zip(from).for_each(|(to, v)| Cell::set(to, v.to_bits()));
}

impl Recipes {
    pub fn new() -> Self {
        let n = MAX_RECIPES;
        let layout = core::alloc::Layout::new::<Shared>();
        // SAFETY: the layout is not empty, and zeroes are a valid value of every column.
        let lent = unsafe { alloc::alloc::alloc_zeroed(layout) }.cast();
        let Some(lent) = core::ptr::NonNull::new(lent) else { alloc::alloc::handle_alloc_error(layout) };
        let chains = |buckets| {
            let mut c = Chains::default();
            c.resize(buckets, n);
            c
        };
        let mut slots = RecipeSlots::new();
        for list in [&mut slots.retiring, &mut slots.cooling, &mut slots.free, &mut slots.range_wait] {
            list.reserve_exact(n);
        }
        let r = Recipes {
            slots,
            lent,
            key: alloc::vec![Key::default(); n],
            asked: alloc::vec![NONE; n],
            under: alloc::vec![NONE; n],
            names: Names { all: Vec::new(), heads: alloc::vec![-1; 4096], free: -1 },
            by_node: chains(n),
            by_diffuse: chains(MAX_SLOTS),
            linked: alloc::vec![0; n],
            by_name: chains(1),
            tex_waits: Places::new(n * TEXTURES),
            refused: Places::new(n),
            refused_gen: alloc::vec![0; n],
            wants: Vec::with_capacity(64),
        };
        for c in [&r.lent().row, &r.lent().range] {
            c.iter().for_each(|c| c.set(-1));
        }
        r.told();
        r
    }

    pub fn lent(&self) -> &Shared {
        // SAFETY: owned by `self`, and only ever reached by shared reference.
        unsafe { self.lent.as_ref() }
    }

    pub fn slots(&self) -> &RecipeSlots {
        &self.slots
    }

    /// Says in the head what a change left.
    fn told(&self) {
        let h = &self.lent().head;
        h.count.set(self.slots.count() as i32);
        h.high.set(self.slots.high() as i32);
        h.cap.set(self.slots.cap() as i32);
        h.spilled.set(self.slots.spilled() as i32);
        h.retired.set(self.slots.retired_total() as i32);
        h.retired_in_use.set(self.slots.retired_in_use() as i32);
        h.double_retire.set(self.slots.double_retire() as i32);
        h.tex_waits.set(self.tex_waits.list.len() as i32);
        h.range_waits.set(self.slots.range_wait_len() as i32);
        h.refused.set(self.refused.list.len() as i32);
    }

    /// A slot that is held, from a number of C#'s.
    pub fn held(&self, r: i32) -> Option<usize> {
        usize::try_from(r).ok().filter(|&r| self.slots.is_held(r))
    }

    pub fn set_cap(&mut self, cap: usize) {
        self.slots.set_cap_override(cap);
        self.told();
    }

    pub fn reset_counts(&mut self) {
        self.slots.reset_session_counts();
        self.lent().head.reclassified.set(0);
        self.told();
    }

    fn node_bucket(&self, key: Key) -> usize {
        bucket((key.model as u64) << 32 | key.node_key as u32 as u64, self.by_node.buckets())
    }

    /// The recipe of a node, under the part's own material `name` where it has one (which may be none, the empty name).
    pub fn find(&self, key: Key, name: Option<&[u16]>) -> Option<usize> {
        let name = match name {
            Some(n) => self.names.find(n)?,
            None => NONE,
        };
        self.of_node(key).find(|&r| self.asked[r] == name)
    }

    fn of_node(&self, key: Key) -> impl Iterator<Item = usize> + '_ {
        self.by_node.walk(self.node_bucket(key)).filter(move |&r| self.key[r] == key)
    }

    /// The last recipe that was made of a node with a material of the part's own, whatever that is: most nodes have one such at
    /// most, and whoever asks sees at once whether it is the one meant.
    #[inline]
    pub fn find_overridden(&self, key: Key) -> Option<usize> {
        self.of_node(key).find(|&r| self.asked[r] != NONE)
    }

    /// A slot for a new recipe, which nodes with this key are answered with unless it is `dynamic`. None when the table is full.
    pub fn take(&mut self, key: Key, name: Option<&[u16]>, dynamic: bool) -> Option<usize> {
        let asked = match name {
            Some(n) => self.names.hold(n)?,
            None => NONE,
        };
        let r = self.slots.take();
        let Ok(r) = usize::try_from(r) else {
            if asked != NONE {
                self.names.let_go(asked);
            }
            self.told();
            return None;
        };
        self.asked[r] = asked;
        self.key[r] = key;
        if !dynamic && key.model != 0 {
            self.by_node.link(self.node_bucket(key), r);
            self.nodes(asked).fetch_add(1, Ordering::Relaxed);
        }
        let c = self.lent();
        c.slot_gen[r].set(self.slots.gen_of(r));
        if key.model != 0 || dynamic {
            c.node[r].set(key.node()); // a check's own slot, no model's, says what the last one did
        }
        c.said[r].set(if dynamic { DYNAMIC } else { 0 } | if name.is_some() { OVERRIDDEN } else { 0 });
        c.flags[r].set(0);
        c.row[r].set(-1);
        c.range[r].set(-1);
        c.held[r].store(1, Ordering::Release);
        self.told();
        Some(r)
    }

    fn nodes(&self, asked: u32) -> &AtomicI32 {
        let h = &self.lent().head;
        if asked == NONE { &h.nodes } else { &h.nodes_with_material }
    }

    /// Dynamic recipe `r` is given another material of the part's own, or the model's back.
    pub fn ask_with(&mut self, r: usize, name: Option<&[u16]>) -> bool {
        let to = match name {
            Some(n) => match self.names.hold(n) {
                Some(n) => n,
                None => return false,
            },
            None => NONE,
        };
        let had = core::mem::replace(&mut self.asked[r], to);
        if had != NONE {
            self.names.let_go(had);
        }
        let c = &self.lent().said[r];
        c.set(c.get() & !OVERRIDDEN | if name.is_some() { OVERRIDDEN } else { 0 });
        true
    }

    /// No node is answered with `r` any more.
    fn unfile(&mut self, r: usize) {
        let key = core::mem::take(&mut self.key[r]);
        if key.model != 0 && self.lent().said[r].get() & DYNAMIC == 0 {
            self.by_node.unlink(self.node_bucket(key), r);
            self.nodes(self.asked[r]).fetch_sub(1, Ordering::Relaxed);
        }
    }

    fn unlink(&mut self, r: usize) {
        let was = core::mem::take(&mut self.linked[r]);
        if was != 0 {
            self.by_diffuse.unlink(was as usize, r);
        }
        self.under(r, None);
    }

    /// Files `r` under its diffuse, so that what the registry learns of it reaches `r`.
    fn link(&mut self, r: usize, diffuse: u32) {
        let was = core::mem::take(&mut self.linked[r]);
        if was != 0 {
            self.by_diffuse.unlink(was as usize, r);
        }
        let slot = slot_of(diffuse);
        if slot != 0 && slot < MAX_SLOTS {
            self.linked[r] = slot as u32;
            self.by_diffuse.link(slot, r);
        }
    }

    /// Files `r` under a material, so that its landing reaches `r`; a name there is no memory for reaches nobody.
    fn under(&mut self, r: usize, name: Option<u32>) {
        let had = core::mem::replace(&mut self.under[r], name.unwrap_or(NONE));
        for (name, on) in [(had, false), (self.under[r], true)] {
            if name == NONE {
                continue;
            }
            // the chain of a name starts in the name: `by_name` keeps the links alone
            let n = name as usize;
            if on {
                self.by_name.link_at(&mut self.names.all[n].head, r);
            } else {
                self.by_name.unlink_at(&mut self.names.all[n].head, r);
                self.names.let_go(name);
            }
        }
    }

    /// Puts a recipe's material in its columns and files it where what is still to come finds it. `under` is the material it is
    /// drawn under. Whatever it held before has been given back ([`Self::strip`]).
    pub fn fill(&mut self, r: usize, t: &Terms, under: &[u16], d: Diffuse, on: Routes) -> Looked {
        let c = self.lent();
        let said = c.said[r].get() & TENANCY | t.said & !TENANCY;
        c.said[r].set(said);
        set(&c.ambient[r], &t.ambient);
        set(&c.diffuse[r], &t.diffuse);
        set(&c.feat_f[r], &t.feat_f);
        set(&c.params[r], &t.params);
        c.feat[r].set(t.feat);
        c.content[r].set(t.content);
        c.row[r].set(t.row);
        c.slots[r].set(t.slots);
        c.faces[r].set(t.faces);
        c.src[r].set(t.src);
        if t.feat >= CONTENT {
            c.head.content_serial.fetch_add(1, Ordering::Relaxed);
        }
        c.textures[r].iter().zip(&t.textures).for_each(|(to, &id)| Cell::set(to, id));
        for s in 0..TEXTURES {
            if t.waits >> s & 1 != 0 {
                self.tex_waits.put(r * TEXTURES + s);
            }
        }
        if t.refused != 0 {
            self.refuse(r);
        }
        self.link(r, t.textures[0]);
        let name = if under.is_empty() { None } else { self.names.hold(under) };
        self.under(r, name);
        let l = look(&self.stated(r), &d, t.flags, on);
        let c = self.lent();
        c.class[r].set(l.class);
        c.dst[r].set(l.dst);
        c.flags[r].set(l.flags);
        self.told();
        self.wanted(r, false)
    }

    /// Recipe `r` is a merged proxy's: the material terms of `like` over a box and a range of its own, plain and opaque.
    /// The textures it names are `t`'s.
    pub fn fill_like(&mut self, r: usize, like: usize, t: &Terms) {
        let name = Some(self.under[like]).filter(|&n| n != NONE);
        if let Some(n) = name {
            self.names.all[n as usize].refs += 1;
        }
        let c = self.lent();
        for (of, n) in [(&c.ambient, 4), (&c.diffuse, 4)] {
            (0..n).for_each(|k| of[r][k].set(of[like][k].get()));
        }
        (0..PARAMS).for_each(|k| c.params[r][k].set(c.params[like][k].get()));
        c.feat_f[r].iter().for_each(|f| f.set(0));
        for (to, v) in [(&c.feat, 0), (&c.content, 0), (&c.row, -1), (&c.slots, c.slots[like].get() | t.slots)] {
            to[r].set(v);
        }
        for (to, v) in [(&c.class, 0), (&c.src, t.src), (&c.dst, 1), (&c.faces, 0), (&c.said, c.said[r].get() & TENANCY)] {
            to[r].set(v);
        }
        c.flags[r].set(t.flags);
        c.textures[r].iter().zip(&t.textures).for_each(|(to, &id)| Cell::set(to, id));
        for s in 0..TEXTURES {
            if t.waits >> s & 1 != 0 {
                self.tex_waits.put(r * TEXTURES + s);
            }
        }
        if t.refused != 0 {
            self.refuse(r);
        }
        self.link(r, t.textures[0]);
        self.under(r, name);
        self.told();
    }

    /// Where `r`'s mesh lies in its model, and the range it draws; without one (-1) it waits for the arena to have room.
    pub fn place(&mut self, r: usize, at: &Place, range: i32) {
        let c = self.lent();
        set(&c.centre[r], &at.centre);
        c.radius[r].set(at.radius.to_bits());
        set(&c.bounds[r], &at.bounds);
        self.set_range(r, range, true);
    }

    pub fn set_range(&mut self, r: usize, range: i32, wait: bool) {
        self.lent().range[r].set(range);
        if range < 0 && wait {
            self.slots.enqueue_range_wait(r);
        }
        self.told();
    }

    /// The content row of `r`, and in the word its records carry.
    pub fn set_row(&mut self, r: usize, row: i32) {
        let c = self.lent();
        c.row[r].set(row);
        Cell::set(&c.feat_f[r][2], (row as f32).to_bits());
    }

    /// Takes the recipes that wait for a range into `out`. It has room for all: one it has none for would wait no more.
    pub fn take_range_waits(&mut self, out: &mut [u32]) -> usize {
        let n = self.slots.drain_range_wait(out);
        self.told();
        n
    }

    /// The registry refused `r` a texture: it is asked for again once a slot can take a name.
    fn refuse(&mut self, r: usize) {
        self.refuse_under(r, self.slots.gen_of(r));
    }

    /// `r` was refused a texture while its slot had generation `generation`.
    pub fn refuse_under(&mut self, r: usize, generation: u32) {
        if self.refused.put(r) {
            self.refused_gen[r] = generation;
            self.lent().awaits[r].set(1);
            self.lent().head.refused.set(self.refused.list.len() as i32);
        }
    }

    /// The recipe to ask again for, the last refused first; those that went since are dropped on the way.
    pub fn refused_next(&mut self) -> Option<usize> {
        while let Some(&r) = self.refused.list.last() {
            let r = r as usize;
            if self.slots.is_held(r) && self.slots.gen_of(r) == self.refused_gen[r] {
                return Some(r);
            }
            self.forget_refusal(r);
        }
        None
    }

    /// `r` has every texture it names.
    pub fn forget_refusal(&mut self, r: usize) {
        self.refused.take(r);
        self.lent().awaits[r].set(0);
        self.told();
    }

    /// `r` was given the texture `id` it missed in slot `s`.
    pub fn give(&mut self, r: usize, s: usize, id: u32, waits: bool) {
        self.lent().textures[r][s].set(id);
        if waits {
            self.tex_waits.put(r * TEXTURES + s);
        }
        if s == 0 {
            self.link(r, id);
            // under its material it is the last filed again, too
            let name = Some(self.under[r]).filter(|&n| n != NONE);
            if let Some(n) = name {
                self.names.all[n as usize].refs += 1;
            }
            self.under(r, name);
        }
        self.told();
    }

    fn stated(&self, r: usize) -> Stated {
        let said = self.lent().said[r].get();
        let is = |bit| said & bit != 0;
        Stated {
            additive: is(ADDITIVE),
            hinted: is(HINTED),
            water: is(WATER),
            coverage: is(COVERAGE),
            stage_blends: is(STAGE_BLENDS),
            glass: glass::is(f32::from_bits(self.lent().params[r][TRANSMISSION].get())),
            faces: self.lent().faces[r].get(),
        }
    }

    /// What `r`'s look asks of its content pair, noted in `wants` too.
    fn wanted(&mut self, r: usize, moved: bool) -> Looked {
        let c = self.lent();
        let (class, feat) = (c.class[r].get(), c.feat[r].get());
        let lit = c.flags[r].get() & LIT != 0 && feat >= CONTENT;
        let covered = lit && covers(class, c.said[r].get() & COVERAGE != 0);
        let l = Looked { moved, blended: lit && class == BLENDED, covered };
        let bits = l.blended as u8 | (l.covered as u8) << 1;
        if bits != 0 {
            if let Some(w) = self.wants.iter_mut().rev().find(|w| w.0 == feat) {
                w.1 |= bits;
            } else if self.wants.try_reserve(1).is_ok() {
                self.wants.push((feat, bits));
            }
            self.lent().head.wants.set(self.wants.len() as i32);
        }
        l
    }

    /// The next of the content pairs wanted since this was last asked, the first noted first.
    pub fn take_want(&mut self) -> Option<(i32, u8)> {
        let want = (!self.wants.is_empty()).then(|| self.wants.remove(0));
        self.lent().head.wants.set(self.wants.len() as i32);
        want
    }

    /// Asks `r`'s look again, its diffuse or, with `late`, its material having landed.
    pub fn look_again(&mut self, r: usize, late: Option<&Late>, d: Diffuse, on: Routes) -> Looked {
        let c = self.lent();
        if c.said[r].get() & MESHED == 0 || !self.slots.is_held(r) {
            return Looked::default();
        }
        if let Some(l) = late {
            const TERMS: u8 = WATER | COVERAGE | STAGE_BLENDS;
            c.said[r].set(c.said[r].get() & !TERMS | l.said & TERMS);
            c.faces[r].set(l.faces);
            c.content[r].set(l.content);
        }
        let was = (c.class[r].get(), c.dst[r].get(), c.flags[r].get());
        let l = look(&self.stated(r), &d, was.2, on);
        let moved = was != (l.class, l.dst, l.flags);
        c.class[r].set(l.class);
        c.dst[r].set(l.dst);
        c.flags[r].set(l.flags);
        if moved {
            if was.0 != l.class {
                c.head.reclassified.fetch_add(1, Ordering::Relaxed);
            }
            // a content recipe whose state moved names pipeline keys the prewarm has not seen
            if c.feat[r].get() >= CONTENT {
                c.head.content_serial.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.wanted(r, moved)
    }

    /// Empties the list of what the last reclassification moved.
    pub fn moved_none(&mut self) {
        let h = &self.lent().head;
        h.moved_named.set(0);
        h.moved_more.set(0);
    }

    /// Notes that `r`'s look moved.
    pub fn note_moved(&mut self, r: usize) {
        let h = &self.lent().head;
        let n = h.moved_named.get() as usize;
        match h.moved.get(n) {
            Some(to) => {
                to.set(r as i32);
                h.moved_named.set(n as i32 + 1);
            }
            None => h.moved_more.set(1),
        }
    }

    /// Asks the look of every recipe under the registry's slot `slot` again; answers how many moved.
    pub fn diffuse_landed(&mut self, slot: usize, d: Diffuse, on: Routes) -> i32 {
        let mut moved = 0;
        let mut at = if slot < MAX_SLOTS { self.by_diffuse.head(slot) } else { -1 };
        while let Ok(r) = usize::try_from(at) {
            at = self.by_diffuse.after(r);
            if self.look_again(r, None, d, on).moved {
                self.note_moved(r);
                moved += 1;
            }
        }
        moved
    }

    /// The recipes drawn under material `name`, the last filed first.
    pub fn under_material(&self, name: &[u16]) -> impl Iterator<Item = usize> + '_ {
        let head = self.names.find(name).map_or(-1, |n| self.names.all[n as usize].head);
        self.by_name.walk_from(head)
    }

    /// The recipes whose diffuse is in the registry's slot `slot`, the last filed first.
    pub fn under_diffuse(&self, slot: usize) -> impl Iterator<Item = usize> + '_ {
        self.by_diffuse.walk_from(if slot < MAX_SLOTS { self.by_diffuse.head(slot) } else { -1 })
    }

    /// The `i`th name there is, and the recipes under it; a name only asked with has none.
    pub fn name_at(&self, i: usize) -> Option<(&[u16], bool)> {
        self.names.all.get(i).map(|n| (&n.text[..], n.refs != 0 && n.head >= 0))
    }

    /// The material `r` is drawn under.
    pub fn name_of(&self, r: usize) -> &[u16] {
        self.under.get(r).and_then(|&n| self.names.all.get(n as usize)).map_or(&[], |n| &n.text[..])
    }

    pub fn tex_waits(&self) -> &[u32] {
        &self.tex_waits.list
    }

    pub fn refused(&self) -> &[u32] {
        &self.refused.list
    }

    /// Drops every wait for a texture that `loading` no longer says is on its way; answers how many.
    pub fn textures_landed(&mut self, loading: impl Fn(u32) -> bool) -> i32 {
        let mut landed = 0;
        for k in (0..self.tex_waits.list.len()).rev() {
            let o = self.tex_waits.list[k] as usize;
            if !loading(self.lent().textures[o / TEXTURES][o % TEXTURES].get()) {
                self.tex_waits.take(o);
                landed += 1;
            }
        }
        self.told();
        landed
    }

    /// Takes `r`'s material off it: what it held elsewhere is the caller's to give back, and nothing that lands reaches it.
    pub fn strip(&mut self, r: usize) -> Gone {
        self.unlink(r);
        self.forget_refusal(r);
        let c = self.lent();
        let gone = Gone {
            row: c.row[r].get(),
            range: c.range[r].get(),
            textures: core::array::from_fn(|s| c.textures[r][s].get()),
        };
        c.row[r].set(-1);
        c.faces[r].set(0);
        for s in 0..TEXTURES {
            self.lent().textures[r][s].set(0);
            self.tex_waits.take(r * TEXTURES + s);
        }
        self.told();
        gone
    }

    /// `r` has just been retired: all it held, and its name is nobody's.
    pub fn release(&mut self, r: usize) -> Gone {
        self.unfile(r);
        let gone = self.strip(r);
        let asked = core::mem::replace(&mut self.asked[r], NONE);
        if asked != NONE {
            self.names.let_go(asked);
        }
        let c = self.lent();
        c.range[r].set(-1);
        c.said[r].set(0);
        self.told();
        gone
    }

    fn after_retire(&mut self, r: usize, how: u8) -> u8 {
        if how == RETIRE_NOW {
            self.lent().held[r].store(0, Ordering::Release);
        }
        if how == RETIRE_NOW || how == RETIRE_ORPHANED {
            self.unfile(r);
        }
        self.told();
        how
    }

    /// `r` is to go. On [`RETIRE_NOW`] the caller releases it; a part that still draws it keeps it until it lets go.
    pub fn retire(&mut self, r: usize) -> u8 {
        let how = self.slots.request_retire(r);
        self.after_retire(r, how)
    }

    /// One part's own recipe goes, unless the slot went to another since.
    pub fn retire_dynamic(&mut self, r: usize, generation: u32) -> u8 {
        let how = self.slots.retire_dynamic(r, generation);
        self.after_retire(r, how)
    }

    /// A part leaves `was` for `to`, -1 for none. The recipe that nobody draws any more and was to go, if there is one: the caller
    /// releases it.
    #[inline]
    pub fn assign(&mut self, was: i32, to: i32) -> Option<usize> {
        let r = usize::try_from(self.slots.assign_delta(was, to)).ok()?;
        self.after_retire(r, RETIRE_NOW);
        Some(r)
    }

    /// A frame has passed: what went two frames ago can be handed out again.
    pub fn pump(&mut self) {
        self.slots.pump_quarantine();
    }

    /// For a check: an empty table where this one was, and what it was. The memory C# reads stays where it is.
    pub fn set_aside(&mut self) -> Recipes {
        let mut had = Recipes::new();
        self.trade(&mut had);
        self.told();
        had
    }

    /// Puts back what [`Self::set_aside`] answered.
    pub fn put_back(&mut self, mut had: Recipes) {
        self.trade(&mut had);
    }

    /// All of `self` for all of `other`, each in the memory it had.
    fn trade(&mut self, other: &mut Recipes) {
        core::mem::swap(self, other);
        core::mem::swap(&mut self.lent, &mut other.lent);
        // SAFETY: two tables, each its own memory of plain numbers, and the one caller is the only one in them.
        unsafe { core::ptr::swap_nonoverlapping(self.lent.as_ptr(), other.lent.as_ptr(), 1) };
    }

    /// The first recipe of `model` from `from` on, one that is to go already aside.
    pub fn of_model(&self, model: u32, from: usize) -> Option<usize> {
        let high = self.slots.high();
        if model == 0 || from >= high {
            return None;
        }
        self.key[from..high].iter().position(|k| k.model == model).map(|at| from + at)
    }
}

#[cfg(test)]
mod tests;
