use super::*;
use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
use slint::platform::{Key, WindowEvent};

mod rendered;

trait ReceivedFields {
    fn received_field(&self, index: usize) -> ReceivedField;
    fn received(&self, index: usize) -> slint::SharedString {
        self.received_field(index).value
    }
    fn set_received(&self, index: usize, value: slint::SharedString);
}

impl ReceivedFields for AppWindow {
    fn received_field(&self, index: usize) -> ReceivedField {
        self.get_received_fields().row_data(index).unwrap()
    }

    fn set_received(&self, index: usize, value: slint::SharedString) {
        let mut field = self.received_field(index);
        field.value = value;
        self.get_received_fields().set_row_data(index, field);
    }
}

#[test]
fn readback_handles_callsigns_exchanges_and_empty_drafts() {
    assert_eq!(
        phonetics("w6demo/p"),
        "Whiskey Six Delta Echo Mike Oscar Slash Papa"
    );
    assert_eq!(phonetics("  2a   ct "), "Two Alpha · Charlie Tango");
    assert_eq!(phonetics(""), "");
    assert_eq!(phonetics("  "), "");
}

#[test]
fn corrections_preserve_radio_context_drafts_and_model_identity() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, operator, _clock) = create_app().unwrap();
    let model = ui.get_contacts();
    ui.set_mode_index(1);
    assert!(ui.invoke_change_frequency("14.030".into()));
    ui.set_callsign("K6ABC".into());
    ui.set_received(0, "2A".into());
    ui.set_received(1, "SCV".into());
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(ui.get_count(), 6);
    assert_eq!(model.row_count(), 6);
    assert_eq!(ui.get_contacts(), model);
    let original = model.row_data(0).unwrap();

    ui.set_mode_index(0);
    assert!(ui.invoke_change_frequency("14.260".into()));
    ui.set_callsign("K7DRAFT".into());
    ui.set_received(0, "1D".into());
    ui.set_received(1, "SCV".into());
    ui.invoke_edit_contact(0);
    assert!(ui.get_editing());
    assert_eq!(ui.get_edit_frequency(), "14.030");
    assert_eq!(ui.get_edit_mode(), "CW");
    assert_eq!(operator.get_frequency(), "14.030");
    assert_eq!(operator.get_mode(), "CW");
    assert_eq!(ui.get_frequency(), "14.260");
    assert_eq!(ui.get_mode(), "USB");

    ui.set_callsign("K6FIX".into());
    ui.invoke_submit();
    wait_for_write(&ui);
    let corrected = model.row_data(0).unwrap();
    assert_eq!(corrected.call, "K6FIX");
    assert_eq!(corrected.frequency, original.frequency);
    assert_eq!(corrected.mode, original.mode);
    assert_eq!(corrected.time, original.time);
    assert_eq!(ui.get_callsign(), "K7DRAFT");
    assert_eq!(ui.get_exchange(), "1D SCV");
    assert!(!ui.get_editing());
    assert_eq!(operator.get_frequency(), "14.260");
    assert_eq!(operator.get_mode(), "USB");
    assert_eq!(ui.get_contacts(), model);

    ui.invoke_edit_contact(0);
    ui.set_callsign("DISCARD".into());
    ui.invoke_edit_contact(1);
    ui.invoke_clear_draft();
    assert_eq!(ui.get_callsign(), "K7DRAFT");
    assert_eq!(model.row_data(0).unwrap().call, "K6FIX");
    assert_eq!(ui.get_contacts(), model);
}

fn wait_for_write(ui: &AppWindow) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while ui.get_storage_busy() || ui.get_score_pending() {
        assert!(
            std::time::Instant::now() < deadline,
            "write timed out: {}",
            ui.get_status()
        );
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(10));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(
        !ui.get_retry_available(),
        "storage failure: {}",
        ui.get_status()
    );
}

fn key(ui: &AppWindow, key: Key) {
    let text: slint::SharedString = key.into();
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text });
    wait_for_write(ui);
}

fn visible_rows(ui: &AppWindow) -> Vec<ElementHandle> {
    ElementQuery::from_root(ui)
        .match_descendants()
        .match_accessible_role(AccessibleRole::ListItem)
        .find_all()
}

#[test]
fn contact_list_keyboard_and_accessible_actions_open_corrections() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, _operator, _clock) = create_app().unwrap();
    ui.show().unwrap();
    for _ in 0..20 {
        key(&ui, Key::Tab);
        if visible_rows(&ui)
            .iter()
            .any(|row| row.accessible_item_selected() == Some(true))
        {
            break;
        }
    }
    assert!(
        visible_rows(&ui)
            .iter()
            .any(|row| row.accessible_item_selected() == Some(true)),
        "Tab must reach the contact list"
    );
    key(&ui, Key::DownArrow);
    key(&ui, Key::Return);
    assert!(ui.get_editing());
    assert_eq!(ui.get_callsign(), "VE3XYZ");
    ui.invoke_clear_draft();

    let row = visible_rows(&ui)
        .into_iter()
        .find(|row| row.accessible_item_index() == Some(0))
        .unwrap();
    row.invoke_accessible_default_action();
    assert!(ui.get_editing());
    assert_eq!(ui.get_callsign(), "W1AW");
    ui.hide().unwrap();
}

#[test]
fn long_contact_list_scrolls_keyboard_selection_into_view() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().unwrap();
    let rows = Rc::new(VecModel::from(
        (0..200)
            .map(|index| ContactRow {
                call: format!("K6TEST{index}").into(),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    ));
    ui.set_contacts(rows.clone().into());
    let edited = Rc::new(std::cell::Cell::new(None));
    let result = edited.clone();
    ui.on_edit_contact(move |index| result.set(Some(index)));
    ui.show().unwrap();
    for _ in 0..20 {
        key(&ui, Key::Tab);
        if visible_rows(&ui)
            .iter()
            .any(|row| row.accessible_item_selected() == Some(true))
        {
            break;
        }
    }
    key(&ui, Key::End);
    let visible = visible_rows(&ui);
    assert!(
        visible.len() < 200,
        "Offscreen rows should remain virtualized"
    );
    assert!(visible
        .iter()
        .any(|row| row.accessible_item_index() == Some(199)
            && row.accessible_item_selected() == Some(true)));
    key(&ui, Key::Home);
    assert!(visible_rows(&ui)
        .iter()
        .any(|row| row.accessible_item_index() == Some(0)
            && row.accessible_item_selected() == Some(true)));
    key(&ui, Key::End);
    key(&ui, Key::Return);
    assert_eq!(edited.get(), Some(199));

    rows.set_vec(Vec::new());
    edited.set(None);
    key(&ui, Key::Tab);
    key(&ui, Key::DownArrow);
    key(&ui, Key::Return);
    assert_eq!(edited.get(), None);
    ui.hide().unwrap();
}

#[test]
fn frequency_entry_updates_radio_and_rejects_invalid_values() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, operator, _clock) = create_app().unwrap();
    ui.show().unwrap();
    let begin = || {
        ElementHandle::find_by_accessible_label(&ui, "Edit frequency")
            .next()
            .unwrap()
            .invoke_accessible_default_action();
        wait_for_write(&ui);
        ElementHandle::find_by_accessible_label(&ui, "Frequency in MHz")
            .next()
            .unwrap()
    };
    let input = begin();
    input.set_accessible_value("14.075");
    key(&ui, Key::Return);
    assert_eq!(ui.get_frequency(), "14.075");
    assert_eq!(ui.get_tuning(), 75.0);
    assert_eq!(operator.get_frequency(), "14.075");

    let input = begin();
    input.set_accessible_value("not a frequency");
    key(&ui, Key::Return);
    assert_eq!(ui.get_frequency(), "14.075");
    assert!(ui.get_status().contains("14.000 to 14.350"));
    input.set_accessible_value("14.300");
    key(&ui, Key::Escape);
    assert_eq!(ui.get_frequency(), "14.075");
    assert_eq!(ui.get_status(), "");

    for invalid in ["", "NaN", "inf", "13.999", "14.351"] {
        assert!(!ui.invoke_change_frequency(invalid.into()));
        assert_eq!(ui.get_frequency(), "14.075");
        assert_eq!(ui.get_tuning(), 75.0);
    }
    assert!(ui.invoke_change_frequency(" 14.350 ".into()));
    assert_eq!(ui.get_frequency(), "14.350");
    assert_eq!(ui.get_tuning(), 350.0);
    assert!(ui.invoke_change_frequency("14".into()));
    assert_eq!(ui.get_frequency(), "14.000");
    ui.hide().unwrap();
}

