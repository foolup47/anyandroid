//! What the theme says, for the inflater.
//!
//! A layout can name a style instead of a value (`android:textAppearance="?android:attr/..."`), and
//! that style can answer with another attribute (`?textColorTertiary`). Answering those needs two
//! things: the activity's theme, which is a chain of style ids, and a lookup of one attribute in one
//! style. Both already exist: `ResTable::style_chain` walks the chain (it is what `anyandroid theme`
//! prints) and `ResTable::style_item` reads one item. This module puts them together and follows the
//! `?attr` hops, the same rule the Java `Resources.Theme.dereference` follows on the other side of the
//! bridge.
//!
//! The chain stops where the app's table stops. `AppDarkBaseTheme`'s parent is
//! `android:style/Theme.Material` (0x01030224, `android.R.style.Theme_Material` in the android-14
//! signature list this repository holds), a framework style that is not in the APK and that this
//! repository does not vendor (docs/DECISIONS.md entry 13). The values a device gets from that style
//! are written down below, each with the AOSP file it was read from, and are labelled DOCUMENTED, NOT
//! MEASURED. A pinned framework-res table replaces the table below and nothing else.

use anyandroid_apk::arsc::{DeviceConfig, Entry, ResTable, Value};

/// `android:textAppearance`: the attribute that names the style a text view is drawn in.
pub const ATTR_TEXT_APPEARANCE: u32 = 0x0101_0034;
/// `android:textColor`, read out of that style.
pub const ATTR_TEXT_COLOR: u32 = 0x0101_0098;
/// `android:textAppearanceSmall`.
const ATTR_TEXT_APPEARANCE_SMALL: u32 = 0x0101_0042;
/// `android:textColorTertiary`.
const ATTR_TEXT_COLOR_TERTIARY: u32 = 0x0101_0212;
/// `android:style/TextAppearance.Material.Small`, from `android.R.style` in the android-14 signature
/// list (`target/tools/current-android-14.txt`), which is where every framework id here comes from.
const STYLE_TEXT_APPEARANCE_MATERIAL_SMALL: u32 = 0x0103_0206;

/// The colour the dark Material theme gives `textColorTertiary`, which is the item
/// `TextAppearance.Material.Small` sets as its `textColor`: 70% white.
///
/// DOCUMENTED, NOT MEASURED. The sources, all AOSP `android-14.0.0_r1`, `core/res/res`:
/// `values/themes_material.xml`, style `Theme.Material`, sets `textColorTertiary` to
/// `@color/secondary_text_material_dark`; `color/secondary_text_material_dark.xml` answers with
/// `@color/secondary_text_default_material_dark` for the enabled state and applies no alpha to it;
/// `values/colors_material.xml` defines that colour as `#b3ffffff`.
const DOCUMENTED_TEXT_COLOR_TERTIARY: u32 = 0xB3FF_FFFF;

/// Where `Theme.Material`'s `textAppearanceSmall` item was read from.
pub const SRC_TEXT_APPEARANCE_SMALL: &str = "documented, not measured: AOSP android-14.0.0_r1 \
core/res/res/values/themes_material.xml, style Theme.Material, sets textAppearanceSmall to \
style/TextAppearance.Material.Small";

/// Where `TextAppearance.Material.Small`'s `textColor` item was read from.
pub const SRC_APPEARANCE_TEXT_COLOR: &str = "documented, not measured: AOSP android-14.0.0_r1 \
core/res/res/values/styles_material.xml, style TextAppearance.Material.Small, sets textColor to \
?attr/textColorTertiary";

/// Where the colour `Theme.Material` gives `textColorTertiary` was read from.
pub const SRC_TEXT_COLOR_TERTIARY: &str = "documented, not measured: AOSP android-14.0.0_r1 \
core/res/res/values/themes_material.xml gives textColorTertiary @color/secondary_text_material_dark, \
core/res/res/color/secondary_text_material_dark.xml answers it with \
@color/secondary_text_default_material_dark, and core/res/res/values/colors_material.xml defines that \
as #b3ffffff";

/// A value the theme gives, and where it came from.
#[derive(Debug, Clone, PartialEq)]
pub enum Resolved {
    /// From the app's own table: the value, and the style in the chain that set it.
    Table(Value, u32),
    /// From a framework style this repository does not hold. Documented, not measured.
    Documented(Documented, &'static str),
}

/// A value written down from AOSP rather than read out of a table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Documented {
    /// A style id the framework theme points at.
    Style(u32),
    /// A colour the framework theme gives an attribute.
    Color(u32),
}

