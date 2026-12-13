//! Shared "no value" diagnostics for `get`/`getg`/`unset`/`unsetg`.
//!
//! An option that is registered but simply has no value must read differently
//! from a key the registry never heard of; otherwise `getg LANGUAGE` looks like
//! a typo instead of "nothing is set".

use crate::LIB;
use safer_ffi::prelude::*;

/// Which store the lookup touched.
#[derive(Clone, Copy)]
pub enum Scope {
    Session,
    Global,
}

impl Scope {
    fn template(self) -> &'static str {
        match self {
            Scope::Session => "std.err.setting.not_set_session",
            Scope::Global => "std.err.setting.not_set_global",
        }
    }
}

/// Report that `key` produced no value: "not set" when the registry knows the
/// key, "doesn't exist" when it does not.
pub fn report_absent(key: &str, scope: Scope) {
    let lib = LIB.get().expect("`cli-core` not initialized");
    cli_core_macros::load_core_symbols!(lib, print_content, option_is_registered);
    let registered = option_is_registered(&safer_ffi::String::from(key)).code == 0;
    let template = if registered { scope.template() } else { "std.err.setting.key_not_found" };
    print_content(&crate::tr(template).replace("{key}", key).into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_map_to_distinct_templates() {
        assert_eq!(Scope::Session.template(), "std.err.setting.not_set_session");
        assert_eq!(Scope::Global.template(), "std.err.setting.not_set_global");
    }
}