#[test]
fn three_field_entry_advances_with_enter_and_preserves_partial_drafts() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, operator, _clock) = create_app().unwrap();
    ui.show().unwrap();
    type_text(&ui, "k6abc");
    key(&ui, Key::Return);
    type_text(&ui, "2a");
    key(&ui, Key::Return);
    type_text(&ui, "scv");
    assert_eq!(ui.get_callsign(), "K6ABC");
    assert_eq!(ui.received(0), "2A");
    assert_eq!(ui.received(1), "scv");
    assert_eq!(
        ui.invoke_exchange_readback("section".into(), ui.received(1)),
        "Santa Clara Valley"
    );
    assert!(
        ElementHandle::find_by_accessible_label(&ui, "Santa Clara Valley")
            .next()
            .is_some()
    );
    assert_eq!(operator.get_exchange(), "2A SCV");
    key(&ui, Key::Return);
    assert_eq!(ui.get_count(), 6);
    assert_eq!(ui.get_contacts().row_data(0).unwrap().exchange, "2A SCV");
    assert_eq!(ui.get_callsign(), "");
    assert_eq!(ui.received(0), "");
    assert_eq!(ui.received(1), "");

    // A class containing both exchange parts cannot fill in for a missing section.
    ui.set_callsign("W6TEST".into());
    ui.set_received(0, "1D SCV".into());
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(ui.get_count(), 6);
    ui.set_received(0, "1D".into());
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(ui.get_count(), 6);

    ui.invoke_edit_contact(0);
    assert_eq!(ui.received(0), "2A");
    assert_eq!(ui.received(1), "SCV");
    ui.set_received(0, "3A".into());
    ui.set_received(1, "CT".into());
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(ui.get_contacts().row_data(0).unwrap().exchange, "3A CT");
    assert_eq!(ui.get_callsign(), "W6TEST");
    assert_eq!(ui.received(0), "1D");
    assert_eq!(ui.received(1), "");
    assert_eq!(
        ui.invoke_exchange_readback("section".into(), ui.received(1)),
        ""
    );
    ui.set_received(1, "ZZZ".into());
    ui.invoke_draft_changed();
    assert_eq!(
        ui.invoke_exchange_readback("section".into(), ui.received(1)),
        "Unknown code"
    );
    assert!(ElementHandle::find_by_accessible_label(&ui, "Unknown code")
        .next()
        .is_some());
    assert_eq!(ui.invoke_phonetics(ui.received(1)), "Zulu Zulu Zulu");
    ui.set_received(1, "".into());
    ui.invoke_edit_contact(0);
    ui.set_received(1, "DISCARD".into());
    ui.invoke_clear_draft();
    assert_eq!(ui.received(0), "1D");
    assert_eq!(ui.received(1), "");
    ui.hide().unwrap();
}

#[test]
fn entry_field_widths_stay_stable_as_text_and_readbacks_grow() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, _operator, _clock) = create_app().unwrap();
    ui.show().unwrap();
    for width in [1120.0, 1320.0] {
        ui.window().dispatch_event(WindowEvent::Resized {
            size: slint::LogicalSize::new(width, 850.0),
        });
        ui.invoke_clear_draft();
        let fields: Vec<_> = ["Callsign", "Class", "Section"]
            .into_iter()
            .map(|label| {
                ElementHandle::find_by_accessible_label(&ui, label)
                    .next()
                    .unwrap()
            })
            .collect();
        let baseline: Vec<_> = fields
            .iter()
            .map(|field| (field.absolute_position().x, field.size().width))
            .collect();
        for (call, class, section) in [
            ("W1AW", "", ""),
            ("W6LONGCALL/P", "12A", "SCV"),
            ("W6LONGCALL/P", "123456789A", "LONGSECTION"),
            ("", "", ""),
        ] {
            ui.set_callsign(call.into());
            ui.set_received(0, class.into());
            ui.set_received(1, section.into());
            ui.invoke_draft_changed();
            for (field, &(x, field_width)) in fields.iter().zip(&baseline) {
                assert!(
                    (field.absolute_position().x - x).abs() < 0.5,
                    "Field moved at window width {width}"
                );
                assert!(
                    (field.size().width - field_width).abs() < 0.5,
                    "Field resized at window width {width}"
                );
            }
        }
    }
    ui.hide().unwrap();
}

#[test]
fn band_segments_and_marker_stay_fixed_when_mode_changes() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, _operator, _clock) = create_app().unwrap();
    ui.show().unwrap();
    for width in [1120.0, 1320.0] {
        ui.window().dispatch_event(WindowEvent::Resized {
            size: slint::LogicalSize::new(width, 850.0),
        });
        let segments: Vec<_> =
            ElementHandle::find_by_element_type_name(&ui, "BandSegment").collect();
        assert_eq!(segments.len(), 5);
        let marker = ElementHandle::find_by_element_id(&ui, "AppWindow::band-marker")
            .next()
            .unwrap();
        let marker_position = marker.absolute_position();
        let baseline: Vec<_> = segments
            .iter()
            .map(|segment| (segment.absolute_position(), segment.size()))
            .collect();
        for mode in [1, 2, 0] {
            ui.set_mode_index(mode);
            assert_eq!(
                marker.absolute_position(),
                marker_position,
                "Frequency marker moved with mode"
            );
            for (segment, (position, size)) in segments.iter().zip(&baseline) {
                assert_eq!(
                    segment.absolute_position(),
                    *position,
                    "Segment moved at width {width}, mode {mode}"
                );
                assert_eq!(
                    segment.size(),
                    *size,
                    "Segment resized at width {width}, mode {mode}"
                );
            }
        }
    }
    ui.hide().unwrap();
}

fn type_text(ui: &AppWindow, text: &str) {
    for character in text.chars() {
        let text: slint::SharedString = character.to_string().into();
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    }
}

#[test]
fn package_drives_three_received_fields_and_its_own_duplicate_key() {
    use logger::contest::ContestConfig;

    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let mut config = ContestConfig::field_day("K6TEST", "1D", "SCV");
    let package = config.package.take().unwrap();
    let source = package
        .source
        .replace(
            "describe=function(_,d) return description(d) end",
            "describe=function(_,d)
            local result=description(d)
            result.received_fields[3]=field('grid','Grid square','CM87')
            return result
        end",
        )
        .replace(
            "return {q.normalized_callsign,q.band,mode(q),county}",
            "return {q.normalized_callsign,q.normalized_received.grid or ''}",
        );
    config.package = Some(package.with_source(source).unwrap());
    let session = DesktopSession::open(
        &dir.database(),
        SessionOptions {
            config: Some(config),
            ..SessionOptions::default()
        },
    )
    .unwrap();
    let (ui, _, runtime) = ui_adapter::create_app(session).unwrap();
    ui.show().unwrap();
    assert_eq!(ui.get_received_fields().row_count(), 3);
    assert_eq!(ui.received_field(2).label, "Grid square");

    type_text(&ui, "W1AW");
    key(&ui, Key::Return);
    type_text(&ui, "2A");
    key(&ui, Key::Return);
    type_text(&ui, "CT");
    key(&ui, Key::Return);
    assert_eq!(ui.get_count(), 0);
    type_text(&ui, "CM87");
    assert_eq!(ui.received(2), "CM87");
    key(&ui, Key::Return);
    assert_eq!(ui.get_count(), 1);
    assert_eq!(
        ui.get_contacts().row_data(0).unwrap().exchange,
        "2A CT CM87"
    );

    ui.set_callsign("W1AW".into());
    ui.set_received(0, "2A".into());
    ui.set_received(1, "CT".into());
    ui.set_received(2, "CM87".into());
    assert!(ui.invoke_change_frequency("7.250".into()));
    assert!(ui.get_duplicate(), "package key ignores band");
    ui.set_received(2, "CM88".into());
    ui.invoke_draft_changed();
    assert!(!ui.get_duplicate(), "package key includes grid");
    ui.hide().unwrap();
    drop(ui);
    drop(runtime);

    let reopened = DesktopSession::open(&dir.database(), SessionOptions::default()).unwrap();
    assert_eq!(reopened.received_fields()[2].key, "grid");
    assert_eq!(
        reopened.contacts[0].snapshot.as_ref().unwrap().received["grid"],
        "CM87"
    );
}

