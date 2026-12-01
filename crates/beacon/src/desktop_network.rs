use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use beacon_core::locations::{Location, Locations};
use beacon_core::{Liability, Unit};
use chrono::{DateTime, Utc};
use eframe::egui::{self, Color32, Pos2, RichText, Shape, Stroke, Vec2};

use crate::desktop::{ACCENT, ALERT, MUTED, utc};
use crate::store::read_bounded;

const MAP_LINK_LIMIT: usize = 60;
const MEASURED_EXAMPLE: &[u8] = include_bytes!("../../../fixtures/three-bank/locations.json");
const ESTIMATED_EXAMPLE: &[u8] =
    include_bytes!("../../../fixtures/network-estimation/locations.json");
const LAND: &[u8] = include_bytes!("../../../assets/natural-earth-land-lines.json");
const WATER: Color32 = Color32::from_rgb(232, 240, 238);
const OUTLINE: Color32 = Color32::from_rgb(119, 147, 143);

static THREE_BANK: OnceLock<Option<Locations>> = OnceLock::new();
static ESTIMATED: OnceLock<Option<Locations>> = OnceLock::new();
static OUTLINES: OnceLock<Option<Vec<Vec<Coordinate>>>> = OnceLock::new();

pub enum Example {
    ThreeBank,
    Estimation,
}

impl Example {
    fn locations(self) -> Option<&'static Locations> {
        match self {
            Self::ThreeBank => THREE_BANK.get_or_init(|| Locations::parse(MEASURED_EXAMPLE).ok()),
            Self::Estimation => ESTIMATED.get_or_init(|| Locations::parse(ESTIMATED_EXAMPLE).ok()),
        }
        .as_ref()
    }
}

pub struct NetworkView<'a> {
    pub scope: &'a str,
    pub revision: &'a str,
    pub as_of: DateTime<Utc>,
    pub unit: Unit,
    pub links: &'a [Liability],
    pub example: Option<Example>,
}

#[derive(Default)]
pub struct Panel {
    locations: Option<Locations>,
    error: Option<String>,
    country: Option<String>,
    scene: Option<Scene>,
}

impl Panel {
    pub fn show(&mut self, ui: &mut egui::Ui, id: &'static str, view: NetworkView<'_>) {
        egui::CollapsingHeader::new("Exposure map")
            .id_salt(id)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Open location file…").clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .set_title("Open institution locations")
                            .add_filter("JSON locations", &["json"])
                            .pick_file()
                    {
                        match read_bounded(&path, 1024 * 1024)
                            .and_then(|bytes| Ok(Locations::parse(&bytes)?))
                        {
                            Ok(locations) => {
                                self.locations = Some(locations);
                                self.scene = None;
                                self.error = None;
                            }
                            Err(error) => self.error = Some(error.to_string()),
                        }
                    }
                    if self.locations.is_some() && ui.button("Clear locations").clicked() {
                        self.locations = None;
                        self.scene = None;
                        self.error = None;
                    }
                });
                if let Some(error) = &self.error {
                    ui.colored_label(ALERT, error);
                }
                let fallback = view
                    .example
                    .and_then(Example::locations)
                    .filter(|locations| locations.available_at <= view.as_of);
                let locations = match self.locations.as_ref() {
                    Some(locations) if locations.matches(view.scope, view.as_of) => Some(locations),
                    Some(_) => {
                        ui.colored_label(
                            ALERT,
                            "The location file has a different scope or later availability time.",
                        );
                        fallback
                    }
                    None => fallback,
                };
                let Some(locations) = locations else {
                    ui.label("Open a location file to place the institutions in this network.");
                    ui.label("Location scope");
                    ui.monospace(view.scope);
                    return;
                };
                ui.label(
                    RichText::new(format!(
                        "{} · available {}",
                        locations.source,
                        utc(locations.available_at)
                    ))
                    .small()
                    .color(MUTED),
                );
                let countries: BTreeSet<_> = locations
                    .institutions
                    .iter()
                    .map(|row| row.country.as_str())
                    .collect();
                if self
                    .country
                    .as_deref()
                    .is_some_and(|country| !countries.contains(country))
                {
                    self.country = None;
                }
                ui.horizontal(|ui| {
                    ui.label("Country focus");
                    egui::ComboBox::from_id_salt("risk-map-country")
                        .selected_text(self.country.as_deref().unwrap_or("All countries"))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.country, None, "All countries");
                            for country in countries {
                                ui.selectable_value(
                                    &mut self.country,
                                    Some(country.to_owned()),
                                    country,
                                );
                            }
                        });
                });
                if !self.scene.as_ref().is_some_and(|scene| {
                    scene.revision == view.revision && scene.country == self.country
                }) {
                    self.scene = Some(Scene::new(
                        view.revision,
                        view.links,
                        locations,
                        self.country.clone(),
                    ));
                }
                if let Some(scene) = &self.scene {
                    scene.draw(ui);
                    ui.label(format!(
                        "{} plotted · {} in view · {} with missing locations",
                        scene.arcs.len(),
                        scene.placed,
                        scene.missing
                    ));
                    ui.label(
                        RichText::new(format!(
                            "Debtor → creditor · nominal amounts in {}",
                            view.unit
                        ))
                        .small()
                        .color(MUTED),
                    );
                }
            });
    }
}

