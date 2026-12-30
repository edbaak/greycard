//! For the tests: a uniform's Rust struct held to the WGSL struct it is
//! uploaded as, by reading the shader, so a field moved on either side
//! alone fails. naga only reads the text, so no GPU is needed.

/// The struct `name` in the WGSL `source` is `size` bytes, and each of
/// `fields`, a name and its offset in the Rust struct, is where the
/// shader's member of that name is. Padding is left out of `fields`: it
/// may go by another name on each side, and the size covers it.
pub(crate) fn assert_laid_out(source: &str, name: &str, size: usize, fields: &[(&str, usize)]) {
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|e| panic!("{name}:\n{}", e.emit_to_string(source)));
    let (_, ty) = module
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("the shader has no {name}"));
    let naga::TypeInner::Struct { members, span } = &ty.inner else {
        panic!("{name} is not a struct");
    };
    for &(field, offset) in fields {
        let member = members
            .iter()
            .find(|m| m.name.as_deref() == Some(field))
            .unwrap_or_else(|| panic!("the shader has no {name}.{field}"));
        assert_eq!(member.offset as usize, offset, "{name}.{field}");
    }
    assert_eq!(*span as usize, size, "the size of {name}");
}