#[test]
fn section_names_require_confirmation_before_logging() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, _operator, _clock) = create_app().unwrap();
    ui.show().unwrap();
    ui.set_callsign("K6ABC".into());
    ui.set_received(0, "1D".into());
    key(&ui, Key::Return);
    key(&ui, Key::Return);
    let section_field = ElementHandle::find_by_accessible_label(&ui, "Section")
        .next()
        .unwrap();
    let original_bounds = (section_field.absolute_position(), section_field.size());
    type_text(&ui, "western new york");
    assert_eq!(
        ui.received(1),
        "western new york",
        "Search must not rewrite editor text"
    );
    assert!(
        ElementHandle::find_by_accessible_label(&ui, "Section suggestions")
            .next()
            .is_some()
    );
    assert_eq!(
        (section_field.absolute_position(), section_field.size()),
        original_bounds,
        "Suggestions must not resize or move the field"
    );
    assert_eq!(ui.get_count(), 5);
    key(&ui, Key::Return);
    assert_eq!(ui.received(1), "WNY");
    assert_eq!(
        ui.invoke_exchange_readback("section".into(), ui.received(1)),
        "Western New York"
    );
    assert_eq!(ui.get_count(), 5, "Confirming a suggestion must not log");
    key(&ui, Key::Return);
    assert_eq!(ui.get_count(), 6);
    assert_eq!(ui.get_contacts().row_data(0).unwrap().exchange, "1D WNY");

    ui.set_callsign("W6TEST".into());
    ui.set_received(0, "2A".into());
    key(&ui, Key::Return);
    key(&ui, Key::Return);
    type_text(&ui, "new york");
    assert_eq!(ui.received(1), "new york");
    let second = ui
        .invoke_exchange_suggestions("section".into(), ui.received(1))
        .row_data(1)
        .unwrap()
        .code;
    key(&ui, Key::DownArrow);
    key(&ui, Key::Return);
    assert_eq!(ui.received(1), second);
    assert_eq!(ui.get_count(), 6);

    let input = ElementHandle::find_by_accessible_label(&ui, "Section")
        .next()
        .unwrap();
    input.set_accessible_value("westrn new");
    key(&ui, Key::Escape);
    assert!(
        ElementHandle::find_by_accessible_label(&ui, "Section suggestions")
            .next()
            .is_none()
    );
    key(&ui, Key::Return);
    assert_eq!(
        ui.get_count(),
        6,
        "Enter after dismissing should reopen suggestions"
    );
    let choice = ElementHandle::find_by_accessible_label(&ui, "WNY — Western New York")
        .next()
        .unwrap();
    choice.invoke_accessible_default_action();
    assert_eq!(ui.received(1), "WNY");
    assert_eq!(ui.get_count(), 6);

    input.set_accessible_value("western new york");
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(ui.get_count(), 6, "Submit must not save an unresolved name");
    assert!(ui.get_status().contains("Choose a section"));
    ui.hide().unwrap();
}

#[test]
fn unchanged_section_results_reuse_the_same_model() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, _operator, _clock) = create_app().unwrap();
    let first = ui.invoke_exchange_suggestions("section".into(), "western n".into());
    assert_eq!(first.row_count(), 1);
    assert_eq!(first.row_data(0).unwrap().code, "WNY");
    assert_eq!(
        first,
        ui.invoke_exchange_suggestions("section".into(), "western new".into())
    );
    assert_eq!(
        first,
        ui.invoke_exchange_suggestions("section".into(), "WESTERN NEW YORK".into())
    );
    let different = ui.invoke_exchange_suggestions("section".into(), "santa clara".into());
    assert_ne!(first, different);
    assert_eq!(different.row_data(0).unwrap().code, "SCV");
    assert_eq!(
        first.row_data(0).unwrap().code,
        "WNY",
        "Cached models must remain immutable"
    );
}

#[test]
fn deletion_and_undo_preserve_drafts_and_active_corrections() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, operator, _clock) = create_app().unwrap();
    ui.show().unwrap();
    let model = ui.get_contacts();
    let original = model.row_data(1).unwrap();
    assert!(ElementHandle::find_by_accessible_label(&ui, "Delete")
        .next()
        .is_none());
    ui.invoke_delete_contact();
    wait_for_write(&ui);
    assert_eq!(ui.get_count(), 5);

    ui.set_callsign("VE3XYZ".into());
    ui.set_received(0, "1D".into());
    ui.set_received(1, "western n".into());
    ui.invoke_edit_contact(1);
    ui.set_callsign("DISCARDED".into());
    ElementHandle::find_by_accessible_label(&ui, "Delete")
        .next()
        .unwrap()
        .invoke_accessible_default_action();
    wait_for_write(&ui);
    assert_eq!(ui.get_count(), 4);
    assert_eq!(model.row_count(), 4);
    assert_eq!(ui.get_contacts(), model);
    assert!(!ui.get_editing());
    assert_eq!(ui.get_callsign(), "VE3XYZ");
    assert_eq!(ui.received(0), "1D");
    assert_eq!(ui.received(1), "western n");
    assert_eq!(
        ui.get_deleted_call(),
        "VE3XYZ",
        "Delete must retain the saved contact, not unsaved edits"
    );
    assert_eq!(operator.get_status(), ui.get_status());
    ui.invoke_draft_changed();
    assert!(!ui.get_duplicate());
    assert!(
        ElementHandle::find_by_accessible_label(&ui, "Restore VE3XYZ")
            .next()
            .is_some(),
        "Undo must survive further typing"
    );

    // A newly logged contact must remain first after restoring the older deletion.
    ui.set_callsign("K9NEW".into());
    ui.set_received(0, "2A".into());
    ui.set_received(1, "SCV".into());
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(ui.get_count(), 5);
    ui.set_callsign("VE3XYZ".into());
    ui.set_received(0, "1D".into());
    ui.set_received(1, "western n".into());
    ui.invoke_edit_contact(3);
    assert_eq!(ui.get_callsign(), "N4DEMO");
    ui.set_callsign("N4FIX".into());
    ElementHandle::find_by_accessible_label(&ui, "Restore VE3XYZ")
        .next()
        .unwrap()
        .invoke_accessible_default_action();
    wait_for_write(&ui);
    assert_eq!(ui.get_count(), 6);
    assert_eq!(ui.get_contacts(), model);
    assert_eq!(model.row_data(0).unwrap().call, "K9NEW");
    assert_eq!(model.row_data(2).unwrap(), original);
    assert!(ui.get_editing());
    assert_eq!(
        ui.get_callsign(),
        "N4FIX",
        "Undo must preserve the active correction"
    );
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(model.row_data(4).unwrap().call, "N4FIX");
    assert_eq!(model.row_data(3).unwrap().call, "K7ABC");
    assert_eq!(ui.get_callsign(), "VE3XYZ");
    assert_eq!(ui.received(1), "western n");
    assert!(ui.get_duplicate());
    assert_eq!(ui.get_deleted_call(), "");
    assert!(ElementHandle::find_by_accessible_label(&ui, "Delete")
        .next()
        .is_none());
    ui.hide().unwrap();
}

