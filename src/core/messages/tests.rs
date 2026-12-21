//! Test module of the parent facade, split out for size —
//! `super` is still the parent module, so private access and
//! `use super::*` semantics are identical to the inline mod.

use super::*;

#[test]
fn injury_name_to_level_maps_wounds_scars_and_nsys() {
    // Standard wounds.
    assert_eq!(injury_name_to_level("rightLeg", "Injury1"), 1);
    assert_eq!(injury_name_to_level("chest", "Injury3"), 3);
    // Scars are levels 4-6.
    assert_eq!(injury_name_to_level("leftArm", "Scar1"), 4);
    assert_eq!(injury_name_to_level("leftArm", "Scar3"), 6);
    // Nervous system reports under its OWN prefix — the regression: these
    // must map like Injury, not fall through to 0.
    assert_eq!(injury_name_to_level("nsys", "Nsys1"), 1);
    assert_eq!(injury_name_to_level("nsys", "Nsys2"), 2);
    assert_eq!(injury_name_to_level("nsys", "Nsys3"), 3);
    // Cleared: name equals the body-part id, or an unknown name.
    assert_eq!(injury_name_to_level("nsys", "nsys"), 0);
    assert_eq!(injury_name_to_level("rightLeg", "rightLeg"), 0);
    assert_eq!(injury_name_to_level("blood", "Transparent"), 0);
}

// ===========================================
// Stream routing precedence (route_for)
// ===========================================

fn routes(entries: &[(&str, StreamRoute)]) -> std::collections::BTreeMap<String, StreamRoute> {
    entries
        .iter()
        .map(|(id, route)| (id.to_string(), route.clone()))
        .collect()
}

fn deliver(candidates: &[&str]) -> RouteDecision {
    RouteDecision::Deliver {
        candidates: candidates.iter().map(|c| c.to_string()).collect(),
    }
}

#[test]
fn route_subscribed_window_always_wins() {
    // Even a discard route loses to a subscribed window.
    let map = routes(&[("speech", StreamRoute::Discard)]);
    assert_eq!(
        route_for("speech", true, &map, "main"),
        RouteDecision::Subscribed
    );
}

#[test]
fn route_discard_drops_orphaned_stream() {
    let map = routes(&[("speech", StreamRoute::Discard)]);
    assert_eq!(
        route_for("speech", false, &map, "main"),
        RouteDecision::Discard
    );
    // Lookup is case-insensitive, matching the legacy drop list.
    assert_eq!(
        route_for("SPEECH", false, &map, "main"),
        RouteDecision::Discard
    );
}

#[test]
fn route_main_delivers_to_main() {
    let map = routes(&[("ooc", StreamRoute::Main)]);
    assert_eq!(route_for("ooc", false, &map, "story"), deliver(&["main"]));
}

#[test]
fn route_window_prefers_window_then_fallback_then_main() {
    let map = routes(&[("bounty", StreamRoute::Window("bounty".to_string()))]);
    // Delivery takes the first candidate window that exists, so a
    // missing "bounty" window falls back to "story", then "main" —
    // never auto-creating or auto-opening anything.
    assert_eq!(
        route_for("bounty", false, &map, "story"),
        deliver(&["bounty", "story", "main"])
    );
    // Duplicates collapse (fallback already "main").
    assert_eq!(
        route_for("bounty", false, &map, "main"),
        deliver(&["bounty", "main"])
    );
}

#[test]
fn route_unrouted_stream_keeps_fallback_behavior() {
    let map = routes(&[("speech", StreamRoute::Discard)]);
    assert_eq!(
        route_for("bounty", false, &map, "story"),
        deliver(&["story", "main"])
    );
    assert_eq!(route_for("bounty", false, &map, "main"), deliver(&["main"]));
    let empty = routes(&[]);
    assert_eq!(
        route_for("anything", false, &empty, "main"),
        deliver(&["main"])
    );
}

// ===========================================
// Helper function to create minimal processor for testing
// ===========================================

fn create_test_processor() -> MessageProcessor {
    let config = Config::default();
    MessageProcessor::new(config, SavedDialogPositions::default())
}

fn make_redirect_pattern(pattern: &str) -> crate::config::HighlightPattern {
    crate::config::HighlightPattern {
        pattern: pattern.to_string(),
        fg: None,
        bg: None,
        bold: false,
        color_entire_line: false,
        fast_parse: true,
        case_insensitive: false,
        sound: None,
        sound_volume: None,
        rumble: None,
        category: None,
        squelch: false,
        silent_prompt: false,
        redirect_to: Some("alerts".to_string()),
        redirect_mode: crate::config::RedirectMode::RedirectOnly,
        replace: None,
        stream: None,
        window: None,
        set_status: None,
        status_duration: None,
        clear_status: None,
        alert: None,
        compiled_regex: None,
    }
}

// ===========================================
// GameObjects registry dual-write (migration step 2)
// ===========================================

#[test]
fn discovery_routes_container_signal_bank_popup_stream_queue() {
    // U3: no offer registry. A container sets the newly_registered
    // signal; a dialog (bank) pops up only once the user shows it; a
    // streamWindow pushes a WindowDiscovery for AppCore to bind.
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::default();

    let feed = [
        ParsedElement::Container {
            id: "77".to_string(),
            title: "Backpack".to_string(),
            target: Some("#77".to_string()),
        },
        ParsedElement::DialogOpen {
            id: "bank".to_string(),
            title: Some("Bank".to_string()),
            save: true,
            location: None,
        },
        ParsedElement::StreamWindow {
            id: "thoughts".to_string(),
            subtitle: None,
            title: Some("Thoughts".to_string()),
        },
    ];
    for element in &feed {
        processor.process_element(
            element,
            &mut game_state,
            &mut ui_state,
            &mut std::collections::HashMap::new(),
            &mut None,
            &mut false,
            &mut None,
            &mut None,
            &mut None,
            None,
        );
    }

    // Container → registry + newly-registered signal.
    assert!(game_state.objects.container("77").is_some());
    assert_eq!(
        processor.newly_registered_container,
        Some(("77".to_string(), "Backpack".to_string()))
    );
    // U6: bank does NOT pop up by default (hidden-until-shown —
    // nothing pops unless its id is in shown_dialog_ids).
    assert!(ui_state.active_dialog.is_none());
    // Stream → a WindowDiscovery for AppCore to register.
    let disc = &ui_state.pending_window_discoveries;
    assert!(disc
        .iter()
        .any(|d| d.id == "thoughts" && d.kind == crate::data::WindowDiscoveryKind::Stream));

    // But once the user shows "bank", its re-sent openDialog pops up.
    ui_state.shown_dialog_ids.insert("bank".to_string());
    processor.process_element(
        &ParsedElement::DialogOpen {
            id: "bank".to_string(),
            title: Some("Bank".to_string()),
            save: true,
            location: None,
        },
        &mut game_state,
        &mut ui_state,
        &mut std::collections::HashMap::new(),
        &mut None,
        &mut false,
        &mut None,
        &mut None,
        &mut None,
        None,
    );
    assert!(ui_state
        .active_dialog
        .as_ref()
        .is_some_and(|d| d.id == "bank"));
}

#[test]
#[ignore = "diagnostic: prints resolved rects for the real frame"]
fn uberbar_dump_resolved_rects() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::default();
    let frame1 = include_str!("../../../tests/fixtures/uberbar_frame.xml");
    let frame2 = include_str!("../../../tests/fixtures/uberbar_update_frame.xml");
    let mut parser =
        crate::parser::XmlParser::with_presets(Vec::new(), std::collections::HashMap::new());
    let mut feed =
        |ui_state: &mut UiState, gs: &mut GameState, frame: &str, proc: &mut MessageProcessor| {
            for element in &parser.parse_line(frame) {
                proc.process_element(
                    element,
                    gs,
                    ui_state,
                    &mut std::collections::HashMap::new(),
                    &mut None,
                    &mut false,
                    &mut None,
                    &mut None,
                    &mut None,
                    None,
                );
            }
        };
    feed(&mut ui_state, &mut game_state, frame1, &mut processor);
    eprintln!("--- after OPEN frame (clear=t) ---");
    {
        let d = ui_state.dialog_store.get("UberBar").unwrap();
        eprintln!(
            "  labels in store: {}",
            d.display_labels
                .iter()
                .map(|l| l.id.as_str())
                .collect::<Vec<_>>()
                .join(",")
        );
    }
    feed(&mut ui_state, &mut game_state, frame2, &mut processor);
    eprintln!("--- after UPDATE frame (no clear) ---");
    let dialog = ui_state.dialog_store.get("UberBar").unwrap();
    eprintln!(
        "  labels in store: {}",
        dialog
            .display_labels
            .iter()
            .map(|l| l.id.as_str())
            .collect::<Vec<_>>()
            .join(",")
    );
    let (controls, size) = dialog.positioned_controls().unwrap();
    eprintln!("canvas = {:?}", size);
    use crate::data::ui_state::PositionedControlKind as K;
    for c in &controls {
        let name = match c.kind {
            K::Skin(i) => format!("skin:{}", dialog.skins[i].id),
            K::ProgressBar(i) => format!("bar:{}", dialog.progress_bars[i].id),
            K::Label(i) => format!(
                "label:{}={}",
                dialog.display_labels[i].id, dialog.display_labels[i].value
            ),
            K::Button(i) => format!("btn:{}", dialog.buttons[i].id),
            K::DropDown(i) => format!("dd:{}", dialog.dropdowns[i].id),
            K::Image(i) => format!("img:{}", dialog.images[i].id),
            K::Link(i) => format!("link:{}", dialog.links[i].id),
            K::SpinBox(i) => format!("spin:{}", dialog.spinboxes[i].id),
        };
        eprintln!(
            "  {:<22} x={:6.1} y={:6.1} w={:6.1} h={:5.1}",
            name, c.rect.0, c.rect.1, c.rect.2, c.rect.3
        );
    }
}

#[test]
fn uberbar_partial_update_preserves_the_label_column() {
    // Resident panels re-send only CHANGED rows (no clear='t'). The bug:
    // display_labels were REPLACED wholesale, so an update carrying a few
    // values wiped the whole label column — the "Today:/Pulse:" labels
    // vanished and value labels jumped (their anchor_left target gone).
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::default();
    let mut parser =
        crate::parser::XmlParser::with_presets(Vec::new(), std::collections::HashMap::new());
    let mut feed = |ui: &mut UiState, gs: &mut GameState, f: &str, p: &mut MessageProcessor| {
        for e in &parser.parse_line(f) {
            p.process_element(
                e,
                gs,
                ui,
                &mut std::collections::HashMap::new(),
                &mut None,
                &mut false,
                &mut None,
                &mut None,
                &mut None,
                None,
            );
        }
    };

    // Open: a label + its value, both positioned.
    feed(&mut ui_state, &mut game_state,
            "<openDialog id='UB' resident='true'><dialogData id='UB' clear='t'>\
             <label id='ublog' value='Today:' anchor_left='ubinjury' top='5' left='5' width='50' height='15'/>\
             <label id='ublogv' value='0' justify='6' anchor_left='ublog' top='5' left='0' width='50' height='15'/>\
             </dialogData></openDialog>", &mut processor);

    // Update: ONLY the value changes, no clear, label not re-sent.
    feed(&mut ui_state, &mut game_state,
            "<dialogData id='UB'>\
             <label id='ublogv' value='42' anchor_left='ublog' top='5' left='0' width='50' height='15'/>\
             </dialogData>", &mut processor);

    let d = ui_state.dialog_store.get("UB").unwrap();
    assert!(
        d.display_labels
            .iter()
            .any(|l| l.id == "ublog" && l.value == "Today:"),
        "the label column must survive a partial update; labels: {:?}",
        d.display_labels.iter().map(|l| &l.id).collect::<Vec<_>>()
    );
    assert!(
        d.display_labels
            .iter()
            .any(|l| l.id == "ublogv" && l.value == "42"),
        "the value must update in place"
    );
    // And its anchor still resolves (value sits right of the label, not
    // collapsed to an absolute fallback).
    let (controls, _) = d.positioned_controls().unwrap();
    use crate::data::ui_state::PositionedControlKind as K;
    let xof = |id: &str| {
        d.display_labels
            .iter()
            .position(|l| l.id == id)
            .and_then(|i| {
                controls
                    .iter()
                    .find(|c| c.kind == K::Label(i))
                    .map(|c| c.rect.0)
            })
    };
    assert!(
        xof("ublogv").unwrap() > xof("ublog").unwrap(),
        "value stays right of its label"
    );
}

