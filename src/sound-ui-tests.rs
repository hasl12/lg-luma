use super::*;
use crate::{
    sound::{self, Switch},
    state::{INPUTS_SECTION, Subpage},
};

const HEADPHONES: &str = "bt:00:00:00:00:00:01";
const EARBUDS: &str = "bt:00:00:00:00:00:02";

fn with_sound(choices: &[&str]) -> State {
    let mut state = ready();
    state.preferences.sound_outputs = choices.iter().map(|id| (*id).to_owned()).collect();
    state.sound_response(Ok(sound::demo()));
    state
}

fn has(state: &State, target: &Target) -> bool {
    controls(state)
        .iter()
        .any(|control| control.target == *target)
}

#[test]
fn the_header_control_appears_only_with_enabled_outputs_and_joins_header_navigation() {
    let mut state = with_sound(&[]);
    assert!(!has(&state, &Target::SoundOutput));
    state.preferences.sound_outputs = vec![sound::TV_SPEAKER.into(), HEADPHONES.into()];
    assert!(has(&state, &Target::SoundOutput));
    state.focus = Target::SettingsMenu;
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::SoundOutput);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::SettingsMenu);
}

#[test]
fn the_menu_opens_on_the_playing_output_and_switches_to_another() {
    let mut state = with_sound(&[sound::TV_SPEAKER, HEADPHONES, EARBUDS]);
    state.focus = Target::SoundOutput;
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::Sound)));
    assert_eq!(state.focus, Target::SoundChoice(sound::TV_SPEAKER.into()));
    assert_eq!(
        controls(&state).len(),
        3,
        "Only the enabled choices are targets"
    );
    state.direction(Direction::Down, &controls(&state));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::SoundChoice(EARBUDS.into()));
    assert_eq!(
        state.activate(),
        [Effect::SetSound(Switch::Bluetooth {
            address: "00:00:00:00:00:02".into(),
            connect: true
        })]
    );
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::SoundOutput);

    state.activate();
    state.focus = Target::SoundChoice(sound::TV_SPEAKER.into());
    assert!(
        state.activate().is_empty(),
        "Choosing the playing output does nothing"
    );
    state.activate();
    state.back();
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::SoundOutput);
}

#[test]
fn a_failed_switch_is_reported_and_read_again() {
    let mut state = with_sound(&[sound::TV_SPEAKER]);
    state.sound_set_response(Err("refused".into()));
    assert_eq!(
        state.notice.as_ref().unwrap().0,
        state.preferences.language.t("soundSwitchError")
    );
    assert!(state.sound_refresh.due(std::time::Instant::now(), true));
}

#[test]
fn settings_choose_which_outputs_the_launcher_offers() {
    let mut state = with_sound(&[]);
    state.open(2);
    state.section = INPUTS_SECTION;
    state.focus = Target::SoundSettings;
    assert!(has(&state, &Target::SoundSettings));
    state.activate();
    assert_eq!(state.subpage, Some(Subpage::SoundOutputs));
    assert_eq!(state.focus, Target::SoundToggle(sound::TV_SPEAKER.into()));
    for id in [
        sound::TV_SPEAKER,
        sound::ARC,
        sound::OPTICAL,
        HEADPHONES,
        EARBUDS,
    ] {
        assert!(has(&state, &Target::SoundToggle(id.into())), "{id}");
    }
    assert_eq!(state.activate(), [Effect::Save]);
    state.focus = Target::SoundToggle(HEADPHONES.into());
    assert_eq!(state.activate(), [Effect::Save]);
    assert_eq!(
        state.preferences.sound_outputs,
        [sound::TV_SPEAKER, HEADPHONES]
    );
    assert_eq!(state.activate(), [Effect::Save]);
    assert_eq!(state.preferences.sound_outputs, [sound::TV_SPEAKER]);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.subpage, None);
    assert_eq!(state.focus, Target::SoundSettings);
}

#[test]
fn a_saved_device_that_is_no_longer_paired_can_still_be_removed() {
    let mut state = with_sound(&["bt:aa:bb:cc:dd:ee:ff"]);
    state.open(2);
    state.section = INPUTS_SECTION;
    state.subpage = Some(Subpage::SoundOutputs);
    let gone = Target::SoundToggle("bt:aa:bb:cc:dd:ee:ff".into());
    assert!(has(&state, &gone));
    state.focus = gone;
    assert_eq!(state.activate(), [Effect::Save]);
    assert!(state.preferences.sound_outputs.is_empty());
}

#[test]
fn every_language_renders_the_header_menu_and_settings() {
    for language in crate::i18n::Language::ALL {
        let mut state = with_sound(&[sound::TV_SPEAKER, HEADPHONES]);
        state.preferences.language = language;
        scene(&state);
        state.focus = Target::SoundOutput;
        state.activate();
        scene(&state);
        state.back();
        state.open(2);
        state.section = INPUTS_SECTION;
        scene(&state);
        state.subpage = Some(Subpage::SoundOutputs);
        state.sound_loaded = false;
        scene(&state);
    }
}

#[test]
fn saved_choices_are_sanitized_on_load() {
    let mut preferences: Preferences = serde_json::from_value(json!({
        "sound_outputs": ["tv_speaker", "bt_soundbar", "bt:00:00:00:00:00:01", "tv_speaker"]
    }))
    .unwrap();
    preferences.sanitize();
    assert_eq!(
        preferences.sound_outputs,
        ["tv_speaker", "bt:00:00:00:00:00:01"]
    );
}
