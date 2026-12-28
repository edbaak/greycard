//! A Quick Brush's next-stroke settings are kept with its mask and
//! written with it, and are no part of the picture or of a step.

use super::*;
use crate::mask::{Component, Shape};
use crate::{Adjustment, Edit, Exported, Sidecar};

/// A mask Midtones (-) made, with `strokes` strokes painted, the next
/// one set to `radius`.
fn painted(strokes: usize, radius: f32) -> Edit {
    let mut edit = Edit::default();
    edit.adjustments.push(Adjustment {
        id: 1,
        name: "Midtones (-)".into(),
        quick_brush: Some(QuickBrush {
            id: "midtones-minus".into(),
            radius,
            ..Default::default()
        }),
        ..Default::default()
    });
    edit.adjustments[0].mask.components.push(Component {
        shape: Shape::Brush {
            strokes: (0..strokes)
                .map(|i| Stroke {
                    points: vec![[0.1 * i as f32, 0.5]],
                    ..Default::default()
                })
                .collect(),
        },
        ..Default::default()
    });
    edit
}

fn brush(edit: &Edit) -> &QuickBrush {
    edit.adjustments[0].quick_brush.as_ref().unwrap()
}

fn read(s: &Sidecar) -> Sidecar {
    Sidecar::from_json(&s.to_json(), &Edit::default()).unwrap()
}

#[test]
fn settings_alone_are_no_step_and_are_written_under_the_state() {
    let mut s = Sidecar::default();
    assert!(s.record(painted(1, 0.05)));
    let (id, states) = (s.current_id().map(str::to_string), s.states());
    // Written once, so the value kept of it is there to go stale.
    assert_eq!(brush(read(&s).current()).radius, 0.05);

    let mut live = painted(1, 0.05);
    *live.adjustments[0].quick_brush.as_mut().unwrap() = QuickBrush {
        id: "midtones-minus".into(),
        radius: 0.2,
        feather: 0.3,
        opacity: 0.7,
        dab_flow: 0.4,
        op: Op::Subtract,
        fresh: false,
    };
    assert!(s.keep_brush_settings(&live));
    assert!(!s.keep_brush_settings(&live), "kept already");
    assert!(!s.record(live.clone()), "no step");
    assert_eq!(s.states(), states);
    assert_eq!(s.current_id().map(str::to_string), id);

    let back = read(&s);
    assert!(brush(back.current()).same_settings(brush(&live)));
    assert_eq!(back.current_id().map(str::to_string), id);
}

/// A state's id is made from none of the settings, so two copies that
/// painted the same have the same state.
#[test]
fn settings_are_in_no_state_s_id() {
    let id = |edit: &Edit| crate::sync::state_id("", edit, None);
    assert_eq!(id(&painted(1, 0.05)), id(&painted(1, 0.2)));
    assert_ne!(id(&painted(1, 0.05)), id(&painted(2, 0.05)));
    let mut other = painted(1, 0.05);
    other.adjustments[0].quick_brush.as_mut().unwrap().id = "another".into();
    assert_ne!(id(&painted(1, 0.05)), id(&other));
}

#[test]
fn undo_redo_and_a_snapshot_leave_the_settings_as_last_set() {
    let mut s = Sidecar::default();
    s.record(painted(1, 0.05));
    s.take_snapshot("One stroke", 1);
    s.record(painted(2, 0.05));
    s.keep_brush_settings(&painted(2, 0.2));

    assert!(s.undo());
    assert_eq!(s.current(), &painted(1, 0.05), "the stroke is undone");
    assert_eq!(brush(s.current()).radius, 0.2);
    // Set again between the two.
    s.keep_brush_settings(&painted(1, 0.3));
    assert!(s.redo());
    assert_eq!(s.current(), &painted(2, 0.05));
    assert_eq!(brush(s.current()).radius, 0.3);

    assert!(s.restore_snapshot(0));
    assert_eq!(s.current(), &painted(1, 0.05));
    assert_eq!(brush(s.current()).radius, 0.3);
    s.keep_brush_settings(&painted(1, 0.4));
    assert!(!s.restore_snapshot(0), "the current state already");
    assert_eq!(brush(read(&s).current()).radius, 0.4);
}

/// Undone with its mask, the brush comes back as it was last set.
#[test]
fn a_mask_undone_and_redone_has_its_last_settings() {
    let mut s = Sidecar::default();
    s.record(painted(1, 0.05));
    s.keep_brush_settings(&painted(1, 0.2));
    assert!(s.undo());
    assert!(s.current().adjustments.is_empty());
    assert!(!s.keep_brush_settings(&painted(1, 0.4)), "no mask to keep");
    assert!(s.redo());
    assert_eq!(brush(s.current()).radius, 0.2);
}