#[test]
fn uberbar_real_frame_multispace_positions() {
    // The REAL frame uses multi-space attribute formatting and a
    // PanelBackground skin ('ubbars') that health anchors to via
    // anchor_top='ubbars'. Assert positioned_controls() returns Some
    // (the DialogPanel renderer has no flow fallback, so None = blank).
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::default();

    let frame = "<openDialog type='dynamic' id='UberBar' title='x' location='main' resident='true'><dialogData id='UberBar' clear='t'>\
<skin id='ubinjury'    name='InjuriesPanel'    controls='nsys,head' top='5' left='5' width='100' height='150' align='nw'/>\
<label id='ublog'    value='Today:'      justify='4'  anchor_left='ubinjury'  align='n'    top='5' left='5' height='15' width='50'/>\
<image id='ubbars'    name='PanelBackground'    justify='4'  anchor_left='ubinjury'  align='n'    top='3' left='5' height='120' width='0'/>\
<progressBar id='health'    value='100'  text='193/193'  customText='t' anchor_left='ubinjury' anchor_top='ubbars'  top='3' left='4' width='100' height='15'/>\
</dialogData></openDialog>";

    let mut parser =
        crate::parser::XmlParser::with_presets(Vec::new(), std::collections::HashMap::new());
    for element in &parser.parse_line(frame) {
        processor.process_element(
            element,
            &mut game_state,
            &mut ui_state,
            &mut std::collections::HashMap::new(),
            &mut None,
            &mut false,
            &mut None,
            &mut None,
            &mut None,
            None,
        );
    }

    let dialog = ui_state.dialog_store.get("UberBar").expect("store entry");
    assert!(
        dialog.progress_bars.iter().any(|b| b.id == "health"),
        "health bar ingested"
    );
    assert!(
        dialog.display_labels.iter().any(|l| l.id == "ublog"),
        "label ingested"
    );
    let positioned = dialog.positioned_controls();
    assert!(
            positioned.is_some(),
            "positioned_controls() is None -> panel renders BLANK. bars={:?} labels={:?} their layouts: bar={:?} label={:?}",
            dialog.progress_bars.iter().map(|b| &b.id).collect::<Vec<_>>(),
            dialog.display_labels.iter().map(|l| &l.id).collect::<Vec<_>>(),
            dialog.progress_bars.first().map(|b| b.layout.is_some()),
            dialog.display_labels.first().map(|l| l.layout.is_some()),
        );
}

#[test]
fn uberbar_resident_open_dialog_registers_a_dialogpanel_discovery() {
    // Bug repro: launching uberbar_eo (a resident openDialog id='UberBar')
    // never adds a row to the Windows list. Trace parse -> process and
    // assert a DialogPanel discovery is queued for AppCore to register.
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::default();

    // The real opening frame the script emits (trimmed).
    let frame = "<closeDialog id='UberBar'/>\
            <openDialog type='dynamic' id='UberBar' title=\"Nisugi's Uberbar\" target='UberBar' location='main' height='282' width='190' resident='true'>\
            <dialogData id='UberBar' clear='t'>\
            <skin id='ubinjury' name='InjuriesPanel' controls='nsys,leftArm,rightArm' top='5' left='5' width='100' height='150' align='nw'/>\
            <progressBar id='health' value='95' text='95/100' customText='t' anchor_left='ubinjury' anchor_top='ubbars' top='3' left='4' width='100' height='15'/>\
            </dialogData></openDialog>";

    let mut parser =
        crate::parser::XmlParser::with_presets(Vec::new(), std::collections::HashMap::new());
    let elements = parser.parse_line(frame);

    // The parser must emit a DialogPanelOpen for the resident dialog.
    assert!(
        elements
            .iter()
            .any(|e| matches!(e, ParsedElement::DialogPanelOpen { id, .. } if id == "UberBar")),
        "parser did not emit DialogPanelOpen for UberBar; got: {:?}",
        elements
            .iter()
            .map(|e| format!("{:?}", std::mem::discriminant(e)))
            .collect::<Vec<_>>()
    );

    for element in &elements {
        processor.process_element(
            element,
            &mut game_state,
            &mut ui_state,
            &mut std::collections::HashMap::new(),
            &mut None,
            &mut false,
            &mut None,
            &mut None,
            &mut None,
            None,
        );
    }

    // And processing it must queue a DialogPanel discovery.
    assert!(
        ui_state
            .pending_window_discoveries
            .iter()
            .any(|d| d.id == "UberBar" && d.kind == crate::data::WindowDiscoveryKind::DialogPanel),
        "no DialogPanel discovery queued for UberBar (is claims_dialog('UberBar') wrongly true? \
             discoveries: {:?})",
        ui_state
            .pending_window_discoveries
            .iter()
            .map(|d| (&d.id, &d.kind))
            .collect::<Vec<_>>()
    );
}

#[test]
fn dialog_popup_gated_on_shown_dialog_ids() {
    // U6: a dialog pops up ONLY if the user has shown it (its id in
    // shown_dialog_ids). Empty set = nothing pops up.
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::default();
    let open = |id: &str| ParsedElement::DialogOpen {
        id: id.to_string(),
        title: Some(id.to_string()),
        save: false,
        location: None,
    };

    // Not shown → no popup.
    processor.process_element(
        &open("shop"),
        &mut game_state,
        &mut ui_state,
        &mut std::collections::HashMap::new(),
        &mut None,
        &mut false,
        &mut None,
        &mut None,
        &mut None,
        None,
    );
    assert!(ui_state.active_dialog.is_none());

    // Shown → pops up.
    ui_state.shown_dialog_ids.insert("shop".to_string());
    processor.process_element(
        &open("shop"),
        &mut game_state,
        &mut ui_state,
        &mut std::collections::HashMap::new(),
        &mut None,
        &mut false,
        &mut None,
        &mut None,
        &mut None,
        None,
    );
    assert!(ui_state
        .active_dialog
        .as_ref()
        .is_some_and(|d| d.id == "shop"));
}

#[test]
fn hidden_combat_dialogdata_never_opens_popup() {
    // Real shapes from a 2026-07-28 session log: the combat window is a
    // RESIDENT openDialog (so no DialogOpen is emitted) whose dialogData
    // then arrives both embedded and standalone. The user never showed
    // 'combat', so none of it may create the generic popup.
    let mut parser = crate::parser::XmlParser::new();
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::default();

    let lines = [
            "<openDialog type='dynamic' id='combat' title='Combat' location='right' target='combat' height='288' resident='true'><dialogData id='combat' clear='t'><image id='unsheathe' name='SwordBtn' cmd='_ready weapon' tooltip='Unsheathe Weapon' echo='ready weapon' align='n' top='3' left='-50' height='29' width='29'/></dialogData></openDialog>",
            "<dialogData id='combat'><progressBar id='pbarStance' value='100' text='defensive (100%)' top='51' width='130' height='16' left='0' align='n' tooltip='Percent of stance contributing to defense'/></dialogData>",
            "<dialogData id='combat'><cmdButton id='cmdDefStance' value='defense' cmd='_stance defensive' tooltip='Assume a Defensive Stance' echo='stance defensive' height='20' width='55' top='70' left='0' align='nw'/><cmdButton id='cmdTarget' value='target' cmd='target random' tooltip='Select a Random Target' height='20' width='55' top='93' left='0' align='nw'/></dialogData>",
        ];
    for line in &lines {
        for element in parser.parse_line(line) {
            processor.process_element(
                &element,
                &mut game_state,
                &mut ui_state,
                &mut std::collections::HashMap::new(),
                &mut None,
                &mut false,
                &mut None,
                &mut None,
                &mut None,
                None,
            );
        }
    }

    assert!(
        ui_state.active_dialog.is_none(),
        "hidden combat dialogData opened the generic popup: {:?}",
        ui_state.active_dialog.as_ref().map(|d| &d.id)
    );
    // It was recorded as a DialogPanel discovery (Hidden by default).
    let disc = ui_state
        .pending_window_discoveries
        .iter()
        .find(|d| d.id == "combat");
    assert!(
        disc.is_some_and(|d| d.kind == crate::data::WindowDiscoveryKind::DialogPanel),
        "combat should be a DialogPanel discovery"
    );
    // Even hidden, its full state accumulated in the store, so showing
    // it later renders fully formed rather than from deltas.
    let stored = ui_state.dialog_store.get("combat").expect("combat stored");
    assert_eq!(stored.progress_bars.len(), 1, "stance bar stored");
    assert_eq!(stored.buttons.len(), 2, "both stance/target buttons stored");
}

#[test]
fn combat_registers_as_resident_and_ingests_all_controls() {
    // The real login-time combat panel (2026-01 log): resident
    // openDialog + the full set of dialogData chunks. It must register
    // as a RESIDENT dialog offer and accumulate every control type in
    // the store (icons, links, spinbox, buttons, dropdowns, bar).
    let mut parser = crate::parser::XmlParser::new();
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::default();

    let lines = [
            "<openDialog type='dynamic' id='combat' title='Combat' location='right' target='combat' height='288' resident='true'><dialogData id='combat' clear='t'><image id='unsheathe' name='SwordBtn' cmd='_ready weapon' tooltip='Unsheathe Weapon' align='n' top='3' left='-50' height='29' width='29'/><link id='lnConfigure' value='configure' cmd='_cmbtpl configure dialog' top='30' align='n' left='0'/></dialogData></openDialog>",
            "<dialogData id='combat'><progressBar id='pbarStance' value='100' text='defensive (100%)' top='51' width='130' height='16' left='0' align='n'/></dialogData>",
            "<dialogData id='combat'><cmdButton id='cmdDefStance' value='defense' cmd='_stance defensive' top='70' left='0' align='nw'/><cmdButton id='cmdOffStance' value='offense' cmd='_stance offensive' top='70' left='0' align='ne'/></dialogData>",
            "<dialogData id='combat'><dropDownBox id='dDBStance' value='defensive' cmd='_stance %dDBStance%' content_text='offensive,defensive' content_value='offensive,defensive' top='70' anchor_left='cmdDefStance' anchor_right='cmdOffStance'/></dialogData>",
            "<dialogData id='combat'><upDownEditBox id='uDEQuickstrike' min='-60' max='60' value='-1' top='231' left='0' width='50' height='26'/><cmdButton id='cmdQuickstrike' value='prepare to quickstrike' cmd='quickstrike %uDEQuickstrike%' top='234' left='53'/></dialogData>",
            "<dialogData id='combat'><link id='lnSkin' value='skin' cmd='_skin' top='260' left='0'/><link id='mstrike' value='multistrike' cmd='mstrike'/></dialogData>",
        ];
    for line in &lines {
        for element in parser.parse_line(line) {
            processor.process_element(
                &element,
                &mut game_state,
                &mut ui_state,
                &mut std::collections::HashMap::new(),
                &mut None,
                &mut false,
                &mut None,
                &mut None,
                &mut None,
                None,
            );
        }
    }

    // Combat is recorded as a DialogPanel discovery (Hidden by default)
    // and never pops up as a transient dialog.
    let disc = ui_state
        .pending_window_discoveries
        .iter()
        .find(|d| d.id == "combat")
        .expect("combat discovery");
    assert_eq!(disc.kind, crate::data::WindowDiscoveryKind::DialogPanel);
    assert!(ui_state.active_dialog.is_none(), "no transient popup");

    // Store accumulated the whole panel.
    let s = ui_state.dialog_store.get("combat").expect("stored");
    assert_eq!(s.images.len(), 1, "sword icon");
    assert_eq!(s.buttons.len(), 3, "defense + offense + quickstrike");
    assert_eq!(s.dropdowns.len(), 1, "stance");
    assert_eq!(s.spinboxes.len(), 1, "quickstrike offset");
    assert_eq!(s.progress_bars.len(), 1, "stance bar");
    assert_eq!(s.links.len(), 3, "configure + skin + multistrike");
    // %id% resolves the spinbox value in a button command.
    assert_eq!(
        s.command_with_placeholders("quickstrike %uDEQuickstrike%"),
        "quickstrike -1"
    );
}

