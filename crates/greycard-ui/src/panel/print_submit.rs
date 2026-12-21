//! Preparing and submitting a print job without changing queue defaults.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use greycard_render::export::Space;
use greycard_render::print::Paper;
use lcms2::{
    ColorSpaceSignature, Flags, Intent, PixelFormat, Profile, ProfileClassSignature, Transform,
};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};
use slint::ComponentHandle;

use super::print_printer::{self, Choice, DriverKind, DriverOption, Setting};
use crate::{App, queue};

#[derive(Clone)]
pub(crate) enum Color {
    Printer,
    Calibrate,
    Application {
        profile: PathBuf,
        intent: String,
        bpc: bool,
    },
}

pub(crate) struct Options {
    pub queue: String,
    pub settings: Vec<Setting>,
    pub paper: String,
    pub landscape: bool,
    pub color: Color,
}

pub(crate) struct PendingJob {
    pub set: Arc<queue::Set>,
    pub directory: tempfile::TempDir,
    pub options: Options,
    pub driver: DriverKind,
    pub paths: Vec<Option<PathBuf>>,
    pub incomplete: Option<String>,
}

pub(super) fn off(choice: &str) -> bool {
    let label = choice.to_ascii_lowercase();
    (label == "off" || label.starts_with("off ") || label.starts_with("off ("))
        || label.contains("no color adjustment")
        || label.contains("no color correction")
}

pub(super) fn calibration_off(choice: &Choice) -> bool {
    choice.label_from_ppd && off(&choice.label)
}

pub(super) fn calibration_selected(options: &[DriverOption]) -> bool {
    options
        .iter()
        .find(|option| option.title == "Driver color")
        .and_then(|option| {
            option
                .choices
                .iter()
                .find(|choice| choice.value == option.selected)
        })
        .is_some_and(calibration_off)
}

pub(super) fn application_managed(available: &[DriverOption]) -> Result<bool> {
    let Some(option) = available
        .iter()
        .find(|option| option.title == "Driver color" && !option.choices.is_empty())
    else {
        return Ok(false);
    };
    let choice = option
        .choices
        .iter()
        .find(|choice| choice.value == option.selected)
        .context("Choose a driver color setting")?;
    if off(&choice.label) {
        return Ok(true);
    }
    ensure!(
        choice.label_from_ppd,
        "Cannot determine whether the driver color setting is off because its label is unavailable"
    );
    Ok(false)
}

pub(super) fn check_options(options: &Options, available: &[DriverOption]) -> Result<()> {
    for option in available.iter().filter(|option| !option.choices.is_empty()) {
        ensure!(
            options
                .settings
                .iter()
                .any(|setting| setting.keyword == option.keyword),
            "Choose a value for {}",
            option.title
        );
    }
    for selected in &options.settings {
        let option = available
            .iter()
            .find(|option| option.keyword == selected.keyword)
            .with_context(|| format!("Driver option {} is unavailable", selected.keyword))?;
        ensure!(
            option
                .choices
                .iter()
                .any(|choice| choice.value == selected.value),
            "Driver choice {} is unavailable for {}",
            selected.value,
            option.title
        );
        ensure!(
            selected.keyword.chars().all(safe_option_char)
                && selected.value.chars().all(safe_option_char),
            "Driver option contains unsupported characters"
        );
    }
    let color = available
        .iter()
        .find(|option| option.title == "Driver color");
    let selected_color = color.and_then(|option| {
        let value = options
            .settings
            .iter()
            .find(|setting| setting.keyword == option.keyword)?;
        option
            .choices
            .iter()
            .find(|choice| choice.value == value.value)
    });
    match &options.color {
        Color::Application { .. } => ensure!(
            selected_color.is_some_and(|choice| off(&choice.label)),
            "Application-managed color requires driver color to be off"
        ),
        Color::Calibrate => ensure!(
            selected_color.is_some_and(calibration_off),
            "Calibration requires a confirmed driver color off choice"
        ),
        Color::Printer => ensure!(
            !selected_color.is_some_and(|choice| off(&choice.label)),
            "Choose a printer-managed driver color setting, not off"
        ),
    }
    Ok(())
}

