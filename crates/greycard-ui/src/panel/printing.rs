use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use greycard_render::export::{Format, OnExists, Pixels, Rendered, Settings, Sharpen, Space};
use greycard_render::print::{Fit, Grid, Layout, Mode, MultiLayout, PPI, Paper};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::deliver::{
    Pending, pressed_frames, set_frames_of, sheet_folder, start_print_set, start_set,
};
use super::print_printer::{self, DriverKind, DriverOption, Preset, Setting};
use super::print_submit::{self, Color, Options, PendingJob};
use crate::{
    App, PrintDriverOption, PrintPage, PrintTile, Shared, WORKER, chooser, display, queue, tr,
    worker::Job,
};

#[derive(Clone, PartialEq)]
struct PreviewKey {
    frames: super::deliver::SetFrames,
    monitor: display::MonitorProfile,
    proof: Option<display::Proof>,
    bpc: bool,
}

#[derive(Default)]
struct MultiPreview {
    cached: Option<PreviewKey>,
    generation: i32,
    request_generation: i32,
    pending: Option<(u64, PreviewKey, greycard_core::stop::Stop)>,
    next_id: u64,
}

struct PreviewPixels {
    width: u32,
    height: u32,
    bytes: Vec<u8>,
}

#[derive(Default)]
struct PrinterSession {
    generation: u64,
    queues: Vec<String>,
    options: Vec<DriverOption>,
    pending: Vec<Setting>,
    unavailable: Vec<Setting>,
    presets: Vec<Preset>,
    ready: bool,
    driver: DriverKind,
    pending_color_mode: String,
    color_conflict: bool,
    calibration: bool,
}

const CALIBRATION_CHOICE: &str = "calibrate:";

fn strings(values: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        values
            .into_iter()
            .map(SharedString::from)
            .collect::<Vec<_>>(),
    ))
}

fn show_printers(app: &App, session: &PrinterSession) {
    let selected = app.get_print_printer().to_string();
    let mut values = vec![String::new()];
    let mut labels = vec![tr!("No printer selected")];
    for queue in &session.queues {
        values.push(queue.clone());
        labels.push(queue.clone());
    }
    if !selected.is_empty() && !session.queues.contains(&selected) {
        labels.push(tr!("{} (unavailable)", selected));
        values.push(selected);
    }
    app.set_print_printers(strings(values));
    app.set_print_printer_labels(strings(labels));
}

fn show_options(app: &App, options: &[DriverOption], calibration: bool) {
    let rows = options
        .iter()
        .map(|option| {
            let mut values = vec![String::new()];
            let mut labels = vec![if option.choices.is_empty() {
                tr!("Not offered by driver")
            } else {
                tr!("Choose a value")
            }];
            let off_choices = option
                .choices
                .iter()
                .filter(|choice| print_submit::off(&choice.label))
                .count();
            for choice in &option.choices {
                values.push(choice.value.clone());
                labels.push(
                    if option.title == "Driver color" && print_submit::off(&choice.label) {
                        if off_choices > 1 {
                            tr!("Use ICC Profile ({})", choice.label)
                        } else {
                            tr!("Use ICC Profile")
                        }
                    } else {
                        choice.label.clone()
                    },
                );
                if option.title == "Driver color" && print_submit::calibration_off(choice) {
                    values.push(format!("{CALIBRATION_CHOICE}{}", choice.value));
                    labels.push(if off_choices > 1 {
                        tr!("Calibrate ({})", choice.label)
                    } else {
                        tr!("Calibrate")
                    });
                }
            }
            PrintDriverOption {
                label: match option.title {
                    "Media type" => tr!("Media type"),
                    "Paper feed" => tr!("Paper feed"),
                    "Quality" => tr!("Quality"),
                    "Black ink" => tr!("Black ink"),
                    "Color mode" => tr!("Color mode"),
                    "Driver color" => tr!("Driver color"),
                    other => other.to_string(),
                }
                .into(),
                values: strings(values),
                labels: strings(labels),
                current: if calibration && option.title == "Driver color" {
                    format!("{CALIBRATION_CHOICE}{}", option.selected).into()
                } else {
                    option.selected.as_str().into()
                },
            }
        })
        .collect::<Vec<_>>();
    app.set_print_driver_options(ModelRc::new(VecModel::from(rows)));
    let mode = print_submit::application_managed(options);
    app.set_print_application_color(!calibration && matches!(&mode, Ok(true)));
    if calibration {
        app.set_print_image_layout(0);
    }
    app.set_print_calibration_color(calibration && !options.is_empty());
    let message = if calibration && print_submit::calibration_selected(options) {
        tr!(
            "Calibration uses default edits and no printer ICC profile. The normal pipeline can change chart values; the macOS print path is not yet verified."
        )
    } else {
        match mode {
            Ok(true) => tr!("Printing uses the chosen ICC profile."),
            Ok(false) => {
                tr!("The printer manages color; the ICC profile is used only for soft proofing.")
            }
            Err(_) => {
                tr!(
                    "Choose a clearly labeled driver color setting to determine how printing manages color."
                )
            }
        }
    };
    app.set_print_color_description(
        if options.is_empty() {
            String::new()
        } else {
            message
        }
        .into(),
    );
}

fn show_presets(app: &App, session: &PrinterSession, selected: Option<&str>) {
    let names = std::iter::once(tr!("New preset"))
        .chain(session.presets.iter().map(|p| p.name.clone()))
        .collect::<Vec<_>>();
    let index = selected
        .and_then(|name| session.presets.iter().position(|p| p.name == name))
        .map_or(0, |i| i + 1);
    app.set_print_preset_names(strings(names));
    app.set_print_preset_index(index as i32);
    app.set_print_preset_confirm(false);
    app.set_print_preset_delete_confirm(false);
}

fn apply_saved(options: &mut [DriverOption], saved: &[Setting]) -> Vec<Setting> {
    let mut unavailable = Vec::new();
    for setting in saved {
        match options
            .iter_mut()
            .find(|option| option.keyword == setting.keyword)
        {
            Some(option) if option.choices.iter().any(|c| c.value == setting.value) => {
                option.selected.clone_from(&setting.value);
            }
            Some(option) => {
                option.selected.clear();
                unavailable.push(setting.clone());
            }
            None => unavailable.push(setting.clone()),
        }
    }
    unavailable
}

fn ask_printer(app: &App, session: &Arc<Mutex<PrinterSession>>, queue: String) {
    let generation = {
        let mut session = session.lock().expect("print session lock");
        session.generation += 1;
        session.options.clear();
        session.ready = false;
        app.set_print_printer_warning("".into());
        show_options(app, &session.options, session.calibration);
        show_printers(app, &session);
        if queue.is_empty() {
            app.set_print_printer_loading(false);
            app.set_print_printer_message("".into());
            return;
        }
        if !session.queues.contains(&queue) {
            app.set_print_printer_loading(false);
            app.set_print_printer_message(
                tr!("This printer queue is not configured on this Mac.").into(),
            );
            return;
        }
        session.generation
    };
    app.set_print_printer_loading(true);
    app.set_print_printer_message(tr!("Reading local driver choices...").into());
    let weak = app.as_weak();
    let session = Arc::clone(session);
    std::thread::spawn(move || {
        let result = print_printer::capabilities(&queue);
        if let Err(e) = slint::invoke_from_event_loop(move || {
            let Some(app) = weak.upgrade() else { return };
            let mut session = session.lock().expect("print session lock");
            if !app.get_print_open() || session.generation != generation {
                return;
            }
            app.set_print_printer_loading(false);
            match result {
                Ok((mut options, missing_labels, driver)) => {
                    let unavailable = apply_saved(&mut options, &session.pending);
                    session.pending.clear();
                    session.color_conflict = match session.pending_color_mode.as_str() {
                        "Application" => {
                            !matches!(print_submit::application_managed(&options), Ok(true))
                        }
                        "Printer" => {
                            !matches!(print_submit::application_managed(&options), Ok(false))
                        }
                        "" => false,
                        _ => true,
                    };
                    session.color_conflict |=
                        session.calibration && !print_submit::calibration_selected(&options);
                    if !session.color_conflict {
                        session.pending_color_mode.clear();
                    }
                    let available = unavailable.is_empty();
                    session.unavailable = unavailable;
                    session.options = options;
                    session.ready = true;
                    session.driver = driver;
                    app.set_print_printer_warning(driver.warning().into());
                    show_options(&app, &session.options, session.calibration);
                    let message = if session.color_conflict {
                        tr!(
                            "The saved color mode conflicts with this driver. Choose a driver color setting or another printer."
                        )
                    } else {
                        match (available, missing_labels) {
                            (false, true) => {
                                tr!(
                                    "Some saved choices are unavailable; some choices show driver codes."
                                )
                            }
                            (false, false) => {
                                tr!("Some saved driver choices are no longer available.")
                            }
                            (true, true) => {
                                tr!(
                                    "Some choices show driver codes because their labels are unavailable."
                                )
                            }
                            (true, false) => String::new(),
                        }
                    };
                    app.set_print_printer_message(message.into());
                }
                Err(e) => {
                    tracing::warn!("printer choices: {e:#}");
                    app.set_print_printer_message(
                        tr!("Cannot read printer choices: {}", format!("{e:#}")).into(),
                    );
                }
            }
        }) {
            tracing::warn!("printer choices could not reach the UI: {e}");
        }
    });
}

fn refresh_printers(app: &App, session: &Arc<Mutex<PrinterSession>>) {
    if !cfg!(target_os = "macos") {
        app.set_print_printer_message(
            tr!("Direct printing is available on macOS only; TIFF export is available.").into(),
        );
        return;
    }
    let generation = {
        let mut session = session.lock().expect("print session lock");
        session.generation += 1;
        if !session.options.is_empty() {
            session.pending = session
                .options
                .iter()
                .filter(|o| !o.selected.is_empty())
                .map(|o| Setting {
                    keyword: o.keyword.clone(),
                    value: o.selected.clone(),
                })
                .chain(session.unavailable.iter().cloned())
                .collect();
        }
        session.options.clear();
        session.ready = false;
        app.set_print_printer_warning("".into());
        show_options(app, &session.options, session.calibration);
        session.generation
    };
    app.set_print_printer_loading(true);
    app.set_print_printer_message(tr!("Reading local printer queues...").into());
    let weak = app.as_weak();
    let session = Arc::clone(session);
    std::thread::spawn(move || {
        let result = print_printer::queues();
        if let Err(e) = slint::invoke_from_event_loop(move || {
            let Some(app) = weak.upgrade() else { return };
            let mut state = session.lock().expect("print session lock");
            if !app.get_print_open() || state.generation != generation {
                return;
            }
            app.set_print_printer_loading(false);
            match result {
                Ok(queues) => {
                    state.queues = queues;
                    show_printers(&app, &state);
                    let selected = app.get_print_printer().to_string();
                    if selected.is_empty() {
                        let message = if state.queues.is_empty() {
                            tr!("No local printer queues found.")
                        } else {
                            tr!("Choose a printer queue to see its driver choices.")
                        };
                        app.set_print_printer_message(message.into());
                    } else {
                        drop(state);
                        ask_printer(&app, &session, selected);
                    }
                }
                Err(e) => {
                    tracing::warn!("printer queues: {e:#}");
                    state.queues.clear();
                    show_printers(&app, &state);
                    app.set_print_printer_message(
                        tr!("Cannot read printer queues: {}", format!("{e:#}")).into(),
                    );
                }
            }
        }) {
            tracing::warn!("printer queues could not reach the UI: {e}");
        }
    });
}