#[test]
fn shown_dialog_updates_replace_controls_by_id() {
    // The always-ingest store replaces same-id controls (no pile-up) on
    // every dialogData refresh — independent of whether it's shown.
    // Assert against the store (the update-by-id happens there).
    let mut parser = crate::parser::XmlParser::new();
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::default();

    let chunk = "<dialogData id='combat'><cmdButton id='cmdTarget' value='target' cmd='target random' top='93' left='0'/><cmdButton id='cmdAttack' value='attack' cmd='attack' top='93' left='55'/><dropDownBox id='dDBStance' value='defensive' cmd='_stance %dDBStance%' content_text='offensive,defensive' content_value='offensive,defensive' top='70'/></dialogData>";
    let updated = "<dialogData id='combat'><dropDownBox id='dDBStance' value='offensive' cmd='_stance %dDBStance%' content_text='offensive,defensive' content_value='offensive,defensive' top='70'/></dialogData>";
    for line in [chunk, chunk, updated] {
        for element in parser.parse_line(line) {
            processor.process_element(
                &element,
                &mut game_state,
                &mut ui_state,
                &mut std::collections::HashMap::new(),
                &mut None,
                &mut false,
                &mut None,
                &mut None,
                &mut None,
                None,
            );
        }
    }

    let dialog = ui_state.dialog_store.get("combat").expect("stored");
    // Re-sent controls replaced their same-id entries, no pile-up
    // (the old extend produced target/attack duplicates live).
    assert_eq!(dialog.buttons.len(), 2, "buttons: {:?}", dialog.buttons);
    assert_eq!(dialog.dropdowns.len(), 1);
    // The refresh updated the dropdown's current value...
    assert_eq!(dialog.dropdowns[0].value, "offensive");
    // ...which %id% substitution resolves in sibling commands.
    assert_eq!(
        dialog.command_with_placeholders("_stance %dDBStance%"),
        "_stance offensive"
    );
}

#[test]
fn container_feed_populates_registry_in_parallel() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::default();

    // Real look-in-container sequence: <container> then
    // <clearContainer> then header + item <inv> lines.
    let feed = [
        ParsedElement::Container {
            id: "77".to_string(),
            title: "Bandolier".to_string(),
            target: Some("#77".to_string()),
        },
        ParsedElement::ClearContainer {
            id: "77".to_string(),
        },
        ParsedElement::ContainerItem {
            container_id: "77".to_string(),
            content: r#"In the <a exist="77" noun="bandolier">bandolier</a>:"#.to_string(),
        },
        ParsedElement::ContainerItem {
            container_id: "77".to_string(),
            content: r#" a <a exist="101" noun="crystal">quartz crystal</a>"#.to_string(),
        },
        ParsedElement::ContainerItem {
            container_id: "77".to_string(),
            content: r#" a <a exist="102" noun="sword">short sword</a>"#.to_string(),
        },
    ];
    for element in &feed {
        processor.process_element(
            element,
            &mut game_state,
            &mut ui_state,
            &mut std::collections::HashMap::new(),
            &mut None,
            &mut false,
            &mut None,
            &mut None,
            &mut None,
            None,
        );
    }

    // Registry holds the two items, header skipped, ids intact.
    let items = game_state.objects.items_in("77");
    assert_eq!(items.len(), 2, "header excluded, both items kept");
    assert_eq!(items[0].id, "101");
    assert_eq!(items[0].name, "quartz crystal");
    assert_eq!(items[1].id, "102");
}

#[test]
fn stow_container_feed_targets_object_in_registry() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::default();

    let feed = [
        ParsedElement::Container {
            id: "stow".to_string(),
            title: "My Shroud".to_string(),
            target: Some("#691".to_string()),
        },
        ParsedElement::ClearContainer {
            id: "stow".to_string(),
        },
        ParsedElement::ContainerItem {
            container_id: "stow".to_string(),
            content: r#"In the <a exist="691" noun="shroud">shroud</a>:"#.to_string(),
        },
        ParsedElement::ContainerItem {
            container_id: "stow".to_string(),
            content: r#" a <a exist="742" noun="feather">disir feather</a>"#.to_string(),
        },
    ];
    for element in &feed {
        processor.process_element(
            element,
            &mut game_state,
            &mut ui_state,
            &mut std::collections::HashMap::new(),
            &mut None,
            &mut false,
            &mut None,
            &mut None,
            &mut None,
            None,
        );
    }

    // Header (the shroud object) skipped via command_target, feather
    // kept; the command target is the object id, not "#stow".
    let items = game_state.objects.items_in("stow");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "742");
    assert_eq!(
        game_state
            .objects
            .container("stow")
            .unwrap()
            .command_target(),
        "691"
    );
}

// ===========================================
// Active effect expiry derivation
// ===========================================

#[test]
fn test_active_effect_derives_expires_at_from_game_time() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::default();
    game_state.game_time = 1_000_000;

    let element = ParsedElement::ActiveEffect {
        category: "Buffs".to_string(),
        id: "509".to_string(),
        value: 92,
        text: "Strength of the Bull".to_string(),
        time: "00:01:05".to_string(),
    };
    processor.process_element(
        &element,
        &mut game_state,
        &mut ui_state,
        &mut std::collections::HashMap::new(),
        &mut None,
        &mut false,
        &mut None,
        &mut None,
        &mut None,
        None,
    );

    let store = game_state.effects.get("Buffs").expect("Buffs store");
    assert_eq!(store.effects.len(), 1);
    assert_eq!(store.effects[0].expires_at, Some(1_000_065));

    // Unparseable duration -> no expiry
    let element = ParsedElement::ActiveEffect {
        category: "Buffs".to_string(),
        id: "905".to_string(),
        value: 100,
        text: "Prestidigitation".to_string(),
        time: "Indefinite".to_string(),
    };
    processor.process_element(
        &element,
        &mut game_state,
        &mut ui_state,
        &mut std::collections::HashMap::new(),
        &mut None,
        &mut false,
        &mut None,
        &mut None,
        &mut None,
        None,
    );
    let store = game_state.effects.get("Buffs").expect("Buffs store");
    let indef = store.effects.iter().find(|e| e.id == "905").unwrap();
    assert_eq!(indef.expires_at, None);
}

// ===========================================
// dashboard runtime auto-discovery of status indicators
// ===========================================

// ===========================================
// seen-streams registry (custom-window authoring source)
// ===========================================

#[test]
fn test_note_seen_stream_records_ids_sorted() {
    let mut processor = create_test_processor();
    processor.note_seen_stream("familiar", None);
    processor.note_seen_stream("bounty", None);
    let seen = processor.seen_streams();
    assert_eq!(
        seen,
        vec![("bounty".to_string(), None), ("familiar".to_string(), None),]
    );
}

#[test]
fn test_note_seen_stream_skips_main_and_blank() {
    let mut processor = create_test_processor();
    processor.note_seen_stream("main", None);
    processor.note_seen_stream("MAIN", None);
    processor.note_seen_stream("   ", None);
    assert!(processor.seen_streams().is_empty());
}

#[test]
fn trailing_blank_bounty_line_does_not_replace_current_task() {
    let mut processor = create_test_processor();
    let mut ui_state = UiState::default();

    // Command echo makes later blank lines "interior" to the overall message
    // chunk, even though they are empty within the bounty stream itself.
    processor.current_stream = "main".to_string();
    processor.current_segments = vec![TextSegment::plain(">bounty")];
    processor.flush_current_stream(&mut ui_state);

    processor.current_stream = "bounty".to_string();
    processor.current_segments = vec![TextSegment::plain(
        "You have been tasked to recover a carved malachite bracelet that an unfortunate citizen lost after being attacked by an Illoke elder in the bowels of Thanatoph near Wehnimer's Landing.  The heirloom can be identified by the initials MZ engraved upon it.  Hunt down the creature and LOOT the item from its corpse.",
    )];
    processor.flush_current_stream(&mut ui_state);
    let (_, compact) = processor.take_bounty_buffer().expect("task buffered");
    assert_eq!(compact[0], "LOOT Heirloom");

    // A formatting line after the task must not become the authoritative
    // bounty merely because another stream already emitted visible text.
    processor.current_segments = vec![TextSegment::plain("")];
    processor.flush_current_stream(&mut ui_state);
    assert!(
        processor.take_bounty_buffer().is_none(),
        "blank formatting replaced the current bounty"
    );
}

#[test]
fn test_note_seen_stream_label_fills_without_clobber() {
    let mut processor = create_test_processor();
    // First seen with no label, then a title arrives -> label fills in.
    processor.note_seen_stream("room", None);
    processor.note_seen_stream("room", Some("Room"));
    assert_eq!(
        processor.seen_streams(),
        vec![("room".to_string(), Some("Room".to_string()))]
    );
    // A later push without a title must not wipe the known label.
    processor.note_seen_stream("room", None);
    assert_eq!(
        processor.seen_streams(),
        vec![("room".to_string(), Some("Room".to_string()))]
    );
}

// ===========================================
// map_stream_to_window tests - core game streams
// ===========================================

#[test]
fn test_map_stream_main() {
    let processor = create_test_processor();
    assert_eq!(processor.map_stream_to_window("main"), "main");
}

#[test]
fn test_map_stream_room() {
    let processor = create_test_processor();
    assert_eq!(processor.map_stream_to_window("room"), "room");
}

#[test]
fn test_map_stream_inventory() {
    let processor = create_test_processor();
    assert_eq!(processor.map_stream_to_window("inv"), "inventory");
}

// ===========================================
// Redirect match tests
// ===========================================

#[test]
fn test_redirect_fast_parse_ignores_empty_literals() {
    let mut config = Config::default();
    config.highlight_settings.redirect_enabled = true;
    config
        .highlights
        .insert("empty_redirect".to_string(), make_redirect_pattern("||"));

    let processor = MessageProcessor::new(config, SavedDialogPositions::default());
    let result = processor.check_redirect_match("anything");
    assert!(result.is_none());
}

