//! Local CUPS queue and driver choices for the print sheet.

use std::path::{Component, Path};
use std::process::Command;
use std::{fs, io::Write};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::tr;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preset {
    pub name: String,
    pub queue: String,
    pub settings: Vec<Setting>,
    pub proof_file: String,
    pub proof: bool,
    pub intent: String,
    pub black_point_compensation: Option<bool>,
    pub gamut: bool,
    pub color_mode: String,
    pub calibration: bool,
}

impl Preset {
    pub(super) fn black_point_compensation(&self) -> bool {
        self.black_point_compensation
            .unwrap_or(self.intent == "Relative")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Setting {
    pub keyword: String,
    pub value: String,
}

pub(crate) fn load_presets(path: &Path) -> Result<Vec<Preset>> {
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    serde_json::from_slice(&data).with_context(|| format!("reading {}", path.display()))
}

pub(crate) fn change_presets(
    path: &Path,
    change: impl FnOnce(&mut Vec<Preset>) -> Result<()>,
) -> Result<Vec<Preset>> {
    let mut presets = load_presets(path)?;
    change(&mut presets)?;
    let data = serde_json::to_vec_pretty(&presets).context("encoding printer presets")?;
    let parent = path.parent().context("printer preset file has no parent")?;
    fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .with_context(|| format!("creating {}", temporary.display()))?;
    let result = file
        .write_all(&data)
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&temporary, path));
    if let Err(e) = result {
        if let Err(cleanup) = fs::remove_file(&temporary) {
            tracing::warn!("removing {}: {cleanup}", temporary.display());
        }
        return Err(e).with_context(|| format!("saving {}", path.display()));
    }
    Ok(presets)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    pub value: String,
    pub label: String,
    pub label_from_ppd: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DriverOption {
    pub title: &'static str,
    pub keyword: String,
    pub choices: Vec<Choice>,
    pub selected: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DriverKind {
    AirPrint,
    NonAirPrint,
    #[default]
    Unknown,
}

impl DriverKind {
    pub(crate) fn warning(self) -> String {
        match self {
            Self::AirPrint => {
                tr!(
                    "This queue uses AirPrint, which may limit print quality. For best results, install and select the printer manufacturer's driver."
                )
            }
            Self::Unknown => {
                tr!(
                    "Cannot determine whether this queue uses AirPrint. For best print quality, check that it uses the printer manufacturer's driver."
                )
            }
            Self::NonAirPrint => String::new(),
        }
    }
}

const OPTIONS: &[(&str, &[&str])] = &[
    ("Media type", &["EPIJ_Medi", "MediaType"]),
    ("Paper feed", &["EPIJ_FdSo", "InputSlot"]),
    (
        "Quality",
        &["EPIJ_Qual", "cupsPrintQuality", "PrintQuality"],
    ),
    ("Black ink", &["EPIJ_SelBKInk"]),
    ("Color mode", &["ColorModel"]),
    ("Driver color", &["EPIJ_CMat"]),
];

pub(super) fn command(program: &str, args: &[&str]) -> Result<String> {
    let output = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .with_context(|| format!("starting {program}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        bail!("{program}: {}", detail.trim());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(crate) fn queues() -> Result<Vec<String>> {
    let output = command("/usr/bin/lpstat", &["-a"])?;
    Ok(output
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect())
}

pub(crate) fn capabilities(queue: &str) -> Result<(Vec<DriverOption>, bool, DriverKind)> {
    let mut parts = Path::new(queue).components();
    if !matches!(parts.next(), Some(Component::Normal(_))) || parts.next().is_some() {
        bail!("Invalid printer queue name");
    }
    let output = command("/usr/bin/lpoptions", &["-p", queue, "-l"])?;
    let path = Path::new("/etc/cups/ppd").join(format!("{queue}.ppd"));
    let ppd = match std::fs::read(&path) {
        Ok(ppd) => Some(ppd),
        Err(error) => {
            tracing::warn!("reading printer driver {}: {error}", path.display());
            None
        }
    };
    let ppd = ppd.as_deref().map(String::from_utf8_lossy);
    let (options, missing_labels) = parse_options(&output, ppd.as_deref());
    Ok((options, missing_labels, driver_kind(ppd.as_deref())))
}

fn driver_kind(ppd: Option<&str>) -> DriverKind {
    let Some(ppd) = ppd else {
        return DriverKind::Unknown;
    };
    let mut attributes = ppd.lines().filter_map(|line| {
        let (key, value) = line.trim().split_once(':')?;
        Some((key, value.trim().trim_matches('"')))
    });
    if attributes.clone().any(|(key, value)| {
        (key == "*APAirPrint" && value.eq_ignore_ascii_case("true"))
            || (key == "*NickName" && value.to_ascii_lowercase().contains("airprint"))
    }) {
        return DriverKind::AirPrint;
    }
    if attributes
        .clone()
        .any(|(key, value)| key == "*APAirPrint" && value.eq_ignore_ascii_case("false"))
        || attributes.any(|(key, value)| {
            (key == "*cupsFilter" || key == "*cupsFilter2")
                && value.contains("/Library/Printers/EPSON/")
        })
    {
        return DriverKind::NonAirPrint;
    }
    DriverKind::Unknown
}

pub(super) fn paper_supported(queue: &str, paper: &str) -> Result<bool> {
    let output = command("/usr/bin/lpoptions", &["-p", queue, "-l"])?;
    Ok(output.lines().any(|line| {
        line.split_once(':').is_some_and(|(name, values)| {
            name.split('/').next() == Some("PageSize")
                && values
                    .split_whitespace()
                    .any(|value| value.trim_start_matches('*') == paper)
        })
    }))
}

fn parse_options(output: &str, ppd: Option<&str>) -> (Vec<DriverOption>, bool) {
    let mut missing_labels = false;
    let options = OPTIONS
        .iter()
        .map(|(title, candidates)| {
            let found = candidates.iter().find_map(|keyword| {
                output.lines().find_map(|line| {
                    let (name, values) = line.split_once(':')?;
                    (name.split('/').next()? == *keyword).then_some((*keyword, values))
                })
            });
            let Some((keyword, values)) = found else {
                return DriverOption {
                    title,
                    keyword: String::new(),
                    choices: Vec::new(),
                    selected: String::new(),
                };
            };
            let choices = values
                .split_whitespace()
                .map(|value| {
                    let value = value.trim_start_matches('*');
                    let label = ppd.and_then(|ppd| choice_label(ppd, keyword, value));
                    if label.is_none() {
                        missing_labels = true;
                    }
                    Choice {
                        value: value.to_owned(),
                        label: label.unwrap_or(value).to_owned(),
                        label_from_ppd: label.is_some(),
                    }
                })
                .collect();
            let selected = values
                .split_whitespace()
                .find_map(|value| value.strip_prefix('*'))
                .unwrap_or_default()
                .to_owned();
            DriverOption {
                title,
                keyword: keyword.to_owned(),
                choices,
                selected,
            }
        })
        .collect();
    (options, missing_labels)
}

fn choice_label<'a>(ppd: &'a str, keyword: &str, value: &str) -> Option<&'a str> {
    ppd.lines().find_map(|line| {
        let line = line.strip_prefix('*')?.strip_prefix(keyword)?;
        let line = line.strip_prefix(' ')?.strip_prefix(value)?;
        let label = line.strip_prefix('/')?.split_once(':')?.0;
        (!label.is_empty()).then_some(label)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driver_choices_use_local_labels_and_preserve_codes() {
        let options = "EPIJ_Medi/Media Type: *13 97\nInputSlot/Feed: *Auto Manual\n";
        let ppd = "*EPIJ_Medi 13/Epson Premium Glossy: \"\"\n\
                   *EPIJ_Medi 97/Fine Art Paper: \"\"\n\
                   *InputSlot Auto/Automatic: \"\"\n\
                   *InputSlot Manual/Manual Feed: \"\"\n";
        let (parsed, missing) = parse_options(options, Some(ppd));
        assert!(!missing);
        assert_eq!(parsed[0].keyword, "EPIJ_Medi");
        assert_eq!(parsed[0].choices[0].value, "13");
        assert_eq!(parsed[0].choices[0].label, "Epson Premium Glossy");
        assert_eq!(parsed[0].selected, "13");
        assert_eq!(parsed[1].choices[1].label, "Manual Feed");
        assert!(parsed[2].choices.is_empty());
        let (unlabelled, missing) = parse_options(options, None);
        assert!(missing);
        assert_eq!(unlabelled[0].choices[0].label, "13");
    }

    #[test]
    fn ppd_labels_require_exact_option_and_choice() {
        let ppd = "*EPIJ_Medi 130/Other: \"\"\n*EPIJ_Medi 13/Glossy: \"\"";
        assert_eq!(choice_label(ppd, "EPIJ_Medi", "13"), Some("Glossy"));
        assert_eq!(choice_label(ppd, "EPIJ_Med", "13"), None);
    }

    #[test]
    fn driver_kind_distinguishes_airprint_epson_and_unknown() {
        assert_eq!(
            driver_kind(Some("*APAirPrint: True\n*NickName: \"Epson-AirPrint\"\n")),
            DriverKind::AirPrint
        );
        assert_eq!(
            driver_kind(Some("*NickName: \"Epson-AirPrint\"\n")),
            DriverKind::AirPrint
        );
        assert_eq!(
            driver_kind(Some(
                "*NickName: \"EPSON SC-P800 Series\"\n*cupsFilter: \"application/vnd.cups-raster 0 /Library/Printers/EPSON/InkjetPrinter2/Filter/rastertoescpII\"\n"
            )),
            DriverKind::NonAirPrint
        );
        assert_eq!(driver_kind(None), DriverKind::Unknown);
        assert_eq!(
            driver_kind(Some("*NickName: \"Generic PostScript Printer\"\n")),
            DriverKind::Unknown
        );
        assert_eq!(
            driver_kind(Some("*APAirPrint: False\n")),
            DriverKind::NonAirPrint
        );
    }

    #[test]
    fn older_presets_keep_their_implicit_black_point_compensation() {
        let relative: Preset = serde_json::from_str(r#"{"intent":"Relative"}"#).unwrap();
        let perceptual: Preset = serde_json::from_str(r#"{"intent":"Perceptual"}"#).unwrap();
        assert!(relative.black_point_compensation());
        assert!(!perceptual.black_point_compensation());
        let explicit: Preset =
            serde_json::from_str(r#"{"intent":"Relative","black_point_compensation":false}"#)
                .unwrap();
        assert!(!explicit.black_point_compensation());
    }

    #[test]
    fn calibration_preset_preserves_driver_choice_and_legacy_presets_are_not_calibration() {
        let legacy: Preset = serde_json::from_str(r#"{"name":"old"}"#).unwrap();
        assert!(!legacy.calibration);
        let preset = Preset {
            name: "target".into(),
            calibration: true,
            settings: vec![Setting {
                keyword: "EPIJ_CMat".into(),
                value: "3".into(),
            }],
            ..Preset::default()
        };
        let restored: Preset =
            serde_json::from_str(&serde_json::to_string(&preset).unwrap()).unwrap();
        assert_eq!(restored, preset);
    }

    #[test]
    fn corrupt_preset_file_is_not_overwritten() {
        let dir = crate::testing::scratch_dir("print-presets-corrupt");
        let file = dir.join("presets.json");
        fs::write(&file, b"not JSON").unwrap();
        assert!(
            change_presets(&file, |presets| {
                presets.clear();
                Ok(())
            })
            .is_err()
        );
        assert_eq!(fs::read(&file).unwrap(), b"not JSON");
        crate::testing::remove_dir_retry(&dir);
    }
}