/// A mask of the same id another brush made, or none, takes nothing.
#[test]
fn settings_go_to_the_brush_they_are_of() {
    let mut other = painted(1, 0.05);
    other.adjustments[0].quick_brush.as_mut().unwrap().id = "another".into();
    assert!(!other.take_brush_settings(&painted(1, 0.2)));
    let mut elsewhere = painted(1, 0.05);
    elsewhere.adjustments[0].id = 9;
    assert!(!elsewhere.take_brush_settings(&painted(1, 0.2)));
    let mut plain = painted(1, 0.05);
    plain.adjustments[0].quick_brush = None;
    assert!(!plain.take_brush_settings(&painted(1, 0.2)));
    // Whether the mask is an unpainted one stays its own.
    let mut fresh = painted(0, 0.05);
    fresh.adjustments[0].quick_brush.as_mut().unwrap().fresh = true;
    assert!(fresh.take_brush_settings(&painted(0, 0.2)));
    assert!(brush(&fresh).fresh);
}

/// A state shown under another turn than it was placed under is written
/// from the copy kept as placed, which takes the settings too.
#[test]
fn settings_are_written_under_a_turned_state() {
    let mut s = Sidecar::default();
    s.record(painted(1, 0.05));
    s.turn_by(1, Some(1.5)).expect("turned");
    let mut live = s.current().clone();
    live.adjustments[0].quick_brush.as_mut().unwrap().radius = 0.2;
    assert!(s.keep_brush_settings(&live));
    let back = read(&s);
    assert_eq!(brush(back.current()).radius, 0.2);
    assert_eq!(back.current_written().placed_under, 0, "placed as it was");
}

/// An export finished after the size moved is still of its state.
#[test]
fn an_export_is_noted_on_its_state_after_the_settings_moved() {
    let mut s = Sidecar::default();
    s.record(painted(1, 0.05));
    let exported = s.current().clone();
    assert!(s.keep_brush_settings(&painted(1, 0.2)));
    let record = Exported {
        file: "/out/a.jpg".into(),
        at: 1,
        ..Default::default()
    };
    assert!(s.record_export(&exported, record));
    assert_eq!(s.exports(s.position()).len(), 1);
}

/// A save of the settings alone reaches the other copy of a sidecar.
#[test]
fn a_copy_without_the_last_settings_is_behind() {
    use crate::sync::{Compared, Side, Stamp, compare};
    let stamp = |at| Stamp {
        at,
        host: "here".into(),
    };
    let mut s = Sidecar::default();
    s.record(painted(1, 0.05));
    s.advance(&stamp(1));
    let copy = read(&s);
    let mut s = read(&s);
    s.keep_brush_settings(&painted(1, 0.2));
    s.advance(&stamp(2));
    assert_eq!(compare(&copy, &s), Compared::Behind(Side::Local));
    assert_eq!(
        brush(crate::sync::join(&copy, &s).current()).radius,
        0.2,
        "the later save's"
    );
}

#[test]
fn the_develop_key_has_no_quick_brush_in_it() {
    let key = |e: &Edit| e.develop_key_with(&[], None);
    let mut plain = painted(1, 0.05);
    plain.adjustments[0].quick_brush = None;
    assert_eq!(key(&painted(1, 0.05)), key(&painted(1, 0.2)));
    assert_eq!(key(&painted(1, 0.05)), key(&plain));
    assert_ne!(key(&painted(1, 0.05)), key(&painted(2, 0.05)));
}

/// An id this build has no brush for (a later custom one, a newer
/// build's) is a mask's as any is, kept through a read and a save.
#[test]
fn an_unknown_brush_s_id_is_written_back_as_it_was() {
    let mut edit = painted(1, 0.1);
    edit.adjustments[0].quick_brush = Some(QuickBrush {
        id: "custom/Søft glow 7".into(),
        opacity: 0.4,
        ..Default::default()
    });
    let mut s = Sidecar::default();
    s.record(edit);
    let json = read(&s).to_json();
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let state = v["current"]["adjustments"][0]["masking_brush"].clone();
    assert_eq!(
        state,
        serde_json::json!({"id": "custom/Søft glow 7", "opacity": 0.4})
    );
    assert_eq!(json, s.to_json());
}

/// Two sidecars are equal when their files are, settings and all: what
/// decides a write must see a size that moved alone.
#[test]
fn sidecars_with_other_settings_are_not_equal() {
    let mut a = Sidecar::default();
    a.record(painted(1, 0.05));
    let mut b = a.clone();
    assert!(b.keep_brush_settings(&painted(1, 0.2)));
    assert_eq!(a.current(), b.current(), "the same picture");
    assert_ne!(a, b);
}

/// A mask switched off and on is no step, a size set between or not.
#[test]
fn a_switch_flipped_back_after_a_size_is_no_step() {
    let mut s = Sidecar::default();
    s.record(painted(1, 0.05));
    let states = s.states();
    let mut live = s.current().clone();
    live.adjustments[0].enabled = false;
    assert!(s.line_mut(None).unwrap().record_rested(live.clone(), &[]));
    live.adjustments[0].quick_brush.as_mut().unwrap().radius = 0.2;
    assert!(s.keep_brush_settings(&live));
    live.adjustments[0].enabled = true;
    s.line_mut(None).unwrap().record_rested(live, &[]);
    assert_eq!(s.states(), states);
    assert!(s.current().adjustments[0].enabled);
    assert_eq!(brush(s.current()).radius, 0.2);
}