fn safe_option_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')
}

fn transform(color: &Color) -> Result<Option<Transform<[u16; 3], [u16; 3]>>> {
    let Color::Application {
        profile,
        intent,
        bpc,
    } = color
    else {
        return Ok(None);
    };
    let source = Profile::new_icc(&Space::AdobeRgb.icc()?).context("opening Adobe RGB profile")?;
    let output = Profile::new_file(profile)
        .with_context(|| format!("opening printer profile {}", profile.display()))?;
    ensure!(
        output.color_space() == ColorSpaceSignature::RgbData,
        "The printer profile must have RGB device coordinates"
    );
    ensure!(
        output.device_class() == ProfileClassSignature::OutputClass,
        "Choose a printer output ICC profile"
    );
    let intent = match intent.as_str() {
        "Perceptual" => Intent::Perceptual,
        "Relative" => Intent::RelativeColorimetric,
        "Saturation" => Intent::Saturation,
        "Absolute" => Intent::AbsoluteColorimetric,
        _ => bail!("Unknown rendering intent: {intent}"),
    };
    let flags = if *bpc {
        Flags::BLACKPOINT_COMPENSATION
    } else {
        Flags::default()
    };
    Ok(Some(
        Transform::new_flags(
            &source,
            PixelFormat::RGB_16,
            &output,
            PixelFormat::RGB_16,
            intent,
            flags,
        )
        .context("building printer color transform")?,
    ))
}

pub(crate) fn validate(options: &Options, expected_driver: DriverKind) -> Result<bool> {
    ensure!(!options.queue.is_empty(), "Choose a printer");
    ensure!(
        print_printer::queues()?.contains(&options.queue),
        "The printer queue is unavailable"
    );
    let (available, _, driver) = print_printer::capabilities(&options.queue)?;
    if driver != expected_driver {
        return Ok(true);
    }
    check_options(options, &available)?;
    ensure!(
        print_printer::paper_supported(&options.queue, &options.paper)?,
        "The printer does not report support for {}",
        options.paper
    );
    transform(&options.color)?;
    Ok(false)
}

fn make_pdf(
    source: &Path,
    destination: &Path,
    options: &Options,
    transform: Option<&Transform<[u16; 3], [u16; 3]>>,
) -> Result<()> {
    let image = image::ImageReader::open(source)
        .with_context(|| format!("opening {}", source.display()))?
        .decode()
        .with_context(|| format!("reading {}", source.display()))?;
    let image::DynamicImage::ImageRgb16(image) = image else {
        bail!("The prepared print page is not a 16-bit RGB TIFF");
    };
    let (width, height) = image.dimensions();
    let mut pixels = image.into_raw();
    if let Some(transform) = transform {
        transform.transform_in_place(bytemuck::cast_slice_mut(&mut pixels));
    }

    let mut compressor = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    for chunk in pixels.chunks(8192) {
        let bytes: Vec<u8> = chunk
            .iter()
            .flat_map(|sample| sample.to_be_bytes())
            .collect();
        compressor
            .write_all(&bytes)
            .context("compressing print page")?;
    }
    let compressed = compressor.finish().context("compressing print page")?;
    drop(pixels);

    let paper = Paper::ALL
        .into_iter()
        .find(|paper| paper.name() == options.paper)
        .context("Unsupported print paper")?;
    let (width_mm, height_mm) = paper.millimeters();
    let (width_mm, height_mm) = if options.landscape {
        (height_mm, width_mm)
    } else {
        (width_mm, height_mm)
    };
    let width_pt = (width_mm * 72.0 / 25.4) as f32;
    let height_pt = (height_mm * 72.0 / 25.4) as f32;
    let mut pdf = Pdf::new();
    let catalog = Ref::new(1);
    let pages = Ref::new(2);
    let page = Ref::new(3);
    let image = Ref::new(4);
    let content = Ref::new(5);
    let profile = Ref::new(6);
    let image_name = Name(b"PageImage");
    pdf.catalog(catalog).pages(pages);
    pdf.pages(pages).kids([page]).count(1);
    let mut page_writer = pdf.page(page);
    page_writer
        .parent(pages)
        .media_box(Rect::new(0.0, 0.0, width_pt, height_pt));
    page_writer.contents(content);
    page_writer.resources().x_objects().pair(image_name, image);
    page_writer.finish();
    let mut image_writer = pdf.image_xobject(image, &compressed);
    image_writer
        .width(i32::try_from(width)?)
        .height(i32::try_from(height)?);
    image_writer
        .bits_per_component(16)
        .filter(Filter::FlateDecode);
    if matches!(options.color, Color::Printer) {
        image_writer.color_space().icc_based(profile);
    } else {
        image_writer.color_space().device_rgb();
    }
    image_writer.finish();
    if matches!(options.color, Color::Printer) {
        pdf.icc_profile(profile, &Space::AdobeRgb.icc()?).n(3);
    }
    let mut draw = Content::new();
    draw.save_state()
        .transform([width_pt, 0.0, 0.0, height_pt, 0.0, 0.0]);
    draw.x_object(image_name).restore_state();
    pdf.stream(content, &draw.finish());
    std::fs::write(destination, pdf.finish()).context("writing print PDF")
}

