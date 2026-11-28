//! TV sound output: the settings service names the output kind (`soundOutput`), and the
//! Bluetooth service tells which paired audio device is connected. Reads and switches run on
//! the platform worker; this module only models, parses and validates them.
use crate::i18n::Language;
use serde_json::Value;
use std::time::{Duration, Instant};

pub const TV_SPEAKER: &str = "tv_speaker";
pub const ARC: &str = "external_arc";
pub const OPTICAL: &str = "external_optical";
/// The settings value for every Bluetooth audio device; the device comes from the BT service.
pub const BLUETOOTH: &str = "bt_soundbar";
pub const WIRED: [&str; 3] = [TV_SPEAKER, ARC, OPTICAL];
const BLUETOOTH_PREFIX: &str = "bt:";
/// Launcher choices kept in preferences.
pub const MAX_CHOICES: usize = 16;

/// A paired Bluetooth device that can play audio (A2DP sink).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub address: String,
    pub name: String,
    /// A2DP is connected, so the TV can play through it.
    pub connected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// The settings service's raw `soundOutput`, for example `tv_speaker` or `bt_soundbar`.
    pub output: String,
    pub devices: Vec<Device>,
}

/// A validated MAC address in lower case.
pub fn address(value: &str) -> Option<String> {
    let value = value.trim().to_ascii_lowercase();
    let parts: Vec<_> = value.split(':').collect();
    (parts.len() == 6
        && parts
            .iter()
            .all(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_hexdigit())))
    .then_some(value)
}

pub fn bluetooth_id(address: &str) -> String {
    format!("{BLUETOOTH_PREFIX}{address}")
}

/// The Bluetooth address of a launcher choice, if it names a device.
pub fn bluetooth_address(id: &str) -> Option<String> {
    address(id.strip_prefix(BLUETOOTH_PREFIX)?)
}

/// Only fixed wired outputs and validated Bluetooth addresses reach TV commands.
pub fn valid_id(id: &str) -> bool {
    WIRED.contains(&id) || bluetooth_address(id).is_some_and(|a| bluetooth_id(&a) == id)
}

pub fn parse_output(settings: &Value) -> Option<String> {
    let output = settings.get("soundOutput")?.as_str()?;
    (!output.is_empty()
        && output.len() <= 48
        && output
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_'))
    .then(|| output.to_owned())
}

/// Paired devices with an A2DP sink, sorted by name; others (remotes, keyboards) are ignored.
pub fn parse_devices(devices: &Value) -> Vec<Device> {
    let mut list: Vec<_> = devices
        .as_array()
        .into_iter()
        .flatten()
        .filter(|device| device["paired"].as_bool() == Some(true))
        .filter(|device| {
            device["serviceClasses"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|class| class["mnemonic"].as_str() == Some("A2DP-sink"))
        })
        .filter_map(|device| {
            let address = address(device["address"].as_str()?)?;
            let name: String = device["name"]
                .as_str()
                .unwrap_or("")
                .chars()
                .filter(|c| !c.is_control())
                .take(64)
                .collect();
            let name = name.trim();
            Some(Device {
                name: if name.is_empty() {
                    address.clone()
                } else {
                    name.to_owned()
                },
                connected: device["connectedProfiles"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|profile| profile.as_str() == Some("a2dp")),
                address,
            })
        })
        .collect();
    list.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.address.cmp(&b.address))
    });
    list.dedup_by(|a, b| a.address == b.address);
    list
}

impl Status {
    /// The launcher choice that is playing now. Bluetooth names a device only when exactly one
    /// audio device is connected; otherwise the TV does not say which one plays.
    pub fn active(&self) -> Option<String> {
        if WIRED.contains(&self.output.as_str()) {
            return Some(self.output.clone());
        }
        if self.output == BLUETOOTH {
            let mut connected = self.devices.iter().filter(|device| device.connected);
            return match (connected.next(), connected.next()) {
                (Some(device), None) => Some(bluetooth_id(&device.address)),
                _ => None,
            };
        }
        None
    }

    pub fn device(&self, id: &str) -> Option<&Device> {
        let address = bluetooth_address(id)?;
        self.devices.iter().find(|device| device.address == address)
    }

    /// Every output the settings page can offer: wired outputs and paired audio devices.
    pub fn choices(&self) -> Vec<String> {
        WIRED
            .iter()
            .map(|id| (*id).to_owned())
            .chain(
                self.devices
                    .iter()
                    .map(|device| bluetooth_id(&device.address)),
            )
            .collect()
    }

