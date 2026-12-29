//! The draw seats and the frame's fold over the live scene database ([`cx_core::alloy::db::seats`], [`cx_core::alloy::db::fold`]).
//!
//! The game thread makes every call. What the fold reads of the scene database it reads one element at a time out of the lent
//! columns, as [`super::scene`] has it.

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec::Vec;

use cx_core::alloy::db::box_grid::BoxGrid;
use cx_core::alloy::db::db_table::INDEX_MASK;
use cx_core::alloy::db::draw_recipe::MAX_RECIPES;
use cx_core::alloy::db::fold::audit::SeatAudit;
use cx_core::alloy::db::fold::near::{self, Missing};
use cx_core::alloy::db::fold::{Fold, Go, Line, MAX_WAITING, Object, Of, Scene, Tables, seat, vacate};
use cx_core::alloy::db::recipes::Recipes;
use cx_core::alloy::db::scene_columns::{SceneTable, column_named};
use cx_core::alloy::db::seats::{Home, Homes, MAX_SEATS, Seats, Sizes};

use super::scene::scene;
use super::scene_tables::SceneRows;
use super::textures;

const PART_OBJ: usize = column_named("PartObj", 4);
const PART_SLOT: usize = column_named("PartSlot", 4);
const PART_RECIPE: usize = column_named("PartRecipe", 4);
const PART_TEXTURES: usize = column_named("PartTexId", 4);
const OBJ_SCENE: usize = column_named("ObjScene", 4);
const OBJ_FIRST: usize = column_named("ObjPartFirst", 4);
const OBJ_COUNT: usize = column_named("ObjPartCount", 4);
const OBJ_FLAGS: usize = column_named("ObjFlags", 2);
const OBJ_SPHERE: usize = column_named("ObjSphere", 16);
const SCENE_WORLD: usize = column_named("SceneIsWorld", 1);

/// Where the fold reads the scene database: every column has as many rows as `sizes` says of its table, and the flag of a scene one
/// a row of `scenes`.
#[derive(Clone, Copy)]
pub struct World {
    pub objects: *mut SceneRows,
    pub parts: *mut SceneRows,
    pub scenes: *mut SceneRows,
    pub sizes: Sizes,
    pub part_obj: *const u32,
    pub part_slot: *mut i32,
    pub part_recipe: *const i32,
    /// Four of a part, the diffuse first.
    pub part_textures: *const [u32; 4],
    pub obj_scene: *const u32,
    pub obj_first: *const i32,
    pub obj_count: *const i32,
    pub obj_flags: *const u16,
    pub obj_sphere: *const [f32; 4],
    pub scene_world: *const u8,
}

impl World {
    /// The scene database there is.
    fn live() -> Self {
        let s = scene();
        let sizes = Sizes {
            slots: MAX_SEATS,
            recipes: MAX_RECIPES,
            parts: SceneTable::Parts.rows(),
            objects: SceneTable::Objects.rows(),
        };
        Self::of(&s.columns, |t| s.tables[t as usize], sizes)
    }

    /// One of these columns, in the order of [`COLUMNS`](cx_core::alloy::db::scene_columns::COLUMNS), and tables.
    pub fn of(columns: &[*mut u8], table: impl Fn(SceneTable) -> *mut SceneRows, sizes: Sizes) -> Self {
        let at = |k: usize| columns[k];
        Self {
            objects: table(SceneTable::Objects),
            parts: table(SceneTable::Parts),
            scenes: table(SceneTable::Scenes),
            sizes,
            part_obj: at(PART_OBJ).cast(),
            part_slot: at(PART_SLOT).cast(),
            part_recipe: at(PART_RECIPE).cast(),
            part_textures: at(PART_TEXTURES).cast(),
            obj_scene: at(OBJ_SCENE).cast(),
            obj_first: at(OBJ_FIRST).cast(),
            obj_count: at(OBJ_COUNT).cast(),
            obj_flags: at(OBJ_FLAGS).cast(),
            obj_sphere: at(OBJ_SPHERE).cast(),
            scene_world: at(SCENE_WORLD),
        }
    }

    fn table(&self, of: Of) -> &SceneRows {
        // SAFETY: a table lives as long as the process, and the game thread is in this call.
        unsafe { &*if of == Of::Objects { self.objects } else { self.parts } }
    }

    fn table_mut(&mut self, of: Of) -> &mut SceneRows {
        // SAFETY: as above, and no other reference over it is held.
        unsafe { &mut *if of == Of::Objects { self.objects } else { self.parts } }
    }
}

impl Homes for World {
    fn object_of(&self, part: usize) -> Home {
        // SAFETY: a part the table has, which is the trait's word.
        let id = unsafe { self.part_obj.add(part).read() };
        let object = (id & INDEX_MASK) as usize;
        if object >= self.sizes.objects {
            return Home::default();
        }
        // SAFETY: compared with how many objects there are.
        Home { object, lives: self.table(Of::Objects).valid(id), flags: unsafe { self.obj_flags.add(object).read() } }
    }