#[test]
fn multiple_deletions_can_be_undone_in_reverse_order() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, _operator, _clock) = create_app().unwrap();
    let model = ui.get_contacts();
    let original: Vec<_> = model.iter().collect();
    for remaining in (0..5).rev() {
        ui.invoke_edit_contact(0);
        ui.invoke_delete_contact();
        wait_for_write(&ui);
        assert_eq!(ui.get_count(), remaining);
        assert_eq!(model.row_count(), remaining as usize);
    }
    ui.invoke_delete_contact();
    wait_for_write(&ui);
    assert_eq!(ui.get_count(), 0);
    for restored in 1..=5 {
        ui.invoke_undo_delete();
        wait_for_write(&ui);
        assert_eq!(ui.get_count(), restored);
        assert_eq!(ui.get_contacts(), model);
    }
    assert_eq!(model.iter().collect::<Vec<_>>(), original);
    assert_eq!(ui.get_deleted_call(), "");
    ui.invoke_undo_delete();
    wait_for_write(&ui);
    assert_eq!(ui.get_count(), 5);
}

struct UiDirectory(std::path::PathBuf);
impl UiDirectory {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("logger-ui-recovery-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn database(&self) -> std::path::PathBuf {
        self.0.join("log.sqlite")
    }
    fn app(&self) -> (AppWindow, OperatorWindow, ui_adapter::AppRuntime) {
        let session = DesktopSession::open(&self.database(), SessionOptions::default()).unwrap();
        ui_adapter::create_test_app(session).unwrap()
    }
}
impl Drop for UiDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn durable_ui_starts_empty_commits_once_and_recovers_correction_and_undo() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let id;
    {
        let (ui, op, runtime) = dir.app();
        assert_eq!(ui.get_count(), 0);
        assert_eq!(ui.get_station_call(), "Not set");
        assert_eq!(op.get_sent_exchange(), "Not set");
        ui.set_callsign("K6ABC".into());
        ui.set_received(0, "2A".into());
        ui.set_received(1, "scv".into());
        ui.invoke_set_cue("Repeat section".into());
        ui.invoke_submit();
        assert_eq!(
            ui.get_count(),
            0,
            "no optimistic log row before commit completion"
        );
        assert_eq!(ui.get_callsign(), "");
        assert!(ui.get_draft_enabled());
        assert!(ui.get_storage_busy());
        assert!(!ui.get_entry_enabled());
        assert_eq!(op.get_status(), "Saving K6ABC…");
        ui.invoke_submit(); // Repeated Enter/click cannot allocate another contact.
        wait_for_write(&ui);
        assert_eq!(ui.get_count(), 1);
        assert_eq!(ui.get_cue(), "");
        assert_eq!(op.get_cue(), "");
        assert!(ui.get_status().starts_with("Logged"));
        id = runtime.state.borrow().contacts[0].identity.id;
        ui.set_callsign("NEXT".into());
        ui.set_received(0, "1D".into());
        ui.set_received(1, "western n".into());
        ui.invoke_edit_contact(0);
        ui.set_callsign("K6FIX".into());
        ui.invoke_draft_changed();
        runtime.flush(&ui, &op);
    }
    {
        let (ui, op, runtime) = dir.app();
        assert_eq!(ui.get_count(), 1);
        assert!(ui.get_editing());
        assert_eq!(ui.get_callsign(), "K6FIX");
        assert_eq!(ui.received(1), "SCV");
        assert_eq!(ui.get_edit_frequency(), "14.250");
        assert_eq!(runtime.state.borrow().editing(), Some(id));
        assert_eq!(op.get_call(), "K6FIX");
        ui.invoke_submit();
        wait_for_write(&ui);
        assert_eq!(ui.get_callsign(), "NEXT");
        assert_eq!(ui.received(1), "western n");
        // A callsign-only correction preserves the originally copied section text.
        assert_eq!(
            runtime.state.borrow().contacts[0]
                .snapshot
                .as_ref()
                .unwrap()
                .received["section"],
            "scv"
        );
        ui.invoke_edit_contact(0);
        ui.set_callsign("UNSAVED".into());
        ui.invoke_delete_contact();
        wait_for_write(&ui);
        assert_eq!(ui.get_count(), 0);
        assert_eq!(ui.get_deleted_call(), "K6FIX");
        runtime.flush(&ui, &op);
    }
    {
        let (ui, _op, runtime) = dir.app();
        assert_eq!(ui.get_count(), 0);
        assert_eq!(ui.get_deleted_call(), "K6FIX");
        assert_eq!(ui.get_callsign(), "NEXT");
        assert_eq!(ui.received(1), "western n");
        ui.invoke_undo_delete();
        wait_for_write(&ui);
        assert_eq!(ui.get_count(), 1);
        assert_eq!(ui.get_contacts().row_data(0).unwrap().call, "K6FIX");
        assert_eq!(runtime.state.borrow().contacts[0].identity.id, id);
    }
}

#[test]
fn storage_completions_advance_cqp_entry_without_timer_ticks() {
    use logger::contest::ContestConfig;

    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: true,
            renderer_name: None,
        },
    )))
    .unwrap();
    let dir = UiDirectory::new();
    let session = DesktopSession::open(
        &dir.database(),
        SessionOptions {
            config: Some(ContestConfig::cqp("K6TEST", "SCLA")),
            ..Default::default()
        },
    )
    .unwrap();
    let (ui, _, runtime) = ui_adapter::create_app(session).unwrap();
    ui.show().unwrap();
    // Start the initial serial reservation, then leave the fallback timer idle.
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(10));
    let wait_for_entry = || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !ui.get_entry_enabled() {
            assert!(std::time::Instant::now() < deadline, "{}", ui.get_status());
            std::thread::sleep(std::time::Duration::from_millis(1));
            slint::quit_event_loop().unwrap();
            slint::run_event_loop().unwrap();
        }
    };
    wait_for_entry();

    ui.set_callsign("W1AW".into());
    ui.set_received(0, "7".into());
    ui.set_received(1, "CT".into());
    ui.invoke_submit();
    assert!(!ui.get_entry_enabled());
    wait_for_entry();
    assert_eq!(ui.get_count(), 1);
    assert!(ui.get_sent_exchange().starts_with("2 "));
    ui.hide().unwrap();
    drop(runtime);
}

