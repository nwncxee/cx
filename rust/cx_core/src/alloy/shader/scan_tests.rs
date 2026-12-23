//! What the walks over a server's text answer on declarations it never ends, and on whole ones.

use super::scan::{At, global, uniform};

#[test]
fn a_file_scope_declaration_needs_its_end() {
    let run = " ".repeat(1 << 18);
    assert!(global(At::new(&["float a", &run, "x"].concat(), 0)).is_none());
    let whole = global(At::new("const vec3 k[2] = vec3[](vec3(1), vec3(2));", 0));
    assert_eq!(whole.map(|g| g.0), Some("k[2] = vec3[](vec3(1), vec3(2))"));
}

#[test]
fn a_uniform_needs_its_end() {
    let run = " ".repeat(1 << 18);
    assert!(uniform(&["uniform float a", &run, "x"].concat()).is_none());
    assert_eq!(uniform("uniform vec4 vTint ;  "), Some(("vec4", "vTint")));
}
