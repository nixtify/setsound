//! The connection to the sound server: PipeWire through its PulseAudio interface, or PulseAudio itself.
//!
//! Everything runs in the main loop of the program and never waits for an answer, so it needs no threads.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
    time::Duration,
};

use gtk::glib;
use libpulse_binding::{
    callbacks::ListResult,
    context::{Context, FlagSet, State, subscribe::InterestMaskSet},
    proplist::Proplist,
    volume::ChannelVolumes,
};
use libpulse_glib_binding::Mainloop;

use crate::{
    NAME,
    sound::{self, Description, Device, Kind, Knob, Snapshot, Stream},
    who::Clues,
};

/// One action causes several events, and all of them are answered together.
const SETTLE: Duration = Duration::from_millis(8);
const FIRST_PAUSE: Duration = Duration::from_millis(250);
const LONGEST_PAUSE: Duration = Duration::from_secs(2);

pub enum Event {
    Changed(Snapshot),
    /// There is no connection. The next attempt comes by itself.
    Lost,
    /// Something that the person asked for did not work.
    Refused,
}

#[derive(Clone)]
pub struct Server(Rc<Inner>);

struct Inner {
    // Stands before the main loop, because it has to be gone before that is.
    context: RefCell<Option<Context>>,
    mainloop: Mainloop,
    tell: Box<dyn Fn(Event)>,
    /// Grows with every connection, so that late answers of an old one are ignored.
    connection: Cell<u32>,
    pause: Cell<Duration>,
    reading: Cell<bool>,
    read_again: Cell<bool>,
    /// Volumes on their way to the server, and what should follow. Dragging a slider asks for more than the server
    /// needs to know, so only the newest one waits.
    volumes: RefCell<HashMap<(Kind, u32), Option<ChannelVolumes>>>,
}

impl Server {
    pub fn connect(tell: impl Fn(Event) + 'static) -> Option<Self> {
        let server = Self(Rc::new(Inner {
            context: RefCell::default(),
            mainloop: Mainloop::new(None)?,
            tell: Box::new(tell),
            connection: Cell::default(),
            pause: Cell::new(FIRST_PAUSE),
            reading: Cell::default(),
            read_again: Cell::default(),
            volumes: RefCell::default(),
        }));
        server.0.connect();
        Some(server)
    }

    pub fn set_volume(&self, knob: &Knob, volume: f64) {
        let key = (knob.kind, knob.id);
        let channels = knob.at(volume);
        if let Some(next) = self.0.volumes.borrow_mut().get_mut(&key) {
            *next = Some(channels);
            return;
        }
        self.0.send_volume(key, &channels);
    }

    pub fn set_muted(&self, knob: &Knob, muted: bool) {
        self.0.ask(|context, done| {
            let mut server = context.introspect();
            let _ = match knob.kind {
                Kind::Output => server.set_sink_mute_by_index(knob.id, muted, Some(done)),
                Kind::Input => server.set_source_mute_by_index(knob.id, muted, Some(done)),
                Kind::Playing => server.set_sink_input_mute(knob.id, muted, Some(done)),
                Kind::Recording => server.set_source_output_mute(knob.id, muted, Some(done)),
            };
        });
    }

    /// Makes a device the one that everything uses unless told otherwise.
    pub fn set_default(&self, device: &Device) {
        self.0.ask(|context, done| {
            let _ = match device.knob.kind.listens() {
                false => context.set_default_sink(&device.name, done),
                true => context.set_default_source(&device.name, done),
            };
        });
    }

    /// Sends a sound of an app to another device.
    pub fn move_to(&self, stream: &Stream, device: &Device) {
        self.0.ask(|context, done| {
            let mut server = context.introspect();
            let _ = match stream.knob.kind.listens() {
                false => server.move_sink_input_by_index(stream.knob.id, device.knob.id, Some(done)),
                true => server.move_source_output_by_index(stream.knob.id, device.knob.id, Some(done)),
            };
        });
    }
}

