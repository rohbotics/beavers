use logger::{activity::*, core::ContactId};
use serde_json::json;
use std::collections::BTreeMap;

const SOURCE: &str = r#"
return {
  api_version = 1, id = "test.activity",
  describe = function(_, data)
    return { title = data.title, setup_fields = {}, sent_fields = {},
      received_fields = {}, serial_required = false, exports = {"adif"} }
  end,
  validate = function(settings)
    if settings.call == "" then
      return {{code="station.call", message="Enter a callsign.",
        needs_review=true, blocks_score=true, blocks_export=true}}
    end
    return {}
  end,
  evaluate = function(input)
    local rows = {}
    for _, q in ipairs(input.contacts) do
      rows[#rows+1] = {contact_id=q.id, duplicate=false, credits=1, points=1,
        duplicate_keys={{q.callsign,q.band,q.mode}}, multiplier_keys={}}
    end
    return {score={credited_qsos=#rows, points=#rows, multiplier=1, bonus=0, total=#rows},
      contacts=rows, issues={}, exports={}}
  end
}
"#;
fn package(source: &str) -> PackageSnapshot {
    PackageSnapshot::new("test.activity", source, json!({"title":"Test activity"})).unwrap()
}
fn input() -> EvaluationInput {
    EvaluationInput {
        settings: json!({"call":"W1AW"}),
        contacts: vec![],
        report: json!({}),
    }
}
fn contact(id: ContactId, time: i64) -> ContactFacts {
    ContactFacts {
        id,
        occurred_at: time,
        utc_date: "2026-11-15".into(),
        occurred_at_nanos: 0,
        callsign: "W1AW".into(),
        normalized_callsign: "W1AW".into(),
        normalized_mode: "USB".into(),
        normalized_received: BTreeMap::new(),
        frequency_hz: 14_250_000,
        band: "20m".into(),
        mode: "USB".into(),
        mode_kind: "usb".into(),
        sent: BTreeMap::new(),
        received: BTreeMap::new(),
        notes: String::new(),
        uncertain: false,
        excluded: false,
        conflicted: false,
    }
}
#[test]
fn snapshot_binds_code_data_identity_and_versions_and_round_trips_offline() {
    let snapshot = package(SOURCE);
    let saved = serde_json::to_vec(&snapshot).unwrap();
    let restored: PackageSnapshot = serde_json::from_slice(&saved).unwrap();
    assert_eq!(snapshot, restored);
    for (field, value) in [
        ("source", json!(format!("{SOURCE} "))),
        ("data", json!({"title":"Changed"})),
        ("id", json!("another.activity")),
        ("api_version", json!(99)),
        ("runtime_version", json!("changed")),
    ] {
        let mut altered: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        altered[field] = value;
        assert!(serde_json::from_value::<PackageSnapshot>(altered).is_err());
    }
    assert_eq!(
        LuaEngine::default().describe(&restored).unwrap().title,
        "Test activity"
    );
}
#[test]
fn warm_bytecode_cache_requires_matching_verified_package_content() {
    let engine = LuaEngine::default();
    let original = package(SOURCE);
    assert_eq!(engine.describe(&original).unwrap().title, "Test activity");
    assert_eq!(engine.describe(&original).unwrap().title, "Test activity");

    let changed = SOURCE.replace("title = data.title", "title = 'Changed'");
    let mut tampered = serde_json::to_value(&original).unwrap();
    tampered["source"] = json!(&changed);
    assert!(serde_json::from_value::<PackageSnapshot>(tampered).is_err());

    let revised = package(&changed);
    assert_eq!(revised.id, original.id);
    assert_eq!(engine.describe(&revised).unwrap().title, "Changed");
    assert_eq!(engine.describe(&original).unwrap().title, "Test activity");
}

#[test]
fn setup_tables_are_nested_read_only_and_can_be_projected_per_handler() {
    let source = r#"
return {
    api_version=2, id="test.setup",
    setup=function(raw)
        return {
            default={title=raw.title},
            per_handler={keys={refs={"A", "B"}, lookup={b="second", a="first"}}},
        }
    end,
    describe=function(_, refs)
        return {title=refs.title, setup_fields={}, sent_fields={}, received_fields={},
                serial_required=false, exports={"adif"}}
    end,
    keys=function(input, refs)
        assert(refs.title == nil and #refs.refs == 2)
        local keys={}
        for key, value in pairs(refs.lookup) do keys[#keys+1]={key,value} end
        for _, value in ipairs(refs.refs) do keys[#keys+1]={value} end
        input.contact.callsign="LOCAL"
        keys[#keys+1]={input.contact.callsign}
        return keys
    end
}
"#;
    let engine = LuaEngine::default();
    let package =
        PackageSnapshot::new_with_setup("test.setup", source, json!({"title":"Prepared"})).unwrap();
    assert_eq!(engine.describe(&package).unwrap().title, "Prepared");
    let definition = ActivityDefinition {
        package,
        settings: json!({}),
    };
    let input = contact(ContactId::new(), 20);
    let expected = vec![
        vec!["a", "first"],
        vec!["b", "second"],
        vec!["A"],
        vec!["B"],
        vec!["LOCAL"],
    ];
    for _ in 0..2 {
        assert_eq!(
            engine.duplicate_keys(&definition, &input).unwrap().unwrap(),
            expected
        );
        assert_eq!(input.callsign, "W1AW");
    }

    for mutation in [
        "refs.refs[1]='changed'",
        "table.insert(refs.refs, 'changed')",
    ] {
        let changed = source.replace(r#"input.contact.callsign="LOCAL""#, mutation);
        let package = definition.package.with_source(changed).unwrap();
        let altered = ActivityDefinition {
            package,
            settings: json!({}),
        };
        let error = engine.duplicate_keys(&altered, &input).unwrap_err();
        assert!(
            error.to_string().contains("read-only setup data"),
            "{error}"
        );
    }
}

#[test]
fn reused_vm_keeps_globals_and_module_state_local_to_the_call() {
    let source = r#"
        local calls=0
        return {api_version=2, id="test.reuse",
            setup=function() return {default={}} end,
            keys=function(input)
                assert(previous == nil and _G == nil and getmetatable == nil and rawset == nil)
                assert(string.dump == nil and ("").dump == nil and math.random == nil)
                previous=true
                calls=calls+1
                input.contact.callsign="LOCAL"
                string={upper=function() return "SHADOW" end}
                return {{tostring(calls), ("a"):upper(), string.upper(), input.contact.callsign}}
            end}
    "#;
    let package = PackageSnapshot::new_with_setup("test.reuse", source, json!({})).unwrap();
    let definition = ActivityDefinition {
        package,
        settings: json!({}),
    };
    let facts = contact(ContactId::new(), 20);
    let engine = LuaEngine::default();
    let expected = vec![vec!["1", "A", "SHADOW", "LOCAL"]];
    for _ in 0..3 {
        assert_eq!(
            engine.duplicate_keys(&definition, &facts).unwrap().unwrap(),
            expected
        );
        assert_eq!(facts.callsign, "W1AW");
    }
    for write in [
        "math.abs = false",
        "local library=string; library.upper=false",
        "table.insert(string, 'new')",
        "table.move({'new'}, 1, 1, 1, string)",
    ] {
        let source = source.replace("previous=true", write);
        let altered = ActivityDefinition {
            package: definition.package.with_source(source).unwrap(),
            settings: json!({}),
        };
        let error = engine.duplicate_keys(&altered, &facts).unwrap_err();
        assert!(
            error.to_string().contains("read-only sandbox library"),
            "{error}"
        );
        assert_eq!(
            engine.duplicate_keys(&definition, &facts).unwrap().unwrap(),
            expected
        );
    }
}

#[test]
fn evaluation_orders_contacts_and_replay_has_no_vm_state() {
    let mut facts = input();
    let earlier = ContactId::new();
    let later = ContactId::new();
    facts.contacts = vec![contact(later, 20), contact(earlier, 10)];
    let engine = LuaEngine::default();
    let snapshot = package(SOURCE);
    let a = engine.evaluate(&snapshot, &facts).unwrap();
    facts.contacts.reverse();
    let b = engine.evaluate(&snapshot, &facts).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.contacts[0].contact_id, earlier);
    facts.contacts.remove(0);
    assert_eq!(
        engine.evaluate(&snapshot, &facts).unwrap().contacts.len(),
        1
    );
    facts.contacts.clear();
    assert_eq!(
        engine
            .evaluate(&snapshot, &facts)
            .unwrap()
            .score
            .unwrap()
            .total,
        0
    );
}
#[test]
fn structured_issues_do_not_depend_on_message_copy() {
    let definition = ActivityDefinition {
        package: package(SOURCE),
        settings: json!({"call":""}),
    };
    let issues = LuaEngine::default().validate_settings(&definition).unwrap();
    assert_eq!(issues[0].code, "station.call");
    assert!(issues[0].blocks_export);
}
#[test]
fn noncompetitive_activity_can_omit_a_score() {
    let source = SOURCE.replace(
        "score={credited_qsos=#rows, points=#rows, multiplier=1, bonus=0, total=#rows},",
        "",
    );
    let result = LuaEngine::default()
        .evaluate(&package(&source), &input())
        .unwrap();
    assert!(result.score.is_none());
}
#[test]
fn runtime_has_no_host_io_clock_random_imports_or_error_catching() {
    let checks = r#"
assert(io == nil and os == nil and debug == nil and package == nil)
assert(require == nil and load == nil and loadfile == nil and dofile == nil)
assert(coroutine == nil and pcall == nil and xpcall == nil and collectgarbage == nil)
assert(next == nil and math.random == nil and math.randomseed == nil and string.dump == nil)
local keys = {}
for k in pairs({z=1,a=2,m=3}) do keys[#keys+1] = k end
assert(table.concat(keys,",") == "a,m,z")
"#;
    LuaEngine::default()
        .describe(&package(&format!("{checks}\n{SOURCE}")))
        .unwrap();
}
#[test]
fn runaway_scripts_and_memory_growth_fail_without_changing_inputs() {
    let facts = input();
    let saved = facts.clone();
    let loop_source = SOURCE.replace("local rows = {}", "while true do end; local rows = {}");
    let engine = LuaEngine {
        instruction_limit: 20_000,
        ..LuaEngine::default()
    };
    assert!(engine
        .evaluate(&package(&loop_source), &facts)
        .unwrap_err()
        .to_string()
        .contains("instruction limit"));
    let allocation = SOURCE.replace(
        "local rows = {}",
        "local huge = string.rep('x', 16000000); local rows = {}",
    );
    let engine = LuaEngine {
        memory_limit: 1024 * 1024,
        ..LuaEngine::default()
    };
    assert!(engine.evaluate(&package(&allocation), &facts).is_err());
    assert_eq!(facts, saved);
}
#[test]
fn invalid_identity_duplicate_input_and_inconsistent_score_are_rejected() {
    let engine = LuaEngine::default();
    let bad = SOURCE.replace("total=#rows", "total=99");
    assert!(engine.evaluate(&package(&bad), &input()).is_err());
    let bad = SOURCE.replace("id = \"test.activity\"", "id = \"other\"");
    assert!(engine.describe(&package(&bad)).is_err());
    let mut facts = input();
    let row = contact(ContactId::new(), 0);
    facts.contacts = vec![row.clone(), row];
    assert!(engine.evaluate(&package(SOURCE), &facts).is_err());
    let missing = SOURCE.replace("contacts=rows", "contacts={}");
    facts.contacts.pop();
    assert!(engine.evaluate(&package(&missing), &facts).is_err());
}

#[test]
fn fractional_values_cycles_and_protected_error_loops_are_rejected() {
    let engine = LuaEngine::default();
    let fractional = SOURCE.replace("total=#rows", "total=0.5");
    assert!(engine.evaluate(&package(&fractional), &input()).is_err());
    let cycle = SOURCE.replace("local rows = {}", "local rows = {}; rows[1] = rows");
    assert!(engine.evaluate(&package(&cycle), &input()).is_err());
    let engine = LuaEngine {
        instruction_limit: 20_000,
        ..LuaEngine::default()
    };
    let protected = SOURCE.replace(
        "local rows = {}",
        "while true do pcall(function() while true do end end) end; local rows = {}",
    );
    assert!(engine.evaluate(&package(&protected), &input()).is_err());
}
