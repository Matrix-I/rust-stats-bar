//! The daemon's event loop, on the main thread. One timer serves every reader. Menu clicks
//! arrive from the hub, system-bus updates from the system connection, display updates from the
//! session connection, and the panel's requests from the socket. The `zbus` connections the daemon
//! owns (system and session) are both ticked here on the main thread, not on threads of their own
//! (spike S2).

use std::error::Error;
use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender, WeakSender};
use futures_lite::{StreamExt, future};
use ksni::{Handle, TrayMethods};
use statsbar_core::bluetooth::{BluetoothState, Power};
use statsbar_core::display::Display;
use statsbar_core::ipc::{Event, GpuPage, Page};
use statsbar_core::network::NetworkInfo;
use statsbar_core::schedule::ReaderId;
use statsbar_core::throughput::Reading;
use statsbar_readers::battery::BatteryReader;
use statsbar_readers::cpu::CpuReader;
use statsbar_readers::fan::FanReader;
use statsbar_readers::gpu::GpuReader;
use statsbar_readers::memory::MemoryReader;
use statsbar_readers::network::{InterfaceCounters, NetworkReader};

use crate::app::{
    App, BluetoothLabel, Command, NetworkStatus, PAGES, READERS, pages_for_reader, readers_of, slot,
};
use crate::bluez::BluetoothWatch;
use crate::config::Items;
use crate::display::DisplayWatch;
use crate::ipc::{Change, Options, Server};
use crate::launch::Launcher;
use crate::nm::NetworkWatch;
use crate::pages::{Pages, System};
use crate::power::{ProfileWatch, is_power_saver};
use crate::public_ip::Endpoints;
use crate::tray::{
    Hub, Look, MetricItem, battery_look, bluetooth_look, network_look, percent_look,
};
use crate::worker::{Worker, WorkerResult};
use crate::{autostart, config, paths, summary};

pub type BoxError = Box<dyn Error>;

/// Connecting and registering an item only has to tell "slow" from "hung"; the value S2 ran with.
const SETUP_TIMEOUT: Duration = Duration::from_secs(5);
/// How long one tray update or property read may hold up the loop; the value S2 ran with.
const CALL_TIMEOUT: Duration = Duration::from_secs(1);
/// Clicks come at human speed; a few slots absorb a double click while the loop is reading.
const COMMAND_CAPACITY: usize = 8;
/// Ticks one bus executor may run back-to-back before yielding so a signal burst on one bus
/// cannot starve the other bus or the main event loop.
const BUS_TICK_BUDGET: usize = 64;

/// Runs `call`, giving up after `timeout`, so a hung bus or watcher is reported by name instead
/// of stalling the loop.
async fn bounded<T>(
    what: &str,
    timeout: Duration,
    call: impl Future<Output = T>,
) -> Result<T, BoxError> {
    future::or(async { Ok(call.await) }, async {
        async_io::Timer::after(timeout).await;
        Err(format!("{what} timed out after {timeout:?}").into())
    })
    .await
}

/// Polls `events` before `timer`, so a zero-wait timer never starves a ready event.
async fn race_events_before_timer<T>(
    events: impl Future<Output = T>,
    timer: impl Future<Output = T>,
) -> T {
    future::or(events, timer).await
}

