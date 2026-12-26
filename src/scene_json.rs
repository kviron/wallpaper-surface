//! Optional strict adapter for a documented literal subset of scene.json.
//! Not a full project importer or SceneScript executor. Separate flat_assets resolves a narrow model/material/TEX subset.
use crate::{
    Extent,
    dynamics::Binding,
    package::Package,
    scene::{
        self, Content, ImagePlacement, ImageResource, Layer, Manifest, Scene, SceneError,
        SpriteAssetBinding,
    },
};
use serde_core::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use std::collections::{BTreeMap, BTreeSet};
#[path = "flat_assets.rs"]
pub mod flat_assets;
#[cfg(all(feature = "scene-script", not(target_arch = "wasm32")))]
#[path = "script_package.rs"]
pub mod script_package;
#[path = "scene_settings.rs"]
pub mod settings;

#[derive(Clone, Copy, Debug)]
pub struct JsonBudget {
    pub bytes: usize,
    pub nodes: usize,
    pub depth: usize,
    pub string_bytes: usize,
    pub layers: usize,
    pub grants: usize,
}
#[derive(Debug, PartialEq, Eq)]
pub enum ImportError {
    Budget,
    Json,
    DuplicateField,
    MissingField(&'static str),
    WrongType(&'static str),
    UnsupportedField(String),
    UnsupportedValue(&'static str),
    MissingScene,
    MissingModel,
    MissingImageGrant,
    MissingFontGrant,
    DuplicateGrant,
    ForeignModelGrant,
    InvalidViewport,
    Scene(SceneError),
}
impl From<SceneError> for ImportError {
    fn from(value: SceneError) -> Self {
        Self::Scene(value)
    }
}
impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ImportError {}

/// Host has separately validated that this exact model asset resolves to a flat,
/// already decoded RGBA image with no unimplemented rendering behavior.
/// Bytes must be borrowed from the same package's named model asset.
pub struct FlatImageGrant<'a> {
    pub model: &'a str,
    pub model_bytes: &'a [u8],
    pub image: ImageResource,
}
/// Exact host-granted mapping from a manifest font reference and authored point
/// size to its own font identifier and physical-pixel size. No guessed conversion.
pub struct FontGrant<'a> {
    pub reference: &'a str,
    pub point_size: u32,
    pub font_id: u64,
    pub size_px: u32,
}

/// Import scene.json from a verified in-memory package, plus host-approved
/// resource grants and separate SDK-authored declarative bindings.
/// Author-script and animated/user-property objects in the JSON are rejected.
pub fn import_package(
    package: &Package<'_>,
    budget: JsonBudget,
    images: Vec<FlatImageGrant<'_>>,
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
) -> Result<Scene, ImportError> {
    if images
        .len()
        .checked_add(fonts.len())
        .ok_or(ImportError::Budget)?
        > budget.grants
    {
        return Err(ImportError::Budget);
    }
    let (layout, objects) = read_layout(package, budget)?;
    build_import(package, layout, objects, images, fonts, bindings)
}
fn build_import(
    package: &Package<'_>,
    layout: AuthoredLayout,
    objects: Vec<J>,
    images: Vec<FlatImageGrant<'_>>,
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
) -> Result<Scene, ImportError> {
    let mut image_map = BTreeMap::new();
    let mut image_ids = BTreeSet::new();
    let mut resources = Vec::new();
    for g in images {
        if !model_path(g.model) {
            return Err(ImportError::UnsupportedValue("image"));
        }
        if image_map.insert(g.model.to_owned(), g.image.id).is_some()
            || !image_ids.insert(g.image.id)
        {
            return Err(ImportError::DuplicateGrant);
        }
        let actual = package.asset(g.model).ok_or(ImportError::MissingModel)?;
        if actual.is_empty() || !std::ptr::eq(actual, g.model_bytes) {
            return Err(ImportError::ForeignModelGrant);
        }
        resources.push(g.image);
    }
    build_scene(layout, objects, image_map, resources, fonts, bindings)
}
#[derive(Clone, Copy)]
struct AuthoredLayout {
    extent: Extent,
    clear_color: Option<[u8; 3]>,
}
fn read_layout(
    package: &Package<'_>,
    budget: JsonBudget,
) -> Result<(AuthoredLayout, Vec<J>), ImportError> {
    let bytes = package
        .asset("scene.json")
        .ok_or(ImportError::MissingScene)?;
    let (settings, objects) = settings::parse_layout(bytes, budget, false)?;
    let clear_color = settings.flat_backdrop()?;
    Ok((
        AuthoredLayout {
            extent: settings.extent(),
            clear_color,
        },
        objects,
    ))
}
fn build_scene(
    layout: AuthoredLayout,
    objects: Vec<J>,
    image_map: BTreeMap<String, u64>,
    resources: Vec<ImageResource>,
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
) -> Result<Scene, ImportError> {
    build_scene_with_images(
        layout,
        objects,
        image_map,
        resources,
        fonts,
        bindings,
        &BTreeMap::new(),
    )
}
fn build_scene_with_images(
    layout: AuthoredLayout,
    objects: Vec<J>,
    image_map: BTreeMap<String, u64>,
    resources: Vec<ImageResource>,
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
    overrides: &BTreeMap<u64, u64>,
) -> Result<Scene, ImportError> {
    build_scene_with_geometry(
        layout,
        objects,
        image_map,
        resources,
        fonts,
        bindings,
        overrides,
        &[],
    )
}
#[allow(clippy::too_many_arguments)]
fn build_scene_with_geometry(
    layout: AuthoredLayout,
    objects: Vec<J>,
    image_map: BTreeMap<String, u64>,
    resources: Vec<ImageResource>,
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
    overrides: &BTreeMap<u64, u64>,
    placements: &[ImagePlacement],
) -> Result<Scene, ImportError> {
    build_scene_with_sprite_geometry(
        layout,
        objects,
        image_map,
        resources,
        fonts,
        bindings,
        overrides,
        placements,
        &[],
    )
}
#[allow(clippy::too_many_arguments)]
fn build_scene_with_sprite_geometry(
    layout: AuthoredLayout,
    objects: Vec<J>,
    image_map: BTreeMap<String, u64>,
    resources: Vec<ImageResource>,
    fonts: &[FontGrant<'_>],
    bindings: Vec<Binding>,
    overrides: &BTreeMap<u64, u64>,
    placements: &[ImagePlacement],
    sprites: &[SpriteAssetBinding],
) -> Result<Scene, ImportError> {
    let extent = layout.extent;
    let height = extent.height();
    let mut font_map = BTreeMap::new();
    for f in fonts {
        if f.point_size == 0 || f.size_px == 0 || f.reference.is_empty() {
            return Err(ImportError::UnsupportedValue("font"));
        }
        if font_map
            .insert((f.reference, f.point_size), (f.font_id, f.size_px))
            .is_some()
        {
            return Err(ImportError::DuplicateGrant);
        }
    }
    let mut layers = Vec::new();
    let mut hidden = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for object in objects {
        let mut object = object.object("objects item")?;
        let id = required(&mut object, "id")?.u64("id")?;
        if !ids.insert(id) {
            return Err(SceneError::DuplicateLayer.into());
        }
        if let Some(name) = object.remove("name") {
            name.string("name")?;
        }
        let coords = triple(required(&mut object, "origin")?, "origin")?;
        let x = integer(coords[0], "origin")?;
        let source_y = integer(coords[1], "origin")?;
        let y = i32::try_from(i64::from(height) - i64::from(source_y))
            .map_err(|_| ImportError::UnsupportedValue("origin"))?;
        if coords[2] != 0.0 {
            return Err(ImportError::UnsupportedValue("origin"));
        }
        if let Some(scale) = object.remove("scale")
            && triple(scale, "scale")? != [1., 1., 1.]
        {
            return Err(ImportError::UnsupportedValue("scale"));
        }
        if let Some(angles) = object.remove("angles")
            && triple(angles, "angles")? != [0., 0., 0.]
        {
            return Err(ImportError::UnsupportedValue("angles"));
        }
        let visible = required(&mut object, "visible")?.boolean("visible")?;
        let alpha = normalized(required(&mut object, "alpha")?.number("alpha")?, "alpha")?;
        let opacity = if visible {
            alpha
        } else {
            hidden.insert(id);
            0
        };
        let image = object.remove("image");
        let text = object.remove("text");
        let content = match (image, text) {
            (Some(image), None) => {
                let path = image.string("image")?;
                if !model_path(&path) {
                    return Err(ImportError::UnsupportedValue("image"));
                }
                if required(&mut object, "alignment")?.string("alignment")? != "topleft" {
                    return Err(ImportError::UnsupportedValue("alignment"));
                }
                if let Some(color) = object.remove("color")
                    && triple(color, "color")? != [1., 1., 1.]
                {
                    return Err(ImportError::UnsupportedValue("color"));
                }
                let resource = *image_map
                    .get(path.as_str())
                    .ok_or(ImportError::MissingImageGrant)?;
                Content::Image {
                    resource: overrides.get(&id).copied().unwrap_or(resource),
                }
            }
            (None, Some(text)) => {
                let text = text.string("text")?;
                if required(&mut object, "horizontalalign")?.string("horizontalalign")? != "left" {
                    return Err(ImportError::UnsupportedValue("horizontalalign"));
                }
                if required(&mut object, "verticalalign")?.string("verticalalign")? != "top" {
                    return Err(ImportError::UnsupportedValue("verticalalign"));
                }
                let font = required(&mut object, "font")?.string("font")?;
                let points = required(&mut object, "pointsize")?.u32("pointsize")?;
                let rgb = triple(required(&mut object, "color")?, "color")?;
                let color = [
                    normalized(rgb[0], "color")?,
                    normalized(rgb[1], "color")?,
                    normalized(rgb[2], "color")?,
                    255,
                ];
                let &(font, size_px) = font_map
                    .get(&(font.as_str(), points))
                    .ok_or(ImportError::MissingFontGrant)?;
                Content::Text {
                    font,
                    size_px,
                    color,
                    text,
                }
            }
            _ => return Err(ImportError::UnsupportedValue("layer kind")),
        };
        done(object)?;
        layers.push(Layer {
            id,
            x,
            y,
            opacity,
            content,
        });
    }
    // An opacity binding must not implicitly enable a statically hidden authored layer.
    for b in &bindings {
        if let Binding::Numeric { layer, .. } = b
            && hidden.contains(layer)
        {
            return Err(ImportError::UnsupportedValue("hidden layer binding"));
        }
    }
    let mut scene = Scene::new_with_sprite_assets(
        Manifest {
            version: scene::VERSION,
            extent,
            layers,
            bindings,
        },
        resources,
        placements,
        sprites,
    )?;
    scene.set_clear_color(layout.clear_color)?;
    Ok(scene)
}
fn model_path(s: &str) -> bool {
    s.starts_with("models/") && s.ends_with(".json")
}
fn normalized(v: f64, field: &'static str) -> Result<u8, ImportError> {
    if !v.is_finite() || !(0.0..=1.0).contains(&v) {
        return Err(ImportError::UnsupportedValue(field));
    }
    Ok((v * 255.).round() as u8)
}
fn integer(v: f64, field: &'static str) -> Result<i32, ImportError> {
    if !v.is_finite() || v.fract() != 0.0 || v < f64::from(i32::MIN) || v > f64::from(i32::MAX) {
        return Err(ImportError::UnsupportedValue(field));
    }
    Ok(v as i32)
}
fn triple(value: J, field: &'static str) -> Result<[f64; 3], ImportError> {
    let value = value.string(field)?;
    let mut parts = value.split_ascii_whitespace();
    let mut out = [0.; 3];
    for target in &mut out {
        *target = parts
            .next()
            .ok_or(ImportError::UnsupportedValue(field))?
            .parse()
            .map_err(|_| ImportError::UnsupportedValue(field))?;
        if !f64::is_finite(*target) {
            return Err(ImportError::UnsupportedValue(field));
        }
    }
    if parts.next().is_some() {
        return Err(ImportError::UnsupportedValue(field));
    }
    Ok(out)
}

type Map = BTreeMap<String, J>;
enum J {
    Null,
    Bool(bool),
    Signed(i64),
    Unsigned(u64),
    Float(f64),
    String(String),
    Array(Vec<J>),
    Object(Map),
}
impl J {
    fn object(self, field: &'static str) -> Result<Map, ImportError> {
        if let Self::Object(v) = self {
            Ok(v)
        } else {
            Err(ImportError::WrongType(field))
        }
    }
    fn array(self, field: &'static str) -> Result<Vec<J>, ImportError> {
        if let Self::Array(v) = self {
            Ok(v)
        } else {
            Err(ImportError::WrongType(field))
        }
    }
    fn string(self, field: &'static str) -> Result<String, ImportError> {
        if let Self::String(v) = self {
            Ok(v)
        } else {
            Err(ImportError::WrongType(field))
        }
    }
    fn boolean(self, field: &'static str) -> Result<bool, ImportError> {
        if let Self::Bool(v) = self {
            Ok(v)
        } else {
            Err(ImportError::WrongType(field))
        }
    }
    fn u64(self, field: &'static str) -> Result<u64, ImportError> {
        if let Self::Unsigned(v) = self {
            Ok(v)
        } else {
            Err(ImportError::WrongType(field))
        }
    }
    fn u32(self, field: &'static str) -> Result<u32, ImportError> {
        u32::try_from(self.u64(field)?).map_err(|_| ImportError::UnsupportedValue(field))
    }
    fn number(self, field: &'static str) -> Result<f64, ImportError> {
        match self {
            Self::Unsigned(v) => Ok(v as f64),
            Self::Signed(v) => Ok(v as f64),
            Self::Float(v) => Ok(v),
            _ => Err(ImportError::WrongType(field)),
        }
    }
}
fn required(map: &mut Map, field: &'static str) -> Result<J, ImportError> {
    map.remove(field).ok_or(ImportError::MissingField(field))
}
fn done(map: Map) -> Result<(), ImportError> {
    if let Some((key, _)) = map.into_iter().next() {
        Err(ImportError::UnsupportedField(key))
    } else {
        Ok(())
    }
}

// serde_json owns the JSON grammar. A visitor adds bounded structure and rejects
// duplicate fields before a map can overwrite any previous value.
struct Seed<'a> {
    budget: JsonBudget,
    nodes: &'a mut usize,
    depth: usize,
    error: &'a mut Option<ImportError>,
}
impl Seed<'_> {
    fn fail<E: de::Error>(&mut self, error: ImportError) -> E {
        *self.error = Some(error);
        E::custom("scene input rejected")
    }
    fn node<E: de::Error>(&mut self) -> Result<(), E> {
        if *self.nodes >= self.budget.nodes || self.depth > self.budget.depth {
            return Err(self.fail(ImportError::Budget));
        }
        *self.nodes += 1;
        Ok(())
    }
    fn child(&mut self) -> Seed<'_> {
        Seed {
            budget: self.budget,
            nodes: self.nodes,
            depth: self.depth.saturating_add(1),
            error: self.error,
        }
    }
    fn string<E: de::Error>(&mut self, s: &str) -> Result<(), E> {
        if s.len() > self.budget.string_bytes {
            return Err(self.fail(ImportError::Budget));
        }
        Ok(())
    }
}
impl<'de> DeserializeSeed<'de> for Seed<'_> {
    type Value = J;
    fn deserialize<D: de::Deserializer<'de>>(mut self, d: D) -> Result<J, D::Error> {
        self.node()?;
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Seed<'_> {
    type Value = J;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("bounded JSON")
    }
    fn visit_unit<E: de::Error>(self) -> Result<J, E> {
        Ok(J::Null)
    }
    fn visit_bool<E: de::Error>(self, v: bool) -> Result<J, E> {
        Ok(J::Bool(v))
    }
    fn visit_i64<E: de::Error>(self, v: i64) -> Result<J, E> {
        Ok(J::Signed(v))
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> Result<J, E> {
        Ok(J::Unsigned(v))
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<J, E> {
        Ok(J::Float(v))
    }
    fn visit_str<E: de::Error>(mut self, v: &str) -> Result<J, E> {
        self.string(v)?;
        Ok(J::String(v.to_owned()))
    }
    fn visit_string<E: de::Error>(mut self, v: String) -> Result<J, E> {
        self.string(&v)?;
        Ok(J::String(v))
    }
    fn visit_seq<A: SeqAccess<'de>>(mut self, mut a: A) -> Result<J, A::Error> {
        let mut values = Vec::new();
        while let Some(value) = a.next_element_seed(self.child())? {
            values.push(value);
        }
        Ok(J::Array(values))
    }
    fn visit_map<A: MapAccess<'de>>(mut self, mut a: A) -> Result<J, A::Error> {
        let mut map = BTreeMap::new();
        while let Some(key) = a.next_key::<String>()? {
            self.string(&key)?;
            if map.contains_key(&key) {
                return Err(self.fail(ImportError::DuplicateField));
            }
            self.node()?;
            let value = a.next_value_seed(self.child())?;
            map.insert(key, value);
        }
        Ok(J::Object(map))
    }
}
fn parse(bytes: &[u8], budget: JsonBudget) -> Result<J, ImportError> {
    parse_counted(bytes, budget).map(|(value, _)| value)
}
fn parse_counted(bytes: &[u8], budget: JsonBudget) -> Result<(J, usize), ImportError> {
    if bytes.len() > budget.bytes {
        return Err(ImportError::Budget);
    }
    let mut nodes = 0;
    let mut error = None;
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    let parsed = Seed {
        budget,
        nodes: &mut nodes,
        depth: 0,
        error: &mut error,
    }
    .deserialize(&mut decoder)
    .map_err(|_| error.unwrap_or(ImportError::Json))?;
    decoder.end().map_err(|_| ImportError::Json)?;
    Ok((parsed, nodes))
}