impl Inner {
    fn connect(self: &Rc<Self>) {
        self.connection.set(self.connection.get() + 1);
        self.reading.set(false);
        self.read_again.set(false);
        self.volumes.borrow_mut().clear();
        let Some(mut context) = Context::new(&self.mainloop, NAME) else { return self.lost() };
        let inner = Rc::downgrade(self);
        let connection = self.connection.get();
        context.set_state_callback(Some(Box::new(move || {
            // The library calls this in the middle of its own work, where the context must not be touched.
            let inner = Weak::clone(&inner);
            glib::idle_add_local_once(move || {
                if let Some(inner) = inner.upgrade().filter(|inner| inner.connection.get() == connection) {
                    inner.state_changed();
                }
            });
        })));
        let started = context.connect(None, FlagSet::NOAUTOSPAWN, None).is_ok();
        self.context.replace(Some(context));
        if !started {
            self.lost();
        }
    }

    fn state_changed(self: &Rc<Self>) {
        let state = self.context.borrow().as_ref().map(Context::get_state);
        match state {
            Some(State::Ready) => {
                self.pause.set(FIRST_PAUSE);
                self.listen();
                self.read_soon();
            }
            Some(State::Failed | State::Terminated) => self.lost(),
            _ => {}
        }
    }

    fn lost(self: &Rc<Self>) {
        self.connection.set(self.connection.get() + 1);
        self.context.replace(None);
        (self.tell)(Event::Lost);
        let pause = self.pause.get();
        self.pause.set((pause * 2).min(LONGEST_PAUSE));
        let inner = Rc::downgrade(self);
        glib::timeout_add_local_once(pause, move || {
            if let Some(inner) = inner.upgrade() {
                inner.connect();
            }
        });
    }

    fn listen(self: &Rc<Self>) {
        let mut context = self.context.borrow_mut();
        let Some(context) = &mut *context else { return };
        let inner = Rc::downgrade(self);
        context.set_subscribe_callback(Some(Box::new(move |_, _, _| {
            if let Some(inner) = inner.upgrade() {
                inner.read_soon();
            }
        })));
        let interest = InterestMaskSet::SINK
            | InterestMaskSet::SOURCE
            | InterestMaskSet::SINK_INPUT
            | InterestMaskSet::SOURCE_OUTPUT
            | InterestMaskSet::SERVER;
        context.subscribe(interest, |_| {});
    }

    fn read_soon(self: &Rc<Self>) {
        if self.reading.replace(true) {
            self.read_again.set(true);
            return;
        }
        let inner = Rc::downgrade(self);
        let connection = self.connection.get();
        glib::timeout_add_local_once(SETTLE, move || {
            if let Some(inner) = inner.upgrade().filter(|inner| inner.connection.get() == connection) {
                inner.read();
            }
        });
    }

