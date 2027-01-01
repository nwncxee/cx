//! Cloaks, hair, tails and banners: the faces of the walls that one may touch ([`near`]), nearest first ([`sorted`]).

mod near;
mod sorted;

pub use near::{FACES, Faces, Hangs, Near, PAIRS, SKIN, VERTS, box_under, touch};