    fn seat_of(&self, part: usize) -> i32 {
        // SAFETY: as in `object_of`.
        unsafe { self.part_slot.add(part).read() }
    }

    fn set_seat(&mut self, part: usize, slot: i32) {
        // SAFETY: as in `object_of`.
        unsafe { self.part_slot.add(part).write(slot) };
    }
}

impl Scene for World {
    fn dirty(&self, of: Of, k: usize) -> Option<(usize, u32)> {
        self.table(of).dirty(k)
    }

    fn lives(&self, of: Of, row: usize) -> bool {
        self.table(of).live_at(row)
    }

    fn high(&self, of: Of) -> usize {
        self.table(of).high()
    }

    fn mark(&mut self, of: Of, row: usize, bits: u32) {
        self.table_mut(of).mark(row, bits);
    }

    fn marks(&self, of: Of) -> i64 {
        self.table(of).marks()
    }

    fn marked_at(&self, of: Of, row: usize) -> i64 {
        self.table(of).marked_at(row)
    }

    fn take_dirty(&mut self, of: Of) {
        self.table_mut(of).take_dirty();
    }

    fn object(&self, row: usize) -> Object {
        // SAFETY: an object the table has, which is the trait's word.
        unsafe {
            Object {
                scene: self.obj_scene.add(row).read(),
                first: self.obj_first.add(row).read(),
                count: self.obj_count.add(row).read(),
                flags: self.obj_flags.add(row).read(),
                sphere: self.obj_sphere.add(row).read(),
            }
        }
    }

    fn recipe_of(&self, part: usize) -> i32 {
        // SAFETY: as in `object_of`.
        unsafe { self.part_recipe.add(part).read() }
    }

    fn own_diffuse(&self, part: usize) -> u32 {
        // SAFETY: as in `object_of`; one element of the four, as the module's rule has it.
        unsafe { self.part_textures.add(part).cast::<u32>().read() }
    }

    fn is_world(&self, id: u32) -> bool {
        // SAFETY: the scenes' table is one of the scene database's; a valid id names a row of it.
        unsafe { (*self.scenes).valid(id) && self.scene_world.add((id & INDEX_MASK) as usize).read() != 0 }
    }
}

/// Lifetime owner of the seats and of what the fold keeps from one frame to the next.
pub struct SeatDesk {
    world: World,
    pub seats: Seats,
    pub fold: Fold,
    pub audit: SeatAudit,
}

impl SeatDesk {
    /// Empty seats for the scene database there is.
    pub fn live() -> Box<Self> {
        // SAFETY: the scene database's columns and tables live as long as the process.
        unsafe { Self::over(World::live(), MAX_WAITING) }
    }

    /// Empty seats for `world`, where `waiting` parts may wait at once.
    ///
    /// # Safety
    /// What `world` points to is there for as long as the desk, and nobody else is in it during a call.
    pub unsafe fn over(world: World, waiting: usize) -> Box<Self> {
        let n = world.sizes;
        Box::new(Self { world, seats: Seats::new(n), fold: Fold::new(n.objects, n.parts, waiting), audit: SeatAudit::default() })
    }

    fn part(&self, part: i32) -> Option<usize> {
        usize::try_from(part).ok().filter(|&p| p < self.world.sizes.parts)
    }

    /// The slot `part` draws `recipe` in, -1 for none, and what C# writes there.
    #[inline]
    pub fn seat(&mut self, part: i32, recipe: i32) -> (i32, Line) {
        let got = self.part(part).and_then(|p| seat(&mut self.seats, &mut self.world, p, recipe));
        got.map_or((-1, Line::default()), |(slot, line)| (slot, line.unwrap_or_default()))
    }

    #[inline]
    pub fn release(&mut self, part: i32) -> Line {
        self.part(part).and_then(|p| vacate(&mut self.seats, &mut self.world, p)).unwrap_or_default()
    }

    /// See [`Seats::retold`].
    pub fn retold(&mut self, part: i32, recipe: i32) -> bool {
        self.part(part).is_some_and(|p| self.seats.retold(&self.world, p, recipe))
    }

    /// See [`Fold::step`].
    pub fn step(&mut self, grid: &mut BoxGrid, go: Go) -> bool {
        self.fold.step(&mut Tables { seats: &mut self.seats, grid, db: &mut self.world }, go)
    }

    /// See [`Fold::made`].
    pub fn made(&mut self, grid: &mut BoxGrid, part: i32, d: u32) -> [Line; 2] {
        let Some(p) = self.part(part) else { return Default::default() };
        self.fold.made(&mut Tables { seats: &mut self.seats, grid, db: &mut self.world }, p, d)
    }

    /// See [`near::missing`].
    pub fn missing(&self, recipes: &Recipes, from: [f32; 3], out: &mut Vec<Missing>) {
        near::missing(&self.world, &self.seats, recipes, textures::loading, from, out);
    }

    /// See [`SeatAudit::step`].
    pub fn audit(&mut self, grid: &BoxGrid) -> i64 {
        self.audit.step(&self.seats, &self.fold, grid, &self.world)
    }
}