fn layout(
    paper: i32,
    landscape: bool,
    mode: &str,
    margin: f32,
    opening_width: f32,
    opening_height: f32,
) -> Result<Layout> {
    let paper = usize::try_from(paper)
        .ok()
        .and_then(|i| Paper::ALL.get(i).copied())
        .context("Choose A4, A3 or A2 paper")?;
    let mode = match mode {
        "Centered" => Mode::Centered,
        "Balanced" => Mode::Balanced,
        "Passe-Partout" => Mode::PassePartout {
            width_mm: f64::from(opening_width),
            height_mm: f64::from(opening_height),
        },
        _ => anyhow::bail!("Choose a print layout mode"),
    };
    Ok(Layout {
        paper,
        landscape,
        mode,
        margin_mm: f64::from(margin),
    })
}

fn multi_layout(app: &App) -> Result<MultiLayout> {
    let grid = match app.get_print_image_layout() {
        1 => Grid::Two,
        2 => Grid::Three,
        3 => Grid::Four,
        _ => anyhow::bail!("Choose a multi-image layout"),
    };
    let fit = match app.get_print_image_fit().as_str() {
        "Fit" => Fit::Contain,
        "Fill" => Fit::Cover,
        _ => anyhow::bail!("Choose how images fit"),
    };
    Ok(MultiLayout {
        page: layout(
            app.get_print_paper(),
            app.get_print_orientation() == "Landscape",
            app.get_print_mode().as_str(),
            app.get_print_margin(),
            app.get_print_opening_width(),
            app.get_print_opening_height(),
        )?,
        grid,
        fit,
        spacing_mm: f64::from(app.get_print_image_spacing()),
    })
}

fn preview_frame(frame: super::deliver::SetFrames) -> Vec<queue::Frame> {
    frame
        .into_iter()
        .map(|(source, edit, turn, seed_blend, version)| queue::Frame {
            source,
            edit,
            turn,
            seed_blend,
            version,
            time_shift: 0,
            read_position: false,
            said: Box::default(),
            ours: None,
            out: PathBuf::new(),
            moved_from: None,
        })
        .collect()
}

