//! UI tests: the real manager, driven through its accessibility tree like a person would use it.
//! They click buttons by their names, type into fields by their labels and check the result
//! both on screen and on disk.

use egui::accesskit::{Action, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use guise_core::model::*;
use guise_core::{DataDir, Store, store};

use crate::app::App;

fn temp_store() -> (Store, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("guise-ui-{}", store::new_id()));
    let st = Store::open(DataDir::new(&root)).unwrap();
    // No onboarding, no motion (so every frame settles at once) and no network.
    let settings = Settings { show_onboarding: false, motion: MotionPref::Reduced, check_updates: false, ..Default::default() };
    st.save_settings(&settings).unwrap();
    (st, root)
}

fn add_profile(st: &Store, name: &str) -> Profile {
    // Distinct creation times keep the default order (newest first) predictable.
    static ORDER: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    let p = Profile {
        id: store::new_id(),
        name: name.into(),
        created_at: 1_700_000_000 + ORDER.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        fingerprint: guise_core::fingerprint::generate(guise_core::fingerprint::random_seed(), &NewProfileDefaults::default()),
        ..Default::default()
    };
    st.save_profile(&p).unwrap();
    p
}

fn harness(st: &Store) -> Harness<'static, App> {
    harness_sized(st, [1280.0, 820.0])
}

fn harness_sized(st: &Store, size: [f32; 2]) -> Harness<'static, App> {
    let st = st.clone();
    let mut h = Harness::builder().with_size(size).with_max_steps(200).build_eframe(move |cc| App::new(cc, st, None));
    h.run();
    h
}

/// Start a new profile the way a person would: the header's button, or the welcome card's when
/// there are no profiles yet.
fn open_new_profile(h: &mut Harness<'static, App>) {
    if h.query_by_label("New profile").is_some() {
        h.get_by_label("New profile").click();
    } else {
        h.get_by_label("Create a profile").click();
    }
    h.run();
}

/// Controls a keyboard user can reach that don't say what they are or what they're called.
fn unnamed_controls(h: &Harness<'_, App>) -> Vec<String> {
    let mut bad = Vec::new();
    for node in h.root().children_recursive() {
        let n = node.accesskit_node();
        if !n.data().supports_action(Action::Focus) || n.is_hidden() {
            continue;
        }
        let named = n.label().is_some_and(|l| !l.trim().is_empty()) || n.value().is_some_and(|v| !v.trim().is_empty());
        if n.role() == Role::Unknown || !named {
            bad.push(format!("{:?} {:?} at {:?}", n.role(), n.label(), n.bounding_box()));
        }
    }
    bad
}

fn assert_all_named(h: &Harness<'_, App>, screen: &str) {
    let bad = unnamed_controls(h);
    assert!(bad.is_empty(), "{screen}: controls without a role or name:\n{}", bad.join("\n"));
}

/// Ids of the controls that can take keyboard focus right now.
fn focusable_ids(h: &Harness<'_, App>) -> std::collections::HashSet<String> {
    h.root()
        .children_recursive()
        .filter(|n| n.accesskit_node().data().supports_action(Action::Focus))
        .map(|n| format!("{:?}", n.accesskit_node().id()))
        .collect()
}

fn focused_id(h: &Harness<'_, App>) -> Option<String> {
    h.root().children_recursive().find(|n| n.accesskit_node().is_focused()).map(|n| format!("{:?}", n.accesskit_node().id()))
}

#[test]
fn creates_a_profile() {
    let (st, root) = temp_store();
    let mut h = harness(&st);
    open_new_profile(&mut h);
    h.run();
    let name = h.get_by_role_and_label(Role::TextInput, "Name");
    name.click();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, "Name").type_text("Shop account");
    h.run();
    h.get_by_label("Create profile").click();
    h.run();
    let saved = st.load_profiles();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].name, "Shop account");
    assert!(h.query_by_label("Shop account").is_some() || h.state().profiles.iter().any(|p| p.name == "Shop account"));
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