fn elapsed_nanos(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

/// Reuses the open reader, or opens one, then reads it. A failed read leaves the reader in its
/// slot; the caller's `read_failed` closes it, so the next attempt reopens its files.
fn read_with<R, T>(
    slot: &mut Option<R>,
    open: impl FnOnce() -> io::Result<R>,
    read: impl FnOnce(&mut R) -> io::Result<T>,
) -> io::Result<T> {
    let reader = match slot.take() {
        Some(reader) => reader,
        None => open()?,
    };
    read(slot.insert(reader))
}

pub async fn run() -> Result<(), BoxError> {
    let config_home = paths::config_home(|key| std::env::var_os(key))
        .ok_or("neither XDG_CONFIG_HOME nor HOME is an absolute path")?;
    let runtime_dir = paths::runtime_dir(|key| std::env::var_os(key))
        .ok_or("XDG_RUNTIME_DIR is not an absolute path")?;
    let system_facts = System {
        own_uid: rustix::process::geteuid().as_raw(),
        page_size: u64::try_from(rustix::param::page_size())?,
        ticks_per_second: rustix::param::clock_ticks_per_second(),
    };
    // Before any tray item: a second daemon must leave no trace.
    let server = Server::bind(
        &runtime_dir,
        Options {
            allowed_uid: system_facts.own_uid,
            handshake_timeout: SETUP_TIMEOUT,
        },
    )?;
    let root = PathBuf::from("/");
    let pages = Pages::new(&root, system_facts);
    let config_file = paths::config_file(&config_home);
    let autostart_file = paths::autostart_file(&config_home);

    let loaded = config::load(&config_file);
    if let Some(warning) = &loaded.warning {
        eprintln!("statsbard: {warning}");
    }
    let launch_at_login = autostart::is_enabled(&autostart_file).unwrap_or_else(|error| {
        eprintln!("statsbard: {}: {error}", autostart_file.display());
        false
    });

    let (sender, receiver) = async_channel::bounded(COMMAND_CAPACITY);
    let app = App::new(loaded.config, launch_at_login);
    let launcher = Launcher::beside(std::env::current_exe()?, std::env::var_os("GSK_RENDERER"));
    let mut daemon = Daemon::start(
        app,
        sender,
        launcher,
        server,
        pages,
        Files {
            root,
            config: config_file,
            config_writable: loaded.writable,
            autostart: autostart_file,
        },
    )
    .await?;

    let system = connect_system_bus().await;
    let session = connect_session_bus().await;

    let work = daemon.run(receiver, system.as_ref(), session.as_ref());
    let drive = future::race(drive_bus(system.as_ref()), drive_bus(session.as_ref()));
    future::race(work, drive).await
}

async fn drive_bus(connection: Option<&zbus::Connection>) -> Result<(), BoxError> {
    match connection {
        Some(connection) => {
            let mut ticks = 0usize;
            loop {
                connection.executor().tick().await;
                ticks += 1;
                if ticks >= BUS_TICK_BUDGET {
                    ticks = 0;
                    future::yield_now().await;
                }
            }
        }
        None => future::pending().await,
    }
}

/// The daemon's system-bus `zbus` connection, used for power profiles, NetworkManager, and BlueZ.
/// Any failure, even a malformed `DBUS_SYSTEM_BUS_ADDRESS`, leaves power saver off (requirement 6)
/// instead of stopping the daemon.
async fn connect_system_bus() -> Option<zbus::Connection> {
    let builder = match zbus::connection::Builder::system() {
        Ok(builder) => builder.internal_executor(false),
        Err(error) => {
            eprintln!("statsbard: no system bus address, power saver stays off: {error}");
            return None;
        }
    };
    match bounded("system bus connect", SETUP_TIMEOUT, builder.build()).await {
        Ok(Ok(connection)) => Some(connection),
        Ok(Err(error)) => {
            eprintln!("statsbard: no system bus, power saver stays off: {error}");
            None
        }
        Err(error) => {
            eprintln!("statsbard: {error}; power saver stays off");
            None
        }
    }
}

/// The daemon's session-bus `zbus` connection, used for Mutter `DisplayConfig`. Any failure
/// leaves displays empty instead of stopping the daemon.
async fn connect_session_bus() -> Option<zbus::Connection> {
    let builder = match zbus::connection::Builder::session() {
        Ok(builder) => builder.internal_executor(false),
        Err(error) => {
            eprintln!("statsbard: no session bus address, displays unavailable: {error}");
            return None;
        }
    };
    match bounded("session bus connect", SETUP_TIMEOUT, builder.build()).await {
        Ok(Ok(connection)) => Some(connection),
        Ok(Err(error)) => {
            eprintln!("statsbard: no session bus, displays unavailable: {error}");
            None
        }
        Err(error) => {
            eprintln!("statsbard: {error}; displays unavailable");
            None
        }
    }
}

struct Files {
    root: PathBuf,
    config: PathBuf,
    config_writable: bool,
    autostart: PathBuf,
}

/// The open readers. A hidden metric's reader is dropped, which closes its files.
#[derive(Default)]
struct Readers {
    cpu: Option<CpuReader>,
    memory: Option<MemoryReader>,
    battery: Option<BatteryReader>,
    fan: Option<FanReader>,
    network: Option<NetworkReader>,
    iface_counters: Option<InterfaceCounters>,
    gpu: Option<GpuReader>,
}

impl Readers {
    fn close(&mut self, id: ReaderId) {
        match id {
            ReaderId::Cpu => self.cpu = None,
            ReaderId::Memory => self.memory = None,
            ReaderId::Battery => self.battery = None,
            ReaderId::Fan => self.fan = None,
            ReaderId::Network => {
                self.network = None;
                self.iface_counters = None;
            }
            ReaderId::Gpu => self.gpu = None,
            // Its BlueZ subscription is held by the loop (`Daemon::sync_bluetooth`), not here.
            ReaderId::Bluetooth => {}
        }
    }
}

enum Wake {
    Timer,
    Command(Command),
    CommandsClosed,
    Profile(Result<String, BoxError>),
    ProfileEnded,
    Panel(Change),
    NetworkChanged,
    NetworkEnded,
    BluetoothChanged,
    BluetoothEnded,
    DisplaysChanged,
    DisplaysEnded,
    Worker(WorkerResult),
}

#[derive(Clone, PartialEq, Eq)]
struct HubShown {
    rows: Vec<String>,
    displays: Vec<String>,
    items: Items,
    launch_at_login: bool,
}

struct Daemon {
    app: App,
    files: Files,
    hub: Handle<Hub>,
    /// For the metric items' "Open details…". Weak, so the command channel still closes, and the
    /// loop still ends, once the hub and every item have dropped their senders.
    commands: WeakSender<Command>,
    launcher: Launcher,
    hub_shown: Option<HubShown>,
    /// Indexed by `app::slot`.
    items: [Option<Handle<MetricItem>>; 7],
    readers: Readers,
    server: Server,
    pages: Pages,
    /// Each page as last published, indexed by `page_slot`, for a watcher that joins later.
    published: [Option<Event>; 6],
    worker: Worker,
    nm_active: bool,
    nm_info: Option<NetworkInfo>,
    last_primary: Option<String>,
    last_interface: Option<String>,
    displays: Vec<Display>,
    displays_failing: bool,
}

fn page_slot(page: Page) -> usize {
    match page {
        Page::Cpu => 0,
        Page::Memory => 1,
        Page::Battery => 2,
        Page::Network => 3,
        Page::Gpu => 4,
        Page::Bluetooth => 5,
    }
}

impl Daemon {
    async fn start(
        app: App,
        commands: Sender<Command>,
        launcher: Launcher,
        server: Server,
        pages: Pages,
        files: Files,
    ) -> Result<Daemon, BoxError> {
        let weak_commands = commands.downgrade();
        let hub = Hub::new(commands, app.config.items.clone(), app.launch_at_login);
        let hub = bounded("hub item spawn", SETUP_TIMEOUT, hub.spawn()).await??;
        let mut daemon = Daemon {
            app,
            files,
            hub,
            commands: weak_commands,
            launcher,
            hub_shown: None,
            items: Default::default(),
            readers: Readers::default(),
            server,
            pages,
            published: Default::default(),
            worker: Worker::spawn(Endpoints::production()),
            nm_active: false,
            nm_info: None,
            last_primary: None,
            last_interface: None,
            displays: Vec::new(),
            displays_failing: false,
        };
        for id in READERS {
            if daemon.app.is_visible(id) {
                daemon.show_item(id).await;
            }
        }
        Ok(daemon)
    }

    async fn run(
        &mut self,
        commands: Receiver<Command>,
        system: Option<&zbus::Connection>,
        session: Option<&zbus::Connection>,
    ) -> Result<(), BoxError> {
        let mut profiles = match system {
            Some(connection) => {
                match bounded(
                    "power profile watch",
                    SETUP_TIMEOUT,
                    ProfileWatch::start(connection),
                )
                .await
                {
                    Ok(Ok(watch)) => Some(watch),
                    Ok(Err(error)) => {
                        eprintln!("statsbard: power profiles unavailable: {error}");
                        None
                    }
                    Err(error) => {
                        eprintln!("statsbard: {error}");
                        None
                    }
                }
            }
            None => None,
        };

        let mut nm = match system {
            Some(connection) => match bounded(
                "network watch",
                SETUP_TIMEOUT,
                NetworkWatch::start(connection),
            )
            .await
            {
                Ok(Ok(watch)) => {
                    self.nm_active = true;
                    let (primary, info) = watch.read_state(connection).await;
                    self.nm_info = info;
                    self.last_primary = primary;
                    self.last_interface = self.nm_info.as_ref().map(|i| i.interface.clone());
                    Some(watch)
                }
                Ok(Err(error)) => {
                    eprintln!("statsbard: NetworkManager unavailable: {error}");
                    None
                }
                Err(error) => {
                    eprintln!("statsbard: {error}");
                    None
                }
            },
            None => None,
        };

        let mut display_watch = match session {
            Some(connection) => match bounded(
                "display watch",
                SETUP_TIMEOUT,
                DisplayWatch::start(connection),
            )
            .await
            {
                Ok(Ok(watch)) => Some(watch),
                Ok(Err(error)) => {
                    eprintln!("statsbard: watching displays failed: {error}");
                    None
                }
                Err(error) => {
                    eprintln!("statsbard: {error}");
                    None
                }
            },
            None => None,
        };
        if display_watch.is_some() {
            self.read_displays(display_watch.as_ref(), session).await;
        }

        let mut bluetooth: Option<BluetoothWatch> = None;
        let start = Instant::now();
        loop {
            self.sync_pages();
            self.launcher.reap();
            self.sync_bluetooth(&mut bluetooth, system, start).await;
            for id in self.app.due(elapsed_nanos(start)) {
                self.sample(id, start, nm.as_ref(), system).await;
            }
            self.refresh_hub().await;

            let wake_at = self.app.next_wake_nanos();
            let timer = async {
                match wake_at {
                    Some(at) => {
                        let wait = at.saturating_sub(elapsed_nanos(start));
                        async_io::Timer::after(Duration::from_nanos(wait)).await;
                        Wake::Timer
                    }
                    None => future::pending().await,
                }
            };
            let command = async {
                match commands.recv().await {
                    Ok(command) => Wake::Command(command),
                    Err(_) => Wake::CommandsClosed,
                }
            };
            let profile = async {
                let Some(watch) = profiles.as_mut() else {
                    return future::pending().await;
                };
                match watch.changes.next().await {
                    Some(change) => {
                        match bounded("ActiveProfile read", CALL_TIMEOUT, change.get()).await {
                            Ok(Ok(value)) => Wake::Profile(Ok(value)),
                            Ok(Err(error)) => Wake::Profile(Err(error.into())),
                            Err(error) => Wake::Profile(Err(error)),
                        }
                    }
                    None => Wake::ProfileEnded,
                }
            };

            let server = &mut self.server;
            let worker = &mut self.worker;
            let panel = async { Wake::Panel(server.next().await) };
            let net_watch = async {
                let Some(watch) = nm.as_mut() else {
                    return future::pending().await;
                };
                match watch.next_change().await {
                    Some(()) => Wake::NetworkChanged,
                    None => Wake::NetworkEnded,
                }
            };
            let bt_watch = async {
                let Some(watch) = bluetooth.as_mut() else {
                    return future::pending().await;
                };
                match watch.next_change().await {
                    Some(()) => Wake::BluetoothChanged,
                    None => Wake::BluetoothEnded,
                }
            };
            let disp_watch = async {
                let Some(watch) = display_watch.as_mut() else {
                    return future::pending().await;
                };
                match watch.next_change().await {
                    Some(()) => Wake::DisplaysChanged,
                    None => Wake::DisplaysEnded,
                }
            };
            let worker_done = async {
                match worker.recv().await {
                    Some(result) => Wake::Worker(result),
                    None => future::pending().await,
                }
            };

            let events = future::or(
                command,
                future::or(
                    profile,
                    future::or(
                        panel,
                        future::or(
                            net_watch,
                            future::or(bt_watch, future::or(disp_watch, worker_done)),
                        ),
                    ),
                ),
            );
            // Bound first, so the futures (and their borrows of `profiles`, `nm`, `bluetooth`,
            // `display_watch`, `server`, and `worker`) are gone before the arms below change any
            // of them.
            let wake = race_events_before_timer(events, timer).await;
            match wake {
                Wake::Timer => {}
                Wake::Command(Command::Quit) | Wake::CommandsClosed => break,
                Wake::Command(command) => self.handle(command).await,
                Wake::Profile(Ok(profile)) => self.app.power_saver = is_power_saver(&profile),
                Wake::Profile(Err(error)) => {
                    eprintln!("statsbard: reading the power profile failed: {error}");
                }
                Wake::Panel(change) => self.handle_panel(change, elapsed_nanos(start)),
                Wake::ProfileEnded => {
                    eprintln!("statsbard: power profile updates ended; keeping the last value");
                    profiles = None;
                }
                Wake::NetworkChanged => {
                    if let (Some(watch), Some(conn)) = (nm.as_ref(), system) {
                        let (primary, info) = watch.read_state(conn).await;
                        self.nm_info = info;
                        let iface = self.nm_info.as_ref().map(|i| i.interface.clone());
                        self.handle_network_change(primary, iface, elapsed_nanos(start));
                    }
                }
                Wake::NetworkEnded => {
                    eprintln!(
                        "statsbard: NetworkManager updates ended; falling back to /proc/net/route"
                    );
                    nm = None;
                    self.nm_active = false;
                    self.nm_info = None;
                    self.readers.close(ReaderId::Network);
                    self.handle_network_change(None, None, elapsed_nanos(start));
                }
                Wake::BluetoothChanged => {
                    self.read_bluetooth(bluetooth.as_ref(), system, start).await;
                }
                Wake::BluetoothEnded => {
                    eprintln!("statsbard: BlueZ updates ended");
                    bluetooth = None;
                    self.show_bluetooth(elapsed_nanos(start), BluetoothState::unavailable())
                        .await;
                }
                Wake::DisplaysChanged => {
                    self.read_displays(display_watch.as_ref(), session).await;
                }
                Wake::DisplaysEnded => {
                    eprintln!("statsbard: display updates ended");
                    display_watch = None;
                    self.displays.clear();
                }
                Wake::Worker(result) => {
                    let now = elapsed_nanos(start);
                    let applied = match result {
                        WorkerResult::Ping { generation, stats } => {
                            self.pages.record_ping(generation, stats)
                        }
                        WorkerResult::PublicIp { generation, ip } => {
                            self.pages.record_public_ip(generation, now, ip)
                        }
                    };
                    if applied && self.server.watched(Page::Network) {
                        self.publish(Page::Network, now);
                    }
                }
            }
        }
        self.shutdown().await;
        Ok(())
    }

    fn handle_network_change(
        &mut self,
        primary: Option<String>,
        interface: Option<String>,
        now: u64,
    ) {
        if !network_identity_changed(
            self.last_primary.as_deref(),
            self.last_interface.as_deref(),
            primary.as_deref(),
            interface.as_deref(),
        ) {
            return;
        }
        self.last_primary = primary;
        self.last_interface = interface;
        self.pages.on_interface_changed();
        self.published[page_slot(Page::Network)] = None;
        if self.server.watched(Page::Network) {
            self.publish(Page::Network, now);
        }
    }

    /// Holds the BlueZ subscription exactly while the Bluetooth item is shown or its page is
    /// watched, and reads when nothing has been read since it became needed: at start, on show,
    /// on a hidden item's page opening, after a Refresh. A shown item's page opens on what the
    /// item already knows; nothing changes until BlueZ says so.
    async fn sync_bluetooth(
        &mut self,
        watch: &mut Option<BluetoothWatch>,
        system: Option<&zbus::Connection>,
        start: Instant,
    ) {
        let id = ReaderId::Bluetooth;
        if !self.app.is_read(id) {
            // Dropping the watch cancels its drainers and removes its match rules from the bus.
            *watch = None;
            return;
        }
        if self.app.bluetooth_needs_read() {
            if watch.is_none() {
                if let Some(connection) = system {
                    match bounded(
                        "BlueZ watch",
                        SETUP_TIMEOUT,
                        BluetoothWatch::start(connection),
                    )
                    .await
                    {
                        Ok(Ok(started)) => *watch = Some(started),
                        Ok(Err(error)) => eprintln!("statsbard: watching BlueZ failed: {error}"),
                        Err(error) => eprintln!("statsbard: {error}"),
                    }
                }
            }
            self.read_bluetooth(watch.as_ref(), system, start).await;
        } else if self.server.watched(Page::Bluetooth)
            && self.published[page_slot(Page::Bluetooth)].is_none()
        {
            self.publish(Page::Bluetooth, elapsed_nanos(start));
        }
    }

    /// BlueZ's state now, or `Unavailable` without a bus, a watch or an answer. A failure is
    /// logged once per outage: an absent BlueZ stays `Unavailable` until it appears.
    async fn read_bluetooth(
        &mut self,
        watch: Option<&BluetoothWatch>,
        system: Option<&zbus::Connection>,
        start: Instant,
    ) {
        let state = match (watch, system) {
            (Some(watch), Some(connection)) => match watch.read(connection).await {
                Ok(state) => state,
                Err(error) => {
                    if self
                        .app
                        .bluetooth()
                        .is_none_or(|known| known.power != Power::Unavailable)
                    {
                        eprintln!("statsbard: reading BlueZ failed: {error}");
                    }
                    BluetoothState::unavailable()
                }
            },
            _ => BluetoothState::unavailable(),
        };
        self.show_bluetooth(elapsed_nanos(start), state).await;
    }

    async fn show_bluetooth(&mut self, now: u64, state: BluetoothState) {
        let redraw = self.app.record_bluetooth(now, state).map(bluetooth_look);
        self.refresh_item(ReaderId::Bluetooth, redraw).await;
        self.publish(Page::Bluetooth, now);
    }

    /// Reads active displays from Mutter and their EDID diagonals. Logs once per outage and
    /// clears stale rows on failure so the Hub hides the section until Mutter returns.
    async fn read_displays(
        &mut self,
        watch: Option<&DisplayWatch>,
        session: Option<&zbus::Connection>,
    ) {
        match (watch, session) {
            (Some(watch), Some(connection)) => {
                match watch.read(connection, &self.files.root).await {
                    Ok(displays) => {
                        self.displays = displays;
                        self.displays_failing = false;
                    }
                    Err(error) => {
                        self.displays.clear();
                        if !std::mem::replace(&mut self.displays_failing, true) {
                            eprintln!("statsbard: reading displays failed: {error}");
                        }
                    }
                }
            }
            _ => {
                self.displays.clear();
            }
        }
    }

    /// Reads one metric, records it, and redraws its item.
    async fn sample(
        &mut self,
        id: ReaderId,
        start: Instant,
        nm: Option<&NetworkWatch>,
        system: Option<&zbus::Connection>,
    ) {
        if id == ReaderId::Network && self.server.watched(Page::Network) {
            if let (Some(watch), Some(conn)) = (nm, system) {
                let (primary, info) = watch.read_state(conn).await;
                self.nm_info = info;
                let iface = self.nm_info.as_ref().map(|i| i.interface.clone());
                self.handle_network_change(primary, iface, elapsed_nanos(start));
            }
        }
        let now = elapsed_nanos(start);
        let root = &self.files.root;
        let readers = &mut self.readers;
        let app = &mut self.app;
        let result = match id {
            ReaderId::Cpu => read_with(&mut readers.cpu, || CpuReader::open(root), CpuReader::read)
                .map(|ticks| {
                    app.record_cpu(now, ticks)
                        .map(|value| percent_look(id, value))
                }),
            ReaderId::Memory => read_with(
                &mut readers.memory,
                || MemoryReader::open(root),
                MemoryReader::read,
            )
            .map(|info| {
                app.record_memory(now, &info)
                    .map(|value| percent_look(id, value))
            }),
            ReaderId::Battery => read_with(
                &mut readers.battery,
                || BatteryReader::open(root),
                BatteryReader::read,
            )
            .map(|reading| {
                app.record_battery(now, &reading.info, reading.adapter_online)
                    .map(battery_look)
            }),
            ReaderId::Fan => read_with(&mut readers.fan, || FanReader::open(root), FanReader::read)
                .map(|speed| {
                    app.record_fan(now, speed)
                        .map(|value| percent_look(id, value))
                }),
            ReaderId::Network => {
                let sample_result = if nm.is_some() {
                    match self.nm_info.as_ref().map(|i| i.interface.as_str()) {
                        Some(iface) => {
                            let counters = readers
                                .iface_counters
                                .get_or_insert_with(|| InterfaceCounters::new(root));
                            counters.read(iface).map(Some)
                        }
                        None => Ok(None),
                    }
                } else {
                    read_with(
                        &mut readers.network,
                        || NetworkReader::open(root),
                        NetworkReader::read,
                    )
                };
                sample_result.map(|sample| {
                    if nm.is_none() {
                        let iface = sample.as_ref().map(|s| s.interface.clone());
                        if iface != self.last_interface {
                            self.last_primary = None;
                            self.last_interface = iface;
                            self.pages.on_interface_changed();
                            self.published[page_slot(Page::Network)] = None;
                        }
                    }
                    let download = app.record_network(now, sample.as_ref())?;
                    app.network()
                        .map(|status| network_look(&download, &status.reading))
                })
            }
            ReaderId::Gpu => read_with(
                &mut readers.gpu,
                || GpuReader::open(root),
                |reader| reader.read(now),
            )
            .map(|sample| {
                app.record_gpu(now, sample)
                    .map(|value| percent_look(id, value))
            }),
            // Never due: BlueZ's signals drive it (`ReaderId::is_polled`).
            ReaderId::Bluetooth => return,
        };
        match result {
            Ok(redraw) => {
                self.refresh_item(id, redraw).await;
                for &page in pages_for_reader(id) {
                    self.publish(page, now);
                }
            }
            Err(error) => self.read_failed(id, now, &error),
        }
    }

    /// Follows who watches each page. Run every pass, since a connection also ends when a write
    /// to it fails.
    fn sync_pages(&mut self) {
        for id in READERS {
            let open = PAGES
                .iter()
                .any(|&page| self.server.watched(page) && readers_of(page).contains(&id));
            self.app.set_page_open(id, open);
            if !self.app.is_read(id) {
                self.readers.close(id);
            }
        }
        for page in PAGES {
            if !self.server.watched(page) {
                self.pages.close(page);
                self.published[page_slot(page)] = None;
            }
        }
    }

    fn handle_panel(&mut self, change: Change, now: u64) {
        match change {
            Change::Subscribed(page) => {
                self.sync_pages();
                self.launcher.reap();
                // What is known already, so a shown item's page does not open empty. Nothing is
                // read for it: a read here would be outside the cadence.
                if let Some(event) = &self.published[page_slot(page)] {
                    self.server.welcome(page, event);
                }
            }
            Change::Refresh(page) => {
                // An ignored refresh must not make the next reading a full scan either.
                let mut taken = false;
                for &id in readers_of(page) {
                    if self.app.refresh(id, now) {
                        taken = true;
                    }
                }
                if taken {
                    self.pages.refresh(page);
                    if page == Page::Gpu {
                        if let Some(gpu) = &mut self.readers.gpu {
                            gpu.force_rescan();
                        }
                    }
                }
            }
            Change::Unwatched => {}
        }
    }

    /// Sends a page to its watchers. A page nobody watches costs nothing here.
    fn publish(&mut self, page: Page, now: u64) {
        if !self.server.watched(page) {
            return;
        }
        let (event, problems) = match page {
            Page::Cpu => {
                let (snapshot, problems) =
                    self.pages.cpu(now, self.app.cpu(), self.app.power_saver);
                (Event::Cpu(snapshot), problems)
            }
            Page::Memory => {
                // Nothing to show until the first reading, which is due at once.
                let Some(&buckets) = self.app.memory() else {
                    return;
                };
                let (snapshot, problems) = self.pages.memory(now, buckets);
                (Event::Memory(snapshot), problems)
            }
            Page::Battery => {
                let Some(&figures) = self.app.battery() else {
                    return;
                };
                let (snapshot, problems) = self.pages.battery(figures, self.app.fan().copied());
                (Event::Battery(snapshot), problems)
            }
            Page::Network => {
                let reading =
                    network_reading(self.nm_active, self.nm_info.as_ref(), self.app.network());
                let (snapshot, work, problems) = self.pages.network(
                    now,
                    self.nm_info.clone(),
                    reading,
                    self.app.config.network.public_ip,
                );
                if work.need_ping {
                    self.worker
                        .request_ping(work.generation, self.app.config.network.ping_host.clone());
                }
                if work.need_public_ip {
                    self.worker.request_public_ip(work.generation);
                }
                (Event::Network(snapshot), problems)
            }
            Page::Gpu => {
                let Some(status) = self.app.gpu() else {
                    return;
                };
                (
                    Event::Gpu(GpuPage {
                        model: status.model.clone(),
                        usage: status.usage,
                        frequency_mhz: status.frequency_mhz,
                        min_frequency_mhz: status.min_frequency_mhz,
                        max_frequency_mhz: status.max_frequency_mhz,
                        memory_bytes: status.memory_bytes,
                    }),
                    Vec::new(),
                )
            }
            Page::Bluetooth => {
                let Some(state) = self.app.bluetooth() else {
                    return;
                };
                (Event::Bluetooth(state.clone()), Vec::new())
            }
        };
        for (what, error) in problems {
            eprintln!("statsbard: reading {what} for the {page:?} page failed: {error}");
        }
        self.server.publish(page, &event);
        self.published[page_slot(page)] = Some(event);
    }

    /// Closes the reader, so the next attempt reopens its files, and logs the first failure in a
    /// row.
    fn read_failed(&mut self, id: ReaderId, now: u64, error: &io::Error) {
        self.readers.close(id);
        if self.app.record_error(id, now) {
            eprintln!("statsbard: reading {id:?} failed: {error}");
        }
    }

    async fn refresh_item(&self, id: ReaderId, redraw: Option<Look>) {
        let Some(handle) = &self.items[slot(id)] else {
            return;
        };
        let rows = self.app.rows(id);
        // A missed update is not retried. The rows are resent on the next sample, but the icon,
        // label and title only when the label changes again, because `App` has already recorded
        // the new value. A 1 s stall on `ksni`'s lock is itself worth investigating, and the log
        // shows it.
        update(
            handle,
            "metric item update",
            move |item: &mut MetricItem| {
                item.rows = rows;
                if let Some(look) = redraw {
                    item.icon = look.icon;
                    item.label = look.label;
                    item.title = look.title;
                }
            },
        )
        .await;
    }

    async fn refresh_hub(&mut self) {
        let shown = HubShown {
            rows: summary::hub_rows(&self.app.overview()),
            displays: summary::display_rows(&self.displays),
            items: self.app.config.items.clone(),
            launch_at_login: self.app.launch_at_login,
        };
        if self.hub_shown.as_ref() == Some(&shown) {
            return;
        }
        let next = shown.clone();
        let delivered = update(&self.hub, "hub update", move |hub: &mut Hub| {
            hub.rows = next.rows;
            hub.displays = next.displays;
            hub.items = next.items;
            hub.launch_at_login = next.launch_at_login;
        })
        .await;
        // Only a delivered update counts as shown, so a timed-out one is retried next pass.
        if delivered {
            self.hub_shown = Some(shown);
        }
    }

    async fn handle(&mut self, command: Command) {
        match command {
            Command::Toggle(id) => self.toggle(id).await,
            Command::ToggleLaunchAtLogin => self.toggle_launch_at_login(),
            Command::OpenPage(page) => {
                if let Err(error) = self.launcher.open(page) {
                    eprintln!("statsbard: opening the panel failed: {error}");
                }
            }
            Command::Quit => {}
        }
    }

    async fn toggle(&mut self, id: ReaderId) {
        if self.app.toggle(id) {
            self.show_item(id).await;
        } else {
            self.hide_item(id).await;
        }
        let files = &self.files;
        if let Err(error) = config::persist(&files.config, &self.app.config, files.config_writable)
        {
            eprintln!("statsbard: {}: {error}", files.config.display());
        }
    }

    async fn show_item(&mut self, id: ReaderId) {
        // `None` only once every sender is gone, when the loop is about to end anyway.
        let Some(commands) = self.commands.upgrade() else {
            return;
        };
        match bounded(
            "metric item spawn",
            SETUP_TIMEOUT,
            MetricItem::new(id, commands).spawn(),
        )
        .await
        {
            Ok(Ok(handle)) => {
                self.items[slot(id)] = Some(handle);
                if id == ReaderId::Bluetooth {
                    if let Some(look) = self
                        .app
                        .bluetooth()
                        .map(|state| bluetooth_look(BluetoothLabel::of(state)))
                    {
                        self.refresh_item(id, Some(look)).await;
                    }
                }
            }
            Ok(Err(error)) => eprintln!("statsbard: showing {id:?} failed: {error}"),
            Err(error) => eprintln!("statsbard: {error}"),
        }
    }

    /// Removes the item and, unless its page is open, closes its files: a hidden metric nobody
    /// watches costs nothing.
    async fn hide_item(&mut self, id: ReaderId) {
        if !self.app.is_read(id) {
            self.readers.close(id);
        }
        if let Some(handle) = self.items[slot(id)].take() {
            shut_down(&handle, "metric item shutdown").await;
        }
    }

    fn toggle_launch_at_login(&mut self) {
        let path = &self.files.autostart;
        match autostart::toggle(path, self.app.launch_at_login, std::env::current_exe) {
            Ok(enabled) => self.app.launch_at_login = enabled,
            Err(error) => eprintln!("statsbard: {}: {error}", path.display()),
        }
    }

    async fn shutdown(&mut self) {
        for item in &mut self.items {
            if let Some(handle) = item.take() {
                shut_down(&handle, "metric item shutdown").await;
            }
        }
        shut_down(&self.hub, "hub shutdown").await;
    }
}

/// Applies `change` to the item and lets `ksni` emit the D-Bus signals. Returns whether the
/// update was delivered.
async fn update<T: ksni::Tray>(
    handle: &Handle<T>,
    what: &str,
    change: impl FnOnce(&mut T),
) -> bool {
    match bounded(what, CALL_TIMEOUT, handle.update(change)).await {
        Ok(Some(())) => true,
        Ok(None) => {
            eprintln!("statsbard: {what}: the tray service has shut down");
            false
        }
        Err(error) => {
            eprintln!("statsbard: {error}");
            false
        }
    }
}

async fn shut_down<T>(handle: &Handle<T>, what: &str) {
    if let Err(error) = bounded(what, CALL_TIMEOUT, handle.shutdown()).await {
        eprintln!("statsbard: {error}");
    }
}

fn network_identity_changed(
    last_primary: Option<&str>,
    last_interface: Option<&str>,
    next_primary: Option<&str>,
    next_interface: Option<&str>,
) -> bool {
    next_primary != last_primary || next_interface != last_interface
}

fn network_reading(
    nm_active: bool,
    nm_info: Option<&NetworkInfo>,
    status: Option<&NetworkStatus>,
) -> Reading {
    if !nm_active {
        return status.map_or_else(Reading::default, |s| s.reading);
    }
    let Some(info) = nm_info else {
        return Reading::default();
    };
    status
        .filter(|s| s.interface.as_deref() == Some(info.interface.as_str()))
        .map_or_else(Reading::default, |s| s.reading)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use statsbar_core::network::{ConnectionKind, NetworkInfo};
    use statsbar_core::throughput::Reading;

    use super::{network_identity_changed, network_reading, race_events_before_timer};
    use crate::app::NetworkStatus;

    fn info_for(interface: &str) -> NetworkInfo {
        NetworkInfo {
            interface: interface.to_owned(),
            kind: ConnectionKind::Wifi,
            mac: None,
            ipv4: Some("192.0.2.10".to_owned()),
            ipv6: None,
            gateway: None,
            dns: vec![],
            wifi: None,
        }
    }

    #[test]
    fn network_reading_drops_stale_rates_when_nm_is_disconnected_or_switched() {
        let stale = NetworkStatus {
            interface: Some("wlo1".to_owned()),
            reading: Reading {
                download_total: 4096,
                upload_total: 1024,
                download_rate: 512.0,
                upload_rate: 128.0,
            },
        };

        // NM active and disconnected: must never publish stale wlo1 rates.
        assert_eq!(
            network_reading(true, None, Some(&stale)),
            Reading::default()
        );

        // NM active on a different interface than last app sample: must publish default.
        assert_eq!(
            network_reading(true, Some(&info_for("enp0s25")), Some(&stale)),
            Reading::default()
        );

        // NM active on matching interface: publishes current reading.
        assert_eq!(
            network_reading(true, Some(&info_for("wlo1")), Some(&stale)),
            stale.reading
        );

        // /proc/net/route fallback (!nm_active): publishes app network reading (or default).
        assert_eq!(network_reading(false, None, Some(&stale)), stale.reading);
        assert_eq!(network_reading(false, None, None), Reading::default());
    }

    #[test]
    fn network_identity_changed_detects_same_interface_primary_switch() {
        let primary_a = Some("/org/freedesktop/NetworkManager/ActiveConnection/2");
        let primary_b = Some("/org/freedesktop/NetworkManager/ActiveConnection/4");

        // 1 s DHCP/signal refresh on same PrimaryConnection and interface does not invalidate.
        assert!(!network_identity_changed(
            primary_a,
            Some("wlo1"),
            primary_a,
            Some("wlo1")
        ));

        // Same interface (wlo1), different PrimaryConnection (SSID switch): invalidates.
        assert!(network_identity_changed(
            primary_a,
            Some("wlo1"),
            primary_b,
            Some("wlo1")
        ));

        // Same PrimaryConnection, different interface: invalidates.
        assert!(network_identity_changed(
            primary_a,
            Some("wlo1"),
            primary_a,
            Some("enp0s25")
        ));

        // Disconnect and reconnect.
        assert!(network_identity_changed(
            primary_a,
            Some("wlo1"),
            None,
            None
        ));
        assert!(!network_identity_changed(None, None, None, None));
    }

    #[test]
    fn ready_events_are_polled_before_a_zero_wait_timer() {
        let (tx, rx) = async_channel::bounded::<&'static str>(1);
        tx.try_send("event").expect("channel has capacity");

        let winner = async_io::block_on(race_events_before_timer(
            async { rx.recv().await.expect("event queued") },
            async {
                async_io::Timer::after(Duration::ZERO).await;
                "timer"
            },
        ));
        assert_eq!(winner, "event");
    }
}