type Coordinate = [f32; 2];

struct Scene {
    revision: String,
    country: Option<String>,
    arcs: Vec<Arc>,
    nodes: Vec<(Coordinate, String)>,
    placed: usize,
    missing: usize,
}

struct Arc {
    from: Coordinate,
    to: Coordinate,
    amount: f64,
}

impl Scene {
    fn new(
        revision: &str,
        links: &[Liability],
        locations: &Locations,
        country: Option<String>,
    ) -> Self {
        let locations: BTreeMap<_, _> = locations
            .institutions
            .iter()
            .map(|location| (location.institution.as_str(), location))
            .collect();
        let mut placed = Vec::new();
        let mut missing = 0;
        for edge in links {
            let from = locations.get(edge.debtor.as_str()).copied();
            let to = locations.get(edge.creditor.as_str()).copied();
            if country.as_deref().is_some_and(|country| {
                !from.is_some_and(|node| node.country == country)
                    && !to.is_some_and(|node| node.country == country)
            }) {
                continue;
            }
            match (from, to) {
                (Some(from), Some(to)) => placed.push((edge, from, to)),
                _ => missing += 1,
            }
        }
        let placed_count = placed.len();
        let by_amount = |(a, _, _): &(&Liability, &Location, &Location),
                         (b, _, _): &(&Liability, &Location, &Location)| {
            b.amount
                .total_cmp(&a.amount)
                .then_with(|| (&a.debtor, &a.creditor).cmp(&(&b.debtor, &b.creditor)))
        };
        if placed.len() > MAP_LINK_LIMIT {
            placed.select_nth_unstable_by(MAP_LINK_LIMIT, by_amount);
            placed.truncate(MAP_LINK_LIMIT);
        }
        placed.sort_unstable_by(by_amount);
        let mut nodes = BTreeMap::new();
        let arcs = placed
            .iter()
            .map(|(edge, from, to)| {
                let from_coord = [from.longitude as f32, from.latitude as f32];
                let to_coord = [to.longitude as f32, to.latitude as f32];
                nodes.insert(from.institution.clone(), from_coord);
                nodes.insert(to.institution.clone(), to_coord);
                Arc {
                    from: from_coord,
                    to: to_coord,
                    amount: edge.amount,
                }
            })
            .collect();
        Self {
            revision: revision.to_owned(),
            country,
            arcs,
            nodes: nodes
                .into_iter()
                .map(|(name, coords)| (coords, name))
                .collect(),
            placed: placed_count,
            missing,
        }
    }

