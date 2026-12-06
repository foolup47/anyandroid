//! The seam between the interpreter and the app's resource table (M5). The Java class
//! `android.content.res.Resources` declares natives that call this trait; the host implements it
//! over the parsed `resources.arsc`, so this crate does not depend on the resource parser.
//!
//! Ids are the resource ids the app passes in (`0x7f010001` and so on). `None` means "this id is
//! not a value of that kind", which the Java side turns into a NotFoundException.

pub trait ResourcesBridge {
    fn string(&self, id: i32) -> Option<String>;

    fn string_array(&self, id: i32) -> Option<Vec<String>>;

    /// The parent style id of `style`, 0 when it declares none. The shim walks the chain itself, so
    /// the order of the theme stack stays in Java.
    fn style_parent(&self, _style: i32) -> i32 {
        0
    }

    /// The `Res_value` type byte one style sets for `attr`; 0 (`TYPE_NULL`) when it sets none.
    fn style_value_type(&self, _style: i32, _attr: i32) -> i32 {
        0
    }

    /// The `Res_value` data word one style sets for `attr`.
    fn style_value_data(&self, _style: i32, _attr: i32) -> i32 {
        0
    }

    /// The text of a string value one style sets for `attr`.
    fn style_string(&self, _style: i32, _attr: i32) -> Option<String> {
        None
    }

    /// `Resources.getIdentifier(name, defType, defPackage)`; -1 when there is no such resource.
    fn identifier(&self, _name: &str, _def_type: &str, _def_package: &str) -> i32 {
        -1
    }
}