#[test]
fn failed_ui_save_retains_draft_and_retry_uses_same_request() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let (ui, op, _runtime) = dir.app();
    let db = rusqlite::Connection::open(dir.database()).unwrap();
    db.execute_batch("CREATE TRIGGER fail_ui_save BEFORE INSERT ON request_receipts BEGIN SELECT RAISE(ABORT,'injected failure'); END;").unwrap();
    ui.set_callsign("K6FAIL".into());
    ui.set_received(0, "2A".into());
    ui.set_received(1, "SCV".into());
    ui.invoke_submit();
    ui.set_callsign("K7NEXT".into());
    ui.set_received(0, "3A".into());
    ui.invoke_draft_changed();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !ui.get_retry_available() {
        assert!(std::time::Instant::now() < deadline);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(10));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(ui.get_count(), 0);
    assert_eq!(ui.get_callsign(), "K7NEXT");
    assert_eq!(ui.received(0), "3A");
    assert!(ui.get_draft_enabled());
    assert!(!ui.get_entry_enabled());
    assert!(ui.get_status().contains("K6FAIL"));
    assert!(ui.get_status().contains("Couldn't save"));
    assert!(ui.get_storage_message().contains("Couldn't save"));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(5));
    assert!(ui.get_storage_message().contains("Couldn't save"));
    assert_eq!(ui.get_status(), op.get_status());
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM revisions WHERE kind='create'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM draft_workspaces", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    let saved: Vec<u8> = db
        .query_row("SELECT payload FROM draft_workspaces", [], |row| row.get(0))
        .unwrap();
    let saved: logger::core::Workspace = serde_json::from_slice(&saved).unwrap();
    let logger::core::WorkspaceState::New { draft } = saved.state else {
        panic!("expected a new draft")
    };
    assert_eq!(draft.callsign, "K6FAIL");
    db.execute_batch("DROP TRIGGER fail_ui_save").unwrap();
    ui.invoke_retry_save();
    wait_for_write(&ui);
    assert_eq!(ui.get_count(), 1);
    assert_eq!(ui.get_callsign(), "K7NEXT");
    assert_eq!(ui.received(0), "3A");
    assert_eq!(
        db.query_row("SELECT count(*) FROM request_receipts", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[test]
fn selected_contact_survives_inserting_a_new_row() {
    i_slint_backend_testing::init_no_event_loop();
    let (ui, _op, _runtime) = create_app().unwrap();
    ui.set_selected_contact(2);
    let selected = ui.get_contacts().row_data(2).unwrap();
    ui.set_callsign("K6NEW".into());
    ui.set_received(0, "1D".into());
    ui.set_received(1, "SCV".into());
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(ui.get_selected_contact(), 3);
    assert_eq!(ui.get_contacts().row_data(3).unwrap(), selected);
}

#[test]
fn ui_backup_includes_contacts_and_current_workspace() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let (ui, op, runtime) = dir.app();
    ui.set_callsign("K6SAVED".into());
    ui.set_received(0, "1D".into());
    ui.set_received(1, "SCV".into());
    ui.invoke_submit();
    wait_for_write(&ui);
    ui.set_callsign("K6DRAFT".into());
    ui.invoke_draft_changed();
    ui.invoke_backup_log();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while ui.get_backup_busy() {
        assert!(std::time::Instant::now() < deadline, "{}", ui.get_status());
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(10));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(
        ui.get_status().starts_with("Backup saved to"),
        "{}",
        ui.get_status()
    );
    assert_eq!(op.get_status(), ui.get_status());
    let backups: Vec<_> = std::fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .contains(".backup-")
        })
        .collect();
    assert_eq!(backups.len(), 1);
    let restored = dir.0.join("restored.sqlite");
    logger::core::LoggingCore::restore_backup(&backups[0], &restored).unwrap();
    let recovered = DesktopSession::open(&restored, SessionOptions::default()).unwrap();
    assert_eq!(recovered.contacts.len(), 1);
    assert_eq!(recovered.entry().callsign, "K6DRAFT");
    assert_eq!(recovered.station_id, runtime.state.borrow().station_id);
}

#[test]
fn newer_typing_survives_an_older_checkpoint_completion() {
    use logger::core::{Draft, Exchange};
    let dir = UiDirectory::new();
    let mut session = DesktopSession::open(&dir.database(), SessionOptions::default()).unwrap();
    session.set_entry(Draft {
        callsign: "FIRST".into(),
        ..Default::default()
    });
    std::thread::sleep(std::time::Duration::from_millis(310));
    session.tick(); // Starts a checkpoint of FIRST without consuming its reply.
    session.set_entry(Draft {
        callsign: "NEWER".into(),
        received: Exchange::from([("section".into(), "western n".into())]),
        ..Default::default()
    });
    session.flush().unwrap();
    drop(session);
    let recovered = DesktopSession::open(&dir.database(), SessionOptions::default()).unwrap();
    assert_eq!(recovered.entry().callsign, "NEWER");
    assert_eq!(recovered.entry().received["section"], "western n");
}

#[test]
fn closing_waits_for_draft_checkpoint_and_keeps_window_on_failure() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let (ui, _op, runtime) = dir.app();
    ui.show().unwrap();
    let db = rusqlite::Connection::open(dir.database()).unwrap();
    db.execute_batch("CREATE TRIGGER fail_draft BEFORE INSERT ON draft_workspaces BEGIN SELECT RAISE(ABORT,'injected draft failure'); END;").unwrap();
    ui.set_callsign("RECOVERME".into());
    ui.invoke_draft_changed();
    ui.window().dispatch_event(WindowEvent::CloseRequested);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !ui.get_retry_available() {
        assert!(std::time::Instant::now() < deadline);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(10));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(ui.window().is_visible());
    assert_eq!(ui.get_callsign(), "RECOVERME");
    assert!(!runtime.state.borrow().closing);
    db.execute_batch("DROP TRIGGER fail_draft").unwrap();
    ui.window().dispatch_event(WindowEvent::CloseRequested);
    while ui.window().is_visible() {
        assert!(std::time::Instant::now() < deadline);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(10));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let encoded: Vec<u8> = db
        .query_row("SELECT payload FROM draft_workspaces", [], |r| r.get(0))
        .unwrap();
    let workspace: logger::core::Workspace = serde_json::from_slice(&encoded).unwrap();
    assert!(
        matches!(workspace.state,logger::core::WorkspaceState::New {draft} if draft.callsign=="RECOVERME")
    );
}