#[test]
fn test_redirect_fast_parse_longest_match_wins() {
    let mut config = Config::default();
    config.highlight_settings.redirect_enabled = true;
    config.highlights.insert(
        "longest_redirect".to_string(),
        make_redirect_pattern("a|ab|abc"),
    );

    let processor = MessageProcessor::new(config, SavedDialogPositions::default());
    let result = processor.check_redirect_match("zz abc zz");
    assert!(matches!(
        result,
        Some((_window, crate::config::RedirectMode::RedirectOnly, 3))
    ));
}

// ===========================================
// Emoji shortcode toggle tests
// ===========================================

#[test]
fn test_emoji_shortcodes_applied_when_enabled() {
    let mut processor = create_test_processor();
    assert!(processor.config.ui.emoji_shortcodes, "default must be on");
    processor.current_segments = vec![TextSegment::plain("You :grin: at 12:30:45.")];
    processor.apply_emoji_shortcodes();
    assert_eq!(
        processor.current_segments[0].text,
        "You \u{1F601} at 12:30:45."
    );
}

#[test]
fn test_emoji_shortcodes_toggle_off_passthrough() {
    let mut config = Config::default();
    config.ui.emoji_shortcodes = false;
    let mut processor = MessageProcessor::new(config, SavedDialogPositions::default());
    processor.current_segments = vec![TextSegment::plain("You :grin: at :notarealcode:.")];
    processor.apply_emoji_shortcodes();
    assert_eq!(
        processor.current_segments[0].text,
        "You :grin: at :notarealcode:."
    );
}

// ===========================================
// Widget data generation tests
// ===========================================

fn process_component(
    processor: &mut MessageProcessor,
    game_state: &mut GameState,
    id: &str,
    value: &str,
) {
    let mut room_components = std::collections::HashMap::new();
    let mut current_room_component = None;
    let mut room_dirty = false;
    processor.handle_component(
        id,
        value,
        game_state,
        &mut room_components,
        &mut current_room_component,
        &mut room_dirty,
    );
}

#[test]
fn test_room_component_generations_bump_on_change_only() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();

    let players_v1 = "Also here: <a exist='-123' noun='Bob'>Bob</a>";
    process_component(&mut processor, &mut game_state, "room players", players_v1);
    assert_eq!(game_state.room_players_generation, 1);
    assert_eq!(game_state.room_players.len(), 1);

    // Identical re-send: previous_room_components dedup must skip processing
    process_component(&mut processor, &mut game_state, "room players", players_v1);
    assert_eq!(
        game_state.room_players_generation, 1,
        "unchanged component must not bump"
    );

    // Real change bumps again
    process_component(
        &mut processor,
        &mut game_state,
        "room players",
        "Also here: <a exist='-456' noun='Alice'>Alice</a>",
    );
    assert_eq!(game_state.room_players_generation, 2);
}

/// Brief mode: a plain living player, no status.
#[test]
fn test_room_players_plain_living() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    process_component(
        &mut processor,
        &mut game_state,
        "room players",
        "Also here: <a exist=\"-1\" noun=\"Bob\">Bob</a>",
    );
    assert_eq!(game_state.room_players.len(), 1);
    let p = &game_state.room_players[0];
    assert_eq!(p.name, "Bob");
    assert!(!p.dead);
    assert_eq!(p.primary_status, None);
    assert_eq!(p.secondary_status, None);
}

/// Brief mode: parenthetical status "(sitting)".
#[test]
fn test_room_players_brief_paren_status() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    process_component(
        &mut processor,
        &mut game_state,
        "room players",
        "Also here: <a exist=\"-1\" noun=\"Kerl\">Kerl</a> (sitting), \
             <a exist=\"-2\" noun=\"Zoleta\">Zoleta</a>",
    );
    assert_eq!(game_state.room_players.len(), 2);
    assert_eq!(
        game_state.room_players[0].secondary_status.as_deref(),
        Some("sitting")
    );
    // The following player must not absorb Kerl's status.
    assert_eq!(game_state.room_players[1].secondary_status, None);
    assert_eq!(game_state.room_players[1].name, "Zoleta");
}

/// Verbose mode: "who is lying down" maps to the canonical "prone".
#[test]
fn test_room_players_verbose_lying_down_maps_to_prone() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    process_component(
        &mut processor,
        &mut game_state,
        "room players",
        "Also here: <a exist=\"-1\" noun=\"Ruuzakilr\">Ruuzakilr</a> who is lying down, \
             <a exist=\"-2\" noun=\"Torgaben\">Torgaben</a>",
    );
    assert_eq!(game_state.room_players.len(), 2);
    assert_eq!(
        game_state.room_players[0].secondary_status.as_deref(),
        Some("prone")
    );
    assert!(!game_state.room_players[0].dead);
    assert_eq!(game_state.room_players[1].secondary_status, None);
}

/// Dead marker: "the body of" sets the dead flag; name stays clean.
#[test]
fn test_room_players_dead_body_of() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    process_component(
        &mut processor,
        &mut game_state,
        "room players",
        "Also here: <a exist=\"-1\" noun=\"Braendon\">Braendon</a>, \
             the body of <a exist=\"-2\" noun=\"Briar\">Briar</a> (prone)",
    );
    assert_eq!(game_state.room_players.len(), 2);
    assert!(!game_state.room_players[0].dead);
    let briar = &game_state.room_players[1];
    assert_eq!(briar.name, "Briar");
    assert!(briar.dead, "\"the body of\" must set dead");
    assert_eq!(briar.secondary_status.as_deref(), Some("prone"));
}

/// The stacked case straight from live logs: dead AND verbose posture.
#[test]
fn test_room_players_dead_plus_verbose() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    process_component(
        &mut processor,
        &mut game_state,
        "room players",
        "Also here: the body of <a exist=\"-1\" noun=\"Lanthilas\">Lanthilas</a> who is lying down",
    );
    assert_eq!(game_state.room_players.len(), 1);
    let p = &game_state.room_players[0];
    assert_eq!(p.name, "Lanthilas");
    assert!(p.dead);
    assert_eq!(p.secondary_status.as_deref(), Some("prone"));
}

/// Title prefixes ("Arena Occultist", "Lord") must NOT become a status
/// (regression guard for the "-> [Occ]" / "-> [Lord]" bug).
#[test]
fn test_room_players_title_prefix_is_not_a_status() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    process_component(
        &mut processor,
        &mut game_state,
        "room players",
        "Also here: Arena Occultist <a exist=\"-1\" noun=\"Sugiin\">Sugiin</a>, \
             Lord <a exist=\"-2\" noun=\"Kazner\">Kazner</a> who is lying down",
    );
    assert_eq!(game_state.room_players.len(), 2);
    let sugiin = &game_state.room_players[0];
    assert_eq!(sugiin.name, "Sugiin");
    assert!(!sugiin.dead);
    assert_eq!(sugiin.primary_status, None, "title must not be a status");
    assert_eq!(sugiin.secondary_status, None);
    // Title + verbose posture together: title dropped, posture kept.
    let kazner = &game_state.room_players[1];
    assert_eq!(kazner.primary_status, None, "title must not be a status");
    assert_eq!(kazner.secondary_status.as_deref(), Some("prone"));
}

/// Legacy article-gated prepended status ("a stunned <link>") still works.
#[test]
fn test_room_players_article_gated_prepended_status() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    process_component(
        &mut processor,
        &mut game_state,
        "room players",
        "Also here: a stunned <a exist=\"-1\" noun=\"Bob\">Bob</a>",
    );
    assert_eq!(game_state.room_players.len(), 1);
    assert_eq!(
        game_state.room_players[0].primary_status.as_deref(),
        Some("stunned")
    );
}

/// Unknown verbose posture passes through raw (nothing silently dropped).
#[test]
fn test_room_players_unknown_verbose_passes_through() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    process_component(
        &mut processor,
        &mut game_state,
        "room players",
        "Also here: <a exist=\"-1\" noun=\"Bob\">Bob</a> who is floating serenely",
    );
    assert_eq!(game_state.room_players.len(), 1);
    assert_eq!(
        game_state.room_players[0].secondary_status.as_deref(),
        Some("floating serenely")
    );
}

#[test]
fn test_room_objs_bumps_creature_and_object_generations() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();

    let objs = "You also see <a exist='789' noun='rock'>a rock</a>.";
    process_component(&mut processor, &mut game_state, "room objs", objs);
    assert_eq!(game_state.room_creatures_generation, 1);
    assert_eq!(game_state.room_objects_generation, 1);

    // Identical re-send: no bumps
    process_component(&mut processor, &mut game_state, "room objs", objs);
    assert_eq!(game_state.room_creatures_generation, 1);
    assert_eq!(game_state.room_objects_generation, 1);
}

// Flatten a styled line's segments to plaintext for readable assertions.
fn line_text(line: &crate::data::widget::StyledLine) -> String {
    line.segments.iter().map(|s| s.text.as_str()).collect()
}

#[test]
fn test_room_desc_mirrors_styled_lines_with_links_to_game_state() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();

    // Fresh state: no prose, generation 0.
    assert!(game_state.room_description.is_empty());
    assert_eq!(game_state.room_description_generation, 0);

    // A desc component with a scenery link must be mirrored WITH its
    // styling and clickable link intact — not flattened to plaintext.
    let desc = "A mossy <a exist='1' noun='fountain'>marble fountain</a> stands here.";
    process_component(&mut processor, &mut game_state, "room desc", desc);
    assert_eq!(game_state.room_description.len(), 1);
    assert_eq!(
        line_text(&game_state.room_description[0]),
        "A mossy marble fountain stands here.",
        "prose text must be preserved"
    );
    // The clickable scenery link must survive — this is the whole point
    // of carrying styled lines rather than plaintext.
    let has_fountain_link = game_state.room_description[0]
        .segments
        .iter()
        .any(|s| s.link_data.as_ref().is_some_and(|l| l.exist_id == "1"));
    assert!(
        has_fountain_link,
        "the scenery link (exist_id=1) must survive to the phone: {:?}",
        game_state.room_description[0].segments
    );
    assert_eq!(game_state.room_description_generation, 1);
}

#[test]
fn test_room_desc_bumps_only_on_change() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();

    let desc = "A quiet clearing.";
    process_component(&mut processor, &mut game_state, "room desc", desc);
    assert_eq!(game_state.room_description_generation, 1);

    // Identical re-send: the component dedup skips it — no bump.
    process_component(&mut processor, &mut game_state, "room desc", desc);
    assert_eq!(
        game_state.room_description_generation, 1,
        "unchanged room desc must not bump the generation"
    );

    // A real change bumps and replaces.
    process_component(&mut processor, &mut game_state, "room desc", "A dark cave.");
    assert_eq!(game_state.room_description_generation, 2);
    assert_eq!(game_state.room_description.len(), 1);
    assert_eq!(line_text(&game_state.room_description[0]), "A dark cave.");
}

#[test]
fn test_room_desc_clears_on_empty_component() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();

    process_component(
        &mut processor,
        &mut game_state,
        "room desc",
        "A grand hall.",
    );
    assert_eq!(game_state.room_description.len(), 1);
    assert_eq!(game_state.room_description_generation, 1);

    // An empty desc component clears the mirrored prose and bumps.
    process_component(&mut processor, &mut game_state, "room desc", "");
    assert!(
        game_state.room_description.is_empty(),
        "empty room desc component must clear the mirrored prose"
    );
    assert_eq!(game_state.room_description_generation, 2);
}