    /// The label for the header pill: the active choice, generic Bluetooth, or the output kind.
    pub fn current_label(&self, language: Language) -> String {
        match self.active() {
            Some(id) => self.label(&id, language),
            None if self.output == BLUETOOTH => language.t("soundBluetooth").into(),
            None => language.t("soundOutput").into(),
        }
    }

    pub fn current_icon(&self) -> &'static str {
        match self.active() {
            Some(id) => icon(&id),
            None if self.output == BLUETOOTH => "headphones",
            None => "volume",
        }
    }

    pub fn label(&self, id: &str, language: Language) -> String {
        match id {
            TV_SPEAKER => language.t("soundTvSpeaker").into(),
            ARC => language.t("soundArc").into(),
            OPTICAL => language.t("soundOptical").into(),
            _ => self.device(id).map_or_else(
                || language.t("soundBluetooth").into(),
                |device| device.name.clone(),
            ),
        }
    }
}

pub fn icon(id: &str) -> &'static str {
    match id {
        TV_SPEAKER => "tv",
        ARC => "input-hdmi",
        OPTICAL => "volume",
        _ => "headphones",
    }
}

/// What the worker must do to play through `id`.
#[derive(Debug, PartialEq, Eq)]
pub enum Switch {
    Wired(&'static str),
    /// Connect A2DP first when the device is paired but not connected.
    Bluetooth {
        address: String,
        connect: bool,
    },
}

pub fn switch(id: &str, status: &Status) -> Option<Switch> {
    if let Some(wired) = WIRED.iter().find(|wired| **wired == id) {
        return Some(Switch::Wired(wired));
    }
    let address = bluetooth_address(id)?;
    let connect = !status
        .devices
        .iter()
        .any(|device| device.address == address && device.connected);
    Some(Switch::Bluetooth { address, connect })
}

/// The desktop preview's in-memory TV: speakers on, one connected and one idle headset.
pub fn demo() -> Status {
    Status {
        output: TV_SPEAKER.into(),
        devices: vec![
            Device {
                address: "00:00:00:00:00:01".into(),
                name: "Headphones".into(),
                connected: true,
            },
            Device {
                address: "00:00:00:00:00:02".into(),
                name: "Earbuds".into(),
                connected: false,
            },
        ],
    }
}

impl Status {
    /// Desktop preview only: what a successful switch does to the TV's state.
    pub fn apply(&mut self, switch: &Switch) {
        match switch {
            Switch::Wired(output) => self.output = (*output).into(),
            Switch::Bluetooth { address, .. } => {
                for device in &mut self.devices {
                    if &device.address == address {
                        device.connected = true;
                    }
                }
                self.output = BLUETOOTH.into();
            }
        }
    }
}

/// Keeps only valid, unique choices in their saved order.
pub fn sanitize(choices: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    choices.retain(|id| valid_id(id) && seen.insert(id.clone()));
    choices.truncate(MAX_CHOICES);
}

/// Reads the sound status while it is shown, without queueing overlapping reads.
#[derive(Default)]
pub struct Refresh {
    next: Option<Instant>,
    in_flight: bool,
}

impl Refresh {
    const INTERVAL: Duration = Duration::from_secs(5);
    const RETRY: Duration = Duration::from_secs(30);

    pub fn due(&mut self, now: Instant, active: bool) -> bool {
        if !active || self.in_flight || self.next.is_some_and(|next| now < next) {
            return false;
        }
        self.in_flight = true;
        true
    }

    /// Read again soon, for example after a switch or when the settings page opens.
    pub fn invalidate(&mut self, now: Instant) {
        self.next = Some(now);
    }