fn job_id(output: &str, queue: &str) -> Result<String> {
    let id = output
        .lines()
        .find_map(|line| line.strip_prefix("request id is "))
        .and_then(|line| line.split_whitespace().next())
        .context("The print command returned no job ID. Check the print queue before retrying")?;
    let number = id
        .strip_prefix(queue)
        .and_then(|suffix| suffix.strip_prefix('-'))
        .context("Unexpected print job ID. Check the print queue before retrying")?;
    ensure!(
        !number.is_empty() && number.bytes().all(|c| c.is_ascii_digit()),
        "Unexpected print job ID. Check the print queue before retrying"
    );
    Ok(id.to_owned())
}

fn submission_command(options: &Options, paths: &[PathBuf]) -> Command {
    let mut command = Command::new("/usr/bin/lp");
    command.env("LC_ALL", "C").arg("-d").arg(&options.queue);
    command.arg("-t").arg("greycard print");
    command.arg("-o").arg(format!("PageSize={}", options.paper));
    command.arg("-o").arg(format!(
        "orientation-requested={}",
        if options.landscape { 4 } else { 3 }
    ));
    for setting in &options.settings {
        command
            .arg("-o")
            .arg(format!("{}={}", setting.keyword, setting.value));
    }
    command.arg("--").args(paths);
    command
}