#[test]
fn test_spellbook_mirrors_to_game_state_on_prompt_flush() {
    // Drive a real Spells stream + prompt the way the game sends it: each
    // <pushStream id="Spells"> line accumulates, and the prompt flushes the
    // buffer. The spellbook must then be mirrored onto GameState as styled
    // lines (keeping spell coloring/links) for remote clients.
    let mut parser = crate::parser::XmlParser::new();
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::default();

    let lines = [
        "<pushStream id='Spells'/>Elemental Defense III (503)   00:14:59",
        "<popStream/>",
        "<pushStream id='Spells'/>Mana Leech (516)   00:29:42",
        "<popStream/>",
        "<prompt time='1700000000'>&gt;</prompt>",
    ];
    for line in &lines {
        for element in parser.parse_line(line) {
            processor.process_element(
                &element,
                &mut game_state,
                &mut ui_state,
                &mut std::collections::HashMap::new(),
                &mut None,
                &mut false,
                &mut None,
                &mut None,
                &mut None,
                None,
            );
        }
    }

    assert_eq!(
        game_state.spellbook.len(),
        2,
        "both spell lines must mirror onto GameState, got {:?}",
        game_state.spellbook
    );
    assert!(
        line_text(&game_state.spellbook[0]).contains("Elemental Defense III"),
        "first spell line wrong: {:?}",
        game_state.spellbook
    );
    // The mirrored line must be a real styled line (segments present),
    // not a flattened string — that's what carries spell color/links.
    assert!(
        !game_state.spellbook[0].segments.is_empty(),
        "spellbook line must carry styled segments"
    );
    assert!(
        game_state.spellbook_generation >= 1,
        "spellbook generation must bump on first population"
    );
}

// ===========================================
// <crtrStatus> tests (fixtures captured from a live GST session,
// via lich-5 PR #1425's spec suite)
// ===========================================

#[test]
fn test_crtr_status_parsed_from_room_objs() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();

    process_component(
        &mut processor,
        &mut game_state,
        "room objs",
        r#"  You notice<crtrStatus exist="607736" hostile="1"/><b> <pushBold/>a <a exist="607736" noun="nymph">sea nymph</a><popBold/></b>."#,
    );

    assert_eq!(game_state.room_creatures.len(), 1);
    let nymph = &game_state.room_creatures[0];
    assert_eq!(nymph.name, "sea nymph");
    let flags = nymph.flags.as_ref().expect("crtrStatus flags attached");
    assert!(flags.hostile);
    assert!(!flags.dead);
    assert!(flags.statuses.is_empty());
}

#[test]
fn test_crtr_status_two_creatures_one_line() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();

    process_component(
        &mut processor,
        &mut game_state,
        "room objs",
        r#"  You notice<crtrStatus exist="607744" hostile="1"/><b> <pushBold/>a <a exist="607744" noun="worm">carrion worm</a><popBold/></b> and<crtrStatus exist="607736" hostile="1" stunned="1"/><b> <pushBold/>a <a exist="607736" noun="nymph">sea nymph</a><popBold/></b> (stunned)."#,
    );

    assert_eq!(game_state.room_creatures.len(), 2);
    let worm = &game_state.room_creatures[0];
    let nymph = &game_state.room_creatures[1];
    assert_eq!(worm.id, "#607744");
    assert!(worm.flags.as_ref().unwrap().statuses.is_empty());
    assert_eq!(
        nymph.flags.as_ref().unwrap().statuses,
        vec!["stunned".to_string()]
    );
    assert_eq!(nymph.display_statuses(), vec!["stunned".to_string()]);
}

#[test]
fn test_crtr_status_full_snapshot_reconciles() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();

    process_component(
        &mut processor,
        &mut game_state,
        "room objs",
        r#"  You notice<crtrStatus exist="607736" hostile="1" stunned="1"/><b> <pushBold/>a <a exist="607736" noun="nymph">sea nymph</a><popBold/></b> (stunned)."#,
    );
    // Dead snapshot: stunned absent means inactive, not unknown
    process_component(
        &mut processor,
        &mut game_state,
        "room objs",
        r#"  You notice<crtrStatus exist="607736" hostile="1" dead="1" prone="1"/><b> <pushBold/>a <a exist="607736" noun="nymph">sea nymph</a><popBold/></b> (dead)."#,
    );

    let nymph = &game_state.room_creatures[0];
    let flags = nymph.flags.as_ref().unwrap();
    assert!(flags.dead);
    assert_eq!(flags.statuses, vec!["prone".to_string()]);
    assert!(nymph.is_dead());
    // Display leads with dead, then transient statuses
    assert_eq!(
        nymph.display_statuses(),
        vec!["dead".to_string(), "prone".to_string()]
    );
}

#[test]
fn test_crtr_status_flag_zero_means_inactive() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();

    process_component(
        &mut processor,
        &mut game_state,
        "room objs",
        r#"  You notice<crtrStatus exist="999001" hostile="0"/><b> <pushBold/>a <a exist="999001" noun="rabbit">field rabbit</a><popBold/></b>."#,
    );

    let rabbit = &game_state.room_creatures[0];
    let flags = rabbit
        .flags
        .as_ref()
        .expect("flags attached even when all inactive");
    assert!(!flags.hostile);
}

#[test]
fn test_crtr_status_maps_immobile_to_immobilized() {
    let flags = crate::core::state::CreatureFlags::from_xml_attrs([
        ("immobile", "1"),
        ("AscensionBoss", "1"),
        ("challenging", "0"),
    ]);
    assert_eq!(flags.statuses, vec!["immobilized".to_string()]);
    assert!(flags.ascension_boss);
    assert!(flags.is_boss());
    assert!(!flags.challenging);
}

#[test]
fn test_crtr_status_standalone_element_updates_existing_creature() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::new();

    process_component(
        &mut processor,
        &mut game_state,
        "room objs",
        r#"  You notice<crtrStatus exist="607736" hostile="1"/><b> <pushBold/>a <a exist="607736" noun="nymph">sea nymph</a><popBold/></b>."#,
    );
    let generation = game_state.room_creatures_generation;

    // Standalone update (outside a component): patches the known creature
    let element = ParsedElement::CreatureStatus {
        id: "607736".to_string(),
        attrs: vec![
            ("hostile".to_string(), "1".to_string()),
            ("stunned".to_string(), "1".to_string()),
        ],
    };
    processor.process_element(
        &element,
        &mut game_state,
        &mut ui_state,
        &mut std::collections::HashMap::new(),
        &mut None,
        &mut false,
        &mut None,
        &mut None,
        &mut None,
        None,
    );

    let nymph = &game_state.room_creatures[0];
    assert_eq!(
        nymph.flags.as_ref().unwrap().statuses,
        vec!["stunned".to_string()]
    );
    assert_eq!(game_state.room_creatures_generation, generation + 1);

    // Unknown id: no-op, no generation bump
    let element = ParsedElement::CreatureStatus {
        id: "111111".to_string(),
        attrs: vec![("stunned".to_string(), "1".to_string())],
    };
    processor.process_element(
        &element,
        &mut game_state,
        &mut ui_state,
        &mut std::collections::HashMap::new(),
        &mut None,
        &mut false,
        &mut None,
        &mut None,
        &mut None,
        None,
    );
    assert_eq!(game_state.room_creatures_generation, generation + 1);
}

// ===========================================
// Stream subscriber index tests
// ===========================================

#[test]
fn canonical_room_identity_keeps_lich_id_and_navigation_uid_distinct() {
    assert_eq!(
        canonical_room_id(Some("228"), Some("7120")).as_deref(),
        Some("228 (u7120)")
    );
    assert_eq!(
        canonical_room_id(Some("228"), Some("228")).as_deref(),
        Some("228")
    );
    assert_eq!(
        canonical_room_id(None, Some("7120")).as_deref(),
        Some("u7120")
    );
}

// ===========================================
// Inline images (<vellumImg>)
// ===========================================

/// Drive one element through the processor with throwaway room/nav state.
fn process_one(
    processor: &mut MessageProcessor,
    element: &crate::parser::ParsedElement,
    ui_state: &mut UiState,
) {
    let mut game_state = crate::core::state::GameState::new();
    processor.process_element(
        element,
        &mut game_state,
        ui_state,
        &mut std::collections::HashMap::new(),
        &mut None,
        &mut false,
        &mut None,
        &mut None,
        &mut None,
        None,
    );
}

/// Emoji resolution splits and rewrites segment text. An image segment's
/// text is a label, not prose, so it must pass through untouched or the
/// painter's reserved run would desync from the drawn image.
#[test]
fn emoji_pass_leaves_inline_image_segments_alone() {
    use crate::data::{FloatAlign, InlineImage};
    let mut segments = vec![TextSegment {
        text: "[img:grin]".to_string(),
        inline_image: Some(InlineImage {
            name: "grin".to_string(),
            rows: 3.0,
            align: FloatAlign::Left,
        }),
        ..Default::default()
    }];
    crate::core::emoji::apply_to_segments(&mut segments);
    assert_eq!(segments.len(), 1, "must not split");
    assert_eq!(segments[0].text, "[img:grin]", "must not rewrite the label");
    assert!(segments[0].inline_image.is_some());
}

#[test]
fn test_redirect_longest_match_wins_across_patterns() {
    let mut config = Config::default();
    config.highlight_settings.redirect_enabled = true;
    let mut short = make_redirect_pattern("hits");
    short.redirect_to = Some("short_win".to_string());
    config.highlights.insert("short".to_string(), short);
    let mut long = make_redirect_pattern("hits you");
    long.redirect_to = Some("long_win".to_string());
    config.highlights.insert("long".to_string(), long);

    let processor = MessageProcessor::new(config, SavedDialogPositions::default());
    let result = processor.check_redirect_match("The troll hits you hard!");
    let (window, _, len) = result.expect("should match");
    assert_eq!(window, "long_win");
    assert_eq!(len, 8);
}

#[test]
fn test_redirect_regex_beats_shorter_literal() {
    let mut config = Config::default();
    config.highlight_settings.redirect_enabled = true;
    let mut lit = make_redirect_pattern("troll");
    lit.redirect_to = Some("lit_win".to_string());
    config.highlights.insert("lit".to_string(), lit);
    let mut rx = make_redirect_pattern(r"troll \w+ you");
    rx.fast_parse = false;
    rx.redirect_to = Some("rx_win".to_string());
    rx.compiled_regex = regex::Regex::new(r"troll \w+ you").ok();
    config.highlights.insert("rx".to_string(), rx);

    let processor = MessageProcessor::new(config, SavedDialogPositions::default());
    let result = processor.check_redirect_match("The troll hits you hard!");
    let (window, _, len) = result.expect("should match");
    assert_eq!(window, "rx_win");
    assert_eq!(len, "troll hits you".len());
}

#[test]
fn test_map_stream_thoughts() {
    let processor = create_test_processor();
    assert_eq!(processor.map_stream_to_window("thoughts"), "thoughts");
}

#[test]
fn test_map_stream_speech() {
    let processor = create_test_processor();
    assert_eq!(processor.map_stream_to_window("speech"), "speech");
}

// ===========================================
// map_stream_to_window tests - communication streams
// ===========================================

#[test]
fn test_map_stream_announcements() {
    let processor = create_test_processor();
    assert_eq!(
        processor.map_stream_to_window("announcements"),
        "announcements"
    );
}

