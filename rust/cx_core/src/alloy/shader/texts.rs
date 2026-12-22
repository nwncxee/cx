//! Every `managed/Alloy/Shaders/*.glsl` as the image carries it, LF line endings whatever the checkout has
//! (`build.rs` writes the table).

#[cfg(not(verus_keep_ghost))]
mod table {
    include!(concat!(env!("OUT_DIR"), "/shader_places.rs"));
    pub(super) const JOINED: &str = include_str!(concat!(env!("OUT_DIR"), "/shader_texts.glsl"));
}

/// Verus runs no build script.
#[cfg(verus_keep_ghost)]
mod table {
    pub(super) const PLACES: &[(&str, usize, usize)] = &[];
    pub(super) const JOINED: &str = "";
}

/// The file `name` (`cx_ownlit_fs.glsl`), its includes unexpanded; `None` for a name no file has.
pub fn embedded(name: &str) -> Option<&'static str> {
    let i = table::PLACES.binary_search_by(|(n, _, _)| (*n).cmp(name)).ok()?;
    let (_, at, end) = table::PLACES[i];
    table::JOINED.get(at..end)
}

/// Every file's name, in ordinal order.
pub fn names() -> impl ExactSizeIterator<Item = &'static str> {
    table::PLACES.iter().map(|(n, _, _)| *n)
}
