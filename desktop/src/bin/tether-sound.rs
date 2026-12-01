//! tether-sound: the sound of a screen share.
//!
//! Captures what every app on this computer plays, except Tether itself (so
//! the call's own voices never echo back to the others), and writes it to
//! stdout as 48 kHz stereo signed 16-bit samples. Tether runs this as a
//! separate process because WebRTC, inside Tether, carries its own copy of
//! PipeWire's symbols.
//!
//! It links each app's output straight into its own input, so nothing about
//! where those apps play changes. It exits when its stdin closes.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    io::{Read, Write},
    rc::Rc,
    sync::mpsc,
};

use pipewire::{self as pw, properties::properties, spa, types::ObjectType};
use spa::pod::Pod;

const RATE: u32 = 48_000;
const CHANNELS: u32 = 2;

struct Port {
    node: u32,
    output: bool,
    channel: String,
}

/// An app's sound output.
struct AppNode {
    client: Option<u32>,
    /// From the node's full properties, once they've arrived.
    pid: Option<Option<u32>>,
    _proxy: Option<(pw::node::Node, pw::node::NodeListener)>,
}

#[derive(Default)]
struct Graph {
    exclude: Option<u32>,
    apps: HashMap<u32, AppNode>,
    /// Each client's process: native PipeWire apps say who they are here,
    /// PulseAudio apps on the node itself.
    clients: HashMap<u32, Option<u32>>,
    ports: HashMap<u32, Port>,
    /// Our own node, once the stream is up.
    ours: Option<u32>,
    links: HashMap<(u32, u32), pw::link::Link>,
}

/// Which of our two input channels an app's channel goes to.
fn wanted(channel: &str, ours: &str) -> bool {
    match channel {
        "MONO" | "FC" | "LFE" | "" => true,
        left if left.ends_with('L') => ours == "FL",
        right if right.ends_with('R') => ours == "FR",
        _ => true,
    }
}