#[test]
fn test_map_stream_logons() {
    let processor = create_test_processor();
    assert_eq!(processor.map_stream_to_window("logons"), "logons");
}

#[test]
fn test_map_stream_death() {
    let processor = create_test_processor();
    assert_eq!(processor.map_stream_to_window("death"), "death");
}

#[test]
fn test_map_stream_loot() {
    let processor = create_test_processor();
    assert_eq!(processor.map_stream_to_window("loot"), "loot");
}

// ===========================================
// map_stream_to_window tests - misc streams
// ===========================================

#[test]
fn test_map_stream_spells() {
    let processor = create_test_processor();
    // Note: case-sensitive - "Spells" not "spells"
    assert_eq!(processor.map_stream_to_window("Spells"), "spells");
}

#[test]
fn test_map_stream_familiar() {
    let processor = create_test_processor();
    assert_eq!(processor.map_stream_to_window("familiar"), "familiar");
}

#[test]
fn test_map_stream_ambients() {
    let processor = create_test_processor();
    assert_eq!(processor.map_stream_to_window("ambients"), "ambients");
}

#[test]
fn test_map_stream_bounty() {
    let processor = create_test_processor();
    assert_eq!(processor.map_stream_to_window("bounty"), "bounty");
}

// ===========================================
// map_stream_to_window tests - unknown streams default to main
// ===========================================

#[test]
fn test_map_stream_unknown_defaults_to_main() {
    let processor = create_test_processor();
    assert_eq!(processor.map_stream_to_window("unknown_stream"), "main");
}

#[test]
fn test_map_stream_empty_defaults_to_main() {
    let processor = create_test_processor();
    assert_eq!(processor.map_stream_to_window(""), "main");
}

#[test]
fn test_map_stream_random_text_defaults_to_main() {
    let processor = create_test_processor();
    assert_eq!(processor.map_stream_to_window("xyz123"), "main");
}

#[test]
fn test_map_stream_case_sensitive_spells() {
    let processor = create_test_processor();
    // "spells" (lowercase) should default to main, not "spells" window
    // Only "Spells" (capital S) maps to spells window
    assert_eq!(processor.map_stream_to_window("spells"), "main");
}

// ===========================================
// MessageProcessor construction tests
// ===========================================

#[test]
fn test_new_processor_has_main_stream() {
    let processor = create_test_processor();
    assert_eq!(processor.current_stream, "main");
}

#[test]
fn test_new_processor_segments_empty() {
    let processor = create_test_processor();
    assert!(processor.current_segments.is_empty());
}

#[test]
fn test_new_processor_buffers_empty() {
    let processor = create_test_processor();
    assert!(processor.inventory_buffer.is_empty());
}

#[test]
fn test_new_processor_not_discarding() {
    let processor = create_test_processor();
    assert!(!processor.discard_current_stream);
}

#[test]
fn test_new_processor_server_time_offset_zero() {
    let processor = create_test_processor();
    assert_eq!(processor.server_time_offset, 0);
}

// ===========================================
// clear_inventory_cache tests
// ===========================================

#[test]
fn test_clear_inventory_cache() {
    let mut processor = create_test_processor();
    // Add some fake previous inventory
    processor.previous_inventory = vec![vec![TextSegment {
        text: "test item".to_string(),
        fg: None,
        bg: None,
        bold: false,
        mono: false,
        span_type: SpanType::Normal,
        link_data: None,
        custom_emoji: None,
        inline_image: None,
    }]];
    assert!(!processor.previous_inventory.is_empty());

    // Clear cache
    processor.clear_inventory_cache();
    assert!(processor.previous_inventory.is_empty());
}

// ===========================================
// Reserve stream buffering tests
// ===========================================

#[test]
fn test_map_stream_reserve() {
    let processor = create_test_processor();
    assert_eq!(processor.map_stream_to_window("reserve"), "reserve");
}

// ===========================================
// Stream mapping completeness tests
// ===========================================

#[test]
fn test_all_known_streams_mapped_correctly() {
    let processor = create_test_processor();

    // Test all documented stream -> window mappings
    let expected_mappings = [
        ("main", "main"),
        ("room", "room"),
        ("inv", "inventory"),
        ("thoughts", "thoughts"),
        ("speech", "speech"),
        ("announcements", "announcements"),
        ("loot", "loot"),
        ("death", "death"),
        ("logons", "logons"),
        ("familiar", "familiar"),
        ("ambients", "ambients"),
        ("bounty", "bounty"),
        ("Spells", "spells"),
    ];

    for (stream, expected_window) in expected_mappings {
        assert_eq!(
            processor.map_stream_to_window(stream),
            expected_window,
            "Stream '{}' should map to window '{}'",
            stream,
            expected_window
        );
    }
}

#[test]
fn bank_open_dialog_block_sets_declared_size_and_grids_all_controls() {
    // End-to-end over the WIRE-VERBATIM bank block (GST log
    // 2026-02-08): parser -> processor -> anchor grid. Pins the
    // element ordering the declared-size capture relies on (the inner
    // dialogData controls create the store slot BEFORE the trailing
    // WindowHints element) and that links + spinboxes land in the
    // grid at compass-resolved rows instead of overlapping at the top
    // (live-test screenshot, 2026-08-06).
    let mut parser =
        crate::parser::XmlParser::with_presets(Vec::new(), std::collections::HashMap::new());
    let elements = parser.parse_line(
            "<openDialog type='dynamic' id='bank' title='Bank' location='right' save='t' height='130' width='0'><dialogData id=\"bank\"><label id=\"balance\" value=\"Balance: 5041236\" align=\"n\" top=\"0\" left=\"0\" height=\"20\" width=\"190\"/><cmdButton id=\"depositBtn\" value=\"Deposit\" echo=\"deposit %depositSB%\" cmd=\"deposit %depositSB%\" align=\"e\" top=\"-25\" left=\"0\" height=\"25\" width=\"80\"/><cmdButton id=\"withdrawBtn\" value=\"Withdraw\" echo=\"withdraw %withdrawSB%\" cmd=\"withdraw %withdrawSB%\" align=\"e\" top=\"5\" left=\"0\" height=\"25\" width=\"80\"/><upDownEditBox id=\"depositSB\" min=\"0\" max=\"0\" value=\"0\" align=\"w\" top=\"-25\" left=\"0\" height=\"25\" width=\"100\"/><upDownEditBox id=\"withdrawSB\" min=\"0\" max=\"5041236\" value=\"5000\" align=\"w\" top=\"5\" left=\"0\" height=\"25\" width=\"100\"/></dialogData></openDialog>",
        );
    assert!(!elements.is_empty());

    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::default();
    for element in &elements {
        processor.process_element(
            element,
            &mut game_state,
            &mut ui_state,
            &mut std::collections::HashMap::new(),
            &mut None,
            &mut false,
            &mut None,
            &mut None,
            &mut None,
            None,
        );
    }

    let dialog = ui_state
        .dialog_store
        .get("bank")
        .expect("bank slot ingested");
    assert_eq!(
        dialog.declared_size,
        Some((0.0, 130.0)),
        "openDialog height reached the store (ordering held)"
    );
    assert_eq!(dialog.spinboxes.len(), 2);

    let (controls, _) = dialog.positioned_controls().expect("positioned");
    use crate::data::ui_state::PositionedControlKind as K;
    let spin_rows: Vec<f32> = controls
        .iter()
        .filter(|c| matches!(c.kind, K::SpinBox(_)))
        .map(|c| c.rect.1)
        .collect();
    assert_eq!(spin_rows.len(), 2, "spinboxes are IN the grid");
    // Compass rows: deposit above withdraw, both center-referenced.
    let (lo, hi) = (
        spin_rows.iter().cloned().fold(f32::MAX, f32::min),
        spin_rows.iter().cloned().fold(f32::MIN, f32::max),
    );
    assert_eq!(lo, 65.0 - 12.5 - 25.0);
    assert_eq!(hi, 65.0 - 12.5 + 5.0);
}

#[test]
fn bug_dialog_box_popup_populates_despite_name_keyed_dialog_data() {
    // Wire-verbatim (GSIV log 2025-12-31): openDialog id='bugDialogBox'
    // whose INNER dialogData keys on name= — the embedded extractors
    // saw nothing, so the popup arrived empty and never usable
    // (live-test report: "we don't get any bug dialog windows").
    let mut parser =
        crate::parser::XmlParser::with_presets(Vec::new(), std::collections::HashMap::new());
    let elements = parser.parse_line(
            "<openDialog type='dynamic' id='bugDialogBox' title='Submit Bug Report' location='detach' height='190' width='500' save='false' noResize='' noDock=''><dialogData name='bugDialogBox'><label id='categoryLabel' value='Category' justify='4' top='5' left='25' width='65'/><dropDownBox id='category' value='ROOM' content_text='CHARACTER,ROOM,TYPO' content_value='CHARACTER,ROOM,TYPO' top='5' left='95' width='330'/><cmdButton id='submitBtn' value='Submit' cmd='bugreport submit' top='160' left='120' width='120'/></dialogData></openDialog>",
        );

    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut ui_state = UiState::default();
    for element in &elements {
        processor.process_element(
            element,
            &mut game_state,
            &mut ui_state,
            &mut std::collections::HashMap::new(),
            &mut None,
            &mut false,
            &mut None,
            &mut None,
            &mut None,
            None,
        );
    }

    let dialog = ui_state
        .dialog_store
        .get("bugDialogBox")
        .expect("store slot under the id");
    assert!(!dialog.dropdowns.is_empty(), "category dropdown ingested");
    assert!(!dialog.buttons.is_empty(), "submit button ingested");
    assert!(
        ui_state
            .active_dialog
            .as_ref()
            .is_some_and(|d| d.id == "bugDialogBox"),
        "the popup actually shows"
    );
}

/// A `<vellumImg>` inside a room component must reach the room window's
/// styled lines, so a script can float art into the room the same way it
/// can into the story window.
#[test]
fn vellum_img_inside_a_room_component_reaches_the_room() {
    use crate::data::FloatAlign;
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();

    process_component(
        &mut processor,
        &mut game_state,
        "room desc",
        "<vellumImg src='sunset' rows='4' align='right'/>A quiet clearing.",
    );

    let image = game_state
        .room_description
        .iter()
        .flat_map(|line| line.segments.iter())
        .find_map(|seg| seg.inline_image.as_ref())
        .expect("room description carries the image");
    assert_eq!(image.name, "sunset");
    assert_eq!(image.rows, 4.0);
    assert_eq!(image.align, FloatAlign::Right);

    // The prose alongside it survives.
    let text: String = game_state
        .room_description
        .iter()
        .flat_map(|line| line.segments.iter())
        .map(|seg| seg.text.as_str())
        .collect();
    assert!(text.contains("A quiet clearing."), "got {text:?}");
}

/// Reproduce the live report: one `<vellumImg>` plus prose in a room
/// component must yield ONE image and keep the text.
#[test]
fn room_component_image_appears_once_and_keeps_text() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut room_components = std::collections::HashMap::new();
    let mut current_room_component = None;
    let mut room_dirty = false;

    processor.handle_component(
        "room desc",
        "<vellumImg src='sunset' rows='4' align='left'/>Stretching like long fingers.",
        &mut game_state,
        &mut room_components,
        &mut current_room_component,
        &mut room_dirty,
    );

    let buffer = room_components
        .get("room desc")
        .expect("component buffered");
    let images: usize = buffer
        .iter()
        .flat_map(|line| line.iter())
        .filter(|s| s.inline_image.is_some())
        .count();
    let text: String = buffer
        .iter()
        .flat_map(|line| line.iter())
        .filter(|s| s.inline_image.is_none())
        .map(|s| s.text.as_str())
        .collect();

    assert_eq!(images, 1, "exactly one image segment, got {images}");
    assert!(
        text.contains("Stretching like long fingers"),
        "prose must survive alongside the image, got {text:?}"
    );
    assert_eq!(buffer.len(), 1, "one line, got {}", buffer.len());
}

