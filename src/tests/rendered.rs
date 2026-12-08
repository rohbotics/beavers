//! Real rasterization, UI input, SQLite commits, and reopen in one scenario suite.
//! Explicit opt-in: python3 scripts/validate.py (artifacts under target/ui-validation).
use super::*;
use std::{fs, path::PathBuf};

fn output() -> PathBuf {
    std::env::var_os("LOGGER_UI_ARTIFACTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/ui-validation"))
}

fn capture(window: &slint::Window, name: &str) {
    // Resolve lazy layout and run queued change handlers before the saved frame.
    // Settle short UI transitions before saving stable reference screenshots.
    window.take_snapshot().expect("layout frame");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(250));
    let pixels = window
        .take_snapshot()
        .expect("real headless renderer snapshot");
    assert!(pixels.width() >= 100 && pixels.height() >= 100);
    let bytes = pixels.as_bytes();
    assert!(
        bytes.as_chunks::<4>().0.iter().any(|p| p != &bytes[..4]),
        "blank screenshot: {name}"
    );
    fs::create_dir_all(output()).unwrap();
    image::save_buffer(
        output().join(format!("{name}.png")),
        bytes,
        pixels.width(),
        pixels.height(),
        image::ColorType::Rgba8,
    )
    .unwrap();
    eprintln!(
        "Screenshot: {}",
        output().join(format!("{name}.png")).display()
    );
}

fn bounds(ui: &AppWindow, label: &str) {
    let item = ElementHandle::find_by_accessible_label(ui, label)
        .next()
        .unwrap_or_else(|| panic!("missing element: {label}"));
    let p = item.absolute_position();
    let s = item.size();
    let window = ui.window().size().to_logical(ui.window().scale_factor());
    assert!(s.width > 0.0 && s.height > 0.0, "zero-sized {label}");
    assert!(
        p.x >= -1.0
            && p.y >= -1.0
            && p.x + s.width <= window.width + 1.0
            && p.y + s.height <= window.height + 1.0,
        "{label} outside window: {p:?} {s:?}, window {window:?}"
    );
}

fn shot(ui: &AppWindow, name: &str) {
    // Fixed presentation labels only; input/storage still use production callbacks.
    ui.set_utc("18:30:00".into());
    ui.set_local_time("11:30:00".into());
    capture(ui.window(), name);
    for label in [
        "Our callsign",
        "Our sent exchange",
        "Current log",
        "Back up",
        "New log",
        "Review & export",
    ] {
        bounds(ui, label);
    }
}

// Populate through the production adapter and SQLite worker, including CQP's
// durable serial allocation. Keep these fictional contacts in disposable test logs.
fn populate(ui: &AppWindow, contest: i32) {
    for i in 0..60 {
        let call = if i % 15 == 0 {
            "W1AW".to_owned()
        } else {
            format!(
                "{}{}A{}{}{}",
                ["K", "N", "W"][i % 3],
                i % 10,
                char::from(b'A' + (i / 26) as u8),
                char::from(b'A' + (i % 26) as u8),
                if i % 9 == 0 { "/P" } else { "" }
            )
        };
        ui.set_mode_index((i % 2) as i32);
        assert!(ui.invoke_change_frequency(if i % 2 == 0 { "14.250" } else { "14.030" }.into()));
        ui.set_callsign(call.into());
        ui.set_received(
            0,
            if contest == 0 {
                ["1D", "2A", "3A"][i % 3].to_owned()
            } else {
                (i + 20).to_string()
            }
            .into(),
        );
        ui.set_received(
            1,
            if contest == 0 {
                ["SCV", "CT", "WWA", "CO"][i % 4]
            } else {
                ["SCLA", "CT", "SCLA/SMAT", "NAPA"][i % 4]
            }
            .into(),
        );
        ui.set_notes(
            if i % 17 == 0 {
                "Fictional contact: verify copied exchange"
            } else {
                ""
            }
            .into(),
        );
        ui.set_uncertain(i % 17 == 0);
        ui.set_excluded(i % 23 == 0);
        ui.invoke_submit();
        wait_for_write(ui);
        assert_eq!(ui.get_count(), (i + 2) as i32, "{}", ui.get_status());
    }
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(5));
}

