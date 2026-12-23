//! What there is to hear and to set, as plain data.

use libpulse_binding::volume::{ChannelVolumes, Volume};

use crate::who::Clues;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Output,
    Input,
    /// An app that plays something.
    Playing,
    /// An app that listens to a microphone.
    Recording,
}

impl Kind {
    /// Whether this is about a microphone.
    pub fn listens(self) -> bool {
        matches!(self, Self::Input | Self::Recording)
    }
}

/// Everything on the server that has a volume.
#[derive(Clone, Debug, PartialEq)]
pub struct Knob {
    pub kind: Kind,
    pub id: u32,
    pub muted: bool,
    channels: ChannelVolumes,
}

impl Knob {
    pub fn new(kind: Kind, id: u32, muted: bool, channels: ChannelVolumes) -> Self {
        Self { kind, id, muted, channels }
    }

    /// 1 is 100%. The loudest channel counts, as in other mixers.
    pub fn volume(&self) -> f64 {
        f64::from(self.channels.max().0) / f64::from(Volume::NORMAL.0)
    }

    /// The channels at another volume, with the same balance between left and right.
    pub fn at(&self, volume: f64) -> ChannelVolumes {
        let mut channels = self.channels;
        let wanted = Volume((volume.max(0.0) * f64::from(Volume::NORMAL.0)).round() as u32);
        channels.scale(wanted);
        channels
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub knob: Knob,
    /// The name that the server knows it by. It stays the same after a restart.
    pub name: String,
    /// The name for people.
    pub title: String,
}

/// One sound of an app. An app can have several.
#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub knob: Knob,
    /// The device that it uses.
    pub device: u32,
    pub clues: Clues,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub outputs: Vec<Device>,
    pub inputs: Vec<Device>,
    pub playing: Vec<Stream>,
    pub recording: Vec<Stream>,
    /// Names of the devices that everything uses unless told otherwise.
    pub output: String,
    pub input: String,
}

impl Snapshot {
    /// The devices that something of this kind can use.
    pub fn devices(&self, kind: Kind) -> &[Device] {
        if kind.listens() { &self.inputs } else { &self.outputs }
    }

    pub fn default_device(&self, kind: Kind) -> Option<&Device> {
        let name = if kind.listens() { &self.input } else { &self.output };
        self.devices(kind).iter().find(|device| device.name == *name)
    }

    pub fn streams(&self, kind: Kind) -> &[Stream] {
        if kind.listens() { &self.recording } else { &self.playing }
    }
}

/// What the server says about a device, for finding a name that people recognize.
#[derive(Debug, Default)]
pub struct Description<'a> {
    pub full: &'a str,
    /// How the device is used right now, such as "Analog Stereo". Most full names end with it.
    pub profile: &'a str,
    /// A short name from the hardware. For HDMI this is usually the monitor.
    pub nick: &'a str,
    pub name: &'a str,
}

/// Words at the end of a name that say what it is and not which one.
const GENERIC: [&str; 4] = ["Gaming Receiver", "Wireless Receiver", "USB Receiver", "Receiver"];

/// Names of chips that are part of a computer. The rest of the name is the family of the processor or the graphics card.
const CHIPS: [&str; 3] = ["HD Audio Controller", "High Definition Audio", "HD-Audio Generic"];

/// "CORSAIR HS80 MAX WIRELESS Gaming Receiver Analog Stereo" is simply "CORSAIR HS80 MAX WIRELESS".
pub fn title(device: &Description) -> String {
    let full = if device.full.trim().is_empty() { device.name } else { device.full }.trim();
    if full.contains("HDMI") || full.contains("DisplayPort") {
        let is_monitor = !device.nick.is_empty() && !device.nick.contains("HDMI");
        return if is_monitor { device.nick.trim() } else { "Monitor" }.into();
    }
    if CHIPS.iter().any(|chip| full.contains(chip)) {
        return "Built-in audio".into();
    }
    let short = without_end(full, device.profile);
    GENERIC
        .iter()
        .map(|words| without_end(short, words))
        .find(|shorter| *shorter != short)
        .unwrap_or(short)
        .into()
}

/// Cuts off an ending, unless nothing sensible would be left.
fn without_end<'a>(text: &'a str, end: &str) -> &'a str {
    match text.strip_suffix(end.trim()) {
        Some(rest) if !end.trim().is_empty() && rest.trim().len() > 2 => rest.trim(),
        _ => text,
    }
}

/// Two devices must not have the same name. Those that do also say how they are connected.
pub fn tell_apart(devices: &mut [(Device, String)]) {
    let titles: Vec<String> = devices.iter().map(|(device, _)| device.title.clone()).collect();
    for (device, profile) in devices {
        let is_double = titles.iter().filter(|title| **title == device.title).count() > 1;
        if is_double && !profile.is_empty() {
            device.title = format!("{}, {profile}", device.title);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(full: &str, profile: &str, nick: &str) -> String {
        title(&Description { full, profile, nick, name: "alsa_output.usb" })
    }

    #[test]
    fn device_names_are_short() {
        let headset = "CORSAIR HS80 MAX WIRELESS Gaming Receiver Analoges Stereo";
        assert_eq!(name(headset, "Analoges Stereo", ""), "CORSAIR HS80 MAX WIRELESS");
        assert_eq!(
            name("Navi 21 HDMI/DP Audio Controller Digital Stereo (HDMI)", "", "LG ULTRAGEAR"),
            "LG ULTRAGEAR"
        );
        assert_eq!(name("Navi 21 HDMI/DP Audio Controller Digital Stereo (HDMI)", "", "HDMI 1"), "Monitor");
        assert_eq!(
            name("Family 17h/19h HD Audio Controller Analog Stereo", "Analog Stereo", ""),
            "Built-in audio"
        );
        assert_eq!(name("Built-in Audio", "", ""), "Built-in Audio");
        assert_eq!(name("Analog Stereo", "Analog Stereo", ""), "Analog Stereo");
        assert_eq!(name("", "", ""), "alsa_output.usb");
    }

    #[test]
    fn equal_names_say_more() {
        let device = |title: &str, profile: &str| {
            let knob = Knob::new(Kind::Output, 1, false, ChannelVolumes::default());
            (Device { knob, name: profile.into(), title: title.into() }, profile.to_string())
        };
        let mut devices = [device("A", "Front"), device("A", "Digital"), device("B", "Front")];
        tell_apart(&mut devices);
        assert_eq!(devices.map(|(device, _)| device.title), ["A, Front", "A, Digital", "B"]);
    }

    #[test]
    fn volume_keeps_the_balance() {
        let mut channels = ChannelVolumes::default();
        channels.set(2, Volume::NORMAL);
        channels.get_mut()[1] = Volume(Volume::NORMAL.0 / 2);
        let knob = Knob::new(Kind::Output, 1, false, channels);
        assert_eq!(knob.volume(), 1.0);
        let quieter = knob.at(0.5);
        assert_eq!(quieter.get()[0].0, Volume::NORMAL.0 / 2);
        assert_eq!(quieter.get()[1].0, Volume::NORMAL.0 / 4);
    }
}