    /// Asks for everything at once. That is a handful of small messages over a connection that is already there.
    fn read(self: &Rc<Self>) {
        let context = self.context.borrow();
        // It can be gone already, before anybody was told.
        let Some(context) = context.as_ref().filter(|context| context.get_state() == State::Ready) else {
            return;
        };
        let answers = Rc::new(Answers {
            inner: Rc::downgrade(self),
            connection: self.connection.get(),
            missing: Cell::new(6),
            found: RefCell::default(),
        });
        let server = context.introspect();
        let into = Rc::clone(&answers);
        server.get_server_info(move |info| {
            let text = |name: &Option<std::borrow::Cow<str>>| name.as_deref().unwrap_or_default().to_string();
            let mut found = into.found.borrow_mut();
            found.output = text(&info.default_sink_name);
            found.input = text(&info.default_source_name);
            drop(found);
            into.one_done();
        });
        let into = Rc::clone(&answers);
        server.get_sink_info_list(move |list| {
            into.take(list, |found, sink| {
                let knob = Knob::new(Kind::Output, sink.index, sink.mute, sink.volume);
                found.outputs.push(device(
                    knob,
                    sink.name.as_deref(),
                    sink.description.as_deref(),
                    &sink.proplist,
                ));
            });
        });
        let into = Rc::clone(&answers);
        server.get_source_info_list(move |list| {
            into.take(list, |found, source| {
                // The echo of an output is not a microphone.
                if source.monitor_of_sink.is_none() {
                    let knob = Knob::new(Kind::Input, source.index, source.mute, source.volume);
                    let (name, full) = (source.name.as_deref(), source.description.as_deref());
                    found.inputs.push(device(knob, name, full, &source.proplist));
                }
            });
        });
        let into = Rc::clone(&answers);
        server.get_sink_input_info_list(move |list| {
            into.take(list, |found, input| {
                if input.has_volume {
                    let knob = Knob::new(Kind::Playing, input.index, input.mute, input.volume);
                    let clues = clues(&input.proplist, input.name.as_deref());
                    found.playing.push((input.client, Stream { knob, device: input.sink, clues }));
                }
            });
        });
        let into = Rc::clone(&answers);
        server.get_source_output_info_list(move |list| {
            into.take(list, |found, output| {
                if output.has_volume && !is_meter(&output.proplist) {
                    let knob = Knob::new(Kind::Recording, output.index, output.mute, output.volume);
                    let clues = clues(&output.proplist, output.name.as_deref());
                    found.recording.push((output.client, Stream { knob, device: output.source, clues }));
                }
            });
        });
        let into = Rc::clone(&answers);
        server.get_client_info_list(move |list| {
            into.take(list, |found, client| {
                found.clients.insert(client.index, clues(&client.proplist, None));
            });
        });
    }

    fn read_done(self: &Rc<Self>, found: Found) {
        self.reading.set(false);
        (self.tell)(Event::Changed(found.finish()));
        if self.read_again.replace(false) {
            self.read_soon();
        }
    }

    /// Runs an order for the server and speaks up if it was refused.
    fn ask(self: &Rc<Self>, order: impl FnOnce(&mut Context, Box<dyn FnMut(bool)>)) {
        let mut context = self.context.borrow_mut();
        let Some(context) = context.as_mut().filter(|context| context.get_state() == State::Ready) else {
            return;
        };
        let inner = Rc::downgrade(self);
        let done = move |worked: bool| {
            if let Some(inner) = inner.upgrade().filter(|_| !worked) {
                (inner.tell)(Event::Refused);
                // The window shows what was wanted. It has to go back to what is.
                inner.read_soon();
            }
        };
        order(context, Box::new(done));
    }

    fn send_volume(self: &Rc<Self>, key: (Kind, u32), channels: &ChannelVolumes) {
        let mut context = self.context.borrow_mut();
        let Some(context) = context.as_mut().filter(|context| context.get_state() == State::Ready) else {
            return;
        };
        self.volumes.borrow_mut().insert(key, None);
        let inner = Rc::downgrade(self);
        let connection = self.connection.get();
        // An app may be gone by now. The next reading shows that, so a failure needs no words.
        let done: Box<dyn FnMut(bool)> = Box::new(move |_| {
            let inner = Weak::clone(&inner);
            glib::idle_add_local_once(move || {
                if let Some(inner) = inner.upgrade().filter(|inner| inner.connection.get() == connection) {
                    let next = inner.volumes.borrow_mut().remove(&key).flatten();
                    if let Some(next) = next {
                        inner.send_volume(key, &next);
                    }
                }
            });
        });
        let (kind, id) = key;
        let mut server = context.introspect();
        let _ = match kind {
            Kind::Output => server.set_sink_volume_by_index(id, channels, Some(done)),
            Kind::Input => server.set_source_volume_by_index(id, channels, Some(done)),
            Kind::Playing => server.set_sink_input_volume(id, channels, Some(done)),
            Kind::Recording => server.set_source_output_volume(id, channels, Some(done)),
        };
    }
}