/// The game declares `<compDef id='sprite'>` on every room change but never
/// fills it (785k empty occurrences in the wire logs), so a script can put a
/// `<vellumImg>` there and have it land in the ROOM window's data — the room
/// stream's own art slot, no story-window detour.
#[test]
fn sprite_component_carries_an_inline_image() {
    use crate::data::FloatAlign;
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut room_components = std::collections::HashMap::new();
    let mut current = None;
    let mut dirty = false;

    processor.handle_component(
        "sprite",
        "<vellumImg src='sunset' rows='4' align='left'/>",
        &mut game_state,
        &mut room_components,
        &mut current,
        &mut dirty,
    );

    let image = room_components
        .get("sprite")
        .expect("sprite buffered")
        .iter()
        .flat_map(|line| line.iter())
        .find_map(|s| s.inline_image.as_ref())
        .expect("sprite carries the image");
    assert_eq!(image.name, "sunset");
    assert_eq!(image.align, FloatAlign::Left);
    assert!(dirty, "room window must repaint");
}

/// `<resource picture='N'/>` (STORY stream) tracks the game's room picture
/// when the user has art installed for that id; `picture='0'` (the
/// near-universal value) clears it, so art never carries between rooms.
#[test]
fn resource_picture_sets_and_clears_story_picture() {
    use crate::core::custom_emoji::{CustomEmoji, CustomEmojiRegistry, EmojiFormat};
    let _guard = crate::core::inline_image::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut registry = CustomEmojiRegistry::default();
    registry.insert_for_test(CustomEmoji {
        name: "32".into(),
        path: std::path::PathBuf::from("32.png"),
        format: EmojiFormat::Png,
    });
    crate::core::inline_image::set_for_test(registry);

    let mut processor = create_test_processor();
    let mut ui_state = UiState::new();
    // One GameState across all three sends, so each case starts from the
    // PREVIOUS room's value — that is what makes the clearing meaningful.
    let mut game_state = crate::core::state::GameState::new();

    let send = |processor: &mut MessageProcessor,
                gs: &mut crate::core::state::GameState,
                id: u32,
                ui: &mut UiState| {
        processor.process_element(
            &crate::parser::ParsedElement::RoomPicture { id },
            gs,
            ui,
            &mut std::collections::HashMap::new(),
            &mut None,
            &mut false,
            &mut None,
            &mut None,
            &mut None,
            None,
        );
    };

    // Installed art resolves.
    send(&mut processor, &mut game_state, 32, &mut ui_state);
    assert_eq!(game_state.story_picture.as_deref(), Some("32"));

    // 0 clears the art the previous room set.
    send(&mut processor, &mut game_state, 0, &mut ui_state);
    assert_eq!(game_state.story_picture, None);

    // An id with NO installed art also clears rather than leaving the last
    // picture up.
    send(&mut processor, &mut game_state, 32, &mut ui_state);
    assert_eq!(game_state.story_picture.as_deref(), Some("32"));
    send(&mut processor, &mut game_state, 999, &mut ui_state);
    assert_eq!(game_state.story_picture, None, "unknown id must clear");
}

/// The `<component id='sprite'>` form must work as well as `<compDef>`, so a
/// script can use whichever it already uses for other room content.
#[test]
fn sprite_accepts_the_component_form_too() {
    let mut processor = create_test_processor();
    let mut game_state = GameState::new();
    let mut room_components = std::collections::HashMap::new();
    let mut current = None;
    let mut dirty = false;

    processor.handle_component(
        "sprite",
        "<vellumImg src='sunset' rows='3'/>",
        &mut game_state,
        &mut room_components,
        &mut current,
        &mut dirty,
    );
    assert!(room_components
        .get("sprite")
        .expect("buffered")
        .iter()
        .flat_map(|l| l.iter())
        .any(|s| s.inline_image.is_some()));
}

// ===========================================
// Room art injection (room_images.toml)
// ===========================================

/// A processor with room art enabled and one image mapped to `rooms`.
fn processor_with_room_art(
    enabled: bool,
    image: &str,
    rooms: &[u64],
    install_art: bool,
) -> (MessageProcessor, std::sync::MutexGuard<'static, ()>) {
    // set_for_test writes process-wide state; hold the lock for the test.
    let guard = crate::core::inline_image::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    use crate::config::room_images::{RoomImageDef, RoomImageIndex, RoomImagesConfig};
    use crate::core::custom_emoji::{CustomEmoji, CustomEmojiRegistry, EmojiFormat};

    // Injection deliberately skips art the user has not installed.
    let mut registry = CustomEmojiRegistry::default();
    if install_art {
        registry.insert_for_test(CustomEmoji {
            name: image.to_string(),
            path: std::path::PathBuf::from(format!("{image}.png")),
            format: EmojiFormat::Png,
        });
    }
    crate::core::inline_image::set_for_test(registry);

    let mut config = Config::default();
    config.room_images.enabled = enabled;
    let mut processor = MessageProcessor::new(config, SavedDialogPositions::default());
    processor.set_room_image_index(RoomImageIndex::build(&RoomImagesConfig {
        images: vec![RoomImageDef {
            name: image.to_string(),
            rooms: rooms.to_vec(),
            rows: None,
            align: None,
            variants: Vec::new(),
        }],
        names: Default::default(),
    }));
    (processor, guard)
}

/// Drive one room change the way the game does: `<nav rm=uid>` first, then
/// the empty `sprite` slot later in the same block.
fn enter_room(
    processor: &mut MessageProcessor,
    uid: &str,
    ui_state: &mut UiState,
) -> Option<String> {
    let mut game_state = crate::core::state::GameState::new();
    let mut components = std::collections::HashMap::new();
    let mut current = None;
    let mut dirty = false;
    process_one(
        processor,
        &crate::parser::ParsedElement::RoomId {
            id: uid.to_string(),
        },
        ui_state,
    );
    processor.handle_component(
        "sprite",
        "",
        &mut game_state,
        &mut components,
        &mut current,
        &mut dirty,
    );
    components
        .get("sprite")?
        .iter()
        .flat_map(|line| line.iter())
        .find_map(|s| s.inline_image.as_ref())
        .map(|i| i.name.clone())
}

/// The core promise: walk into a mapped room and the game's empty sprite
/// slot is filled with that room's art.
#[test]
fn mapped_room_gets_its_art_injected() {
    let (mut processor, _art_guard) = processor_with_room_art(true, "pier", &[7118245], true);
    let mut ui = UiState::new();
    assert_eq!(
        enter_room(&mut processor, "7118245", &mut ui).as_deref(),
        Some("pier")
    );
}

/// Every room sends an EMPTY sprite, so the unchanged-value dedup must not
/// short-circuit it — otherwise art appears only in the first mapped room of
/// a session and never again.
#[test]
fn art_injects_on_every_room_not_just_the_first() {
    let (mut processor, _art_guard) =
        processor_with_room_art(true, "pier", &[7118245, 7118250], true);
    let mut ui = UiState::new();
    assert_eq!(
        enter_room(&mut processor, "7118245", &mut ui).as_deref(),
        Some("pier")
    );
    assert_eq!(
        enter_room(&mut processor, "7118250", &mut ui).as_deref(),
        Some("pier"),
        "dedup must not suppress the repeated empty sprite"
    );
}

/// A variant whose condition matches but whose art file is NOT installed must
/// fall back to the entry's installed base art — not take the room's art down
/// with it. (A typo'd night variant otherwise blanked the room every night.)
#[test]
fn missing_variant_art_falls_back_to_the_base_image() {
    use crate::config::room_images::{
        RoomImageDef, RoomImageIndex, RoomImageVariant, RoomImagesConfig,
    };
    use crate::core::custom_emoji::{CustomEmoji, CustomEmojiRegistry, EmojiFormat};

    let _guard = crate::core::inline_image::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    // Only the BASE art is installed; the variant art is not.
    let mut registry = CustomEmojiRegistry::default();
    registry.insert_for_test(CustomEmoji {
        name: "pier".to_string(),
        path: std::path::PathBuf::from("pier.png"),
        format: EmojiFormat::Png,
    });
    crate::core::inline_image::set_for_test(registry);

    let mut config = Config::default();
    config.room_images.enabled = true;
    let mut processor = MessageProcessor::new(config, SavedDialogPositions::default());
    processor.set_room_image_index(RoomImageIndex::build(&RoomImagesConfig {
        images: vec![RoomImageDef {
            name: "pier".to_string(),
            rooms: vec![7118245],
            rows: None,
            align: None,
            variants: vec![RoomImageVariant {
                name: "pier_nite".to_string(), // not installed (typo/deleted)
                // An empty All is vacuously true: the variant always matches.
                when: crate::config::Condition::All { conditions: vec![] },
            }],
        }],
        names: Default::default(),
    }));

    let mut ui = UiState::new();
    assert_eq!(
        enter_room(&mut processor, "7118245", &mut ui).as_deref(),
        Some("pier"),
        "missing variant art must fall back to the base image, not blank the room"
    );
}

/// An unmapped room leaves the slot empty — no art, no placeholder label.
#[test]
fn unmapped_room_gets_no_art() {
    let (mut processor, _art_guard) = processor_with_room_art(true, "pier", &[7118245], true);
    let mut ui = UiState::new();
    assert_eq!(enter_room(&mut processor, "9999999", &mut ui), None);
}

/// Walking from a mapped room to an unmapped one must CLEAR the art, not
/// leave the previous room's picture up.
#[test]
fn art_clears_when_leaving_a_mapped_room() {
    let (mut processor, _art_guard) = processor_with_room_art(true, "pier", &[7118245], true);
    let mut ui = UiState::new();
    assert!(enter_room(&mut processor, "7118245", &mut ui).is_some());
    assert_eq!(
        enter_room(&mut processor, "9999999", &mut ui),
        None,
        "previous room's art must not persist"
    );
}

/// The master toggle suppresses injection entirely.
#[test]
fn disabled_toggle_suppresses_injection() {
    let (mut processor, _art_guard) = processor_with_room_art(false, "pier", &[7118245], true);
    let mut ui = UiState::new();
    assert_eq!(enter_room(&mut processor, "7118245", &mut ui), None);
}

/// A mapping naming art the user has not installed leaves the slot empty
/// rather than emitting a broken `[img:]` label.
#[test]
fn missing_art_file_leaves_the_slot_empty() {
    let (mut processor, _art_guard) = processor_with_room_art(true, "missing", &[7118245], false);
    let mut ui = UiState::new();
    assert_eq!(enter_room(&mut processor, "7118245", &mut ui), None);
}