fn assert_selected_row_visible(ui: &AppWindow) {
    let row = visible_rows(ui)
        .into_iter()
        .find(|row| row.accessible_item_selected() == Some(true))
        .expect("selected row");
    let list =
        ElementHandle::find_by_accessible_label(ui, "Contacts. Arrow keys select; Enter edits.")
            .next()
            .unwrap();
    let y = row.absolute_position().y;
    let bottom = y + row.size().height;
    let list_top = list.absolute_position().y;
    let list_bottom = list_top + list.size().height;
    assert!(
        y >= list_top - 1.0 && bottom <= list_bottom + 1.0,
        "selected row {y}..{bottom} is clipped by list viewport {list_top}..{list_bottom}"
    );
    let footer = ElementHandle::find_by_accessible_label(ui, "Current log")
        .next()
        .unwrap();
    assert!(
        bottom <= footer.absolute_position().y,
        "selected row must be above the footer"
    );
}

fn populated_views(ui: &AppWindow, prefix: &str) {
    // Tab into the actual list, then exercise its keyboard scrolling rather than
    // replacing the model or changing private scroll offsets for the screenshots.
    ui.set_selected_contact(-1);
    for _ in 0..40 {
        key(ui, Key::Tab);
        if ui.get_selected_contact() >= 0 {
            break;
        }
    }
    assert!(
        ui.get_selected_contact() >= 0,
        "Tab must reach the populated contact list"
    );
    key(ui, Key::Home);
    shot(ui, &format!("{prefix}-populated"));
    let draft = (
        ui.get_callsign(),
        ui.received(0),
        ui.received(1),
        ui.get_mode_index(),
        ui.get_frequency(),
    );
    ui.set_mode_index(0);
    assert!(ui.invoke_change_frequency("14.250".into()));
    ui.set_callsign("W1AW".into());
    ui.set_received(0, if prefix == "fd" { "2A" } else { "42" }.into());
    ui.set_received(1, if prefix == "fd" { "SCV" } else { "SCLA/SMAT" }.into());
    ui.invoke_draft_changed();
    assert!(
        ui.get_duplicate(),
        "fixture should show a duplicate warning"
    );
    shot(ui, &format!("{prefix}-populated-draft"));
    ui.set_callsign(draft.0);
    ui.set_received(0, draft.1);
    ui.set_received(1, draft.2);
    ui.set_mode_index(draft.3);
    assert!(ui.invoke_change_frequency(draft.4));
    ui.invoke_draft_changed();
    for _ in 0..30 {
        key(ui, Key::DownArrow);
    }
    assert_eq!(ui.get_selected_contact(), 30);
    shot(ui, &format!("{prefix}-populated-middle"));
    assert_selected_row_visible(ui);
    key(ui, Key::End);
    let last = ui.get_count() - 1;
    assert_eq!(ui.get_selected_contact(), last);
    shot(ui, &format!("{prefix}-populated-end"));
    assert_selected_row_visible(ui);
    let rows = visible_rows(ui);
    assert!(
        rows.iter()
            .any(|row| row.accessible_item_index() == Some(last as usize)
                && row.accessible_item_selected() == Some(true)),
        "End must reveal the last contact"
    );
    ui.window().set_size(slint::LogicalSize::new(1120.0, 780.0));
    shot(ui, &format!("{prefix}-populated-minimum"));
    assert_selected_row_visible(ui);
    let expected = ui.get_contacts().row_data(last as usize).unwrap().call;
    key(ui, Key::Return);
    assert!(ui.get_editing());
    assert_eq!(
        ui.get_callsign(),
        expected,
        "scrolled selection must edit the right contact"
    );
    ui.invoke_clear_draft();
    ui.window().set_size(slint::LogicalSize::new(1320.0, 850.0));
}