#[test]
fn demo_data_is_seeded_once_and_session_selection_is_explicit() {
    use logger::core::{LoggingCore, SessionId};
    let dir = UiDirectory::new();
    let mut demo = DesktopSession::open(
        &dir.database(),
        SessionOptions {
            demo: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(demo.contacts.len(), 5);
    let original_session = demo.definition.clone();
    for _ in 0..5 {
        let id = demo.contacts[0].identity.id;
        demo.begin_correction(id);
        demo.delete();
        demo.flush().unwrap();
    }
    drop(demo);
    let resumed = DesktopSession::open(
        &dir.database(),
        SessionOptions {
            demo: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(resumed.contacts.is_empty());
    assert_eq!(resumed.deleted.len(), 5);
    drop(resumed);
    let core = LoggingCore::open(dir.database()).unwrap();
    let mut second = original_session;
    second.id = SessionId::new();
    second.name = "Another session".into();
    core.create_session(second.clone()).unwrap().wait().unwrap();
    core.shutdown().unwrap();
    let resumed = DesktopSession::open(&dir.database(), SessionOptions::default()).unwrap();
    assert_ne!(resumed.definition.id, second.id);
    drop(resumed);
    let chosen = DesktopSession::open(
        &dir.database(),
        SessionOptions {
            session_id: Some(second.id),
            demo: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(chosen.definition.id, second.id);
    assert!(chosen.contacts.is_empty());
}

#[test]
fn application_rejects_unconfirmed_section_search_without_ui() {
    use logger::core::{Draft, Exchange, FrequencyHz, RadioMode};
    let dir = UiDirectory::new();
    let mut session = DesktopSession::open(&dir.database(), SessionOptions::default()).unwrap();
    session.set_entry(Draft {
        callsign: "K6LOOKUP".into(),
        received: Exchange::from([
            ("class".into(), "2A".into()),
            ("section".into(), "western new".into()),
        ]),
        ..Default::default()
    });
    session.submit(FrequencyHz::new(14_250_000).unwrap(), RadioMode::Usb);
    assert!(!session.locked());
    assert!(session.notice.contains("Choose a section"));
    session.flush().unwrap();
    assert!(session.contacts.is_empty());
}

fn configure_contest(ui: &AppWindow, contest: i32) {
    ui.set_setup_contest(contest);
    ui.set_setup_call("K6TEST".into());
    ui.set_setup_category(if contest == 0 { "1D" } else { "SO" }.into());
    ui.set_setup_location(if contest == 0 { "SCV" } else { "SCLA" }.into());
    ui.set_setup_operators("K6TEST".into());
    ui.set_setup_logger("K6TEST".into());
    ui.set_setup_power(100);
    ui.set_setup_source(0);
    ui.set_setup_start("2026-06-27 18:00".into());
    ui.invoke_create_session();
    wait_for_write(ui);
    assert!(ui.get_configured(), "{}", ui.get_status());
    assert_eq!(ui.get_serial_contest(), contest == 1);
}
#[test]
fn general_log_setup_logs_without_exchange_and_restores_the_draft() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let (ui, _op, runtime) = dir.app();
    let previous = ui.get_session_index();

    ui.set_setup_contest(3);
    ui.set_setup_call("K6TEST/P".into());
    ui.set_setup_log_name("Home log".into());
    ui.set_setup_location("Santa Clara".into());
    ui.invoke_create_session();
    wait_for_write(&ui);
    assert!(ui.get_general_log(), "{}", ui.get_status());
    assert_eq!(ui.get_session_name(), "Home log");
    assert_eq!(ui.get_station_call(), "K6TEST/P");
    let general = ui.get_session_index();

    ui.set_callsign("W1AW".into());
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(ui.get_count(), 1);
    assert!(runtime.state.borrow().contacts[0]
        .snapshot
        .as_ref()
        .unwrap()
        .received
        .is_empty());

    ui.set_callsign("K7DRAFT".into());
    ui.set_received(0, "57".into());
    ui.set_sent_report("59".into());
    ui.invoke_draft_changed();
    ui.invoke_switch_session(previous);
    wait_for_write(&ui);
    assert!(!ui.get_general_log());
    ui.invoke_switch_session(general);
    wait_for_write(&ui);
    assert!(ui.get_general_log());
    assert_eq!(ui.get_callsign(), "K7DRAFT");
    assert_eq!(ui.get_exchange(), "57");
    assert_eq!(ui.get_sent_report(), "59");
}

fn exports(dir: &UiDirectory) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("logger-export-")
        })
        .collect()
}
#[test]
fn field_day_setup_correction_scoring_review_bonus_and_submission_files() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let (ui, op, runtime) = dir.app();
    configure_contest(&ui, 0);
    assert_eq!(ui.get_sent_exchange(), "1D SCV");
    assert_eq!(op.get_sent_exchange(), "1D SCV");
    ui.set_callsign("W1AW".into());
    ui.set_received(0, "2A".into());
    ui.set_received(1, "CT".into());
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(ui.get_count(), 1);
    ui.invoke_edit_contact(0);
    ui.set_correction_utc("2026-06-27 18:00:00".into());
    ui.set_correction_frequency("14.030".into());
    ui.set_correction_mode(1);
    ui.set_notes("Copy checked against paper".into());
    ui.set_uncertain(true);
    ui.invoke_draft_changed();
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(runtime.state.borrow().score.claimed, 4);
    assert!(runtime.state.borrow().score.blocked());
    ui.invoke_edit_contact(0);
    ui.set_uncertain(false);
    ui.invoke_draft_changed();
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(runtime.state.borrow().score.claimed, 4);
    assert!(!runtime.state.borrow().score.blocked());
    assert_eq!(ui.get_contacts().row_data(0).unwrap().frequency, "14.030");
    ui.invoke_show_review();
    ui.set_review_name("Test Operator".into());
    ui.set_review_email("test@example.com".into());
    ui.set_review_address("1 Radio Street CA USA".into());
    ui.invoke_bonus_changed(11, 1, "".into());
    ui.invoke_save_review(0);
    wait_for_write(&ui);
    assert_eq!(runtime.state.borrow().score.claimed, 54);
    ui.invoke_save_review(1);
    wait_for_write(&ui);
    assert!(exports(&dir).is_empty());
    assert!(
        ui.get_status().contains("I've reviewed this log"),
        "{}",
        ui.get_status()
    );
    ui.set_review_attested(true);
    ui.invoke_save_review(1);
    wait_for_write(&ui);
    let files = exports(&dir);
    assert_eq!(files.len(), 1, "{}", ui.get_status());
    let summary = std::fs::read_to_string(files[0].join("field-day-summary.txt")).unwrap();
    assert!(summary.contains("Claimed score: 54"));
    assert!(summary.contains("Test Operator"));
    assert!(summary.contains("official entry form"));
    let sheet = std::fs::read_to_string(files[0].join("field-day-dupe-sheet.tsv")).unwrap();
    assert!(sheet.contains("20m\tCW\tW1AW"));
    assert_eq!(runtime.state.borrow().report.bonuses.len(), 1);
    let db = rusqlite::Connection::open(dir.database()).unwrap();
    assert!(
        db.query_row("SELECT count(*) FROM report_revisions", [], |r| r
            .get::<_, i64>(0))
            .unwrap()
            >= 3
    );
}
#[test]
fn cqp_ui_serial_allocation_fields_scoring_county_multiplier_and_cabrillo() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let (ui, op, runtime) = dir.app();
    configure_contest(&ui, 1);
    assert!(!ui.invoke_change_frequency("invalid".into()));
    assert_eq!(
        ui.get_entry_message(),
        "Enter a supported amateur-band frequency in MHz."
    );
    assert_eq!(ui.get_sent_exchange(), "1 SCLA");
    assert_eq!(op.get_sent_exchange(), "1 SCLA");
    ui.set_callsign("W1AW".into());
    ui.set_received(0, "0007".into());
    ui.set_received(1, "CT".into());
    ui.invoke_draft_changed();
    assert!(ui.get_status().contains("New multiplier"));
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(ui.get_sent_exchange(), "2 SCLA");
    assert_eq!(ui.get_contacts().row_data(0).unwrap().exchange, "0007 CT");
    ui.invoke_edit_contact(0);
    ui.set_correction_utc("2026-10-03 16:00:00".into());
    ui.set_correction_frequency("14.250".into());
    ui.set_correction_mode(0);
    ui.invoke_draft_changed();
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(runtime.state.borrow().score.claimed, 3);
    assert_eq!(ui.get_sent_exchange(), "2 SCLA");
    ui.invoke_clear_draft();
    wait_for_write(&ui);
    assert_eq!(ui.get_sent_exchange(), "3 SCLA");
    ui.invoke_show_review();
    ui.set_review_name("Test Operator".into());
    ui.set_review_email("test@example.com".into());
    ui.set_review_address("1 Radio Street CA USA".into());
    ui.set_review_attested(true);
    ui.invoke_save_review(1);
    wait_for_write(&ui);
    let files = exports(&dir);
    assert_eq!(files.len(), 1, "{}", ui.get_status());
    let log = std::fs::read_to_string(files[0].join("cqp.log")).unwrap();
    assert!(log.contains("CLAIMED-SCORE: 3"));
    assert!(log.contains("0007"));
    assert!(log.contains("CA-QSO-PARTY"));
    let qso = log
        .lines()
        .find(|l| l.starts_with("QSO:"))
        .unwrap()
        .split_whitespace()
        .collect::<Vec<_>>();
    assert_eq!(qso[6], "1");
    assert_eq!(qso[9], "0007");
}
#[test]
fn cqp_unallocated_serial_is_never_shown_after_storage_failure() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let (ui, _op, _runtime) = dir.app();
    let db = rusqlite::Connection::open(dir.database()).unwrap();
    db.execute_batch("CREATE TRIGGER fail_issue BEFORE INSERT ON serial_allocations BEGIN SELECT RAISE(ABORT,'allocation failure'); END;").unwrap();
    ui.set_setup_contest(1);
    ui.set_setup_call("K6TEST".into());
    ui.set_setup_category("SO".into());
    ui.set_setup_location("SCLA".into());
    ui.invoke_create_session();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !ui.get_retry_available() {
        assert!(std::time::Instant::now() < deadline);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(10));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(!ui.get_sent_exchange().starts_with("1 "));
    assert!(!ui.get_entry_enabled());
    assert_eq!(
        db.query_row("SELECT count(*) FROM serial_allocations", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    db.execute_batch("DROP TRIGGER fail_issue").unwrap();
    ui.invoke_retry_save();
    wait_for_write(&ui);
    assert_eq!(ui.get_sent_exchange(), "1 SCLA");
}

#[test]
fn status_regions_and_temporary_confirmations_stay_independent() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let (ui, _op, _runtime) = dir.app();
    configure_contest(&ui, 1);
    assert_eq!(ui.get_storage_message(), "");
    ui.set_callsign("W1AW".into());
    ui.set_received(0, "7".into());
    ui.set_received(1, "CT".into());
    ui.invoke_draft_changed();
    assert!(ui.received_field(1).status.contains("CT"));
    assert_eq!(ui.get_entry_message(), "");
    ui.invoke_submit();
    wait_for_write(&ui);
    assert!(ui.get_notification().starts_with("Logged"));
    assert_eq!(ui.get_storage_message(), "");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(5));
    assert_eq!(ui.get_notification(), "");
    ui.invoke_submit();
    assert!(ui.get_entry_message().starts_with("Enter "));
    assert_eq!(ui.get_notification(), "");
}

