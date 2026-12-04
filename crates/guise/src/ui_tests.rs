//! UI tests: the real manager, driven through its accessibility tree like a person would use it.
//! They click buttons by their names, type into fields by their labels and check the result
//! both on screen and on disk.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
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
    let st = st.clone();
    let mut h = Harness::builder().with_size([1280.0, 820.0]).with_max_steps(200).build_eframe(move |cc| App::new(cc, st, None));
    h.run();
    h
}

#[test]
fn creates_a_profile() {
    let (st, root) = temp_store();
    let mut h = harness(&st);
    h.get_by_label("New profile").click();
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
    h.get_by_label("New profile").click();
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
    // Rows are sorted by last opened, then newest first: "Delete me" is on top.
    h.get_all_by_label("More actions").next().unwrap().click();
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