/// The activity's theme: a chain of style ids, nearest first.
pub struct Theme<'a> {
    pub chain: Vec<u32>,
    /// Why the walk stopped, when it did. A framework parent is the usual reason and is not an
    /// error: it is where the documented table takes over.
    pub unresolved: Vec<String>,
    table: &'a ResTable,
    device: &'a DeviceConfig,
}

impl<'a> Theme<'a> {
    /// The chain a theme id resolves to. A theme id of 0 is "no theme": an empty chain, which sends
    /// every lookup to the documented table rather than answering nothing at all.
    pub fn new(table: &'a ResTable, device: &'a DeviceConfig, theme_id: u32) -> Theme<'a> {
        let (chain, unresolved) = if theme_id == 0 {
            (Vec::new(), Vec::new())
        } else {
            table.style_chain(theme_id, device)
        };
        Theme {
            chain,
            unresolved,
            table,
            device,
        }
    }

    /// The value this theme gives `attr`, following `?attr` hops. `None` when neither the app's
    /// table nor the documented table answers.
    pub fn attr(&self, attr: u32) -> Option<Resolved> {
        let mut seen: Vec<u32> = Vec::new();
        let mut cur = attr;
        for _ in 0..8 {
            if seen.contains(&cur) {
                return None; // a chain that loops has no value to give
            }
            seen.push(cur);
            match self.plain(cur)? {
                Resolved::Table(Value::Attribute(next), style) => {
                    let _ = style;
                    cur = next;
                }
                other => return Some(other),
            }
        }
        None
    }

    /// One attribute in the theme, without following a `?attr`.
    fn plain(&self, attr: u32) -> Option<Resolved> {
        for style in &self.chain {
            if let Some(v) = self.table.style_item(*style, attr, self.device) {
                return Some(Resolved::Table(v.clone(), *style));
            }
        }
        documented_theme_value(attr).map(|(d, src)| Resolved::Documented(d, src))
    }

    /// The value `style` gives `attr`: from the app's table when the style is there, from the
    /// documented table when it is a framework style.
    fn item(&self, style: u32, attr: u32) -> Option<(Value, &'static str)> {
        if let Some(v) = self.table.style_item(style, attr, self.device) {
            return Some((v.clone(), "from this APK's table"));
        }
        documented_style_item(style, attr)
    }

    /// The style `textAppearance` names, and where that came from.
    fn appearance_style(&self, appearance: &Value) -> Option<(u32, String)> {
        match appearance {
            Value::Attribute(attr) => match self.attr(*attr)? {
                Resolved::Table(Value::Reference(style), _) => Some((
                    style,
                    format!("?0x{attr:08x} -> style 0x{style:08x} (from this APK's table)"),
                )),
                Resolved::Documented(Documented::Style(style), src) => Some((
                    style,
                    format!("?0x{attr:08x} -> style 0x{style:08x} ({src})"),
                )),
                _ => None,
            },
            Value::Reference(style) => Some((
                *style,
                format!("style 0x{style:08x} named directly by the layout"),
            )),
            _ => None,
        }
    }

    /// The items `style` sets that this lookup does not apply. Taking the colour out of a style is
    /// not the same as applying the style, and a report that does not say so reads as if it were.
    pub fn items_not_applied(&self, style: u32) -> Vec<String> {
        if let Some(Entry::Complex { items, .. }) = self.table.resolve(style, self.device) {
            let colour = format!("0x{:08x}", ATTR_TEXT_COLOR);
            return items
                .iter()
                .map(|(attr, _)| format!("0x{attr:08x}"))
                .filter(|a| *a != colour)
                .collect();
        }
        match style {
            STYLE_TEXT_APPEARANCE_MATERIAL_SMALL => {
                vec!["textSize 14sp, the inflater's own default".to_string()]
            }
            _ => Vec::new(),
        }
    }

    /// The colour a `textAppearance` value ends at, with the hops that produced it. This is the one
    /// lookup the inflater needs: an explicit `textColor` on the view wins over it, and a style that
    /// declares no colour leaves the caller its default.
    pub fn text_color(&self, appearance: &Value) -> Option<(u32, String)> {
        let (style, mut source) = self.appearance_style(appearance)?;
        let (item, item_source) = self.item(style, ATTR_TEXT_COLOR)?;
        source.push_str(&format!(" -> textColor {item_source}"));
        let color = match item {
            Value::Attribute(attr) => {
                let (color, hop) = self.color_attr(attr)?;
                source.push_str(&format!(" -> {hop}"));
                color
            }
            other => {
                let color = self.color_value(&other)?;
                source.push_str(&format!(" -> 0x{color:08x}"));
                color
            }
        };
        let rest = self.items_not_applied(style);
        if !rest.is_empty() {
            source.push_str(&format!(" (style items not applied: {})", rest.join(", ")));
        }
        Some((color, source))
    }

    /// A colour-valued attribute, through the theme and its `?attr` hops.
    fn color_attr(&self, attr: u32) -> Option<(u32, String)> {
        match self.attr(attr)? {
            Resolved::Table(v, _) => {
                let color = self.color_value(&v)?;
                Some((
                    color,
                    format!("?0x{attr:08x} = 0x{color:08x} (from this APK's table)"),
                ))
            }
            Resolved::Documented(Documented::Color(color), src) => {
                Some((color, format!("?0x{attr:08x} = 0x{color:08x} ({src})")))
            }
            Resolved::Documented(Documented::Style(_), _) => None,
        }
    }

    fn color_value(&self, v: &Value) -> Option<u32> {
        match v {
            Value::Color(c) => Some(*c),
            Value::Reference(_) => match self.table.resolve_value(v, self.device)? {
                Value::Color(c) => Some(c),
                _ => None,
            },
            _ => None,
        }
    }
}

