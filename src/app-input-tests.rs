//! Fork: installed apps listed among the inputs, such as Moonlight.
use super::*;
use crate::model::{App, Input, with_app_inputs};

const MOONLIGHT: &str = "com.limelight.webos";

/// The desktop demo apps without Moonlight.
fn other_apps() -> Vec<App> {
    let mut apps = demo_inventory().apps;
    apps.retain(|app| app.id != MOONLIGHT);
    apps
}

fn with_moonlight() -> State {
    let mut inventory = demo_inventory();
    inventory.apps = other_apps();
    inventory.apps.push(App::new(MOONLIGHT, "Moonlight"));
    let mut state = State::new(Preferences::default());
    state.app_inputs = true;
    state.set_inventory(inventory, None);
    state
}

fn moonlight(state: &State) -> Option<&Input> {
    state
        .inventory
        .inputs
        .iter()
        .find(|input| input.id == MOONLIGHT)
}

#[test]
fn moonlight_is_an_input_only_while_installed() {
    let mut state = with_moonlight();
    let input = moonlight(&state).expect("Moonlight input");
    assert!(input.is_app_input() && !input.is_usb_storage());
    assert_eq!(input.port, "Moonlight");
    // Auto shows it like a connected device.
    assert!(state.preferences.input_visible(input));
    state.set_apps(other_apps());
    assert!(moonlight(&state).is_none());
}

#[test]
fn desktop_previews_keep_the_demo_inputs() {
    let state = ready();
    assert!(state.inventory.apps.iter().any(|app| app.id == MOONLIGHT));
    assert!(moonlight(&state).is_none());
}

#[test]
fn input_refreshes_keep_one_moonlight_after_the_tv_inputs_and_before_usb() {
    let mut state = with_moonlight();
    let mut inputs = demo_inventory().inputs;
    inputs.push(Input {
        id: "luma.usb.0123456789abcdef".into(),
        title: "Stick".into(),
        port: "USB".into(),
        connected: Some(true),
        signal: None,
    });
    // An input refresh carries only the TV's list; a repeat must not duplicate the app input.
    state.set_inputs(inputs.clone());
    state.set_inputs(state.inventory.inputs.clone());
    let ids: Vec<&str> = state
        .inventory
        .inputs
        .iter()
        .map(|i| i.id.as_str())
        .collect();
    assert_eq!(ids.iter().filter(|id| **id == MOONLIGHT).count(), 1);
    let at = ids.iter().position(|id| *id == MOONLIGHT).unwrap();
    assert_eq!(at, inputs.len() - 1);
    assert_eq!(ids.last(), Some(&"luma.usb.0123456789abcdef"));
}

#[test]
fn selecting_moonlight_launches_the_app() {
    let mut state = with_moonlight();
    state.focus = Target::Input(MOONLIGHT.into());
    assert!(
        state
            .activate()
            .iter()
            .any(|effect| *effect == Effect::Launch(MOONLIGHT.into()))
    );
}

#[test]
fn moonlight_uses_the_computer_icon_and_a_streaming_status() {
    let state = with_moonlight();
    let input = moonlight(&state).unwrap();
    let language = state.preferences.language;
    assert_eq!(view::input_icon(input, None), "computer");
    assert_eq!(view::input_icon(input, Some("Steam")), "steam");
    assert_eq!(
        view::input_status(input, false, language),
        language.t("appInputStream")
    );
    assert_eq!(
        view::input_status(input, true, language),
        format!("Moonlight · {}", language.t("appInputStream"))
    );
}

#[test]
fn app_inputs_need_an_exact_installed_id() {
    let inputs = with_app_inputs(vec![], |id| id == "com.limelight");
    assert!(inputs.is_empty());
    let inputs = with_app_inputs(vec![], |id| id == MOONLIGHT);
    assert_eq!(inputs.len(), 1);
}
