//! A device for pass tests: hands out ids, remembers what lives, and refuses what a test tells it to.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use cx_vk::device::interlude::Look;
use cx_vk::error::{Outcome, Refusal};
use cx_vk::types::{
    BufferDescFfi, BufferId, ImageDescFfi, ImageId, PipelineDescFfi, PipelineId, SamplerDescFfi, SamplerId,
    ShaderId, ShaderKind,
};

use crate::device::PassDevice;

#[derive(Default)]
pub struct Fake {
    next: u32,
    /// Live objects: (kind, id, label).
    pub live: Vec<(&'static str, u32, String)>,
    /// Labels whose create refuses, with what.
    pub refuse: Vec<(String, Refusal)>,
    /// Labels of the compute pipelines asked for ahead, in turn.
    pub ahead: Vec<String>,
    /// The last pipeline desc made.
    pub last_pipe: Option<PipelineDescFfi>,
    /// The last image descs made, by label.
    pub images: Vec<(String, ImageDescFfi, String)>,
    /// `moved_back` answers this once, then false.
    pub moved: bool,
    /// The frame number it answers.
    pub frame: i64,
    /// The interlude's thread runs.
    pub shows_on: bool,
    /// Graphics pipelines it was asked to build, the refused ones too.
    pub builds: u32,
    /// Looks given to it: the pipeline, the images, and the block's four moving terms.
    pub looks: Vec<(u32, Vec<u32>, [f32; 4])>,
    /// Uploads made: (image, bytes).
    pub uploads: Vec<(u32, Vec<u8>)>,
    /// A worker has yet to finish every pipeline asked for ahead.
    pub busy: bool,
    /// It links its pipelines.
    pub links: bool,
}

pub struct FakeDevice {
    pub key: usize,
    pub s: RefCell<Fake>,
}

impl FakeDevice {
    pub fn new(key: usize) -> Self {
        Self { key, s: RefCell::new(Fake::default()) }
    }

    pub fn refuse(&self, label: &str, r: Refusal) {
        self.s.borrow_mut().refuse.push((String::from(label), r));
    }

    pub fn live(&self, kind: &str) -> usize {
        self.s.borrow().live.iter().filter(|o| o.0 == kind).count()
    }

    pub fn has(&self, label: &str) -> bool {
        self.s.borrow().live.iter().any(|o| o.2 == label)
    }

    fn make(&self, kind: &'static str, label: &str) -> Outcome<u32> {
        let mut s = self.s.borrow_mut();
        if let Some(&(_, r)) = s.refuse.iter().find(|(l, _)| l == label) {
            return Err(r);
        }
        s.next += 1;
        let id = s.next;
        s.live.push((kind, id, String::from(label)));
        Ok(id)
    }

    fn kill(&self, kind: &str, id: u32) {
        let mut s = self.s.borrow_mut();
        let at = s.live.iter().position(|o| o.0 == kind && o.1 == id);
        assert!(at.is_some(), "destroyed a {kind} {id} that is not live");
        s.live.remove(at.unwrap());
    }
}

impl PassDevice for FakeDevice {
    fn frame(&self) -> i64 {
        self.s.borrow().frame
    }
    fn key(&self) -> usize {
        self.key
    }
    fn buffer(&self, _d: &BufferDescFfi, label: &str, _last_try: bool) -> Outcome<BufferId> {
        self.make("buffer", label).map(BufferId)
    }
    fn image(&self, d: &ImageDescFfi, label: &str, alias: &str, _last_try: bool) -> Outcome<ImageId> {
        let id = self.make("image", label)?;
        self.s.borrow_mut().images.push((String::from(label), *d, String::from(alias)));
        Ok(ImageId(id))
    }
    fn sampler(&self, _d: &SamplerDescFfi) -> Outcome<SamplerId> {
        self.make("sampler", "sampler").map(SamplerId)
    }
    fn shader(&self, _spirv: &[u8], _kind: ShaderKind, label: &str) -> Outcome<ShaderId> {
        self.make("shader", label).map(ShaderId)
    }
    fn pipeline(&self, d: &PipelineDescFfi, label: &str) -> Outcome<PipelineId> {
        let mut s = self.s.borrow_mut();
        s.last_pipe = Some(*d);
        s.builds += 1;
        drop(s);
        self.make("pipeline", label).map(PipelineId)
    }
    fn pipeline_ahead(&self, d: &PipelineDescFfi, label: &str) -> Outcome<PipelineId> {
        if self.s.borrow().busy {
            self.s.borrow_mut().builds += 1;
            return Err(Refusal::NotYet);
        }
        self.pipeline(d, label)
    }
    fn links(&self) -> bool {
        self.s.borrow().links
    }
    fn compute(&self, _spirv: &[u8], label: &str) -> Outcome<PipelineId> {
        self.make("pipeline", label).map(PipelineId)
    }
    fn compute_ahead(&self, spirv: &[u8], label: &str) -> Outcome<PipelineId> {
        self.s.borrow_mut().ahead.push(String::from(label));
        self.compute(spirv, label)
    }
    fn drop_buffer(&self, id: BufferId) {
        if !id.is_null() {
            self.kill("buffer", id.0);
        }
    }
    fn drop_image(&self, id: ImageId) {
        if !id.is_null() {
            self.kill("image", id.0);
        }
    }
    fn drop_sampler(&self, id: SamplerId) {
        if !id.is_null() {
            self.kill("sampler", id.0);
        }
    }
    fn drop_shader(&self, id: ShaderId) {
        if !id.is_null() {
            self.kill("shader", id.0);
        }
    }
    fn drop_pipeline(&self, id: PipelineId) {
        if !id.is_null() {
            self.kill("pipeline", id.0);
        }
    }
    fn moved_back(&self, seen: &mut i32, _ids: &[ImageId]) -> bool {
        let mut s = self.s.borrow_mut();
        let m = core::mem::take(&mut s.moved);
        if m {
            *seen += 1;
        }
        m
    }
    fn shows_on(&self) -> bool {
        self.s.borrow().shows_on
    }
    fn show_on(&self, look: &Look<'_>) {
        let terms = bytemuck::pod_read_unaligned(&look.block[look.at..look.at + 16]);
        assert_eq!(terms, look.terms, "the look's terms are where it says they are");
        self.s.borrow_mut().looks.push((look.pipeline.0, look.images.iter().map(|i| i.0.0).collect(), terms));
    }
    fn upload(&self, id: ImageId, bytes: &[u8]) -> bool {
        self.s.borrow_mut().uploads.push((id.0, bytes.to_vec()));
        true
    }
}