/// Collects the answers to one reading.
struct Answers {
    inner: Weak<Inner>,
    connection: u32,
    missing: Cell<u8>,
    found: RefCell<Found>,
}

impl Answers {
    fn take<T>(&self, list: ListResult<&T>, keep: impl Fn(&mut Found, &T)) {
        match list {
            ListResult::Item(item) => keep(&mut self.found.borrow_mut(), item),
            ListResult::End | ListResult::Error => self.one_done(),
        }
    }

    fn one_done(&self) {
        self.missing.set(self.missing.get().saturating_sub(1));
        if self.missing.get() == 0
            && let Some(inner) =
                self.inner.upgrade().filter(|inner| inner.connection.get() == self.connection)
        {
            inner.read_done(self.found.take());
        }
    }
}

#[derive(Default)]
struct Found {
    /// Each with how it is connected.
    outputs: Vec<(Device, String)>,
    inputs: Vec<(Device, String)>,
    playing: Vec<(Option<u32>, Stream)>,
    recording: Vec<(Option<u32>, Stream)>,
    clients: HashMap<u32, Clues>,
    output: String,
    input: String,
}

impl Found {
    fn finish(self) -> Snapshot {
        let clients = self.clients;
        let streams = |streams: Vec<(Option<u32>, Stream)>| -> Vec<Stream> {
            let mut streams: Vec<Stream> = streams
                .into_iter()
                .map(|(client, mut stream)| {
                    if let Some(client) = client.and_then(|client| clients.get(&client)) {
                        stream.clues.complete(client);
                    }
                    stream
                })
                .collect();
            streams.sort_by_key(|stream| stream.knob.id);
            streams
        };
        let inputs = devices(self.inputs);
        let mut recording = streams(self.recording);
        // Visualizers and screen recorders listen to an output. That is no use of a microphone.
        recording.retain(|stream| inputs.iter().any(|input| input.knob.id == stream.device));
        Snapshot {
            outputs: devices(self.outputs),
            inputs,
            playing: streams(self.playing),
            recording,
            output: self.output,
            input: self.input,
        }
    }
}

fn devices(mut found: Vec<(Device, String)>) -> Vec<Device> {
    sound::tell_apart(&mut found);
    let mut devices: Vec<Device> = found.into_iter().map(|(device, _)| device).collect();
    devices.sort_by_key(|device| device.title.to_lowercase());
    devices
}

fn property(properties: &Proplist, key: &str) -> String {
    properties.get_str(key).unwrap_or_default()
}

fn device(knob: Knob, name: Option<&str>, full: Option<&str>, properties: &Proplist) -> (Device, String) {
    let (profile, nick) =
        (property(properties, "device.profile.description"), property(properties, "node.nick"));
    let (name, full) = (name.unwrap_or_default(), full.unwrap_or_default());
    let title = sound::title(&Description { full, profile: &profile, nick: &nick, name });
    (Device { knob, name: name.into(), title }, profile)
}

fn clues(properties: &Proplist, media: Option<&str>) -> Clues {
    let mut binary = property(properties, "application.process.binary");
    // If an app does not say which program it is, PipeWire fills in its own.
    if binary.starts_with("pipewire") {
        binary.clear();
    }
    Clues {
        sandbox: property(properties, "pipewire.access.portal.app_id"),
        id: property(properties, "application.id"),
        icon: property(properties, "application.icon_name"),
        binary,
        name: property(properties, "application.name"),
        media: media.unwrap_or_default().into(),
        process: property(properties, "application.process.id").parse().ok(),
    }
}

/// Other mixers listen to everything in order to show its level.
fn is_meter(properties: &Proplist) -> bool {
    property(properties, "application.id") == "org.PulseAudio.pavucontrol"
        || property(properties, "stream.monitor") == "true"
}