fn submit(job: &PendingJob) -> Result<String> {
    ensure!(
        !validate(&job.options, job.driver)?,
        "The printer driver changed during preparation. Review it and try again"
    );
    let transform = transform(&job.options.color)?;
    let mut paths = Vec::with_capacity(job.paths.len());
    for (index, path) in job.paths.iter().enumerate() {
        let source = path.as_ref().context("A print page is missing")?;
        let converted = job.directory.path().join(format!("page-{}.pdf", index + 1));
        make_pdf(source, &converted, &job.options, transform.as_ref())?;
        paths.push(converted);
    }
    let output = submission_command(&job.options, &paths)
        .output()
        .context("starting lp")?;
    ensure!(
        output.status.success(),
        "Print submission failed: {}. Check the print queue before retrying",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    job_id(&String::from_utf8_lossy(&output.stdout), &job.options.queue)
}

pub(crate) fn finish(app: &App, job: PendingJob, tally: &queue::Tally) {
    if job.set.is_canceled() || tally.canceled != 0 {
        app.set_status("Print canceled; nothing was submitted.".into());
        return;
    }
    if let Some(detail) = job
        .incomplete
        .as_ref()
        .or_else(|| tally.failed.first().map(|(_, detail)| detail))
    {
        app.set_status(format!("Print not submitted: {detail}").into());
        return;
    }
    if tally.exported != job.set.total
        || tally.skipped != 0
        || job.paths.iter().any(Option::is_none)
    {
        app.set_status("Print not submitted: a page could not be prepared.".into());
        return;
    }
    app.set_print_submitting(true);
    app.set_status("Submitting print job...".into());
    let weak = app.as_weak();
    std::thread::spawn(move || {
        let result = submit(&job);
        let cleanup = job.directory.close();
        if let Err(e) = slint::invoke_from_event_loop(move || {
            if let Some(app) = weak.upgrade() {
                app.set_print_submitting(false);
                let cleanup = cleanup
                    .err()
                    .map(|error| {
                        tracing::warn!("removing temporary print pages: {error}");
                        format!(" Temporary print files could not be removed: {error}")
                    })
                    .unwrap_or_default();
                match result {
                    Ok(id) => app.set_status(format!("Print submitted: {id}.{cleanup}").into()),
                    Err(error) => {
                        tracing::warn!("print submission: {error:#}");
                        app.set_status(format!("Print: {error:#}.{cleanup}").into());
                    }
                }
            }
        }) {
            tracing::warn!("print submission could not reach the UI: {e}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::print_printer::Choice;
    use greycard_render::export::{self, Format, Origin, Pixels, Rendered, Settings};
    use std::io::Read;

    fn driver() -> Vec<DriverOption> {
        vec![DriverOption {
            title: "Driver color",
            keyword: "EPIJ_CMat".into(),
            selected: "Off".into(),
            choices: vec![
                Choice {
                    value: "Off".into(),
                    label: "Off (No Color Adjustment)".into(),
                    label_from_ppd: true,
                },
                Choice {
                    value: "Auto".into(),
                    label: "Automatic".into(),
                    label_from_ppd: true,
                },
            ],
        }]
    }

    fn options(color: Color, value: &str) -> Options {
        Options {
            queue: "test".into(),
            settings: vec![Setting {
                keyword: "EPIJ_CMat".into(),
                value: value.into(),
            }],
            paper: "A4".into(),
            landscape: false,
            color,
        }
    }

    #[test]
    fn calibration_and_color_modes_require_the_correct_current_driver_choice() {
        let application = || Color::Application {
            profile: "printer.icc".into(),
            intent: "Relative".into(),
            bpc: true,
        };
        assert!(check_options(&options(application(), "Off"), &driver()).is_ok());
        assert!(check_options(&options(application(), "Auto"), &driver()).is_err());
        assert!(check_options(&options(application(), "Off"), &[]).is_err());
        assert!(check_options(&options(Color::Printer, "Off"), &driver()).is_err());
        assert!(check_options(&options(Color::Printer, "Auto"), &driver()).is_ok());
        assert!(check_options(&options(Color::Calibrate, "Off"), &driver()).is_ok());
        assert!(check_options(&options(Color::Calibrate, "Auto"), &driver()).is_err());
        let mut unconfirmed = driver();
        unconfirmed[0].choices[0].label_from_ppd = false;
        assert!(check_options(&options(Color::Calibrate, "Off"), &unconfirmed).is_err());
        let mut changed = driver();
        changed[0].choices.retain(|choice| choice.value != "Off");
        assert!(check_options(&options(application(), "Off"), &changed).is_err());
        assert!(!off("Office color"));
    }

    #[test]
    fn driver_color_selects_application_management_only_when_off() {
        let mut options = driver();
        assert!(application_managed(&options).unwrap());
        options[0].selected = "Auto".into();
        assert!(!application_managed(&options).unwrap());
        options[0].choices[1].label_from_ppd = false;
        assert!(application_managed(&options).is_err());
        options[0].selected.clear();
        assert!(application_managed(&options).is_err());
        assert!(!application_managed(&[]).unwrap());
    }

    #[test]
    fn job_id_must_identify_the_selected_queue() {
        assert_eq!(
            job_id("request id is photo-123 (2 file(s))\n", "photo").unwrap(),
            "photo-123"
        );
        assert!(job_id("request id is another-123 (1 file(s))", "photo").is_err());
        assert!(job_id("unexpected output", "photo").is_err());
    }

    #[test]
    fn submission_passes_settings_and_all_pages_as_separate_arguments() {
        let mut options = options(Color::Printer, "Auto");
        options.landscape = true;
        let command = submission_command(
            &options,
            &[
                PathBuf::from("/tmp/page one.pdf"),
                PathBuf::from("/tmp/page-two.pdf"),
            ],
        );
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            [
                "-d",
                "test",
                "-t",
                "greycard print",
                "-o",
                "PageSize=A4",
                "-o",
                "orientation-requested=4",
                "-o",
                "EPIJ_CMat=Auto",
                "--",
                "/tmp/page one.pdf",
                "/tmp/page-two.pdf",
            ]
        );
    }

    #[test]
    fn calibration_pdf_and_other_modes_keep_16_bit_color_and_apply_only_the_chosen_transform() {
        let dir = tempfile::tempdir().unwrap();
        let profile_path = dir.path().join("printer.icc");
        let mut profile = Profile::new_srgb();
        profile.set_device_class(ProfileClassSignature::OutputClass);
        std::fs::write(&profile_path, profile.icc().unwrap()).unwrap();
        let mode = Color::Application {
            profile: profile_path,
            intent: "Relative".into(),
            bpc: false,
        };
        let transform = transform(&mode).unwrap().unwrap();
        let source = dir.path().join("source.tif");
        let device = dir.path().join("device.pdf");
        let managed = dir.path().join("managed.pdf");
        let calibration = dir.path().join("calibration.pdf");
        let rendered = Rendered {
            width: 2,
            height: 1,
            pixels: Pixels::Sixteen(vec![40000, 20000, 10000, 1000, 30000, 5000]),
            picture: None,
        };
        let settings = Settings {
            format: Format::Tiff,
            space: Space::AdobeRgb.into(),
            ..Settings::default()
        };
        export::write(&rendered, &settings, &source, None, &Origin::default()).unwrap();
        make_pdf(&source, &device, &options(mode, "Off"), Some(&transform)).unwrap();
        make_pdf(&source, &managed, &options(Color::Printer, "Auto"), None).unwrap();
        make_pdf(
            &source,
            &calibration,
            &options(Color::Calibrate, "Off"),
            None,
        )
        .unwrap();

        fn pixels(path: &Path) -> (String, Vec<u16>) {
            let pdf = std::fs::read(path).unwrap();
            let marker = b"/Filter /FlateDecode";
            let at = pdf
                .windows(marker.len())
                .position(|part| part == marker)
                .unwrap();
            let stream = b"stream\n";
            let start = at
                + pdf[at..]
                    .windows(stream.len())
                    .position(|part| part == stream)
                    .unwrap()
                + stream.len();
            let mut raw = Vec::new();
            flate2::read::ZlibDecoder::new(&pdf[start..])
                .read_to_end(&mut raw)
                .unwrap();
            let pixels = raw
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| u16::from_be_bytes([p[0], p[1]]))
                .collect();
            (String::from_utf8_lossy(&pdf).into_owned(), pixels)
        }
        let (device_pdf, device_pixels) = pixels(&device);
        let (managed_pdf, managed_pixels) = pixels(&managed);
        let (calibration_pdf, calibration_pixels) = pixels(&calibration);
        let original = vec![40000, 20000, 10000, 1000, 30000, 5000];
        assert_ne!(device_pixels, original);
        assert_eq!(managed_pixels, original);
        assert_eq!(calibration_pixels, original);
        assert!(device_pdf.contains("/DeviceRGB"));
        assert!(managed_pdf.contains("/ICCBased"));
        assert!(calibration_pdf.contains("/DeviceRGB"));
        assert!(!calibration_pdf.contains("/ICCBased"));
        assert!(device_pdf.contains("/BitsPerComponent 16"));
        assert!(managed_pdf.contains("/BitsPerComponent 16"));
        let media = managed_pdf
            .split("/MediaBox [")
            .nth(1)
            .unwrap()
            .split(']')
            .next()
            .unwrap();
        let dimensions: Vec<f32> = media
            .split_whitespace()
            .map(|value| value.parse().unwrap())
            .collect();
        assert_eq!(dimensions.len(), 4);
        assert!((dimensions[2] - 210.0 * 72.0 / 25.4).abs() < 0.01);
        assert!((dimensions[3] - 297.0 * 72.0 / 25.4).abs() < 0.01);
    }
}