#[test]
fn every_configured_log_can_export_through_the_review_button() {
    i_slint_backend_testing::init_no_event_loop();
    for contest in 0..=1 {
        let dir = UiDirectory::new();
        let (ui, _op, runtime) = dir.app();
        ui.show().unwrap();
        configure_contest(&ui, contest);
        assert!(!ui.get_session_name().contains("practice"));
        ui.set_callsign("W1AW".into());
        ui.set_received(0, if contest == 0 { "2A" } else { "7" }.into());
        ui.set_received(1, "CT".into());
        ui.invoke_submit();
        wait_for_write(&ui);
        assert!(runtime.state.borrow().score.points > 0);
        ui.invoke_show_review();
        assert!(!runtime.state.borrow().score.blocked());
        ui.set_review_name("Test Operator".into());
        ui.set_review_email("test@example.com".into());
        ui.set_review_address("1 Radio Street CA USA".into());
        ui.set_review_attested(true);
        ElementHandle::find_by_accessible_label(&ui, "Export contest files")
            .next()
            .unwrap()
            .invoke_accessible_default_action();
        wait_for_write(&ui);
        let files = exports(&dir);
        assert_eq!(files.len(), 1, "{}", ui.get_status());
        assert!(files[0]
            .join(if contest == 0 {
                "field-day-summary.txt"
            } else {
                "cqp.log"
            })
            .exists());
        ui.hide().unwrap();
    }
}

#[test]
fn old_generated_practice_names_are_hidden_without_rewriting_the_log() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let config = logger::contest::ContestConfig::field_day("K6TEST", "1D", "SCV");
    let mut old = config.session().unwrap();
    old.name.push_str(" · practice");
    let mut value = serde_json::to_value(&config).unwrap();
    value["practice"] = serde_json::json!(true);
    old.definition = serde_json::to_vec(&value).unwrap();
    let core = logger::core::LoggingCore::open(dir.database()).unwrap();
    core.create_session(old.clone()).unwrap().wait().unwrap();
    core.shutdown().unwrap();
    let (ui, _op, runtime) = dir.app();
    assert_eq!(ui.get_session_name(), "Field Day 2026 · K6TEST");
    assert_eq!(
        ui.get_sessions().row_data(0).unwrap(),
        "Field Day 2026 · K6TEST"
    );
    assert_eq!(runtime.state.borrow().definition, old);
}

#[test]
fn setup_dialog_close_and_escape_preserve_the_current_log_and_draft() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let (ui, _op, runtime) = dir.app();
    ui.show().unwrap();
    configure_contest(&ui, 0);
    let session = runtime.state.borrow().definition.id;
    ui.set_callsign("K7DRAFT".into());
    ui.set_received(0, "2A".into());
    ui.set_received(1, "SCV".into());
    ui.invoke_draft_changed();
    let open = || {
        ElementHandle::find_by_accessible_label(&ui, "New log")
            .next()
            .unwrap()
            .invoke_accessible_default_action()
    };
    open();
    assert!(ui.get_setup_visible());
    let dark = ui.global::<Theme>().get_dark();
    ElementHandle::find_by_accessible_label(&ui, "Dark mode")
        .next()
        .unwrap()
        .invoke_accessible_default_action();
    assert_eq!(
        ui.global::<Theme>().get_dark(),
        dark,
        "background actions must be disabled"
    );
    key(&ui, Key::Escape);
    assert!(!ui.get_setup_visible());
    assert_eq!(ui.get_callsign(), "K7DRAFT");
    open();
    ui.set_setup_call("".into());
    ElementHandle::find_by_accessible_label(&ui, "Create log")
        .next()
        .unwrap()
        .invoke_accessible_default_action();
    assert!(ui.get_setup_visible());
    assert!(!ui.get_setup_message().is_empty());
    ElementHandle::find_by_accessible_label(&ui, "Close setup")
        .next()
        .unwrap()
        .invoke_accessible_default_action();
    assert!(!ui.get_setup_visible());
    assert_eq!(ui.get_setup_message(), "");
    assert_eq!(runtime.state.borrow().definition.id, session);
    assert_eq!(ui.get_callsign(), "K7DRAFT");
    assert_eq!(ui.get_exchange(), "2A SCV");
    assert_eq!(ui.get_count(), 0);
    ui.hide().unwrap();
}

#[test]
fn swap_operator_and_logger_updates_the_draft_and_respects_dialog_lock() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let (ui, _op, runtime) = dir.app();
    configure_contest(&ui, 0);
    ui.set_details_visible(true);
    ui.set_operator_call("K6ONE".into());
    ui.set_logger_call("W6TWO".into());
    ui.invoke_draft_changed();
    // Resolve visibility, then let the disclosure animation finish.
    let _ = ElementHandle::find_by_accessible_label(&ui, "Swap operator and logger").next();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(250));
    let swap = ElementHandle::find_by_accessible_label(&ui, "Swap operator and logger")
        .next()
        .unwrap();
    swap.invoke_accessible_default_action();
    assert_eq!(ui.get_operator_call(), "W6TWO");
    assert_eq!(ui.get_logger_call(), "K6ONE");
    assert_eq!(runtime.state.borrow().entry().sent["operator"], "W6TWO");
    assert_eq!(runtime.state.borrow().entry().sent["logger"], "K6ONE");
    ui.set_setup_visible(true);
    swap.invoke_accessible_default_action();
    assert_eq!(ui.get_operator_call(), "W6TWO");
    assert_eq!(ui.get_logger_call(), "K6ONE");
}

#[test]
fn review_dialog_closes_with_escape_and_header_without_changing_the_contact_draft() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let (ui, _op, runtime) = dir.app();
    configure_contest(&ui, 0);
    assert!(ui.get_review_issues().is_empty());
    ui.set_callsign("K7DRAFT".into());
    ui.set_received(0, "2A".into());
    ui.set_received(1, "SCV".into());
    ui.invoke_draft_changed();
    assert!(
        ui.get_review_issues().is_empty(),
        "closed review stays unformatted while typing"
    );
    let log = runtime.state.borrow().definition.id;
    ui.invoke_show_review();
    assert!(ui.get_review_visible());
    assert!(ui.get_review_issues().contains("No contact issues"));
    let dark = ui.global::<Theme>().get_dark();
    ElementHandle::find_by_accessible_label(&ui, "Dark mode")
        .next()
        .unwrap()
        .invoke_accessible_default_action();
    assert_eq!(ui.global::<Theme>().get_dark(), dark);
    ui.set_review_name("Unfinished review".into());
    key(&ui, Key::Escape);
    assert!(!ui.get_review_visible());
    assert_eq!(ui.get_review_name(), "Unfinished review");
    assert_eq!(ui.get_callsign(), "K7DRAFT");
    ui.invoke_show_review();
    ElementHandle::find_by_accessible_label(&ui, "Close review")
        .next()
        .unwrap()
        .invoke_accessible_default_action();
    assert!(!ui.get_review_visible());
    assert_eq!(ui.get_exchange(), "2A SCV");
    assert_eq!(runtime.state.borrow().definition.id, log);
}

