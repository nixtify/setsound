//! What the person sees: apps instead of single sounds.

use crate::{
    sound::{Knob, Stream},
    who::Clues,
};

/// All sounds of one app. They are set together, so one app is one entry, however many sounds it makes.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub streams: Vec<Stream>,
}

/// The volume of several sounds as one: the loudest counts, and it is only muted if all of them are.
pub fn together<'a>(knobs: impl IntoIterator<Item = &'a Knob>) -> (f64, bool) {
    knobs
        .into_iter()
        .fold((0.0, true), |(volume, muted), knob| (knob.volume().max(volume), knob.muted && muted))
}

/// Sorts sounds by app. Those whose app is not known yet are left out until it is.
pub fn groups(streams: &[Stream], name: impl Fn(&Clues) -> Option<String>, hidden: &[String]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for stream in streams {
        let Some(name) = name(&stream.clues).filter(|name| !hidden.contains(name)) else { continue };
        match groups.iter_mut().find(|group| group.name == name) {
            Some(group) => group.streams.push(stream.clone()),
            None => groups.push(Group { name, streams: vec![stream.clone()] }),
        }
    }
    // An order that does not depend on who came first, so that nothing jumps when a song starts again.
    groups.sort_by_cached_key(|group| group.name.to_lowercase());
    groups
}

#[cfg(test)]
mod tests {
    use libpulse_binding::volume::{ChannelVolumes, Volume};

    use super::*;
    use crate::sound::Kind;

    fn stream(id: u32, name: &str, percent: u32, muted: bool) -> Stream {
        let mut channels = ChannelVolumes::default();
        channels.set(2, Volume(Volume::NORMAL.0 * percent / 100));
        let clues = Clues { name: name.into(), ..Clues::default() };
        Stream { knob: Knob::new(Kind::Playing, id, muted, channels), device: 1, clues }
    }

    fn known(clues: &Clues) -> Option<String> {
        (clues.name != "?").then(|| clues.name.clone())
    }

    #[test]
    fn one_app_is_one_entry() {
        let streams =
            [stream(1, "Zero", 50, true), stream(2, "Browser", 100, false), stream(3, "Zero", 100, false)];
        let groups = groups(&streams, known, &[]);
        assert_eq!(groups.iter().map(|group| group.name.as_str()).collect::<Vec<_>>(), ["Browser", "Zero"]);
        assert_eq!(together(groups[1].streams.iter().map(|stream| &stream.knob)), (1.0, false));
    }

    #[test]
    fn hidden_and_unknown_apps_are_left_out() {
        let streams = [stream(1, "Noctalia", 50, true), stream(2, "?", 100, false)];
        assert!(groups(&streams, known, &["Noctalia".into()]).is_empty());
    }
}
