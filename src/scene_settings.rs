//! Bounded non-executing scene root option inventory and conservative flat profile.
use super::{ImportError, J, JsonBudget, Map, done, parse, required, triple};
use crate::Extent;
use std::collections::BTreeMap;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraBasis {
    pub eye: [f64; 3],
    pub center: [f64; 3],
    pub up: [f64; 3],
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingIssue {
    UnknownField(String),
    Unsupported(&'static str),
}
/// Parsed known metadata. Unsupported or unknown fields are listed explicitly;
/// the inspector is not a promise that this scene can render.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneSettings {
    extent: Extent,
    objects: usize,
    camera: Option<CameraBasis>,
    clear_enabled: Option<bool>,
    clear_color: Option<[f64; 3]>,
    bloom: Option<bool>,
    camera_parallax: Option<bool>,
    camera_shake: Option<bool>,
    camera_preview: Option<bool>,
    camera_fade: Option<bool>,
    ambient_color: Option<[f64; 3]>,
    sky_light_color: Option<[f64; 3]>,
    fov: Option<f64>,
    near_z: Option<f64>,
    far_z: Option<f64>,
    control_values: BTreeMap<&'static str, f64>,
    issues: Vec<SettingIssue>,
}
impl SceneSettings {
    pub fn extent(&self) -> Extent {
        self.extent
    }
    pub fn objects(&self) -> usize {
        self.objects
    }
    pub fn camera(&self) -> Option<CameraBasis> {
        self.camera
    }
    pub fn clear_enabled(&self) -> Option<bool> {
        self.clear_enabled
    }
    pub fn clear_color(&self) -> Option<[f64; 3]> {
        self.clear_color
    }
    pub fn bloom(&self) -> Option<bool> {
        self.bloom
    }
    pub fn camera_parallax(&self) -> Option<bool> {
        self.camera_parallax
    }
    pub fn camera_shake(&self) -> Option<bool> {
        self.camera_shake
    }
    pub fn camera_preview(&self) -> Option<bool> {
        self.camera_preview
    }
    pub fn camera_fade(&self) -> Option<bool> {
        self.camera_fade
    }
    pub fn ambient_color(&self) -> Option<[f64; 3]> {
        self.ambient_color
    }
    pub fn sky_light_color(&self) -> Option<[f64; 3]> {
        self.sky_light_color
    }
    pub fn fov(&self) -> Option<f64> {
        self.fov
    }
    pub fn near_z(&self) -> Option<f64> {
        self.near_z
    }
    pub fn far_z(&self) -> Option<f64> {
        self.far_z
    }
    pub fn control_values(&self) -> &BTreeMap<&'static str, f64> {
        &self.control_values
    }
    pub fn issues(&self) -> &[SettingIssue] {
        &self.issues
    }
    /// Clear RGB quantization for supported immutable flat scenes only.
    /// No camera/lighting/active effects are interpreted. The previous
    /// transparent subset is preserved when clearing is disabled or absent.
    pub fn flat_backdrop(&self) -> Result<Option<[u8; 3]>, ImportError> {
        if let Some(issue) = self.issues.first() {
            return Err(match issue {
                SettingIssue::UnknownField(k) => ImportError::UnsupportedField(k.clone()),
                SettingIssue::Unsupported(k) => ImportError::UnsupportedValue(k),
            });
        }
        Ok(if self.clear_enabled == Some(true) {
            self.clear_color
                .map(|rgb| rgb.map(|c| (c * 255.).round() as u8))
        } else {
            None
        })
    }
}
/// Only reads a caller-provided bounded manifest JSON slice. Does not resolve
/// assets or run scripts; unknown field names become explicit issues.
pub fn inspect_scene_settings_json(
    bytes: &[u8],
    budget: JsonBudget,
) -> Result<SceneSettings, ImportError> {
    Ok(parse_layout(bytes, budget, true)?.0)
}
fn optional_bool(m: &mut Map, key: &'static str) -> Result<Option<bool>, ImportError> {
    m.remove(key).map(|v| v.boolean(key)).transpose()
}
fn optional_number(
    m: &mut Map,
    key: &'static str,
    lo: f64,
    hi: f64,
) -> Result<Option<f64>, ImportError> {
    m.remove(key)
        .map(|v| {
            let n = v.number(key)?;
            if n.is_finite() && (lo..=hi).contains(&n) {
                Ok(n)
            } else {
                Err(ImportError::UnsupportedValue(key))
            }
        })
        .transpose()
}
fn optional_rgb(m: &mut Map, key: &'static str) -> Result<Option<[f64; 3]>, ImportError> {
    m.remove(key)
        .map(|v| {
            let a = triple(v, key)?;
            if a.iter().all(|n| (0.0..=1.0).contains(n)) {
                Ok(a)
            } else {
                Err(ImportError::UnsupportedValue(key))
            }
        })
        .transpose()
}
pub(super) fn parse_layout(
    bytes: &[u8],
    budget: JsonBudget,
    inspect: bool,
) -> Result<(SceneSettings, Vec<J>), ImportError> {
    let mut root = parse(bytes, budget)?.object("root")?;
    // Existing strict rendering API refuses all authored camera transforms.
    // Inspection may describe them, but never silently normalize their position.
    if !inspect && root.contains_key("camera") {
        return Err(ImportError::UnsupportedField("camera".into()));
    }
    let mut general = required(&mut root, "general")?.object("general")?;
    let mut projection =
        required(&mut general, "orthogonalprojection")?.object("orthogonalprojection")?;
    let extent = Extent::new(
        required(&mut projection, "width")?.u32("width")?,
        required(&mut projection, "height")?.u32("height")?,
    )
    .map_err(|_| ImportError::InvalidViewport)?;
    done(projection)?;
    let objects = required(&mut root, "objects")?.array("objects")?;
    if objects.len() > budget.layers {
        return Err(ImportError::Budget);
    }
    let mut issues = Vec::new();
    let camera = if let Some(camera) = root.remove("camera") {
        let mut m = camera.object("camera")?;
        let out = CameraBasis {
            eye: triple(required(&mut m, "eye")?, "eye")?,
            center: triple(required(&mut m, "center")?, "center")?,
            up: triple(required(&mut m, "up")?, "up")?,
        };
        for k in m.keys() {
            issues.push(SettingIssue::UnknownField(format!("camera.{k}")));
        }
        issues.push(SettingIssue::Unsupported("camera"));
        Some(out)
    } else {
        None
    };
    let clear_enabled = optional_bool(&mut general, "clearenabled")?;
    let clear_color = optional_rgb(&mut general, "clearcolor")?;
    if (clear_enabled == Some(true) && clear_color.is_none())
        || (clear_enabled.is_none() && clear_color.is_some())
    {
        issues.push(SettingIssue::Unsupported("clearenabled/clearcolor"));
    }
    let bloom = optional_bool(&mut general, "bloom")?;
    let camera_parallax = optional_bool(&mut general, "cameraparallax")?;
    let camera_shake = optional_bool(&mut general, "camerashake")?;
    let camera_preview = optional_bool(&mut general, "camerapreview")?;
    let camera_fade = optional_bool(&mut general, "camerafade")?;
    if camera_fade.is_some() {
        issues.push(SettingIssue::Unsupported("camerafade"));
    }
    let ambient_color = optional_rgb(&mut general, "ambientcolor")?;
    let sky_light_color = optional_rgb(&mut general, "skylightcolor")?;
    let fov = optional_number(&mut general, "fov", 5., 170.)?;
    let near_z = optional_number(&mut general, "nearz", 0.001, 10.)?;
    let far_z = optional_number(&mut general, "farz", 11., 30000.)?;
    for (field, present) in [
        ("ambientcolor", ambient_color.is_some()),
        ("skylightcolor", sky_light_color.is_some()),
        ("fov", fov.is_some()),
        ("nearz", near_z.is_some()),
        ("farz", far_z.is_some()),
    ] {
        if present {
            issues.push(SettingIssue::Unsupported(field));
        }
    }
    let mut control_values = BTreeMap::new();
    for (flag, value, controls) in [
        (
            "bloom",
            bloom,
            &[("bloomstrength", 0., 10.), ("bloomthreshold", 0., 1.)][..],
        ),
        (
            "cameraparallax",
            camera_parallax,
            &[
                ("cameraparallaxamount", 0., 2.),
                ("cameraparallaxdelay", 0., 2.),
                ("cameraparallaxmouseinfluence", -1., 1.),
            ][..],
        ),
        (
            "camerashake",
            camera_shake,
            &[
                ("camerashakespeed", 0., 5.),
                ("camerashakeamplitude", 0., 1.),
                ("camerashakeroughness", 0., 2.),
            ][..],
        ),
    ] {
        if value == Some(true) {
            issues.push(SettingIssue::Unsupported(flag));
        }
        for &(key, lo, hi) in controls {
            if let Some(n) = optional_number(&mut general, key, lo, hi)? {
                control_values.insert(key, n);
                if value != Some(false) {
                    issues.push(SettingIssue::Unsupported(key));
                }
            }
        }
    }
    for key in general.keys() {
        issues.push(SettingIssue::UnknownField(format!("general.{key}")));
    }
    for key in root.keys() {
        issues.push(SettingIssue::UnknownField(key.clone()));
    }
    Ok((
        SceneSettings {
            extent,
            objects: objects.len(),
            camera,
            clear_enabled,
            clear_color,
            bloom,
            camera_parallax,
            camera_shake,
            camera_preview,
            camera_fade,
            ambient_color,
            sky_light_color,
            fov,
            near_z,
            far_z,
            control_values,
            issues,
        },
        objects,
    ))
}