impl Graph {
    /// The apps whose sound we take: all but the excluded process. An app
    /// whose client hasn't shown up yet waits for it.
    fn sources(&self) -> HashSet<u32> {
        self.apps
            .iter()
            .filter(|(_, app)| {
                let Some(own) = app.pid else { return false };
                let pid = own.or_else(|| app.client.and_then(|client| self.clients.get(&client).copied().flatten()));
                let known = own.is_some() || app.client.is_none_or(|client| self.clients.contains_key(&client));
                known && (self.exclude.is_none() || pid != self.exclude)
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// Link every source port to the matching input of ours, once.
    fn sync(&mut self, core: &pw::core::CoreRc) {
        let Some(ours) = self.ours else { return };
        let sources = self.sources();
        let inputs: Vec<(u32, String)> = self
            .ports
            .iter()
            .filter(|(_, port)| port.node == ours && !port.output)
            .map(|(id, port)| (*id, port.channel.clone()))
            .collect();
        let outputs: Vec<(u32, u32, String)> = self
            .ports
            .iter()
            .filter(|(_, port)| port.output && sources.contains(&port.node))
            .map(|(id, port)| (*id, port.node, port.channel.clone()))
            .collect();
        for (output, node, channel) in &outputs {
            for (input, input_channel) in &inputs {
                if !wanted(channel, input_channel) || self.links.contains_key(&(*output, *input)) {
                    continue;
                }
                let link = core.create_object::<pw::link::Link>(
                    "link-factory",
                    &properties! {
                        "link.output.node" => node.to_string(),
                        "link.output.port" => output.to_string(),
                        "link.input.node" => ours.to_string(),
                        "link.input.port" => input.to_string(),
                        "object.linger" => "false",
                    },
                );
                match link {
                    Ok(link) => {
                        self.links.insert((*output, *input), link);
                    }
                    Err(error) => eprintln!("tether-sound: couldn't link {output} to {input}: {error}"),
                }
            }
        }
    }

    fn removed(&mut self, id: u32) {
        self.apps.remove(&id);
        self.clients.remove(&id);
        self.ports.remove(&id);
        self.links.retain(|(output, input), _| *output != id && *input != id);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let exclude: Option<u32> =
        std::env::args().skip_while(|arg| arg != "--exclude-pid").nth(1).and_then(|pid| pid.parse().ok());

    // Tether closes our stdin when the share stops, or when it exits.
    std::thread::spawn(|| {
        let mut sink = [0u8; 64];
        while std::io::stdin().read(&mut sink).is_ok_and(|read| read > 0) {}
        std::process::exit(0);
    });
    // Writes happen off the PipeWire thread so a slow reader never stalls it.
    let (samples, writer) = mpsc::sync_channel::<Vec<u8>>(64);
    std::thread::spawn(move || {
        let mut stdout = std::io::stdout().lock();
        for chunk in writer {
            if stdout.write_all(&chunk).and_then(|()| stdout.flush()).is_err() {
                std::process::exit(0);
            }
        }
    });

    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = context.connect_rc(None)?;
    let registry = core.get_registry_rc()?;
    let graph = Rc::new(RefCell::new(Graph { exclude, ..Graph::default() }));

    let _registry_listener = registry
        .add_listener_local()
        .global({
            let (graph, core, registry) = (graph.clone(), core.clone(), registry.downgrade());
            move |global| {
                let Some(props) = global.props else { return };
                let mut state = graph.borrow_mut();
                match global.type_ {
                    ObjectType::Node => {
                        if props.get("media.class") != Some("Stream/Output/Audio") {
                            return;
                        }
                        let number = |key: &str| props.get(key).and_then(|value| value.parse::<u32>().ok());
                        // The process id is only in the full properties.
                        let Some(registry) = registry.upgrade() else { return };
                        let Ok(node) = registry.bind::<pw::node::Node, _>(global) else { return };
                        let id = global.id;
                        let listener = node
                            .add_listener_local()
                            .info({
                                let (graph, core) = (graph.clone(), core.clone());
                                move |info| {
                                    let pid = info
                                        .props()
                                        .and_then(|props| props.get("application.process.id"))
                                        .and_then(|pid| pid.parse().ok());
                                    let mut graph = graph.borrow_mut();
                                    if let Some(app) = graph.apps.get_mut(&id) {
                                        app.pid = Some(pid);
                                    }
                                    graph.sync(&core);
                                }
                            })
                            .register();
                        let app = AppNode { client: number("client.id"), pid: None, _proxy: Some((node, listener)) };
                        state.apps.insert(global.id, app);
                    }
                    ObjectType::Client => {
                        let number = |key: &str| props.get(key).and_then(|value| value.parse::<u32>().ok());
                        let pid = number("application.process.id").or_else(|| number("pipewire.sec.pid"));
                        state.clients.insert(global.id, pid);
                    }
                    ObjectType::Port => {
                        if props.get("port.monitor") == Some("true") {
                            return;
                        }
                        let Some(node) = props.get("node.id").and_then(|node| node.parse().ok()) else { return };
                        let port = Port {
                            node,
                            output: props.get("port.direction") == Some("out"),
                            channel: props.get("audio.channel").unwrap_or_default().to_owned(),
                        };
                        state.ports.insert(global.id, port);
                    }
                    _ => return,
                }
                state.sync(&core);
            }
        })
        .global_remove({
            let graph = graph.clone();
            move |id| graph.borrow_mut().removed(id)
        })
        .register();

    let stream = pw::stream::StreamRc::new(
        core.clone(),
        "tether-screen-sound",
        properties! {
            *pw::keys::MEDIA_TYPE => "Audio",
            *pw::keys::MEDIA_CATEGORY => "Capture",
            *pw::keys::MEDIA_ROLE => "Screen",
            *pw::keys::NODE_NAME => "tether-screen-sound",
            *pw::keys::NODE_DESCRIPTION => "Tether screen share sound",
            *pw::keys::APP_NAME => "Tether",
            "node.autoconnect" => "false",
        },
    )?;
    let announced = Cell::new(false);
    let _stream_listener = stream
        .add_local_listener::<()>()
        .state_changed({
            let (graph, core) = (graph.clone(), core.clone());
            move |stream, _, _, state| {
                if std::env::var_os("TETHER_SOUND_DEBUG").is_some() {
                    eprintln!("tether-sound: {state:?}");
                }
                if matches!(state, pw::stream::StreamState::Paused | pw::stream::StreamState::Streaming)
                    && !announced.replace(true)
                {
                    let mut graph = graph.borrow_mut();
                    graph.ours = Some(stream.node_id());
                    graph.sync(&core);
                }
            }
        })
        .process(move |stream, _| {
            let Some(mut buffer) = stream.dequeue_buffer() else { return };
            if std::env::var_os("TETHER_SOUND_DEBUG").is_some() {
                eprintln!(
                    "tether-sound: buffer of {} bytes",
                    buffer.datas_mut().first_mut().map_or(0, |d| d.chunk().size())
                );
            }
            let datas = buffer.datas_mut();
            let Some(data) = datas.first_mut() else { return };
            let size = data.chunk().size() as usize;
            let Some(bytes) = data.data() else { return };
            let floats = &bytes[..size.min(bytes.len())];
            let mut out = Vec::with_capacity(floats.len() / 2);
            for sample in floats.as_chunks::<4>().0 {
                let value = f32::from_le_bytes(*sample);
                out.extend_from_slice(&((value.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
            }
            // Dropped rather than queued without limit if Tether falls behind.
            let _ = samples.try_send(out);
        })
        .register()?;

    let mut format = spa::param::audio::AudioInfoRaw::new();
    format.set_format(spa::param::audio::AudioFormat::F32LE);
    format.set_rate(RATE);
    format.set_channels(CHANNELS);
    let mut position = [0; spa::param::audio::MAX_CHANNELS];
    position[0] = libspa_sys::SPA_AUDIO_CHANNEL_FL;
    position[1] = libspa_sys::SPA_AUDIO_CHANNEL_FR;
    format.set_position(position);
    let object = spa::pod::Object {
        type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: spa::param::ParamType::EnumFormat.as_raw(),
        properties: format.into(),
    };
    let bytes = spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(object),
    )?
    .0
    .into_inner();
    let mut params = [Pod::from_bytes(&bytes).ok_or("bad format")?];
    // No AUTOCONNECT: the session manager leaves us alone; we link the apps ourselves.
    stream.connect(spa::utils::Direction::Input, None, pw::stream::StreamFlags::MAP_BUFFERS, &mut params)?;

    mainloop.run();
    Ok(())
}