/// Script art always wins: a non-empty sprite is never overwritten.
#[test]
fn script_sprite_is_not_overwritten_by_room_art() {
    let (mut processor, _art_guard) = processor_with_room_art(true, "pier", &[7118245], true);
    let mut ui = UiState::new();
    process_one(
        &mut processor,
        &crate::parser::ParsedElement::RoomId {
            id: "7118245".into(),
        },
        &mut ui,
    );

    let mut game_state = crate::core::state::GameState::new();
    let mut components = std::collections::HashMap::new();
    let mut current = None;
    let mut dirty = false;
    processor.handle_component(
        "sprite",
        "<vellumImg src='scripted' rows='2'/>",
        &mut game_state,
        &mut components,
        &mut current,
        &mut dirty,
    );
    let image = components
        .get("sprite")
        .unwrap()
        .iter()
        .flat_map(|line| line.iter())
        .find_map(|s| s.inline_image.as_ref())
        .map(|i| i.name.clone());
    assert_eq!(
        image.as_deref(),
        Some("scripted"),
        "a script's own sprite must win over the room mapping"
    );
}

/// The phone/headless clients read `game_state.room_description`, not the
/// GUI's assembled room body — so room art must be mirrored there too, or
/// only the desktop GUI ever shows it.
#[test]
fn room_art_reaches_game_state_for_remote_clients() {
    let (mut processor, _art) = processor_with_room_art(true, "pier", &[7118245], true);
    let mut ui = UiState::new();
    let mut game_state = crate::core::state::GameState::new();

    process_one(
        &mut processor,
        &crate::parser::ParsedElement::RoomId {
            id: "7118245".into(),
        },
        &mut ui,
    );
    // The game sends sprite BEFORE room desc in the room block.
    let mut components = std::collections::HashMap::new();
    let mut current = None;
    let mut dirty = false;
    processor.handle_component(
        "sprite",
        "",
        &mut game_state,
        &mut components,
        &mut current,
        &mut dirty,
    );
    processor.handle_component(
        "room desc",
        "A quiet clearing.",
        &mut game_state,
        &mut components,
        &mut current,
        &mut dirty,
    );

    let line = game_state
        .room_description
        .first()
        .expect("description mirrored");
    assert_eq!(
        line.segments
            .iter()
            .find_map(|s| s.inline_image.as_ref())
            .map(|i| i.name.as_str()),
        Some("pier"),
        "art must ride along with the mirrored description"
    );
    // Art LEADS, so the text wraps beside it rather than under it.
    assert!(
        line.segments[0].inline_image.is_some(),
        "art must be the first segment"
    );
    let text: String = line.segments.iter().map(|s| s.text.as_str()).collect();
    assert!(text.contains("A quiet clearing."), "prose kept: {text:?}");
}

/// A room with art but no description still shows the picture — the empty
/// `room desc` clear must not wipe it.
#[test]
fn room_art_survives_an_empty_description() {
    let (mut processor, _art) = processor_with_room_art(true, "pier", &[7118245], true);
    let mut ui = UiState::new();
    let mut game_state = crate::core::state::GameState::new();
    process_one(
        &mut processor,
        &crate::parser::ParsedElement::RoomId {
            id: "7118245".into(),
        },
        &mut ui,
    );
    let mut components = std::collections::HashMap::new();
    let mut current = None;
    let mut dirty = false;
    processor.handle_component(
        "sprite",
        "",
        &mut game_state,
        &mut components,
        &mut current,
        &mut dirty,
    );
    processor.handle_component(
        "room desc",
        "",
        &mut game_state,
        &mut components,
        &mut current,
        &mut dirty,
    );

    assert!(
        game_state
            .room_description
            .first()
            .is_some_and(|l| l.segments.iter().any(|s| s.inline_image.is_some())),
        "art-only room must still mirror its picture"
    );
}

/// Leaving a mapped room clears the mirrored art, so the phone never shows
/// the previous room's picture.
#[test]
fn mirrored_art_clears_on_an_unmapped_room() {
    let (mut processor, _art) = processor_with_room_art(true, "pier", &[7118245], true);
    let mut ui = UiState::new();
    let mut game_state = crate::core::state::GameState::new();
    let mut components = std::collections::HashMap::new();
    let mut current = None;
    let mut dirty = false;

    process_one(
        &mut processor,
        &crate::parser::ParsedElement::RoomId {
            id: "7118245".into(),
        },
        &mut ui,
    );
    processor.handle_component(
        "sprite",
        "",
        &mut game_state,
        &mut components,
        &mut current,
        &mut dirty,
    );
    processor.handle_component(
        "room desc",
        "First room.",
        &mut game_state,
        &mut components,
        &mut current,
        &mut dirty,
    );
    assert!(game_state.room_description[0].segments[0]
        .inline_image
        .is_some());

    process_one(
        &mut processor,
        &crate::parser::ParsedElement::RoomId {
            id: "9999999".into(),
        },
        &mut ui,
    );
    processor.handle_component(
        "sprite",
        "",
        &mut game_state,
        &mut components,
        &mut current,
        &mut dirty,
    );
    processor.handle_component(
        "room desc",
        "Second room.",
        &mut game_state,
        &mut components,
        &mut current,
        &mut dirty,
    );
    assert!(
        !game_state.room_description[0]
            .segments
            .iter()
            .any(|s| s.inline_image.is_some()),
        "unmapped room must not inherit the previous picture"
    );
}

/// Game art is OFF by default: the client must not send requests to
/// play.net because a user installed it. This pins the opt-in.
#[test]
fn game_art_is_off_by_default() {
    let config = Config::default();
    assert!(
        !config.game_art.enabled,
        "downloading from a third party must be an explicit opt-in"
    );
}

/// With the toggle off, a picture id resolves only against the user's own
/// pool — never a download.
#[test]
fn resource_picture_does_not_fetch_when_disabled() {
    use crate::core::custom_emoji::CustomEmojiRegistry;
    let _guard = crate::core::inline_image::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    crate::core::inline_image::set_for_test(CustomEmojiRegistry::default());

    let mut config = Config::default();
    config.game_art.enabled = false;
    let mut processor = MessageProcessor::new(config, SavedDialogPositions::default());
    let mut ui = UiState::new();
    let mut game_state = crate::core::state::GameState::new();

    processor.process_element(
        &crate::parser::ParsedElement::RoomPicture { id: 1 },
        &mut game_state,
        &mut ui,
        &mut std::collections::HashMap::new(),
        &mut None,
        &mut false,
        &mut None,
        &mut None,
        &mut None,
        None,
    );
    assert_eq!(
        game_state.story_picture, None,
        "no art installed and downloads off: the slot stays empty"
    );
}

/// `<resource picture='N'/>` must put the picture INTO the story line —
/// floated, with the room name wrapping beside it, the way Wrayth shows it.
/// Writing it to game_state alone rendered nothing at all.
#[test]
fn resource_picture_emits_a_floating_story_segment() {
    use crate::core::custom_emoji::{CustomEmoji, CustomEmojiRegistry, EmojiFormat};
    let _guard = crate::core::inline_image::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    // Pretend picture 7 has already been downloaded into the pool.
    let mut registry = CustomEmojiRegistry::default();
    registry.insert_for_test(CustomEmoji {
        name: crate::core::game_art::pool_name(7),
        path: std::path::PathBuf::from("gs-art-7.jpg"),
        format: EmojiFormat::Jpeg,
    });
    crate::core::inline_image::set_for_test(registry);

    let mut config = Config::default();
    config.game_art.enabled = true;
    let mut processor = MessageProcessor::new(config, SavedDialogPositions::default());
    let mut ui = UiState::new();
    let mut game_state = crate::core::state::GameState::new();

    processor.process_element(
        &crate::parser::ParsedElement::RoomPicture { id: 7 },
        &mut game_state,
        &mut ui,
        &mut std::collections::HashMap::new(),
        &mut None,
        &mut false,
        &mut None,
        &mut None,
        &mut None,
        None,
    );

    let image = processor
        .current_segments
        .iter()
        .find_map(|s| s.inline_image.as_ref())
        .expect("the picture must ride the story line as a segment");
    assert_eq!(image.name, crate::core::game_art::pool_name(7));
    assert_eq!(image.align, crate::data::FloatAlign::Left, "floats left");

    crate::core::inline_image::set_for_test(CustomEmojiRegistry::default());
}

// ===========================================
// Prompt display after fallback-to-main streams (arena spectate)
// ===========================================

// ===========================================
// PR #32 risk probes: remote room-story duplication (Risk A) and torn
// inventory snapshots (Risk B). Full-pipeline replays: raw XML through the
// real parser into process_element, flushing at every network-line boundary
// exactly as AppCore does.
// ===========================================

/// Full-pipeline replay harness mirroring AppCore's per-network-line flush.
struct RiskReplay {
    parser: crate::parser::XmlParser,
    processor: MessageProcessor,
    game_state: GameState,
    ui_state: UiState,
    room_components: std::collections::HashMap<String, Vec<Vec<TextSegment>>>,
    current_room_component: Option<String>,
    room_window_dirty: bool,
    nav_room_id: Option<String>,
    lich_room_id: Option<String>,
    room_subtitle: Option<String>,
    _handles: crate::core::remote::RemoteServerHandles,
}

impl RiskReplay {
    fn new() -> Self {
        let mut processor = create_test_processor();
        let (sink, handles, _events) = crate::core::remote::RemoteSink::new(100);
        processor.remote = Some(sink);
        Self {
            parser: crate::parser::XmlParser::new(),
            processor,
            game_state: GameState::new(),
            ui_state: UiState::new(),
            room_components: std::collections::HashMap::new(),
            current_room_component: None,
            room_window_dirty: false,
            nav_room_id: None,
            lich_room_id: None,
            room_subtitle: None,
            _handles: handles,
        }
    }

    fn replay(&mut self, xml: &str) {
        for element in self.parser.parse_line(xml) {
            self.processor.process_element(
                &element,
                &mut self.game_state,
                &mut self.ui_state,
                &mut self.room_components,
                &mut self.current_room_component,
                &mut self.room_window_dirty,
                &mut self.nav_room_id,
                &mut self.lich_room_id,
                &mut self.room_subtitle,
                None,
            );
        }
        self.processor
            .flush_current_stream_with_tts(&mut self.ui_state, None);
    }
}

/// Risk B: a `<prompt>` force-closing a mid-flight `inv` stream (eaten
/// popStream) makes the parser emit a synthetic StreamPop, and
/// `flush_inventory_buffer` commits whatever partial lines arrived as the
/// authoritative snapshot — replacing a complete previous inventory with a
/// truncated one.
#[test]
fn risk_b_prompt_torn_inv_stream_commits_truncated_snapshot() {
    let mut rig = RiskReplay::new();

    // A complete, healthy snapshot first.
    rig.replay("<pushStream id='inv'/>Your worn items are:");
    rig.replay("  <a exist='1' noun='cloak'>a wool cloak</a>");
    rig.replay("  <a exist='2' noun='boots'>some leather boots</a>");
    rig.replay("<popStream/>");
    rig.replay("<prompt time='1'>&gt;</prompt>");
    assert_eq!(
        rig.game_state.inventory.len(),
        3,
        "complete snapshot must commit 3 lines"
    );

    // Torn refresh: push + one line, then the popStream is eaten upstream
    // and a prompt arrives mid-stream.
    rig.replay("<pushStream id='inv'/>Your worn items are:");
    rig.replay("<prompt time='2'>&gt;</prompt>");

    let inv: Vec<String> = rig
        .game_state
        .inventory
        .iter()
        .map(|line| {
            line.segments
                .iter()
                .map(|segment| segment.text.as_str())
                .collect()
        })
        .collect();
    assert_eq!(
        inv,
        vec![
            "Your worn items are:".to_string(),
            "  a wool cloak".to_string(),
            "  some leather boots".to_string(),
        ],
        "a torn inv stream must not replace a complete snapshot with a truncated one; committed: {inv:?}"
    );
}