/// The values the framework theme gives, DOCUMENTED rather than measured. One entry per attribute,
/// each naming the file it was read from.
fn documented_theme_value(attr: u32) -> Option<(Documented, &'static str)> {
    match attr {
        ATTR_TEXT_APPEARANCE_SMALL => Some((
            Documented::Style(STYLE_TEXT_APPEARANCE_MATERIAL_SMALL),
            SRC_TEXT_APPEARANCE_SMALL,
        )),
        ATTR_TEXT_COLOR_TERTIARY => Some((
            Documented::Color(DOCUMENTED_TEXT_COLOR_TERTIARY),
            SRC_TEXT_COLOR_TERTIARY,
        )),
        _ => None,
    }
}

/// The items a framework style sets, DOCUMENTED rather than measured.
fn documented_style_item(style: u32, attr: u32) -> Option<(Value, &'static str)> {
    match (style, attr) {
        (STYLE_TEXT_APPEARANCE_MATERIAL_SMALL, ATTR_TEXT_COLOR) => Some((
            Value::Attribute(ATTR_TEXT_COLOR_TERTIARY),
            SRC_APPEARANCE_TEXT_COLOR,
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The documented table is the one place a framework value is written down, so it is tested as a
    // table: every hop of the chain this repository relies on, and nothing else answering.
    #[test]
    fn the_documented_chain_reaches_the_colour_a_device_draws() {
        let (style, src) = documented_theme_value(ATTR_TEXT_APPEARANCE_SMALL).unwrap();
        assert_eq!(style, Documented::Style(0x0103_0206));
        assert!(src.contains("themes_material.xml"));
        let (item, src) = documented_style_item(0x0103_0206, ATTR_TEXT_COLOR).unwrap();
        assert_eq!(item, Value::Attribute(ATTR_TEXT_COLOR_TERTIARY));
        assert!(src.contains("styles_material.xml"));
        let (color, src) = documented_theme_value(ATTR_TEXT_COLOR_TERTIARY).unwrap();
        assert_eq!(color, Documented::Color(0xB3FF_FFFF));
        assert!(src.contains("colors_material.xml"));
        // 70% white: three quarters of the way to white, not a full-strength colour.
        assert_eq!(DOCUMENTED_TEXT_COLOR_TERTIARY >> 24, 0xB3u32);
    }

    #[test]
    fn an_attribute_the_table_does_not_document_answers_nothing() {
        // 0x01010041 is textAppearanceMedium: a real framework attribute, and one this repository
        // has not written down, so the honest answer is no answer rather than a guess.
        assert_eq!(documented_theme_value(0x0101_0041), None);
        assert_eq!(documented_style_item(0x0103_0206, 0x0101_000e), None);
        assert_eq!(documented_style_item(0x7f09_0002, ATTR_TEXT_COLOR), None);
    }
}