#[test]
#[ignore = "real renderer and screenshot artifacts; run python3 scripts/validate.py"]
fn rendered_workflows() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .unwrap();

    {
        let dir = UiDirectory::new();
        let (ui, _op, _runtime) = dir.app();
        ui.show().unwrap();
        ui.window().set_size(slint::LogicalSize::new(1120.0, 780.0));
        ui.set_setup_contest(3);
        ui.set_setup_location("".into());
        ui.set_setup_visible(true);
        capture(ui.window(), "general-setup-minimum");
        for label in ["Log name", "Station callsign", "Station location"] {
            bounds(&ui, label);
            let item = ElementHandle::find_by_accessible_label(&ui, label)
                .find(|item| {
                    item.accessible_role()
                        == Some(i_slint_backend_testing::AccessibleRole::TextInput)
                })
                .unwrap();
            assert!(item.size().height <= 32.0, "oversized setup field: {label}");
            assert_eq!(item.size().width, 300.0, "setup field width: {label}");
        }
    }

    for contest in 0..=1 {
        let prefix = if contest == 0 { "fd" } else { "cqp" };
        let dir = UiDirectory::new();
        {
            let (ui, op, runtime) = dir.app();
            ui.show().unwrap();
            ui.window().set_size(slint::LogicalSize::new(1320.0, 850.0));
            ui.set_setup_visible(true);
            ui.set_setup_contest(contest);
            ui.set_setup_category(if contest == 0 { "1D" } else { "SO" }.into());
            ui.set_setup_location(if contest == 0 { "SCV" } else { "SCLA" }.into());
            shot(&ui, &format!("{prefix}-setup"));
            bounds(&ui, "Station callsign");
            ui.window().set_size(slint::LogicalSize::new(1120.0, 780.0));
            shot(&ui, &format!("{prefix}-setup-minimum"));
            bounds(&ui, "Station callsign");
            bounds(&ui, "Close setup");
            bounds(&ui, "Create log");
            key(&ui, Key::Escape);
            assert!(!ui.get_setup_visible(), "Escape should close setup");
            ElementHandle::find_by_accessible_label(&ui, "Dark mode")
                .next()
                .unwrap()
                .invoke_accessible_default_action();
            ElementHandle::find_by_accessible_label(&ui, "New log")
                .next()
                .unwrap()
                .invoke_accessible_default_action();
            assert!(ui.get_setup_visible());
            shot(&ui, &format!("{prefix}-setup-minimum-dark"));
            ElementHandle::find_by_accessible_label(&ui, "Close setup")
                .next()
                .unwrap()
                .invoke_accessible_default_action();
            assert!(!ui.get_setup_visible());
            ElementHandle::find_by_accessible_label(&ui, "Light mode")
                .next()
                .unwrap()
                .invoke_accessible_default_action();
            ui.set_setup_visible(true);
            ui.window().set_size(slint::LogicalSize::new(1320.0, 850.0));
            configure_contest(&ui, contest);
            shot(&ui, &format!("{prefix}-empty"));
            bounds(&ui, "Callsign");

            // Edit via accessibility and activate the actual UI control.
            ElementHandle::find_by_accessible_label(&ui, "Callsign")
                .next()
                .unwrap()
                .set_accessible_value("K6TEST");
            ui.set_received(0, if contest == 0 { "2A" } else { "12" }.into());
            ui.set_received(1, if contest == 0 { "SCV" } else { "SCLA" }.into());
            ElementHandle::find_by_accessible_label(&ui, "Log contact · Enter")
                .next()
                .unwrap()
                .invoke_accessible_default_action();
            wait_for_write(&ui);
            assert_eq!(ui.get_count(), 1, "{}", ui.get_status());
            shot(&ui, &format!("{prefix}-logged"));

            ui.invoke_edit_contact(0);
            ui.window().take_snapshot().unwrap();
            let details_height = || {
                ElementHandle::find_by_accessible_label(&ui, "Contact details")
                    .next()
                    .unwrap()
                    .size()
                    .height
            };
            ui.set_details_visible(true);
            ui.window().take_snapshot().unwrap();
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
            ui.window().take_snapshot().unwrap();
            let halfway = details_height();
            assert!(
                halfway > 0.0 && halfway < 160.0,
                "expansion must interpolate: {halfway}"
            );
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(150));
            ui.window().take_snapshot().unwrap();
            let expanded = details_height();
            assert!(expanded > halfway);
            ui.set_details_visible(false);
            ui.window().take_snapshot().unwrap();
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
            ui.window().take_snapshot().unwrap();
            let collapsing = details_height();
            assert!(collapsing > 0.0 && collapsing < expanded);
            // Reversing a transition preserves continuity and ends fully open.
            ui.set_details_visible(true);
            ui.window().take_snapshot().unwrap();
            assert!((details_height() - collapsing).abs() < 1.0);
            assert!(ui.get_details_visible());
            shot(&ui, &format!("{prefix}-correction"));
            bounds(&ui, "Hide contact details");
            ui.window().set_size(slint::LogicalSize::new(1120.0, 780.0));
            shot(&ui, &format!("{prefix}-correction-minimum"));
            bounds(&ui, "Hide contact details");
            ui.window().set_size(slint::LogicalSize::new(1320.0, 850.0));
            ui.set_callsign("K6FIX".into());
            ui.invoke_submit();
            wait_for_write(&ui);
            ElementHandle::find_by_accessible_label(&ui, "Hide contact details")
                .next()
                .unwrap()
                .invoke_accessible_default_action();
            assert!(!ui.get_details_visible());
            assert_eq!(ui.get_contacts().row_data(0).unwrap().call, "K6FIX");

            populate(&ui, contest);
            populated_views(&ui, prefix);

            ui.invoke_show_review();
            shot(&ui, &format!("{prefix}-review"));
            bounds(&ui, "Name for contest entry");
            bounds(&ui, "Close review");
            bounds(&ui, "Export contest files");
            ui.window().set_size(slint::LogicalSize::new(1120.0, 780.0));
            shot(&ui, &format!("{prefix}-review-minimum"));
            bounds(&ui, "Close review");
            bounds(&ui, "Export contest files");
            ui.set_review_visible(false);
            ElementHandle::find_by_accessible_label(&ui, "Dark mode")
                .next()
                .unwrap()
                .invoke_accessible_default_action();
            ui.set_review_visible(true);
            shot(&ui, &format!("{prefix}-review-minimum-dark"));
            bounds(&ui, "Close review");
            bounds(&ui, "Export contest files");
            ui.set_review_visible(false);
            ElementHandle::find_by_accessible_label(&ui, "Light mode")
                .next()
                .unwrap()
                .invoke_accessible_default_action();
            ElementHandle::find_by_accessible_label(&ui, "Dark mode")
                .next()
                .unwrap()
                .invoke_accessible_default_action();
            ui.window().set_size(slint::LogicalSize::new(1120.0, 780.0));
            shot(&ui, &format!("{prefix}-minimum-dark"));
            bounds(&ui, "Callsign");
            ui.window()
                .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.5 });
            ui.window().set_size(slint::LogicalSize::new(1320.0, 850.0));
            // Slint 1.18.1 TestingWindow::set_size assumes scale 1. Supply the
            // physical backing size and then the logical resize event explicitly.
            ui.window().set_size(slint::PhysicalSize::new(1980, 1275));
            ui.window().dispatch_event(WindowEvent::Resized {
                size: slint::LogicalSize::new(1320.0, 850.0),
            });
            shot(&ui, &format!("{prefix}-scale-150"));
            bounds(&ui, "Callsign");
            ui.window()
                .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.0 });
            op.show().unwrap();
            capture(op.window(), &format!("{prefix}-operator"));
            runtime.flush(&ui, &op);
            op.hide().unwrap();
            ui.hide().unwrap();
        }
        let (ui, op, runtime) = dir.app();
        ui.show().unwrap();
        assert_eq!(ui.get_count(), 61);
        assert!(ui.get_contacts().iter().any(|row| row.call == "K6FIX"));
        shot(&ui, &format!("{prefix}-reopened"));
        runtime.flush(&ui, &op);
        ui.hide().unwrap();
    }
    let dir = UiDirectory::new();
    seed_parks(&dir);
    {
        let (ui, op, runtime) = dir.app();
        ui.show().unwrap();
        ui.window().set_size(slint::LogicalSize::new(1320.0, 850.0));
        ui.set_setup_contest(2);
        ui.set_setup_location("".into());
        ui.set_setup_visible(true);
        shot(&ui, "pota-setup");
        ui.window().set_size(slint::LogicalSize::new(1120.0, 780.0));
        shot(&ui, "pota-setup-minimum");
        ui.set_setup_location("Test".into());
        ui.invoke_search_parks();
        assert_eq!(ui.get_setup_park_results().row_count(), 5);
        shot(&ui, "pota-park-search-minimum");
        ui.set_setup_location("Border".into());
        ui.invoke_search_parks();
        ui.invoke_choose_park(0);
        assert_eq!(ui.get_setup_park_regions().row_count(), 3);
        shot(&ui, "pota-park-location-minimum");
        configure_pota(&ui);
        ui.window().set_size(slint::LogicalSize::new(1320.0, 850.0));
        shot(&ui, "pota-empty");
        assert!(ui.invoke_change_frequency("18.100".into()));
        ElementHandle::find_by_accessible_label(&ui, "Callsign")
            .next()
            .unwrap()
            .set_accessible_value("W1AW");
        key(&ui, Key::Return);
        assert_eq!(
            ui.get_count(),
            1,
            "Callsign Enter should log without an exchange: {}",
            ui.get_status()
        );
        shot(&ui, "pota-logged");
        for n in 0..30 {
            ui.set_callsign(format!("K{n}POTA").into());
            ui.set_mode_index(if n % 3 == 0 { 6 } else { 0 });
            ui.set_received(1, if n % 4 == 0 { "US-0006, CA-0008" } else { "" }.into());
            ui.set_received(0, if n % 5 == 0 { "57" } else { "" }.into());
            ui.invoke_submit();
            wait_for_write(&ui);
        }
        assert_eq!(ui.get_count(), 31);
        assert!(!ui.get_score_summary().contains("points"));
        shot(&ui, "pota-populated");
        ui.set_callsign("W1AW".into());
        ui.set_mode_index(0);
        ui.invoke_draft_changed();
        assert!(ui.get_duplicate());
        shot(&ui, "pota-populated-draft");
        ui.invoke_edit_contact(0);
        ui.set_details_visible(true);
        ui.set_correction_mode(6);
        ui.set_sent_report("-10".into());
        shot(&ui, "pota-correction");
        ui.window().set_size(slint::LogicalSize::new(1120.0, 780.0));
        shot(&ui, "pota-correction-minimum");
        bounds(&ui, "Sent report");
        bounds(&ui, "Hide contact details");
        ui.invoke_clear_draft();
        ui.set_details_visible(false);
        ui.invoke_show_review();
        shot(&ui, "pota-review-minimum");
        bounds(&ui, "Export POTA ADIF");
        bounds(&ui, "Close review");
        ui.set_review_attested(true);
        ElementHandle::find_by_accessible_label(&ui, "Export POTA ADIF")
            .next()
            .unwrap()
            .invoke_accessible_default_action();
        wait_for_write(&ui);
        assert!(!exports(&dir).is_empty(), "{}", ui.get_status());
        ui.set_review_visible(false);
        ElementHandle::find_by_accessible_label(&ui, "Dark mode")
            .next()
            .unwrap()
            .invoke_accessible_default_action();
        ui.set_review_visible(true);
        shot(&ui, "pota-review-minimum-dark");
        bounds(&ui, "Export POTA ADIF");
        ui.set_review_visible(false);
        shot(&ui, "pota-minimum-dark");
        runtime.flush(&ui, &op);
        ui.hide().unwrap();
    }
    let (ui, op, runtime) = dir.app();
    ui.show().unwrap();
    assert!(ui.get_pota_activation());
    assert_eq!(ui.get_count(), 31);
    shot(&ui, "pota-reopened");
    runtime.flush(&ui, &op);
    ui.hide().unwrap();
}