#[test]
fn operator_display_is_created_only_on_request_and_reused() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let session = DesktopSession::open(&dir.database(), SessionOptions::default()).unwrap();
    let (ui, display, _runtime) = ui_adapter::create_app(session).unwrap();
    assert!(display.borrow().is_none());
    ui.set_callsign("K6TEST".into());
    ui.invoke_show_operator();
    let op = display.borrow().as_ref().unwrap().clone_strong();
    assert!(op.window().is_visible());
    assert_eq!(op.get_call(), "K6TEST");
    op.hide().unwrap();
    ui.set_callsign("W1AW".into());
    ui.invoke_show_operator();
    assert!(op.window().is_visible());
    assert_eq!(op.get_call(), "W1AW");
    op.hide().unwrap();
}

fn seed_parks(dir: &UiDirectory) {
    logger::parks::CatalogStore::beside(&dir.database())
        .import_csv(include_bytes!("../tests/fixtures/pota-parks.csv"))
        .unwrap();
}
fn configure_pota(ui: &AppWindow) {
    ui.set_setup_contest(2);
    ui.set_setup_call("K6TEST".into());
    ui.set_setup_location("US-0005".into());
    ui.set_setup_region("CA".into());
    ui.set_setup_operators("K6TEST".into());
    ui.set_setup_logger("K6TEST".into());
    ui.invoke_create_session();
    wait_for_write(ui);
    assert!(ui.get_pota_activation(), "{}", ui.get_status());
}
#[test]
fn pota_manual_logging_optional_exchange_duplicates_correction_and_adif_export() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    seed_parks(&dir);
    let (ui, _op, runtime) = dir.app();
    configure_pota(&ui);
    assert_eq!(ui.received_field(0).label, "Received report");
    assert_eq!(ui.received_field(1).label, "Other park");
    assert_eq!(ui.get_sent_exchange(), "US-0005");
    assert!(!ui.get_serial_contest());
    assert!(ui.invoke_change_frequency("18.100".into()));
    ui.set_callsign("W1AW".into());
    ui.invoke_draft_changed();
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(ui.get_count(), 1);
    assert!(!ui.get_score_summary().contains("points"));
    assert!(runtime.state.borrow().score.evaluation_error.is_none());
    ui.set_callsign("W1AW".into());
    ui.invoke_draft_changed();
    assert!(ui.get_duplicate());
    ui.set_received(1, "US-0006,CA-0008".into());
    ui.invoke_draft_changed();
    assert!(!ui.get_duplicate());
    ui.set_received(0, "57".into());
    ui.set_sent_report("59".into());
    ui.invoke_submit();
    wait_for_write(&ui);
    assert_eq!(ui.get_count(), 2);
    ui.invoke_edit_contact(1);
    ui.set_correction_mode(6);
    ui.set_received(1, "".into());
    ui.set_received(0, "".into());
    ui.set_sent_report("".into());
    ui.invoke_submit();
    wait_for_write(&ui);
    let s = runtime.state.borrow();
    let q = s
        .contacts
        .iter()
        .find_map(|c| {
            c.snapshot
                .as_ref()
                .filter(|q| q.radio_mode == logger::core::RadioMode::Other("FT8".into()))
        })
        .unwrap();
    assert!(!q.received.contains_key("their_park"));
    assert!(!q.sent.contains_key("rst_sent"));
    drop(s);
    ui.invoke_show_review();
    ui.set_review_attested(true);
    ElementHandle::find_by_accessible_label(&ui, "Export POTA ADIF")
        .next()
        .unwrap()
        .invoke_accessible_default_action();
    wait_for_write(&ui);
    let paths = exports(&dir);
    assert_eq!(paths.len(), 1, "{}", ui.get_status());
    let adi = std::fs::read_to_string(paths[0].join("activation.adi")).unwrap();
    assert!(adi.contains("<MY_SIG_INFO:7>US-0005"));
    assert!(adi.contains("<SUBMODE:3>FT8"));
    assert!(!adi.contains("CONTEST_ID"));
}

#[test]
fn park_search_selection_requires_cross_border_location_and_pins_display_details() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    seed_parks(&dir);
    let (ui, _op, runtime) = dir.app();
    ui.set_setup_contest(2);
    ui.set_setup_call("K6TEST".into());
    ui.set_setup_operators("K6TEST".into());
    ui.set_setup_logger("K6TEST".into());
    ui.set_setup_visible(true);
    ui.set_setup_location("California".into());
    ui.invoke_search_parks();
    assert!(ui.get_park_catalog_ready());
    assert_eq!(ui.get_setup_park_results().row_count(), 1);
    ui.invoke_choose_park(0);
    assert_eq!(ui.get_setup_location(), "US-0005");
    assert_eq!(ui.get_setup_region(), "CA");
    assert!(ui
        .get_setup_park_description()
        .contains("Test California Park"));
    ui.set_setup_location("Border".into());
    ui.invoke_search_parks();
    ui.invoke_choose_park(0);
    assert_eq!(ui.get_setup_location(), "US-0006");
    assert_eq!(ui.get_setup_region(), "");
    assert_eq!(ui.get_setup_park_regions().row_count(), 3);
    ui.invoke_create_session();
    assert!(!ui.get_pota_activation());
    assert!(ui.get_setup_message().contains("Choose the state/province"));
    ui.invoke_choose_park_region(2);
    assert_eq!(ui.get_setup_region(), "NV");
    ui.invoke_create_session();
    wait_for_write(&ui);
    assert!(ui.get_pota_activation(), "{}", ui.get_status());
    assert_eq!(ui.get_sent_readback(), "Test Border Preserve");
    let snapshot = runtime
        .state
        .borrow()
        .config
        .as_ref()
        .unwrap()
        .park_snapshot
        .clone()
        .unwrap();
    assert_eq!(snapshot.selected_location, "US-NV");
    let changed = String::from_utf8(include_bytes!("../tests/fixtures/pota-parks.csv").to_vec())
        .unwrap()
        .replace("Test Border Preserve,1", "Changed Name,0");
    runtime
        .state
        .borrow()
        .park_catalog
        .import_csv(changed.as_bytes())
        .unwrap();
    ui.set_callsign("W1AW".into());
    ui.invoke_draft_changed();
    assert_eq!(ui.get_sent_readback(), "Test Border Preserve");
    assert_eq!(
        runtime
            .state
            .borrow()
            .config
            .as_ref()
            .unwrap()
            .park_snapshot
            .as_ref()
            .unwrap(),
        &snapshot
    );
    ui.set_setup_visible(true);
    ui.set_setup_location("US-0099".into());
    ui.invoke_search_parks();
    assert!(!ui.get_setup_park_results().row_data(0).unwrap().active);
    ui.invoke_choose_park(0);
    assert_eq!(ui.get_setup_location(), "US-0099");
}
#[test]
fn missing_catalog_blocks_only_new_pota_logs_and_keeps_setup_draft() {
    i_slint_backend_testing::init_no_event_loop();
    let dir = UiDirectory::new();
    let (ui, _op, _runtime) = dir.app();
    ui.set_setup_visible(true);
    ui.set_setup_contest(2);
    ui.set_setup_call("K6TEST".into());
    ui.set_setup_location("US-0005".into());
    ui.invoke_create_session();
    assert!(ui.get_setup_visible());
    assert!(!ui.get_pota_activation());
    assert!(ui.get_setup_message().contains("Download or import"));
    assert_eq!(ui.get_setup_call(), "K6TEST");
    assert_eq!(ui.get_setup_location(), "US-0005");
}
