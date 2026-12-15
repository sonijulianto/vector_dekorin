use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::color::Color;
use crate::shape::VectorObject;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    Millimeters,
    Centimeters,
    Pixels,
}

impl Unit {
    pub fn label(self) -> &'static str {
        match self {
            Unit::Millimeters => "mm",
            Unit::Centimeters => "cm",
            Unit::Pixels => "px",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Layer {
    pub id: Uuid,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub objects: Vec<VectorObject>,
}

impl Layer {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            visible: true,
            locked: false,
            objects: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuidelineOrientation {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Guideline {
    pub id: Uuid,
    pub orientation: GuidelineOrientation,
    pub pos_mm: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapSettings {
    pub show_grid: bool,
    pub grid_spacing_mm: f64,
    pub snap_to_grid: bool,
    pub snap_to_guidelines: bool,
    pub snap_to_page: bool,
    pub snap_to_objects: bool,
}

impl Default for SnapSettings {
    fn default() -> Self {
        Self {
            show_grid: false,
            grid_spacing_mm: 10.0,
            snap_to_grid: false,
            snap_to_guidelines: true,
            snap_to_page: true,
            snap_to_objects: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Page {
    pub id: Uuid,
    pub name: String,
    pub width_mm: f64,
    pub height_mm: f64,
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub guidelines: Vec<Guideline>,
    /// Optional page background color (None = white paper).
    #[serde(default)]
    pub background: Option<Color>,
    /// Print bleed margin outside page trim box in mm (e.g. 3.0 mm).
    #[serde(default = "default_bleed_mm")]
    pub bleed_mm: f64,
    #[serde(default)]
    pub show_bleed: bool,
    /// Inner safe margin inside page trim box in mm (e.g. 5.0 mm).
    #[serde(default = "default_safe_margin_mm")]
    pub safe_margin_mm: f64,
    #[serde(default)]
    pub show_safe_margin: bool,
}

fn default_bleed_mm() -> f64 {
    3.0
}

fn default_safe_margin_mm() -> f64 {
    5.0
}

impl Page {
    /// Creates an A4 page (210 x 297 mm) with a single default layer.
    pub fn new_a4(name: impl Into<String>) -> Self {
        Self::new_custom(name, 210.0, 297.0)
    }

    /// Creates a page with custom dimensions in millimeters.
    pub fn new_custom(name: impl Into<String>, width_mm: f64, height_mm: f64) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            width_mm: width_mm.max(10.0),
            height_mm: height_mm.max(10.0),
            layers: vec![Layer::new("Layer 1")],
            guidelines: Vec::new(),
            background: None,
            bleed_mm: 3.0,
            show_bleed: false,
            safe_margin_mm: 5.0,
            show_safe_margin: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Document {
    pub name: String,
    pub unit: Unit,
    pub pages: Vec<Page>,
    pub active_page_index: usize,
    pub active_layer_index: usize,
    #[serde(default)]
    pub snap: SnapSettings,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            name: "Untitled-1".to_string(),
            unit: Unit::Millimeters,
            pages: vec![Page::new_a4("Page 1")],
            active_page_index: 0,
            active_layer_index: 0,
            snap: SnapSettings::default(),
        }
    }
}

impl Document {
    pub fn new_with_size(name: impl Into<String>, width_mm: f64, height_mm: f64) -> Self {
        Self {
            name: name.into(),
            unit: Unit::Millimeters,
            pages: vec![Page::new_custom("Page 1", width_mm, height_mm)],
            active_page_index: 0,
            active_layer_index: 0,
            snap: SnapSettings::default(),
        }
    }

    pub fn active_page(&self) -> &Page {
        &self.pages[self.active_page_index.min(self.pages.len().saturating_sub(1))]
    }

    pub fn active_page_mut(&mut self) -> &mut Page {
        let idx = self.active_page_index.min(self.pages.len().saturating_sub(1));
        &mut self.pages[idx]
    }

    pub fn active_layer_mut(&mut self) -> &mut Layer {
        let layer_idx = self.active_layer_index;
        let page = self.active_page_mut();
        let idx = layer_idx.min(page.layers.len().saturating_sub(1));
        &mut page.layers[idx]
    }

    pub fn find_object(&self, id: Uuid) -> Option<&VectorObject> {
        for layer in &self.active_page().layers {
            if let Some(obj) = layer.objects.iter().find(|o| o.id == id) {
                return Some(obj);
            }
        }
        None
    }

    pub fn find_object_mut(&mut self, id: Uuid) -> Option<&mut VectorObject> {
        for layer in &mut self.active_page_mut().layers {
            if let Some(obj) = layer.objects.iter_mut().find(|o| o.id == id) {
                return Some(obj);
            }
        }
        None
    }

    pub fn all_objects_iter(&self) -> impl Iterator<Item = &VectorObject> {
        self.active_page()
            .layers
            .iter()
            .filter(|l| l.visible)
            .flat_map(|l| l.objects.iter())
    }

    pub fn hit_test_top(&self, world_pt: kurbo::Point, tolerance_mm: f64) -> Option<Uuid> {
        for layer in self.active_page().layers.iter().rev() {
            if !layer.visible || layer.locked {
                continue;
            }
            for obj in layer.objects.iter().rev() {
                if !obj.locked && obj.hit_test(world_pt, tolerance_mm) {
                    return Some(obj.id);
                }
            }
        }
        None
    }

    pub fn to_vdek_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_vdek_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}