#[test]
fn refuses_an_empty_name() {
    let (st, root) = temp_store();
    let mut h = harness(&st);
    open_new_profile(&mut h);
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Name").click();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.key_press(egui::Key::Backspace);
    h.run();
    h.get_by_label("Create profile").click();
    h.run();
    assert!(st.load_profiles().is_empty(), "nothing is saved without a name");
    assert!(h.query_by_label("Give the profile a name.").is_some(), "the field explains what's missing");
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

#[test]
fn creates_several_profiles_at_once() {
    let (st, root) = temp_store();
    add_profile(&st, "Existing");
    let mut h = harness(&st);
    h.get_by_label("More ways to create").click();
    h.run();
    h.get_by_label("Create several…").click();
    h.run();
    h.get_by_label("Create 10 profiles").click();
    h.run();
    assert_eq!(st.load_profiles().len(), 11);
    // Every profile got its own identity.
    let seeds: std::collections::HashSet<u64> = st.load_profiles().iter().map(|p| p.fingerprint.seed).collect();
    assert_eq!(seeds.len(), 11);
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

#[test]
fn deletes_a_profile_after_confirmation() {
    let (st, root) = temp_store();
    add_profile(&st, "Keep me");
    add_profile(&st, "Delete me");
    let mut h = harness(&st);
    h.get_by_label("More actions for Delete me").click();
    h.run();
    h.get_by_label("Delete…").click();
    h.run();
    assert_eq!(st.load_profiles().len(), 2, "nothing happens before confirming");
    h.get_by_label("Delete profile").click();
    h.run();
    let left = st.load_profiles();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].name, "Keep me");
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

#[test]
fn search_narrows_the_list() {
    let (st, root) = temp_store();
    let alpha = add_profile(&st, "Alpha shop");
    add_profile(&st, "Beta social");
    add_profile(&st, "Gamma research");
    let mut h = harness(&st);
    h.get_by_role_and_label(Role::TextInput, "Search profiles").click();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Search profiles").type_text("alp");
    h.run();
    assert_eq!(h.state_mut().visible_ids(), vec![alpha.id.clone()]);
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

#[test]
fn settings_apply_and_persist() {
    let (st, root) = temp_store();
    let mut h = harness(&st);
    h.get_by_role_and_label(Role::Tab, "Settings").click();
    h.run();
    h.get_by_role_and_label(Role::RadioButton, "Light").click();
    h.run();
    assert_eq!(h.state().settings.theme, ThemePref::Light);
    assert_eq!(st.load_settings().theme, ThemePref::Light, "saved right away");
    h.get_by_role_and_label(Role::RadioButton, "Compact").click();
    h.run();
    assert_eq!(st.load_settings().density, Density::Compact);
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

#[test]
fn imports_a_proxy_list() {
    let (st, root) = temp_store();
    let mut h = harness(&st);
    h.get_by_role_and_label(Role::Tab, "Proxies").click();
    h.run();
    h.get_by_label("Import").click();
    h.run();
    h.get_all_by_role(Role::MultilineTextInput).next().unwrap().click();
    h.run();
    h.get_all_by_role(Role::MultilineTextInput).next().unwrap().type_text("10.0.0.1:8080\nsocks5://u:p@10.0.0.2:1080\nnot a proxy\n");
    h.run();
    // Turn off the network checks for the test.
    h.get_by_role_and_label(Role::CheckBox, "Check them after importing").click();
    h.run();
    h.get_by_label("Import 2 proxies").click();
    h.run();
    let proxies = st.load_proxies();
    assert_eq!(proxies.len(), 2);
    assert_eq!(proxies[1].config.kind, ProxyKind::Socks5);
    assert_eq!(proxies[1].config.username, "u");
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

#[test]
fn every_control_has_a_role_and_a_name() {
    let (st, root) = temp_store();
    for name in ["Alpha shop", "Beta social", "Gamma research"] {
        add_profile(&st, name);
    }
    let mut proxies = vec![
        SavedProxy {
            id: store::new_id(),
            label: "Berlin".into(),
            config: guise_core::proxy::parse("10.0.0.1:8080", ProxyKind::Http).unwrap(),
            created_at: 1,
            last_check: None,
        },
        SavedProxy {
            id: store::new_id(),
            label: String::new(),
            config: guise_core::proxy::parse("socks5://u:p@10.0.0.2:1080", ProxyKind::Http).unwrap(),
            created_at: 2,
            last_check: None,
        },
    ];
    st.save_proxies(&proxies).unwrap();
    proxies.clear();
    let mut h = harness(&st);
    assert_all_named(&h, "profiles");
    h.get_by_role_and_label(Role::CheckBox, "Select all profiles").click();
    h.run();
    assert_all_named(&h, "profiles with a selection");
    h.state_mut().selection.clear();
    h.state_mut().settings.layout = ProfilesLayout::Grid;
    h.run();
    assert_all_named(&h, "cards");
    h.state_mut().settings.layout = ProfilesLayout::Table;
    h.run();
    h.get_by_role_and_label(Role::Tab, "Proxies").click();
    h.run();
    assert_all_named(&h, "proxies");
    h.get_by_role_and_label(Role::Tab, "Settings").click();
    h.run();
    for section in ["Appearance", "Browser", "New profiles", "Behaviour", "Network", "Data", "Shortcuts", "About"] {
        if let Some(tab) = h.query_by_role_and_label(Role::Tab, section) {
            tab.click();
            h.run();
            assert_all_named(&h, &format!("settings: {section}"));
        }
    }
    h.get_by_role_and_label(Role::Tab, "Profiles").click();
    h.run();
    open_new_profile(&mut h);
    h.run();
    for tab in ["Overview", "Proxy", "Identity", "Location", "Advanced"] {
        h.get_by_role_and_label(Role::Tab, tab).click();
        h.run();
        assert_all_named(&h, &format!("editor: {tab}"));
    }
    h.key_press(egui::Key::Escape);
    h.run();
    h.state_mut().editor = None;
    h.run();
    h.get_by_label("More ways to create").click();
    h.run();
    h.get_by_label("Create several…").click();
    h.run();
    assert_all_named(&h, "create several");
    h.state_mut().dialog = None;
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    h.run();
    assert_all_named(&h, "command palette");
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

#[test]
fn escape_closes_an_open_list_before_its_dialog() {
    let (st, root) = temp_store();
    add_profile(&st, "One");
    let mut h = harness(&st);
    h.get_by_label("More ways to create").click();
    h.run();
    h.get_by_label("Create several…").click();
    h.run();
    h.get_by_role_and_label(Role::ComboBox, "Group").click();
    h.run();
    assert!(h.query_by_label("No group").is_some(), "the list is open");
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.state().dialog.is_some(), "Escape closed only the list");
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.state().dialog.is_none(), "a second Escape closes the dialog");

    // The same inside the profile editor.
    open_new_profile(&mut h);
    h.run();
    h.get_by_role_and_label(Role::Tab, "Identity").click();
    h.run();
    h.get_by_role_and_label(Role::ComboBox, "Operating system").click();
    h.run();
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.state().editor.as_ref().is_some_and(|e| e.open), "the editor stays open");
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

#[test]
fn the_palette_never_replaces_the_editor() {
    let (st, root) = temp_store();
    let mut h = harness(&st);
    open_new_profile(&mut h);
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Name").click();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, "Name").type_text("Half typed");
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    assert!(!h.state().palette.open, "the palette doesn't open over the editor");
    assert_eq!(h.state().editor.as_ref().map(|e| e.draft.name.as_str()), Some("Half typed"), "what was typed is still there");
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

#[test]
fn tab_stays_inside_an_open_editor() {
    let (st, root) = temp_store();
    for name in ["One", "Two", "Three"] {
        add_profile(&st, name);
    }
    let mut h = harness(&st);
    let behind = focusable_ids(&h);
    open_new_profile(&mut h);
    h.run();
    for i in 0..40 {
        h.key_press(egui::Key::Tab);
        h.run();
        if let Some(f) = focused_id(&h) {
            assert!(!behind.contains(&f), "Tab press {i} reached a control behind the editor");
        }
    }
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

#[test]
fn dialogs_and_menus_fit_the_smallest_window() {
    let (st, root) = temp_store();
    for i in 0..6 {
        add_profile(&st, &format!("Profile {i}"));
    }
    let mut h = harness_sized(&st, [720.0, 520.0]);
    h.get_by_label("More ways to create").click();
    h.run();
    h.get_by_label("Create several…").click();
    h.run();
    let close = h.get_by_role_and_label(Role::Button, "Close").accesskit_node().bounding_box().expect("close button");
    assert!(close.y0 >= 0.0 && close.y1 <= 520.0, "the dialog's header stays in the window: {close:?}");
    // Its body scrolls to the button, which then sits inside the window.
    h.get_by_label("Create 10 profiles").scroll_to_me();
    h.run();
    let button = h.get_by_label("Create 10 profiles").accesskit_node().bounding_box().expect("button");
    assert!(button.y0 >= 0.0 && button.y1 <= 520.0, "the button scrolls into the window: {button:?}");
    h.get_by_label("Create 10 profiles").click();
    h.run();
    assert_eq!(st.load_profiles().len(), 16, "its button can still be reached");
    // A row menu near the bottom of the window can reach its last item.
    // The lowest row clear of the toasts in the corner (the table also lays out a partly hidden row).
    let last = h
        .query_all(egui_kittest::kittest::by().label_contains("More actions for"))
        .rfind(|n| n.accesskit_node().bounding_box().is_some_and(|b| b.y1 <= 420.0))
        .expect("a row")
        .accesskit_node()
        .label()
        .unwrap();
    h.get_by_label(&last).click();
    h.run();
    let first_item = h.get_by_label("Open a page…").accesskit_node().bounding_box().expect("menu item");
    assert!(first_item.y0 >= 0.0 && first_item.y1 <= 520.0, "the menu opens inside the window: {first_item:?}");
    // The menu scrolls to its last item, which then works.
    h.get_by_label("Delete…").scroll_to_me();
    h.run();
    let item = h.get_by_label("Delete…").accesskit_node().bounding_box().expect("menu item");
    assert!(item.y0 >= 0.0 && item.y1 <= 520.0, "the last item scrolls into the window: {item:?}");
    h.get_by_label("Delete…").click();
    h.run();
    assert!(h.query_by_label("Delete profile").is_some(), "the last item works");
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

fn inside(h: &Harness<'_, App>, label: &str, w: f32, ht: f32) -> bool {
    let b = h.get_by_label(label).accesskit_node().bounding_box().unwrap_or_else(|| panic!("{label} has no bounds"));
    b.x0 >= -0.5 && b.y0 >= -0.5 && b.x1 <= w as f64 + 0.5 && b.y1 <= ht as f64 + 0.5
}

#[test]
fn long_names_keep_everything_in_the_window() {
    let (st, root) = temp_store();
    let group = Group { id: store::new_id(), name: "A group with a really very long name for testing layouts".into(), color: 2, created_at: 1 };
    st.save_groups(std::slice::from_ref(&group)).unwrap();
    let mut p = add_profile(&st, "A profile whose name is as long as the editor allows it to be, eighty letters");
    p.group = Some(group.id.clone());
    st.save_profile(&p).unwrap();
    for (w, ht) in [(1280.0, 820.0), (720.0, 520.0)] {
        let mut h = harness_sized(&st, [w, ht]);
        h.state_mut().group_filter = Some(group.id.clone());
        h.state_mut().touch();
        h.run();
        for label in ["New profile", "More ways to create", "Find anything", "Edit group"] {
            assert!(inside(&h, label, w, ht), "{label} left the {w}x{ht} window with a long group name");
        }
        // A confirmation dialog titled with the long name keeps its buttons in the window.
        h.state_mut().dialog = Some(crate::views::dialogs::Dialog::ConfirmDelete { ids: vec![p.id.clone()], origin: None });
        h.run();
        for label in ["Close", "Delete profile", "Cancel"] {
            assert!(inside(&h, label, w, ht), "{label} left the {w}x{ht} window in a dialog titled with a long name");
        }
        h.state_mut().dialog = None;
        h.run();
    }
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

#[test]
fn settings_rows_leave_room_below_them() {
    let (st, root) = temp_store();
    let mut h = harness(&st);
    h.get_by_role_and_label(Role::Tab, "Settings").click();
    h.run();
    h.get_by_role_and_label(Role::Tab, "About").click();
    h.run();
    let switch = h.get_by_role_and_label(Role::CheckBox, "Check for new versions").accesskit_node().bounding_box().unwrap();
    let button = h.get_by_label("Check now").accesskit_node().bounding_box().unwrap();
    assert!(
        button.y0 - switch.y1 >= 14.0,
        "the button under a settings row overlaps it: switch ends at {}, button starts at {}",
        switch.y1,
        button.y0
    );
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

#[test]
fn delete_counts_only_what_it_deletes() {
    let (st, root) = temp_store();
    let a = add_profile(&st, "Stopped one");
    let b = add_profile(&st, "Running one");
    let mut h = harness(&st);
    let mut run = crate::app::Run::starting(0.0);
    run.state = guise_core::ipc::RunState::Running;
    h.state_mut().runs.insert(b.id.clone(), run);
    h.state_mut().dialog = Some(crate::views::dialogs::Dialog::ConfirmDelete { ids: vec![a.id.clone(), b.id.clone()], origin: None });
    h.run();
    assert!(h.query_by_label("Delete 1 profile").is_some(), "the button counts only the stopped profile");
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

#[test]
fn deleting_a_proxy_is_confirmed_and_names_its_profiles() {
    let (st, root) = temp_store();
    let proxy = SavedProxy {
        id: store::new_id(),
        label: "Office".into(),
        config: ProxyConfig { kind: ProxyKind::Http, host: "10.0.0.9".into(), port: 8080, username: String::new(), password: String::new() },
        created_at: 1_700_000_000,
        last_check: None,
    };
    st.save_proxies(std::slice::from_ref(&proxy)).unwrap();
    let mut user = add_profile(&st, "Seller");
    user.proxy = ProxySetting::Saved { id: proxy.id.clone() };
    st.save_profile(&user).unwrap();
    let mut h = harness(&st);
    h.get_by_role_and_label(Role::Tab, "Proxies").click();
    h.run();
    h.get_by_label("More actions").click();
    h.run();
    h.get_by_label("Delete…").click();
    h.run();
    assert_eq!(st.load_proxies().len(), 1, "nothing happens before confirming");
    assert!(h.query_by_label("Delete Office?").is_some(), "the dialog names the proxy");
    h.get_by_label("Delete proxy").click();
    h.run();
    assert!(st.load_proxies().is_empty());
    assert_eq!(st.load_profile(&user.id).unwrap().proxy, ProxySetting::Direct);
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

#[test]
fn selecting_a_profile_keeps_the_table_in_place() {
    for size in [[720.0, 520.0], [1024.0, 680.0], [1280.0, 820.0]] {
        let (st, root) = temp_store();
        for n in ["One", "Two", "Three"] {
            add_profile(&st, n);
        }
        let mut h = harness_sized(&st, size);
        let row = |h: &Harness<'_, App>| h.get_by_label("Select Two").accesskit_node().bounding_box().expect("row").y0;
        let before = row(&h);
        h.get_by_label("Select Two").click();
        h.run();
        assert!(!h.state().selection.is_empty(), "selected");
        let after = row(&h);
        assert!((before - after).abs() < 0.5, "the table moved from {before} to {after} at {size:?}");
        let _ = guise_core::util::remove_dir_all_retry(&root);
    }
}