fn preview_pixels(
    images: &mut [Rendered],
    lut: &display::Lut3d,
    stop: &greycard_core::stop::Stop,
) -> Result<()> {
    let n = lut.size;
    anyhow::ensure!(n > 1 && lut.rgb.len() == n * n * n, "Invalid display table");
    for image in images {
        let Pixels::Sixteen(pixels) = &mut image.pixels else {
            anyhow::bail!("Print preview requires 16-bit RGB");
        };
        for chunk in pixels.chunks_mut(3 * 2048) {
            anyhow::ensure!(!stop.is_stopped(), "Print preview cancelled");
            for pixel in chunk.as_chunks_mut::<3>().0 {
                let at =
                    [pixel[0], pixel[1], pixel[2]].map(|v| f32::from(v) / 65535.0 * (n - 1) as f32);
                let base = at.map(|v| (v.floor() as usize).min(n - 2));
                let frac = std::array::from_fn::<_, 3, _>(|i| at[i] - base[i] as f32);
                let mut rgb = [0.0; 3];
                let mut warning = 0.0;
                for b in 0..2 {
                    for g in 0..2 {
                        for r in 0..2 {
                            let weight = [r, g, b]
                                .into_iter()
                                .enumerate()
                                .map(|(i, part)| if part == 0 { 1.0 - frac[i] } else { frac[i] })
                                .product::<f32>();
                            let index = (base[2] + b) * n * n + (base[1] + g) * n + base[0] + r;
                            for (out, value) in rgb.iter_mut().zip(lut.rgb[index]) {
                                *out += value * weight;
                            }
                            if lut.warn.get(index).copied().unwrap_or(false) {
                                warning += weight;
                            }
                        }
                    }
                }
                for (out, value) in pixel.iter_mut().zip(rgb) {
                    *out = if warning > 0.5 {
                        32768
                    } else {
                        (value.clamp(0.0, 1.0) * 65535.0).round() as u16
                    };
                }
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments, reason = "Matches the Slint callback")]
fn page(
    paper: i32,
    landscape: bool,
    mode: slint::SharedString,
    margin: f32,
    opening_width: f32,
    opening_height: f32,
    width: i32,
    height: i32,
) -> PrintPage {
    let result = (|| {
        let layout = layout(
            paper,
            landscape,
            mode.as_str(),
            margin,
            opening_width,
            opening_height,
        )?;
        let page = layout.page(u32::try_from(width)?, u32::try_from(height)?)?;
        Ok::<_, anyhow::Error>((layout, page))
    })();
    match result {
        Ok((layout, page)) => {
            let resolution = (f64::from(width) / f64::from(page.image_width))
                .min(f64::from(height) / f64::from(page.image_height))
                * f64::from(PPI);
            let low = resolution < 299.0;
            PrintPage {
                valid: true,
                width: page.width as i32,
                height: page.height as i32,
                image_width: page.image_width as i32,
                image_height: page.image_height as i32,
                left: page.left as i32,
                top: page.top as i32,
                opening_left: page.opening.map_or(0, |o| o.left as i32),
                opening_top: page.opening.map_or(0, |o| o.top as i32),
                opening_width: page.opening.map_or(0, |o| o.width as i32),
                opening_height: page.opening.map_or(0, |o| o.height as i32),
                description: format!(
                    "{}: {} x {} pixels at 300 ppi; image {} x {} pixels",
                    layout.paper.name(),
                    page.width,
                    page.height,
                    page.image_width,
                    page.image_height
                )
                .into(),
                image_details: format!(
                    "Image {:.1} x {:.1} mm; estimated source {:.0} ppi{}",
                    f64::from(page.image_width) * 25.4 / f64::from(PPI),
                    f64::from(page.image_height) * 25.4 / f64::from(PPI),
                    resolution,
                    if low { " (below 300 ppi)" } else { "" },
                )
                .into(),
                margin_details: format!(
                    "Margins: left {:.1}, right {:.1}, top {:.1}, bottom {:.1} mm",
                    f64::from(page.left) * 25.4 / f64::from(PPI),
                    f64::from(page.width - page.left - page.image_width) * 25.4 / f64::from(PPI),
                    f64::from(page.top) * 25.4 / f64::from(PPI),
                    f64::from(page.height - page.top - page.image_height) * 25.4 / f64::from(PPI),
                )
                .into(),
                resolution_low: low,
                ..PrintPage::default()
            }
        }
        Err(e) => PrintPage {
            problem: e.to_string().into(),
            ..PrintPage::default()
        },
    }
}

pub(crate) fn preview_view(
    view: &crate::render::View,
    frame: greycard_edit::geometry::Frame,
    past_edge: bool,
) -> (crate::render::View, u32, u32) {
    let (w, h) = frame.size;
    let scale = 512.0 / w.max(h).max(1.0);
    let width = (w * scale).round().max(1.0) as u32;
    let height = (h * scale).round().max(1.0) as u32;
    let mut preview = view.clone();
    preview.frame_origin = frame.origin;
    preview.frame_size = frame.size;
    preview.zoom = (width as f32 / w).min(height as f32 / h);
    preview.center = (w / 2.0, h / 2.0);
    preview.pixel = 0.0;
    preview.on_grid = false;
    preview.empty_black = past_edge;
    preview.warn = Default::default();
    preview.peaking = None;
    preview.show_mask = None;
    preview.show_sharpen = false;
    preview.show_output_sharpen = false;
    preview.mask_alone = false;
    preview.weigh_by = None;
    preview.weigh_share = false;
    (preview, width, height)
}

pub(crate) fn preview_lut(app: &App, monitor: &display::MonitorProfile) -> Result<display::Lut3d> {
    let proof = preview_proof(app, true)?;
    display::Lut3d::build_with_bpc(
        Space::AdobeRgb,
        monitor,
        proof.as_ref(),
        app.get_print_proof_bpc(),
    )
}

fn preview_proof(app: &App, gamut: bool) -> Result<Option<display::Proof>> {
    Ok(if app.get_print_proof() {
        let file = app.get_print_proof_file();
        anyhow::ensure!(!file.is_empty(), "Choose an ICC profile for the soft proof");
        Some(display::Proof {
            profile: display::ProofProfile::File(PathBuf::from(file.as_str())),
            intent: display::ProofIntent::from_print_name(app.get_print_proof_intent().as_str())
                .context("Choose a proof rendering intent")?,
            warn: gamut && app.get_print_proof_gamut(),
        })
    } else {
        None
    })
}

fn update_multi_geometry(app: &App) -> Result<()> {
    if app.get_print_calibration_color() && app.get_print_image_layout() == 0 {
        anyhow::ensure!(
            app.get_print_preview_tiles().row_count() == 1,
            "The calibration preview is not ready"
        );
        app.set_print_preview_problem("".into());
        app.set_print_preview_ready(true);
        return Ok(());
    }
    let layout = multi_layout(app)?;
    let mut tiles = app.get_print_preview_tiles().iter().collect::<Vec<_>>();
    let sizes = tiles
        .iter()
        .map(|tile| {
            Ok((
                u32::try_from(tile.source_width)?,
                u32::try_from(tile.source_height)?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let page = layout.page(&sizes)?;
    for (tile, placement) in tiles.iter_mut().zip(&page.placements) {
        let destination = placement.destination;
        let source = placement.source;
        tile.left = destination.left as i32;
        tile.top = destination.top as i32;
        tile.width = destination.width as i32;
        tile.height = destination.height as i32;
        tile.crop_left = source.left as i32;
        tile.crop_top = source.top as i32;
        tile.crop_width = source.width as i32;
        tile.crop_height = source.height as i32;
    }
    app.set_print_preview_tiles(ModelRc::new(VecModel::from(tiles)));
    app.set_print_multi_page(PrintPage {
        valid: true,
        width: page.width as i32,
        height: page.height as i32,
        image_width: page.width as i32,
        image_height: page.height as i32,
        opening_left: page.opening.map_or(0, |o| o.left as i32),
        opening_top: page.opening.map_or(0, |o| o.top as i32),
        opening_width: page.opening.map_or(0, |o| o.width as i32),
        opening_height: page.opening.map_or(0, |o| o.height as i32),
        description: format!(
            "{}: {} x {} pixels at 300 ppi",
            layout.page.paper.name(),
            page.width,
            page.height
        )
        .into(),
        image_details: if app.get_print_proof() && app.get_print_proof_gamut() {
            "Gamut warning is unavailable for multi-image previews.".into()
        } else {
            "Preview uses reduced-resolution edited images.".into()
        },
        ..PrintPage::default()
    });
    app.set_print_preview_problem("".into());
    app.set_print_preview_ready(true);
    Ok(())
}

fn show_multi_geometry(app: &App) {
    if let Err(e) = update_multi_geometry(app) {
        app.set_print_preview_ready(false);
        app.set_print_preview_problem(format!("Print preview: {e:#}").into());
    }
}

fn install_multi_layout(app: &App, cache: Arc<Mutex<MultiPreview>>) {
    let weak = app.as_weak();
    app.on_print_layout_multi(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        if !app.get_print_open()
            || (app.get_print_image_layout() == 0 && !app.get_print_calibration_color())
        {
            return;
        }
        let cache = cache.lock().expect("print preview lock");
        if cache.cached.is_some() && cache.generation == app.get_print_preview_generation() {
            drop(cache);
            show_multi_geometry(&app);
        }
    });
}

fn install_printers(app: &App, state: &Rc<Shared>) -> Arc<Mutex<PrinterSession>> {
    let path = state
        .borrow()
        .window
        .settings_file
        .as_ref()
        .map(|path| path.with_file_name("greycard-print-presets.json"));
    let presets = match path.as_ref().map(|path| print_printer::load_presets(path)) {
        Some(Ok(presets)) => presets,
        Some(Err(e)) => {
            tracing::warn!("printer presets: {e:#}");
            app.set_print_preset_message(format!("Cannot read printer presets: {e:#}").into());
            Vec::new()
        }
        None => Vec::new(),
    };
    let session = Arc::new(Mutex::new(PrinterSession {
        presets,
        ..PrinterSession::default()
    }));
    show_presets(app, &session.lock().expect("print session lock"), None);

    {
        let session = Arc::clone(&session);
        let weak = app.as_weak();
        app.on_print_refresh_printers(move || {
            if let Some(app) = weak.upgrade() {
                refresh_printers(&app, &session);
            }
        });
    }
    {
        let session = Arc::clone(&session);
        let weak = app.as_weak();
        app.on_print_printer_selected(move |queue| {
            let Some(app) = weak.upgrade() else { return };
            let mut session_locked = session.lock().expect("print session lock");
            session_locked.pending.clear();
            session_locked.pending_color_mode.clear();
            session_locked.color_conflict = false;
            session_locked.calibration = false;
            session_locked.unavailable.clear();
            drop(session_locked);
            app.set_print_preset_confirm(false);
            app.set_print_preset_delete_confirm(false);
            ask_printer(&app, &session, queue.to_string());
        });
    }
    {
        let session = Arc::clone(&session);
        let weak = app.as_weak();
        app.on_print_driver_option_selected(move |index, value| {
            let Some(app) = weak.upgrade() else { return };
            let mut session = session.lock().expect("print session lock");
            let Some(option) = usize::try_from(index)
                .ok()
                .and_then(|i| session.options.get_mut(i))
            else {
                app.set_print_printer_message("That driver option is no longer available.".into());
                return;
            };
            let is_driver_color = option.title == "Driver color";
            let calibration_value = is_driver_color
                .then(|| value.strip_prefix(CALIBRATION_CHOICE))
                .flatten();
            let selected = calibration_value.unwrap_or(value.as_str());
            if !selected.is_empty()
                && !option.choices.iter().any(|choice| {
                    choice.value == selected
                        && (calibration_value.is_none() || print_submit::calibration_off(choice))
                })
            {
                app.set_print_printer_message("That driver choice is no longer available.".into());
                return;
            }
            option.selected = selected.to_string();
            let keyword = option.keyword.clone();
            if is_driver_color {
                session.calibration = calibration_value.is_some();
                if session.color_conflict {
                    app.set_print_printer_message("".into());
                }
                session.color_conflict = false;
                session.pending_color_mode.clear();
            }
            session
                .unavailable
                .retain(|setting| setting.keyword != keyword);
            show_options(&app, &session.options, session.calibration);
            app.set_print_preset_confirm(false);
            app.set_print_preset_delete_confirm(false);
        });
    }
    {
        let session = Arc::clone(&session);
        let weak = app.as_weak();
        app.on_print_preset_selected(move |index| {
            let Some(app) = weak.upgrade() else { return };
            app.set_print_preset_confirm(false);
            app.set_print_preset_delete_confirm(false);
            app.set_print_preset_message("".into());
            if index == 0 {
                app.set_print_preset_name("".into());
                return;
            }
            let preset = usize::try_from(index - 1).ok().and_then(|i| {
                session
                    .lock()
                    .expect("print session lock")
                    .presets
                    .get(i)
                    .cloned()
            });
            let Some(preset) = preset else {
                app.set_print_preset_message("That preset is no longer available.".into());
                return;
            };
            app.set_print_preset_name(preset.name.as_str().into());
            app.set_print_printer(preset.queue.as_str().into());
            app.set_print_proof_file(preset.proof_file.as_str().into());
            app.set_print_proof_intent(preset.intent.as_str().into());
            app.set_print_proof_bpc(preset.black_point_compensation());
            app.set_print_proof_gamut(preset.gamut);
            app.set_print_proof(preset.proof);
            let mut session_locked = session.lock().expect("print session lock");
            session_locked.pending = preset.settings;
            session_locked.pending_color_mode = preset.color_mode;
            session_locked.color_conflict = false;
            session_locked.calibration = preset.calibration;
            session_locked.unavailable.clear();
            drop(session_locked);
            ask_printer(&app, &session, preset.queue);
        });
    }
    {
        let session = Arc::clone(&session);
        let weak = app.as_weak();
        let path = path.clone();
        app.on_print_preset_save(move || {
            let Some(app) = weak.upgrade() else { return };
            app.set_print_preset_delete_confirm(false);
            let name = app.get_print_preset_name().trim().to_string();
            if name.is_empty() {
                app.set_print_preset_message("Enter a preset name.".into());
                return;
            }
            let Some(path) = path.as_ref() else {
                app.set_print_preset_message("Presets cannot be saved in this session.".into());
                return;
            };
            let session_locked = session.lock().expect("print session lock");
            if !session_locked.ready {
                app.set_print_preset_message("Choose an available printer first.".into());
                return;
            }
            if session_locked.color_conflict {
                app.set_print_preset_message(
                    "Choose a driver color setting to resolve the saved color mode.".into(),
                );
                return;
            }
            if let Some(option) = session_locked
                .options
                .iter()
                .find(|option| !option.choices.is_empty() && option.selected.is_empty())
            {
                app.set_print_preset_message(
                    format!("Choose a value for {} before saving.", option.title).into(),
                );
                return;
            }
            let index = app.get_print_preset_index();
            let selected = if index > 0 {
                let Some(preset) = usize::try_from(index - 1)
                    .ok()
                    .and_then(|i| session_locked.presets.get(i))
                else {
                    app.set_print_preset_message("That preset is no longer available.".into());
                    return;
                };
                Some(preset.name.clone())
            } else {
                None
            };
            let renaming = selected.as_ref().is_some_and(|old| old != &name);
            let exists = session_locked.presets.iter().any(|p| p.name == name);
            if renaming && exists {
                app.set_print_preset_message(
                    "A preset with that name already exists. Choose a different name.".into(),
                );
                return;
            }
            if exists && !app.get_print_preset_confirm() {
                app.set_print_preset_confirm(true);
                app.set_print_preset_message(
                    "Press the save icon again to replace this preset.".into(),
                );
                return;
            }
            let preset = Preset {
                name: name.clone(),
                queue: app.get_print_printer().to_string(),
                settings: session_locked
                    .options
                    .iter()
                    .filter(|o| !o.selected.is_empty())
                    .map(|o| Setting {
                        keyword: o.keyword.clone(),
                        value: o.selected.clone(),
                    })
                    .chain(session_locked.unavailable.iter().cloned())
                    .collect(),
                proof_file: app.get_print_proof_file().to_string(),
                proof: app.get_print_proof(),
                intent: app.get_print_proof_intent().to_string(),
                black_point_compensation: Some(app.get_print_proof_bpc()),
                gamut: app.get_print_proof_gamut(),
                color_mode: String::new(),
                calibration: session_locked.calibration,
            };
            drop(session_locked);
            let kept = print_printer::change_presets(path, |presets| {
                if renaming {
                    anyhow::ensure!(
                        !presets.iter().any(|p| p.name == name),
                        "A preset with that name already exists"
                    );
                    let old = selected.as_deref().context("No preset selected")?;
                    let existing = presets
                        .iter_mut()
                        .find(|p| p.name == old)
                        .context("The selected preset no longer exists")?;
                    *existing = preset;
                } else if let Some(existing) = presets.iter_mut().find(|p| p.name == name) {
                    anyhow::ensure!(exists, "A preset with that name was added; select it first");
                    *existing = preset;
                } else {
                    anyhow::ensure!(
                        !exists,
                        "The preset no longer exists; refresh and try again"
                    );
                    presets.push(preset);
                }
                Ok(())
            });
            let kept = match kept {
                Ok(kept) => kept,
                Err(e) => {
                    tracing::warn!("saving printer preset: {e:#}");
                    app.set_print_preset_message(format!("Could not save preset: {e:#}").into());
                    return;
                }
            };
            let mut session = session.lock().expect("print session lock");
            session.presets = kept;
            show_presets(&app, &session, Some(&name));
            app.set_print_preset_message("Preset saved.".into());
        });
    }
    {
        let session = Arc::clone(&session);
        let weak = app.as_weak();
        app.on_print_preset_delete(move || {
            let Some(app) = weak.upgrade() else { return };
            app.set_print_preset_confirm(false);
            let index = app.get_print_preset_index();
            let name = usize::try_from(index - 1).ok().and_then(|i| {
                session
                    .lock()
                    .expect("print session lock")
                    .presets
                    .get(i)
                    .map(|p| p.name.clone())
            });
            let Some(name) = name else { return };
            let Some(path) = path.as_ref() else {
                app.set_print_preset_message("Presets cannot be deleted in this session.".into());
                return;
            };
            if !app.get_print_preset_delete_confirm() {
                app.set_print_preset_delete_confirm(true);
                app.set_print_preset_message(
                    format!("Press the trash icon again to delete {name}.").into(),
                );
                return;
            }
            let kept = match print_printer::change_presets(path, |presets| {
                presets.retain(|p| p.name != name);
                Ok(())
            }) {
                Ok(kept) => kept,
                Err(e) => {
                    tracing::warn!("deleting printer preset: {e:#}");
                    app.set_print_preset_message(format!("Could not delete preset: {e:#}").into());
                    return;
                }
            };
            let mut session = session.lock().expect("print session lock");
            session.presets = kept;
            show_presets(&app, &session, None);
            app.set_print_preset_name("".into());
            app.set_print_preset_message("Preset deleted.".into());
        });
    }
    session
}

fn calibration_frames(app: &App, state: &Rc<Shared>) -> Result<super::deliver::SetFrames> {
    let mut st = state.borrow_mut();
    let current = st.current.context("Select an image first")?;
    anyhow::ensure!(
        crate::rows::load_frame(&mut st, app, current),
        "The selected image is unavailable or not ready"
    );
    let file = st.file_of(current);
    let path = st.files[file].clone();
    let edit = st
        .line(current)
        .context("The selected image is unavailable or not ready")?
        .current();
    let start = greycard_edit::baseline::FrameStart::of(edit);
    let default = greycard_edit_io::on_disk::fresh_sidecar(&path, st.window.fresh())
        .line
        .current()
        .clone();
    Ok(vec![(path, start.start(default), 0, true, None)])
}

fn prepare(
    app: &App,
    state: &Rc<Shared>,
    calibration: bool,
) -> Result<(PathBuf, Pending, Option<MultiLayout>)> {
    let layout = layout(
        app.get_print_paper(),
        app.get_print_orientation() == "Landscape",
        app.get_print_mode().as_str(),
        app.get_print_margin(),
        app.get_print_opening_width(),
        app.get_print_opening_height(),
    )?;
    let multi = if !calibration && app.get_print_image_layout() > 0 {
        let multi = multi_layout(app)?;
        multi.page(&[(1, 1)])?;
        Some(multi)
    } else {
        layout.page(
            u32::try_from(app.get_frame_width())?,
            u32::try_from(app.get_frame_height())?,
        )?;
        None
    };
    let st = state.borrow();
    anyhow::ensure!(
        st.work.exporting.is_none()
            && !st.work.export_choosing
            && !app.get_print_choosing()
            && !app.get_print_profile_choosing()
            && !app.get_print_checking()
            && !app.get_print_submitting(),
        "Another export or print submission is already under way"
    );
    let (raw, frames) = if calibration {
        drop(st);
        let frames = calibration_frames(app, state)?;
        (frames[0].0.clone(), frames)
    } else {
        let selected = if multi.is_some() {
            super::browser::chosen_frames(&st)
        } else {
            vec![st.current.context("Select an image first")?]
        };
        let current = *selected.first().context("Select images first")?;
        let pressed = st
            .key_of(current)
            .context("The selected image is not available")?;
        drop(st);
        let (raw, _, frames, _) = pressed_frames(state, app, &pressed, &selected)
            .context("The selected image is not ready to export")?;
        anyhow::ensure!(
            frames.len() == selected.len(),
            "Some selected images are unavailable or not ready"
        );
        (raw, frames)
    };
    let stem = raw
        .file_stem()
        .context("The image has no file name")?
        .to_string_lossy();
    let stems = if let Some(multi) = multi {
        (0..frames.len())
            .map(|i| {
                format!(
                    "{stem}-print-{}-page-{:02}",
                    layout.paper.name(),
                    i / multi.grid.capacity() + 1
                )
            })
            .collect()
    } else {
        vec![format!("{stem}-print-{}", layout.paper.name())]
    };
    let pending = Pending {
        frames,
        folder: None,
        sub: None,
        settings: Settings {
            format: Format::Tiff,
            space: Space::AdobeRgb.into(),
            sharpen: Sharpen::Off,
            print_layout: multi.is_none().then_some(layout),
            ..Settings::default()
        },
        preset: None,
        stems,
    };
    Ok((sheet_folder(&state.borrow(), &raw), pending, multi))
}

pub(crate) fn install(app: &App, state: &Rc<Shared>) {
    app.on_print_page(page);
    app.on_print_profile_name(|file| {
        std::path::Path::new(file.as_str())
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned().into())
            .unwrap_or(file)
    });
    let printers = install_printers(app, state);
    {
        let preview = Arc::new(Mutex::new(MultiPreview::default()));
        let cache = Arc::clone(&preview);
        app.on_print_invalidate_multi(move || {
            let mut cache = cache.lock().expect("print preview lock");
            if let Some((_, _, stop)) = cache.pending.take() {
                stop.stop();
            }
        });
        let cache = Arc::clone(&preview);
        let weak = app.as_weak();
        app.on_print_stop_multi(move || {
            let mut cache = cache.lock().expect("print preview lock");
            if let Some((_, _, stop)) = cache.pending.take() {
                stop.stop();
            }
            cache.cached = None;
            if let Some(app) = weak.upgrade() {
                app.set_print_preview_tiles(ModelRc::default());
            }
        });
        install_multi_layout(app, Arc::clone(&preview));
        let state = state.clone();
        let weak = app.as_weak();
        app.on_print_update_multi(move || {
            let Some(app) = weak.upgrade() else { return };
            let calibration = app.get_print_calibration_color() && app.get_print_image_layout() == 0;
            if !app.get_print_open() || (app.get_print_image_layout() == 0 && !calibration) {
                return;
            }
            let generation = app.get_print_preview_generation();
            let prepared = (|| {
                let frames = if calibration {
                    calibration_frames(&app, &state)?
                } else {
                    let layout = multi_layout(&app)?;
                    let chosen = super::browser::chosen_frames(&state.borrow());
                    anyhow::ensure!(!chosen.is_empty(), "Select images to print");
                    let count = chosen.len().div_ceil(layout.grid.capacity());
                    app.set_print_page_count(count as i32);
                    let index = usize::try_from(app.get_print_page_index())?;
                    if index >= count {
                        app.set_print_page_index(0);
                        return Ok(None);
                    }
                    let first = index * layout.grid.capacity();
                    let selected =
                        &chosen[first..(first + layout.grid.capacity()).min(chosen.len())];
                    let frames = set_frames_of(&mut state.borrow_mut(), &app, selected);
                    anyhow::ensure!(
                        frames.len() == selected.len(),
                        "Some selected images are unavailable or not ready"
                    );
                    frames
                };
                let (monitor, _) =
                    super::startup::monitor_settings(&app, &state.borrow().develop.monitors);
                let key = PreviewKey {
                    frames,
                    monitor,
                    proof: if calibration { None } else { preview_proof(&app, false)? },
                    bpc: app.get_print_proof_bpc(),
                };
                Ok::<_, anyhow::Error>(Some(key))
            })();
            let key = match prepared {
                Ok(Some(prepared)) => prepared,
                Ok(None) => return,
                Err(e) => {
                    app.set_print_preview_problem(format!("Print preview: {e:#}").into());
                    return;
                }
            };
            let (id, stop) = {
                let mut cache = preview.lock().expect("print preview lock");
                if cache.cached.as_ref() == Some(&key) {
                    if let Some((_, _, stop)) = cache.pending.take() {
                        stop.stop();
                    }
                    cache.generation = generation;
                    drop(cache);
                    show_multi_geometry(&app);
                    return;
                }
                if let Some((_, pending, _)) = &cache.pending
                    && *pending == key
                {
                    cache.request_generation = generation;
                    return;
                }
                if let Some((_, _, stop)) = cache.pending.take() {
                    stop.stop();
                }
                cache.next_id += 1;
                let id = cache.next_id;
                let stop = greycard_core::stop::Stop::new();
                cache.request_generation = generation;
                cache.pending = Some((id, key.clone(), stop.clone()));
                (id, stop)
            };
            let frames = preview_frame(key.frames.clone());
            let cache = Arc::clone(&preview);
            let work_stop = stop.clone();
            let weak = app.as_weak();
            let complete = Box::new(move |result: Result<Vec<Rendered>, String>| {
                let result = (|| {
                    let mut images = result.map_err(anyhow::Error::msg)?;
                    anyhow::ensure!(!work_stop.is_stopped(), "Print preview cancelled");
                    let lut = display::Lut3d::build_with_bpc(
                        Space::AdobeRgb,
                        &key.monitor,
                        key.proof.as_ref(),
                        key.bpc,
                    )?;
                    preview_pixels(&mut images, &lut, &work_stop)?;
                    images.into_iter().map(|image| {
                        let Pixels::Sixteen(pixels) = image.pixels else {
                            anyhow::bail!("Print preview requires 16-bit RGB");
                        };
                        Ok(PreviewPixels {
                            width: image.width,
                            height: image.height,
                            bytes: pixels.into_iter().map(|v| (v >> 8) as u8).collect(),
                        })
                    }).collect::<Result<Vec<_>>>()
                })();
                if let Err(e) = slint::invoke_from_event_loop(move || {
                    let Some(app) = weak.upgrade() else { return };
                    let mut cache = cache.lock().expect("print preview lock");
                    if !cache.pending.as_ref().is_some_and(|(pending_id, _, _)| *pending_id == id) {
                        return;
                    }
                    cache.pending = None;
                    let generation = cache.request_generation;
                    if !app.get_print_open()
                        || (app.get_print_image_layout() == 0 && !app.get_print_calibration_color())
                        || app.get_print_preview_generation() != generation
                    {
                        return;
                    }
                    match result {
                        Ok(images) => {
                            let tiles = images.into_iter().map(|image| {
                                let buffer = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::clone_from_slice(
                                    &image.bytes, image.width, image.height,
                                );
                                PrintTile {
                                    picture: slint::Image::from_rgb8(buffer),
                                    source_width: image.width as i32,
                                    source_height: image.height as i32,
                                    ..PrintTile::default()
                                }
                            }).collect::<Vec<_>>();
                            cache.cached = Some(key);
                            cache.generation = generation;
                            drop(cache);
                            app.set_print_preview_tiles(ModelRc::new(VecModel::from(tiles)));
                            show_multi_geometry(&app);
                        }
                        Err(e) => {
                            drop(cache);
                            tracing::warn!("multi-image print preview: {e:#}");
                            app.set_print_preview_problem(format!("Print preview: {e:#}").into());
                        }
                    }
                }) {
                    tracing::warn!("print preview could not reach the UI: {e}");
                }
            });
            let queued = WORKER.with(|worker| {
                if let Some(worker) = worker.borrow().as_ref().filter(|worker| worker.running()) {
                    worker.send(Job::PrintPreview { frames, stop, complete });
                    true
                } else {
                    false
                }
            });
            if !queued {
                preview.lock().expect("print preview lock").pending = None;
                app.set_print_preview_problem("Print preview worker is unavailable.".into());
            }
        });
    }
    let weak = app.as_weak();
    app.on_print_choose_profile(move || {
        let Some(app) = weak.upgrade() else { return };
        if !app.get_print_open() || app.get_print_choosing() || app.get_print_profile_choosing() {
            return;
        }
        let folder =
            super::viewport::icc_folder(std::path::Path::new(app.get_print_proof_file().as_str()));
        app.set_print_profile_choosing(true);
        let weak = app.as_weak();
        chooser::choose_open(
            "Choose printer/paper ICC profile",
            folder,
            ("ICC profiles".into(), vec!["*.icc".into(), "*.icm".into()]),
            move |result| {
                if let Err(e) = slint::invoke_from_event_loop(move || {
                    let Some(app) = weak.upgrade() else { return };
                    app.set_print_profile_choosing(false);
                    if !app.get_print_open() {
                        return;
                    }
                    match result {
                        Ok(Some(path)) => {
                            app.set_print_proof_file(path.to_string_lossy().as_ref().into());
                            app.set_print_proof(true);
                            app.set_print_preview_ready(false);
                            app.set_print_preview_problem("".into());
                        }
                        Ok(None) => {}
                        Err(e) => {
                            tracing::warn!("print profile chooser: {e:#}");
                            app.set_print_preview_ready(false);
                            app.set_print_preview_problem(chooser::chooser_failed(&e).into());
                        }
                    }
                }) {
                    tracing::warn!("print profile chooser could not reach the UI: {e}");
                }
            },
        );
    });
    {
        let state = state.clone();
        let weak = app.as_weak();
        app.on_print_submit(move || {
            let Some(app) = weak.upgrade() else { return };
            let result = (|| -> Result<(Pending, Option<MultiLayout>, Options, DriverKind)> {
                let session = printers.lock().expect("print session lock");
                anyhow::ensure!(
                    session.ready && !app.get_print_printer_loading(),
                    "Choose an available printer first"
                );
                let queue = app.get_print_printer().to_string();
                anyhow::ensure!(
                    session.queues.contains(&queue),
                    "The selected printer is unavailable"
                );
                anyhow::ensure!(
                    session.unavailable.is_empty(),
                    "Some saved driver choices are unavailable"
                );
                anyhow::ensure!(
                    !session.color_conflict,
                    "Choose a driver color setting to resolve the saved color mode"
                );
                anyhow::ensure!(
                    session
                        .options
                        .iter()
                        .all(|option| option.choices.is_empty() || !option.selected.is_empty()),
                    "Choose a value for each available driver option"
                );
                let color = if session.calibration {
                    Color::Calibrate
                } else if print_submit::application_managed(&session.options)? {
                        let profile = PathBuf::from(app.get_print_proof_file().as_str());
                        anyhow::ensure!(
                            profile.is_file(),
                            "Choose an available printer/paper ICC profile"
                        );
                        Color::Application {
                            profile,
                            intent: app.get_print_proof_intent().to_string(),
                            bpc: app.get_print_proof_bpc(),
                        }
                } else {
                    Color::Printer
                };
                let paper = layout(
                    app.get_print_paper(),
                    app.get_print_orientation() == "Landscape",
                    app.get_print_mode().as_str(),
                    app.get_print_margin(),
                    app.get_print_opening_width(),
                    app.get_print_opening_height(),
                )?
                .paper
                .name()
                .to_owned();
                let options = Options {
                    queue,
                    settings: session
                        .options
                        .iter()
                        .filter(|option| !option.selected.is_empty())
                        .map(|option| Setting {
                            keyword: option.keyword.clone(),
                            value: option.selected.clone(),
                        })
                        .collect(),
                    paper,
                    landscape: app.get_print_orientation() == "Landscape",
                    color,
                };
                let driver = session.driver;
                print_submit::check_options(&options, &session.options)?;
                drop(session);
                anyhow::ensure!(
                    WORKER.with(|worker| worker
                        .borrow()
                        .as_ref()
                        .is_some_and(|worker| worker.running())),
                    "The print worker is unavailable"
                );
                let (_, pending, multi) =
                    prepare(&app, &state, matches!(options.color, Color::Calibrate))?;
                Ok((pending, multi, options, driver))
            })();
            let (mut pending, multi, options, driver) = match result {
                Ok(result) => result,
                Err(error) => {
                    tracing::warn!("print preparation: {error:#}");
                    app.set_print_printer_message(format!("Cannot print: {error:#}").into());
                    return;
                }
            };
            app.set_print_checking(true);
            app.set_print_printer_message("Checking printer and profile...".into());
            let weak = app.as_weak();
            let printers = Arc::clone(&printers);
            std::thread::spawn(move || {
                let checked = print_submit::validate(&options, driver);
                if let Err(error) = slint::invoke_from_event_loop(move || {
                    let Some(app) = weak.upgrade() else { return };
                    app.set_print_checking(false);
                    if !app.get_print_open() {
                        return;
                    }
                    let result = (|| -> Result<()> {
                        if checked? {
                            refresh_printers(&app, &printers);
                            anyhow::bail!("The printer driver changed. Review its settings and press Print again");
                        }
                        let state = crate::STATE
                            .with(|state| state.borrow().clone())
                            .context("The editor is no longer available")?;
                        let mut st = state.borrow_mut();
                        anyhow::ensure!(
                            st.work.exporting.is_none() && !st.work.export_choosing,
                            "Another export has started"
                        );
                        anyhow::ensure!(
                            WORKER.with(|worker| worker
                                .borrow()
                                .as_ref()
                                .is_some_and(|worker| worker.running())),
                            "The print worker is unavailable"
                        );
                        let directory = tempfile::Builder::new()
                            .prefix("greycard-print-")
                            .tempdir()
                            .context("creating temporary print folder")?;
                        pending.folder = Some(directory.path().to_path_buf());
                        pending.settings.metadata = greycard_render::export::Metadata::None;
                        let set = if let Some(layout) = multi {
                            start_print_set(&mut st, &app, pending, layout)
                        } else {
                            start_set(&mut st, &app, pending, OnExists::Increment)
                        }
                        .context("Could not start print preparation")?;
                        st.work.print_job = Some(PendingJob {
                            paths: vec![None; set.total],
                            set,
                            directory,
                            options,
                            driver,
                            incomplete: None,
                        });
                        app.set_print_open(false);
                        Ok(())
                    })();
                    if let Err(error) = result {
                        tracing::warn!("print preparation: {error:#}");
                        app.set_print_printer_message(format!("Cannot print: {error:#}").into());
                    }
                }) {
                    tracing::warn!("print preflight could not reach the UI: {error}");
                }
            });
        });
    }
    let (state, weak) = (state.clone(), app.as_weak());
    app.on_print_export(move || {
        let Some(app) = weak.upgrade() else { return };
        let prepared = prepare(&app, &state, false);
        let (folder, mut pending, multi) = match prepared {
            Ok(prepared) => prepared,
            Err(e) => {
                tracing::warn!("print export: {e:#}");
                app.set_status(format!("Print layout: {e:#}").into());
                return;
            }
        };
        app.set_print_choosing(true);
        let weak = app.as_weak();
        chooser::choose_folder("Export print TIFF", folder, move |result| {
            if let Err(e) = slint::invoke_from_event_loop(move || {
                let Some(app) = weak.upgrade() else { return };
                let Some(state) = crate::STATE.with(|s| s.borrow().clone()) else {
                    return;
                };
                app.set_print_choosing(false);
                match result {
                    Ok(Some(folder)) => {
                        pending.folder = Some(folder);
                        let mut st = state.borrow_mut();
                        if st.work.exporting.is_some() || st.work.export_choosing {
                            app.set_status("Print layout: another export is under way".into());
                            return;
                        }
                        let started = if let Some(layout) = multi {
                            start_print_set(&mut st, &app, pending, layout)
                        } else {
                            start_set(&mut st, &app, pending, OnExists::Increment)
                        };
                        if started.is_some() {
                            app.set_print_open(false);
                        }
                    }
                    Ok(None) => {}
                    Err(e) => {
                        tracing::warn!("print folder chooser: {e:#}");
                        app.set_status(
                            format!("Print layout: {}", chooser::chooser_failed(&e)).into(),
                        );
                    }
                }
            }) {
                tracing::warn!("print folder chooser could not reach the UI: {e}");
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibration_uses_a_fresh_edit_without_changing_the_original() {
        let app = crate::testing::window(1);
        let (state, _worker) = crate::testing::state_for(&app, vec![PathBuf::from("target.tif")]);
        let mut edited = greycard_edit::Edit::for_picture();
        edited.light.exposure = 1.0;
        edited
            .adjustments
            .push(greycard_edit::Adjustment::default());
        edited.retouch.patches.push(Default::default());
        {
            let mut st = state.borrow_mut();
            st.current = Some(0);
            st.sidecars[0] = greycard_edit::Sidecar::starting_at(&edited);
            st.sidecars[0].turn = 1;
        }
        let frames = calibration_frames(&app, &state).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].1, greycard_edit::Edit::for_picture());
        assert_eq!(frames[0].2, 0);
        let st = state.borrow();
        assert_eq!(st.sidecars[0].line.current(), &edited);
        assert_eq!(st.sidecars[0].turn, 1);
    }

    #[test]
    fn calibration_raw_uses_fresh_settings_and_preserves_frame_facts() {
        let app = crate::testing::window(1);
        let (state, _worker) = crate::testing::state_for(&app, vec![PathBuf::from("target.dng")]);
        let edited = greycard_edit::Edit {
            lift: Some(1.0),
            own_render: Some(false),
            ..greycard_edit::Edit::default()
        };
        {
            let mut st = state.borrow_mut();
            st.current = Some(0);
            st.window.lens_on_new = false;
            st.sidecars[0] = greycard_edit::Sidecar::starting_at(&edited);
        }
        let frames = calibration_frames(&app, &state).unwrap();
        let expected = greycard_edit::baseline::FrameStart::of(&edited)
            .start(greycard_edit::Edit::raw_without_lens());
        assert_eq!(frames[0].1, expected);
        assert!(frames[0].3);
        assert_eq!(state.borrow().sidecars[0].line.current(), &edited);
    }

    #[test]
    fn calibration_preview_shows_the_default_target_not_the_current_edit() {
        crate::testing::drawing_backend();
        let app = crate::testing::window(1);
        app.window()
            .set_size(slint::LogicalSize::new(1000.0, 760.0));
        app.on_print_page(page);
        app.set_frame_width(6000);
        app.set_frame_height(4000);
        app.set_print_open(true);
        app.set_print_calibration_color(true);
        crate::testing::settle(&app);
        let mut edited = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(120, 80);
        for pixel in edited.make_mut_bytes().as_chunks_mut::<3>().0 {
            pixel.copy_from_slice(&[255, 0, 0]);
        }
        app.set_print_picture(slint::Image::from_rgb8(edited));
        let mut target = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(80, 120);
        for pixel in target.make_mut_bytes().as_chunks_mut::<3>().0 {
            pixel.copy_from_slice(&[0, 0, 255]);
        }
        app.set_print_preview_tiles(ModelRc::new(VecModel::from(vec![PrintTile {
            picture: slint::Image::from_rgb8(target),
            source_width: 80,
            source_height: 120,
            ..PrintTile::default()
        }])));
        update_multi_geometry(&app).unwrap();
        crate::testing::settle(&app);
        let shot = app.window().take_snapshot().expect("a drawing backend");
        let mut blue_bounds = (u32::MAX, u32::MAX, 0, 0);
        for (i, pixel) in shot.as_bytes().as_chunks::<4>().0.iter().enumerate() {
            assert!(!(pixel[0] > 240 && pixel[1] < 15 && pixel[2] < 15));
            if pixel[0] < 15 && pixel[1] < 15 && pixel[2] > 240 {
                let (x, y) = (i as u32 % shot.width(), i as u32 / shot.width());
                blue_bounds.0 = blue_bounds.0.min(x);
                blue_bounds.1 = blue_bounds.1.min(y);
                blue_bounds.2 = blue_bounds.2.max(x);
                blue_bounds.3 = blue_bounds.3.max(y);
            }
        }
        assert_ne!(blue_bounds.0, u32::MAX, "the target must be visible");
        assert!(
            blue_bounds.3 - blue_bounds.1 > blue_bounds.2 - blue_bounds.0,
            "the page must use the target's portrait aspect ratio"
        );
    }

    #[test]
    fn calibration_selection_and_preset_keep_the_actual_off_code() {
        let app = crate::testing::window(1);
        let (state, _worker) = crate::testing::state_for(&app, Vec::new());
        let dir = crate::testing::scratch_dir("print-calibration-preset");
        let file = dir.join("greycard-print-presets.json");
        state.borrow_mut().window.settings_file = Some(dir.join("settings.json"));
        let session = install_printers(&app, &state);
        {
            let mut session = session.lock().unwrap();
            session.ready = true;
            session.options = vec![DriverOption {
                title: "Driver color",
                keyword: "EPIJ_CMat".into(),
                selected: "3".into(),
                choices: vec![print_printer::Choice {
                    value: "3".into(),
                    label: "Off (No Color Adjustment)".into(),
                    label_from_ppd: true,
                }],
            }];
            show_options(&app, &session.options, session.calibration);
        }
        let row = app.get_print_driver_options().row_data(0).unwrap();
        assert_eq!(row.labels.row_data(2).unwrap(), "Calibrate");
        app.set_print_image_layout(2);
        app.invoke_print_driver_option_selected(0, "calibrate:3".into());
        assert!(app.get_print_calibration_color());
        assert_eq!(app.get_print_image_layout(), 0);
        assert!(!app.get_print_application_color());
        app.set_print_printer("Photo".into());
        app.set_print_preset_name("Calibration".into());
        app.invoke_print_preset_save();
        let saved = print_printer::load_presets(&file).unwrap();
        assert!(saved[0].calibration);
        assert_eq!(saved[0].settings[0].value, "3");
        app.invoke_print_driver_option_selected(0, "3".into());
        assert!(!app.get_print_calibration_color());
        assert!(app.get_print_application_color());
        app.invoke_print_preset_selected(1);
        let session = session.lock().unwrap();
        assert!(session.calibration);
        assert_eq!(session.pending[0].value, "3");
        drop(session);
        let mut unconfirmed = DriverOption {
            title: "Driver color",
            keyword: "EPIJ_CMat".into(),
            selected: "Off".into(),
            choices: vec![print_printer::Choice {
                value: "Off".into(),
                label: "Off".into(),
                label_from_ppd: false,
            }],
        };
        show_options(&app, &[unconfirmed.clone()], false);
        assert_eq!(
            app.get_print_driver_options()
                .row_data(0)
                .unwrap()
                .labels
                .row_count(),
            2
        );
        unconfirmed.choices[0].label_from_ppd = true;
        show_options(&app, &[unconfirmed], false);
        assert_eq!(
            app.get_print_driver_options()
                .row_data(0)
                .unwrap()
                .labels
                .row_count(),
            3
        );
        crate::testing::remove_dir_retry(&dir);
    }

    #[test]
    fn multi_preview_reuses_images_for_layout_changes_and_crops_fill() {
        crate::testing::drawing_backend();
        let app = crate::testing::window(1);
        app.window()
            .set_size(slint::LogicalSize::new(1000.0, 760.0));
        app.set_print_image_layout(1);
        app.set_print_open(true);
        crate::testing::settle(&app);
        crate::testing::settle(&app);
        crate::testing::settle(&app);

        let mut first = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(120, 40);
        for (index, pixel) in first
            .make_mut_bytes()
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .enumerate()
        {
            pixel.copy_from_slice(if (40..80).contains(&(index % 120)) {
                &[0, 255, 0]
            } else {
                &[255, 0, 0]
            });
        }
        let mut second = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(40, 40);
        for pixel in second.make_mut_bytes().as_chunks_mut::<3>().0 {
            pixel.copy_from_slice(&[0, 0, 255]);
        }
        app.set_print_preview_tiles(ModelRc::new(VecModel::from(vec![
            PrintTile {
                picture: slint::Image::from_rgb8(first),
                source_width: 120,
                source_height: 40,
                ..PrintTile::default()
            },
            PrintTile {
                picture: slint::Image::from_rgb8(second),
                source_width: 40,
                source_height: 40,
                ..PrintTile::default()
            },
        ])));
        update_multi_geometry(&app).unwrap();
        let original = app.get_print_preview_tiles().row_data(0).unwrap();
        let updates = Rc::new(std::cell::Cell::new(0));
        let requests = updates.clone();
        app.on_print_update_multi(move || requests.set(requests.get() + 1));
        install_multi_layout(
            &app,
            Arc::new(Mutex::new(MultiPreview {
                cached: Some(PreviewKey {
                    frames: Vec::new(),
                    monitor: display::MonitorProfile::Srgb,
                    proof: None,
                    bpc: false,
                }),
                generation: app.get_print_preview_generation(),
                ..MultiPreview::default()
            })),
        );
        for margin in [15.0, 20.0, 25.0, 30.0] {
            app.set_print_margin(margin);
            crate::testing::settle(&app);
        }
        let moved = app.get_print_preview_tiles().row_data(0).unwrap();
        assert_ne!(original.left, moved.left);
        assert_eq!(original.picture, moved.picture);
        assert_eq!(
            updates.get(),
            0,
            "layout changes must not request a develop"
        );

        app.set_print_image_fit("Fill".into());
        crate::testing::settle(&app);
        let cropped = app.get_print_preview_tiles().row_data(0).unwrap();
        assert!(cropped.crop_left > 0);
        assert!(cropped.crop_width < cropped.source_width);
        let shot = app.window().take_snapshot().expect("a drawing backend");
        let count = |rgb: [u8; 3]| {
            shot.as_bytes()
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[..3] == rgb)
                .count()
        };
        assert!(
            count([0, 255, 0]) > 10,
            "the middle of the cropped image is visible"
        );
        assert!(count([0, 0, 255]) > 10, "the second image is visible");
        assert_eq!(count([255, 0, 0]), 0, "the cropped image edges are hidden");
        assert_eq!(updates.get(), 0);
    }

    #[test]
    fn printer_preset_rename_and_new_preset_preserve_other_presets() {
        let app = crate::testing::window(1);
        let (state, _worker) = crate::testing::state_for(&app, Vec::new());
        let dir = crate::testing::scratch_dir("print-preset-rename");
        let file = dir.join("greycard-print-presets.json");
        state.borrow_mut().window.settings_file = Some(dir.join("settings.json"));
        let session = install_printers(&app, &state);
        session.lock().unwrap().ready = true;
        app.set_print_printer("Photo".into());

        app.set_print_preset_name("Matte".into());
        app.invoke_print_preset_save();
        app.set_print_preset_name("Fine art".into());
        app.invoke_print_preset_save();
        assert_eq!(
            print_printer::load_presets(&file).unwrap()[0].name,
            "Fine art"
        );
        assert_eq!(print_printer::load_presets(&file).unwrap().len(), 1);

        app.set_print_preset_index(0);
        app.invoke_print_preset_selected(0);
        assert!(app.get_print_preset_name().is_empty());
        app.set_print_preset_name("Glossy".into());
        app.invoke_print_preset_save();
        assert_eq!(print_printer::load_presets(&file).unwrap().len(), 2);

        app.set_print_preset_index(1);
        app.set_print_preset_name("Glossy".into());
        app.invoke_print_preset_save();
        assert!(app.get_print_preset_message().contains("already exists"));
        let presets = print_printer::load_presets(&file).unwrap();
        assert_eq!(
            presets.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            ["Fine art", "Glossy"]
        );

        print_printer::change_presets(&file, |presets| {
            presets.push(Preset {
                name: "External".into(),
                ..Preset::default()
            });
            Ok(())
        })
        .unwrap();
        app.set_print_preset_name("External".into());
        app.invoke_print_preset_save();
        assert!(app.get_print_preset_message().contains("already exists"));
        assert_eq!(print_printer::load_presets(&file).unwrap().len(), 3);

        print_printer::change_presets(&file, |presets| {
            presets.retain(|p| p.name == "Glossy");
            Ok(())
        })
        .unwrap();
        app.set_print_preset_name("Missing".into());
        app.invoke_print_preset_save();
        assert!(app.get_print_preset_message().contains("no longer exists"));
        assert_eq!(
            print_printer::load_presets(&file).unwrap()[0].name,
            "Glossy"
        );
        crate::testing::remove_dir_retry(&dir);
    }

    #[test]
    fn print_preset_line_edits_selects_and_refreshes() {
        use i_slint_backend_testing::ElementHandle;
        use slint::platform::Key;
        use std::cell::Cell;

        let app = crate::testing::window(1);
        app.window()
            .set_size(slint::LogicalSize::new(1100.0, 800.0));
        app.set_print_preset_names(strings(["New preset".into(), "Matte".into()]));
        app.set_print_preset_index(1);
        app.set_print_preset_name("Matte".into());
        app.set_print_open(true);
        let weak = app.as_weak();
        app.on_print_preset_selected(move |index| {
            if let Some(app) = weak.upgrade() {
                app.set_print_preset_name(if index == 0 { "" } else { "Matte" }.into());
            }
        });
        let saves = Rc::new(Cell::new(0));
        let seen = saves.clone();
        app.on_print_preset_save(move || seen.set(seen.get() + 1));
        let deletes = Rc::new(Cell::new(0));
        let seen = deletes.clone();
        app.on_print_preset_delete(move || seen.set(seen.get() + 1));
        let refreshes = Rc::new(Cell::new(0));
        let seen = refreshes.clone();
        app.on_print_refresh_printers(move || seen.set(seen.get() + 1));
        crate::testing::settle(&app);
        let find = |id| {
            ElementHandle::find_by_element_id(&app, id)
                .next()
                .unwrap_or_else(|| panic!("missing {id}"))
        };
        let field = find("PrintSheet::preset-name-field");
        let menu = find("PrintSheet::preset-menu");
        let save = find("PrintSheet::save-preset-button");
        let delete = find("PrintSheet::delete-preset-button");
        let printer = find("PrintSheet::printer-choice");
        let refresh = find("PrintSheet::refresh-printers-button");
        assert_eq!(field.absolute_position().y, save.absolute_position().y);
        assert_eq!(save.absolute_position().y, delete.absolute_position().y);
        assert!(delete.absolute_position().x > save.absolute_position().x);
        assert_eq!(printer.absolute_position().y, refresh.absolute_position().y);
        let at = field.absolute_position();
        crate::testing::click(&app, at.x + 30.0, at.y + field.size().height / 2.0);
        crate::testing::press(&app, "X");
        assert!(app.get_print_preset_name().contains('X'));
        assert_eq!(app.get_print_preset_name().replace('X', ""), "Matte");
        let at = save.absolute_position();
        crate::testing::click(
            &app,
            at.x + save.size().width / 2.0,
            at.y + save.size().height / 2.0,
        );
        assert_eq!(saves.get(), 1);
        let at = delete.absolute_position();
        crate::testing::click(
            &app,
            at.x + delete.size().width / 2.0,
            at.y + delete.size().height / 2.0,
        );
        assert_eq!(deletes.get(), 1);
        let before = refreshes.get();
        let at = refresh.absolute_position();
        crate::testing::click(
            &app,
            at.x + refresh.size().width / 2.0,
            at.y + refresh.size().height / 2.0,
        );
        assert_eq!(refreshes.get(), before + 1);
        let at = menu.absolute_position();
        crate::testing::click(
            &app,
            at.x + menu.size().width - 10.0,
            at.y + menu.size().height / 2.0,
        );
        crate::testing::press(&app, Key::Home);
        crate::testing::press(&app, Key::Return);
        assert_eq!(app.get_print_preset_index(), 0);
        assert!(app.get_print_preset_name().is_empty());
        let at = delete.absolute_position();
        crate::testing::click(
            &app,
            at.x + delete.size().width / 2.0,
            at.y + delete.size().height / 2.0,
        );
        assert_eq!(deletes.get(), 1, "no preset is selected");

        let at = field.absolute_position();
        crate::testing::click(&app, at.x + 30.0, at.y + field.size().height / 2.0);
        crate::testing::press_shift(&app, Key::Tab);
        crate::testing::press(&app, Key::DownArrow);
        crate::testing::press(&app, Key::End);
        crate::testing::press(&app, Key::Return);
        assert_eq!(app.get_print_preset_index(), 1);
        assert_eq!(app.get_print_preset_name(), "Matte");
    }

    #[test]
    fn printer_preset_saves_restores_and_confirms_replacement_and_deletion() {
        let app = crate::testing::window(1);
        let (state, _worker) = crate::testing::state_for(&app, Vec::new());
        let dir = crate::testing::scratch_dir("print-presets");
        let file = dir.join("greycard-print-presets.json");
        state.borrow_mut().window.settings_file = Some(dir.join("settings.json"));
        let session = install_printers(&app, &state);
        {
            let mut session = session.lock().unwrap();
            session.queues = vec!["Photo".into()];
            session.ready = true;
            session.options = vec![DriverOption {
                title: "Media type",
                keyword: "MediaType".into(),
                choices: vec![print_printer::Choice {
                    value: "FineArt".into(),
                    label: "Fine art".into(),
                    label_from_ppd: true,
                }],
                selected: String::new(),
            }];
        }
        app.set_print_printer("Photo".into());
        app.set_print_preset_name("Matte".into());
        app.set_print_proof_file("/profiles/matte.icc".into());
        app.set_print_proof_intent("Relative".into());
        app.set_print_proof_bpc(true);
        app.set_print_proof(true);
        app.invoke_print_preset_save();
        assert!(app.get_print_preset_message().contains("Choose a value"));
        assert!(!file.exists());
        app.invoke_print_driver_option_selected(0, "FineArt".into());
        crate::testing::settle(&app);
        app.invoke_print_preset_save();
        let saved = print_printer::load_presets(&file).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].settings[0].value, "FineArt");
        assert_eq!(saved[0].proof_file, "/profiles/matte.icc");
        assert_eq!(saved[0].black_point_compensation, Some(true));
        assert_eq!(app.get_print_preset_index(), 1);

        app.invoke_print_preset_save();
        assert!(app.get_print_preset_confirm());
        app.invoke_print_preset_delete();
        assert!(!app.get_print_preset_confirm());
        assert!(app.get_print_preset_delete_confirm());
        app.invoke_print_preset_save();
        assert!(!app.get_print_preset_delete_confirm());
        assert!(app.get_print_preset_confirm());
        app.invoke_print_preset_save();
        assert!(!app.get_print_preset_confirm());
        assert_eq!(print_printer::load_presets(&file).unwrap().len(), 1);

        session.lock().unwrap().queues.clear();
        app.set_print_proof(false);
        app.set_print_proof_bpc(false);
        app.set_print_proof_file("".into());
        app.invoke_print_preset_selected(1);
        assert!(app.get_print_proof());
        assert_eq!(app.get_print_proof_file(), "/profiles/matte.icc");
        assert_eq!(app.get_print_proof_intent(), "Relative");
        assert!(app.get_print_proof_bpc());
        assert!(app.get_print_printer_message().contains("not configured"));

        app.invoke_print_preset_delete();
        assert!(app.get_print_preset_delete_confirm());
        assert_eq!(print_printer::load_presets(&file).unwrap().len(), 1);
        app.invoke_print_preset_delete();
        assert!(print_printer::load_presets(&file).unwrap().is_empty());
        crate::testing::remove_dir_retry(&dir);
    }

    #[test]
    fn saved_driver_values_are_restored_only_if_still_offered() {
        let mut options = vec![DriverOption {
            title: "Media type",
            keyword: "MediaType".into(),
            choices: vec![print_printer::Choice {
                value: "FineArt".into(),
                label: "Fine art".into(),
                label_from_ppd: true,
            }],
            selected: String::new(),
        }];
        let saved = vec![
            Setting {
                keyword: "MediaType".into(),
                value: "FineArt".into(),
            },
            Setting {
                keyword: "InputSlot".into(),
                value: "Rear".into(),
            },
        ];
        assert_eq!(apply_saved(&mut options, &saved), vec![saved[1].clone()]);
        assert_eq!(options[0].selected, "FineArt");
        options[0].selected.clear();
        let removed = Setting {
            keyword: "MediaType".into(),
            value: "Removed".into(),
        };
        assert_eq!(
            apply_saved(&mut options, std::slice::from_ref(&removed)),
            vec![removed]
        );
        assert!(options[0].selected.is_empty());
    }

    fn sample_page(
        paper: i32,
        landscape: bool,
        mode: &str,
        margin: f32,
        width: i32,
        height: i32,
    ) -> PrintPage {
        super::page(
            paper,
            landscape,
            mode.into(),
            margin,
            180.0,
            180.0,
            width,
            height,
        )
    }

    #[test]
    fn print_page_matches_shared_layout_and_reports_invalid_input() {
        let page = sample_page(0, false, "Centered", 10.0, 6000, 4000);
        assert!(page.valid);
        assert_eq!(
            (page.width, page.height, page.image_width, page.image_height),
            (2480, 3508, 2244, 1496)
        );
        assert!(!sample_page(-1, false, "Centered", 10.0, 6000, 4000).valid);
        assert!(!sample_page(0, false, "Centered", 105.0, 6000, 4000).valid);
        let balanced = sample_page(0, false, "Balanced", 10.0, 6000, 4000);
        assert!(balanced.valid);
        assert_eq!(
            balanced.margin_details,
            "Margins: left 10.0, right 10.0, top 68.1, bottom 102.3 mm"
        );
        assert_eq!(
            (
                balanced.left,
                balanced.top,
                balanced.image_width,
                balanced.image_height
            ),
            (118, 804, 2244, 1496)
        );
        let exact = sample_page(0, false, "Balanced", 10.0, 2244, 3213);
        assert!(exact.valid);
        let portrait = sample_page(0, true, "Balanced", 25.7, 4000, 6000);
        assert!(portrait.valid);
        assert_eq!(
            (
                portrait.left,
                portrait.top,
                portrait.image_width,
                portrait.image_height
            ),
            (1130, 304, 1248, 1872)
        );
        assert!(!sample_page(0, false, "Unknown", 10.0, 6000, 4000).valid);
    }

    #[test]
    fn image_size_and_estimated_source_resolution_follow_the_layout() {
        let large = sample_page(0, false, "Centered", 10.0, 6000, 4000);
        assert_eq!(
            large.image_details,
            "Image 190.0 x 126.7 mm; estimated source 802 ppi"
        );
        assert!(!large.resolution_low);
        let small = sample_page(0, false, "Centered", 10.0, 600, 400);
        assert_eq!(
            small.image_details,
            "Image 190.0 x 126.7 mm; estimated source 80 ppi (below 300 ppi)"
        );
        assert!(small.resolution_low);
        let below = sample_page(0, false, "Centered", 10.0, 2236, 1491);
        let above = sample_page(0, false, "Centered", 10.0, 2238, 1492);
        assert!(below.resolution_low);
        assert!(!above.resolution_low);
        let a3 = sample_page(1, false, "Centered", 10.0, 6000, 4000);
        assert_ne!(large.image_details, a3.image_details);
    }

    #[test]
    fn passe_partout_reports_the_opening_and_refuses_an_oversized_one() {
        let result = super::page(
            0,
            false,
            "Passe-Partout".into(),
            10.0,
            100.0,
            150.0,
            6000,
            4000,
        );
        assert!(result.valid);
        assert_eq!(
            (
                result.opening_left,
                result.opening_top,
                result.opening_width,
                result.opening_height
            ),
            (649, 868, 1181, 1772)
        );
        assert_eq!(
            (
                result.left,
                result.top,
                result.image_width,
                result.image_height
            ),
            (649, 1360, 1181, 787)
        );
        let invalid = super::page(
            0,
            false,
            "Passe-Partout".into(),
            10.0,
            211.0,
            150.0,
            6000,
            4000,
        );
        assert!(!invalid.valid);
        assert!(invalid.problem.contains("opening"));
    }

    #[test]
    fn edited_preview_uses_the_crop_and_edit_not_the_viewport_zoom_or_overlays() {
        use greycard_edit::geometry::Frame;
        let Some((device, queue)) = greycard_viewport::testing::device("print preview") else {
            return;
        };
        let image = greycard_core::image::WorkingImage {
            width: 128,
            height: 64,
            data: (0..128 * 64)
                .flat_map(|i| {
                    let v = if i % 128 < 64 { 0.01 } else { 0.1 };
                    [v, v, v]
                })
                .collect(),
        };
        let mut renderer = crate::render::Renderer::new(&device, &queue);
        renderer.upload(&greycard_render::halves::Halves::from_image(&image, None));
        let mut view = crate::render::View::blank();
        view.plane = (128.0, 64.0);
        view.frame_size = (128.0, 64.0);
        view.zoom = 3.0;
        view.center = (10.0, 10.0);
        view.warn = crate::render::Warn {
            shadows: true,
            highlights: true,
        };
        view.peaking = Some([1.0, 0.0, 0.0]);
        let full = Frame {
            origin: (0.0, 0.0),
            size: (128.0, 64.0),
        };
        let cropped = Frame {
            origin: (64.0, 0.0),
            size: (64.0, 64.0),
        };
        let mut render = |view: &crate::render::View, frame| {
            let (preview, w, h) = preview_view(view, frame, false);
            assert_eq!(preview.warn, Default::default());
            assert!(preview.peaking.is_none());
            let texture = renderer.render(w, h, &preview).0;
            renderer.read_back(&texture).unwrap()
        };
        let full = render(&view, full);
        let cropped_image = render(&view, cropped);
        let dark = full.get_pixel(64, 128)[0];
        let cropped_value = cropped_image.get_pixel(128, 256)[0];
        assert!(
            cropped_value > dark + 20,
            "the crop must exclude the dark half"
        );
        view.light.exposure = 1.0;
        let brighter = render(&view, cropped);
        assert!(
            brighter.get_pixel(128, 256)[0] > cropped_value,
            "the preview must include the current exposure"
        );
    }

    #[test]
    fn print_proof_uses_the_selected_file_intent_and_gamut_warning() {
        let app = crate::testing::window(1);
        let monitor = display::MonitorProfile::Srgb;
        app.set_proofing(true);
        app.set_proof_profile("Adobe RGB".into());
        app.set_export_space("Display P3".into());
        let plain = preview_lut(&app, &monitor).unwrap();
        let expected = display::Lut3d::build(Space::AdobeRgb, &monitor, None).unwrap();
        assert_eq!(plain.rgb, expected.rgb);
        assert!(plain.warn.is_empty());

        app.set_print_proof(true);
        assert!(
            preview_lut(&app, &monitor)
                .err()
                .unwrap()
                .to_string()
                .contains("Choose an ICC")
        );
        let file =
            std::env::temp_dir().join(format!("greycard-print-proof-{}.icc", std::process::id()));
        std::fs::write(&file, b"not an ICC profile").unwrap();
        app.set_print_proof_file(file.to_string_lossy().as_ref().into());
        assert!(preview_lut(&app, &monitor).is_err());
        std::fs::write(&file, Space::Srgb.icc().unwrap()).unwrap();

        for (name, intent, bpc, warn) in [
            ("Perceptual", display::ProofIntent::Perceptual, false, false),
            ("Relative", display::ProofIntent::Relative, true, true),
            ("Saturation", display::ProofIntent::Saturation, true, false),
            ("Absolute", display::ProofIntent::Absolute, false, true),
        ] {
            app.set_print_proof_intent(name.into());
            app.set_print_proof_bpc(bpc);
            app.set_print_proof_gamut(warn);
            let actual = preview_lut(&app, &monitor).unwrap();
            let expected = display::Lut3d::build_with_bpc(
                Space::AdobeRgb,
                &monitor,
                Some(&display::Proof {
                    profile: display::ProofProfile::File(file.clone()),
                    intent,
                    warn,
                }),
                bpc,
            )
            .unwrap();
            assert_eq!(actual.rgb, expected.rgb);
            assert_eq!(actual.warn, expected.warn);
            assert_eq!(!actual.warn.is_empty(), warn);
        }
        app.set_print_proof_intent("Unknown".into());
        assert!(preview_lut(&app, &monitor).is_err());
        std::fs::remove_file(file).unwrap();
        assert!(preview_lut(&app, &monitor).is_err());
        app.set_print_proof(false);
        assert_eq!(preview_lut(&app, &monitor).unwrap().rgb, plain.rgb);
        assert!(app.get_proofing());
        assert_eq!(app.get_proof_profile(), "Adobe RGB");
        assert_eq!(app.get_export_space(), "Display P3");
    }

    #[test]
    fn changing_print_proof_settings_invalidates_the_preview() {
        let app = crate::testing::window(1);
        crate::testing::settle(&app);
        for change in 0..5 {
            app.set_print_preview_ready(true);
            app.set_print_preview_problem("previous error".into());
            match change {
                0 => app.set_print_proof(true),
                1 => app.set_print_proof_file("/tmp/profile.icc".into()),
                2 => app.set_print_proof_intent("Relative".into()),
                3 => app.set_print_proof_gamut(true),
                4 => app.set_print_proof_bpc(true),
                _ => unreachable!(),
            }
            crate::testing::settle(&app);
            assert!(!app.get_print_preview_ready(), "change {change}");
            assert!(
                app.get_print_preview_problem().is_empty(),
                "change {change}"
            );
        }
    }

    #[test]
    fn print_sheet_escape_closes_it_without_changing_selection_or_export_settings() {
        let app = crate::testing::window(2);
        let steps = Rc::new(std::cell::Cell::new(0));
        let seen = steps.clone();
        app.on_step(move |_, _| seen.set(seen.get() + 1));
        app.on_print_page(page);
        app.set_selected(0);
        app.set_frame_width(6000);
        app.set_frame_height(4000);
        app.set_export_format("JPEG".into());
        app.set_print_open(true);
        assert!(app.invoke_sheet_open());
        crate::testing::press(&app, slint::platform::Key::RightArrow);
        assert_eq!(steps.get(), 0, "the sheet blocks background navigation");
        crate::testing::press(&app, slint::platform::Key::Escape);
        assert!(!app.get_print_open());
        assert_eq!(app.get_selected(), 0);
        assert_eq!(app.get_export_format(), "JPEG");
        crate::testing::press(&app, slint::platform::Key::RightArrow);
        assert_eq!(steps.get(), 1, "closing the sheet restores navigation");
        app.set_print_open(true);
        app.set_print_choosing(true);
        crate::testing::press(&app, slint::platform::Key::Escape);
        assert!(
            app.get_print_open(),
            "the folder chooser still owns the request"
        );
        app.set_print_choosing(false);
        app.set_print_profile_choosing(true);
        crate::testing::press(&app, slint::platform::Key::Escape);
        assert!(
            app.get_print_open(),
            "the profile chooser still owns the request"
        );
    }

    #[test]
    fn preview_keeps_portrait_image_edges_and_circle_in_both_orientations() {
        crate::testing::drawing_backend();
        let app = crate::testing::window(1);
        app.window()
            .set_size(slint::LogicalSize::new(1000.0, 760.0));
        app.on_print_page(page);
        let mut picture = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(120, 180);
        for (i, pixel) in picture
            .make_mut_bytes()
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .enumerate()
        {
            let (x, y) = ((i % 120) as i32, (i / 120) as i32);
            let color = if y < 20 {
                [0, 255, 0]
            } else if y >= 160 {
                [0, 0, 255]
            } else if (x - 60).pow(2) + (y - 90).pow(2) < 25_i32.pow(2) {
                [255, 0, 0]
            } else {
                [40, 40, 40]
            };
            pixel.copy_from_slice(&color);
        }
        app.set_print_picture(slint::Image::from_rgb8(picture));
        app.set_print_open(true);
        app.set_frame_width(4000);
        app.set_frame_height(6000);
        crate::testing::settle(&app);
        let waiting = app.window().take_snapshot().expect("a drawing backend");
        assert!(
            !waiting
                .as_bytes()
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[0] < 15 && p[1] > 240 && p[2] < 15),
            "an old picture is hidden while the preview is being prepared"
        );
        app.set_print_preview_ready(true);
        for (frame_width, frame_height) in [(4000, 6000), (6000, 4000)] {
            app.set_frame_width(frame_width);
            app.set_frame_height(frame_height);
            for mode in ["Centered", "Balanced", "Passe-Partout"] {
                for orientation in ["Portrait", "Landscape"] {
                    app.set_print_mode(mode.into());
                    app.set_print_orientation(orientation.into());
                    crate::testing::settle(&app);
                    let shot = app.window().take_snapshot().expect("a drawing backend");
                    let mut red_bounds = (u32::MAX, u32::MAX, 0, 0);
                    let (mut green, mut blue) = (0, 0);
                    for (i, pixel) in shot.as_bytes().as_chunks::<4>().0.iter().enumerate() {
                        if pixel[0] > 240 && pixel[1] < 15 && pixel[2] < 15 {
                            let (x, y) = (i as u32 % shot.width(), i as u32 / shot.width());
                            red_bounds.0 = red_bounds.0.min(x);
                            red_bounds.1 = red_bounds.1.min(y);
                            red_bounds.2 = red_bounds.2.max(x);
                            red_bounds.3 = red_bounds.3.max(y);
                        }
                        green += usize::from(pixel[0] < 15 && pixel[1] > 240 && pixel[2] < 15);
                        blue += usize::from(pixel[0] < 15 && pixel[1] < 15 && pixel[2] > 240);
                    }
                    assert!(
                        green > 10 && blue > 10,
                        "{mode} {orientation}: both edges must be visible"
                    );
                    assert!(
                        red_bounds.0 != u32::MAX,
                        "{mode} {orientation}: circle missing"
                    );
                    let width = red_bounds.2 - red_bounds.0 + 1;
                    let height = red_bounds.3 - red_bounds.1 + 1;
                    assert!(
                        width.abs_diff(height) <= 2,
                        "{mode} {orientation}: circle is {width} x {height}"
                    );
                }
            }
        }
    }
}