    fn draw(&self, ui: &mut egui::Ui) {
        let width = ui.available_width().max(80.0);
        let height = (width * 0.5).clamp(175.0, 370.0);
        let (response, painter) =
            ui.allocate_painter(egui::vec2(width, height), egui::Sense::hover());
        let rect = response.rect;
        draw_background(&painter, rect);
        let project = |point| project(rect, point);
        let max_amount = self.arcs.first().map_or(1.0, |arc| arc.amount);
        for arc in self.arcs.iter().rev() {
            let stroke = Stroke::new(1.0 + 2.4 * (arc.amount / max_amount).sqrt() as f32, ACCENT);
            let from = project(arc.from);
            let mut to = project(arc.to);
            let distance = to.x - from.x;
            if distance.abs() > rect.width() * 0.5 {
                to.x -= distance.signum() * rect.width();
            }
            draw_arc(&painter, from, to, stroke);
            if to.x < rect.left() || to.x > rect.right() {
                let shift = egui::vec2(rect.width().copysign(from.x - to.x), 0.0);
                draw_arc(&painter, from + shift, to + shift, stroke);
            }
        }
        for (coordinate, institution) in &self.nodes {
            let point = project(*coordinate);
            painter.circle_filled(point, 4.0, ACCENT);
            if self.nodes.len() <= 12 {
                painter.text(
                    point + egui::vec2(7.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    institution,
                    egui::FontId::proportional(12.0),
                    crate::desktop::INK,
                );
            }
        }
    }
}

fn project(rect: egui::Rect, [lon, lat]: Coordinate) -> Pos2 {
    Pos2::new(
        rect.left() + (lon + 180.0) * rect.width() / 360.0,
        rect.top() + (90.0 - lat) * rect.height() / 180.0,
    )
}

fn draw_background(painter: &egui::Painter, rect: egui::Rect) {
    painter.rect_filled(rect, 4, WATER);
    if let Some(outlines) = OUTLINES.get_or_init(|| serde_json::from_slice(LAND).ok()) {
        for outline in outlines {
            let mut path = Vec::new();
            let mut previous: Option<f32> = None;
            for &point in outline {
                if previous.is_some_and(|longitude| (point[0] - longitude).abs() > 180.0) {
                    painter.add(Shape::line(
                        std::mem::take(&mut path),
                        Stroke::new(0.8, OUTLINE),
                    ));
                }
                path.push(project(rect, point));
                previous = Some(point[0]);
            }
            painter.add(Shape::line(path, Stroke::new(0.8, OUTLINE)));
        }
    }
}

fn draw_arc(painter: &egui::Painter, from: Pos2, to: Pos2, stroke: Stroke) {
    let length = from.distance(to);
    if length < 2.0 {
        painter.circle_stroke(from, 6.0, stroke);
        return;
    }
    let bend = (length * 0.19).min(40.0);
    let heading = (to - from) / length;
    let perpendicular = Vec2::new(heading.y, -heading.x);
    let point = |t: f32| from.lerp(to, t) + perpendicular * (4.0 * t * (1.0 - t) * bend);
    let path = (0..=16).map(|index| point(index as f32 / 16.0)).collect();
    painter.add(Shape::line(path, stroke));
    let tip = point(0.85);
    let unit = (tip - point(0.80)).normalized();
    let normal = Vec2::new(-unit.y, unit.x);
    painter.add(Shape::convex_polygon(
        vec![
            tip,
            tip - 7.0 * unit + 3.5 * normal,
            tip - 7.0 * unit - 3.5 * normal,
        ],
        stroke.color,
        Stroke::NONE,
    ));
}

pub(crate) fn funding_map(
    ui: &mut egui::Ui,
    markets: impl Iterator<Item = (&'static str, [f32; 2], Option<bool>, bool)>,
) {
    let width = ui.available_width().max(80.0);
    let (response, painter) = ui.allocate_painter(
        egui::vec2(width, (width * 0.38).clamp(145.0, 290.0)),
        egui::Sense::hover(),
    );
    draw_background(&painter, response.rect);
    for (name, coordinate, alert, label_above) in markets {
        let point = project(response.rect, coordinate);
        match alert {
            Some(true) => {
                painter.circle_filled(point, 13.0, ALERT.gamma_multiply(0.23));
                painter.circle_filled(point, 5.0, ALERT);
            }
            Some(false) => {
                painter.circle_filled(point, 5.0, ACCENT);
            }
            None => {
                painter.circle_stroke(point, 5.0, Stroke::new(1.8, MUTED));
            }
        }
        let (offset, anchor) = if label_above {
            (-13.0, egui::Align2::CENTER_BOTTOM)
        } else {
            (13.0, egui::Align2::CENTER_TOP)
        };
        painter.text(
            point + egui::vec2(0.0, offset),
            anchor,
            name,
            egui::FontId::proportional(12.0),
            crate::desktop::INK,
        );
    }
}