    pub fn completed(&mut self, now: Instant, ok: bool) {
        self.in_flight = false;
        self.next = Some(now + if ok { Self::INTERVAL } else { Self::RETRY });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn devices() -> Value {
        json!([
            {"name": "AirPods Pro - Find My", "paired": true, "address": "14:28:76:8C:29:5C",
             "serviceClasses": [{"mnemonic": "HFP-HF"}, {"mnemonic": "A2DP-sink"}],
             "connectedProfiles": []},
            {"name": "WH-1000XM4", "paired": true, "address": "14:3f:a6:e1:b2:f4",
             "serviceClasses": [{"mnemonic": "A2DP-sink"}, {"mnemonic": "AVRCP-remote"}],
             "connectedProfiles": ["a2dp", "avrcp"]},
            {"name": "LGE MR24", "paired": true, "address": "78:00:a8:42:a8:d3",
             "serviceClasses": [], "connectedProfiles": []},
            {"name": "Unpaired", "paired": false, "address": "00:11:22:33:44:55",
             "serviceClasses": [{"mnemonic": "A2DP-sink"}]},
            {"name": "Bad", "paired": true, "address": "zz:11:22:33:44:55",
             "serviceClasses": [{"mnemonic": "A2DP-sink"}]},
        ])
    }

    #[test]
    fn audio_devices_come_from_paired_a2dp_sinks_only() {
        let list = parse_devices(&devices());
        assert_eq!(
            list.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(),
            ["AirPods Pro - Find My", "WH-1000XM4"]
        );
        assert_eq!(list[0].address, "14:28:76:8c:29:5c");
        assert!(!list[0].connected && list[1].connected);
        assert!(parse_devices(&json!({"x": 1})).is_empty());
    }

    #[test]
    fn the_active_choice_names_the_connected_device_only_when_unambiguous() {
        let mut status = Status {
            output: BLUETOOTH.into(),
            devices: parse_devices(&devices()),
        };
        assert_eq!(status.active().as_deref(), Some("bt:14:3f:a6:e1:b2:f4"));
        assert_eq!(status.current_label(Language::En), "WH-1000XM4");
        status.devices[0].connected = true;
        assert_eq!(status.active(), None);
        assert_eq!(
            status.current_label(Language::En),
            Language::En.t("soundBluetooth")
        );
        status.output = TV_SPEAKER.into();
        assert_eq!(status.active().as_deref(), Some(TV_SPEAKER));
        assert_eq!(status.current_icon(), "tv");
        status.output = "external_speaker".into();
        assert_eq!(status.active(), None);
        assert_eq!(
            status.current_label(Language::En),
            Language::En.t("soundOutput")
        );
    }

    #[test]
    fn outputs_are_parsed_and_validated() {
        assert_eq!(
            parse_output(&json!({"soundOutput": "bt_soundbar"})).as_deref(),
            Some(BLUETOOTH)
        );
        for bad in [
            json!({}),
            json!({"soundOutput": ""}),
            json!({"soundOutput": "a b"}),
        ] {
            assert!(parse_output(&bad).is_none());
        }
        assert!(valid_id(TV_SPEAKER) && valid_id("bt:14:3f:a6:e1:b2:f4"));
        for bad in [
            "bt:14:3F:A6:E1:B2:F4",
            "bt:14:3f",
            "bt_soundbar",
            "rm -rf",
            "bt:'x'",
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
        let mut choices = vec![
            "bt:14:3f:a6:e1:b2:f4".to_owned(),
            "evil".into(),
            TV_SPEAKER.into(),
            TV_SPEAKER.into(),
        ];
        sanitize(&mut choices);
        assert_eq!(choices, ["bt:14:3f:a6:e1:b2:f4", TV_SPEAKER]);
    }

    #[test]
    fn switching_connects_a_disconnected_device_first() {
        let status = Status {
            output: TV_SPEAKER.into(),
            devices: parse_devices(&devices()),
        };
        assert_eq!(switch(ARC, &status), Some(Switch::Wired(ARC)));
        assert_eq!(
            switch("bt:14:3f:a6:e1:b2:f4", &status),
            Some(Switch::Bluetooth {
                address: "14:3f:a6:e1:b2:f4".into(),
                connect: false
            })
        );
        assert_eq!(
            switch("bt:14:28:76:8c:29:5c", &status),
            Some(Switch::Bluetooth {
                address: "14:28:76:8c:29:5c".into(),
                connect: true
            })
        );
        assert_eq!(switch("bt_soundbar", &status), None);
    }

    #[test]
    fn refresh_is_paced_and_never_overlaps() {
        let mut refresh = Refresh::default();
        let now = Instant::now();
        assert!(!refresh.due(now, false));
        assert!(refresh.due(now, true));
        assert!(!refresh.due(now, true));
        refresh.completed(now, true);
        assert!(!refresh.due(now + Duration::from_secs(1), true));
        assert!(refresh.due(now + Refresh::INTERVAL, true));
        refresh.completed(now, false);
        refresh.invalidate(now);
        assert!(refresh.due(now, true));
    }
}
