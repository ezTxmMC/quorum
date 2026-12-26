use crate::i18n::{Lang, tr};
use crate::shell::tray::TrayCommand;
use crate::state::queue::EventSender;
use crate::ui::brand::rasterize_quorum_icon_rgba;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use zbus::blocking::{Connection, connection::Builder as ConnectionBuilder, fdo::DBusProxy};
use zbus::names::BusName;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, StructureBuilder, Type, Value};

const TRAY_ID: &str = "de.eztxm.quorum";
const TRAY_TITLE: &str = "Quorum";
const TRAY_ICON_SIZE: u32 = 64;
const SNI_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const WATCHER_BUS_NAME: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_OBJECT_PATH: &str = "/StatusNotifierWatcher";
const WATCHER_INTERFACE: &str = "org.kde.StatusNotifierWatcher";

const MENU_ITEM_ROOT: i32 = 0;
const MENU_ITEM_OPEN: i32 = 1;
const MENU_ITEM_HIDE: i32 = 2;
const MENU_ITEM_NEW_CHAT: i32 = 3;
const MENU_ITEM_SEPARATOR: i32 = 4;
const MENU_ITEM_QUIT: i32 = 5;

static INSTANCE_COUNTER: AtomicUsize = AtomicUsize::new(1);

type PixmapIcon = (i32, i32, Vec<u8>);
type SniToolTip = (String, Vec<PixmapIcon>, String, String);

#[derive(Clone, Debug, Type, Serialize)]
struct MenuLayout {
    id: i32,
    properties: HashMap<String, OwnedValue>,
    children: Vec<OwnedValue>,
}

struct SharedTrayState {
    icon: PixmapIcon,
    lang: Lang,
    window_open: bool,
    tooltip: String,
    revision: u32,
}

impl SharedTrayState {
    fn menu_item_props(&self, id: i32) -> Option<HashMap<String, OwnedValue>> {
        match id {
            MENU_ITEM_ROOT => {
                let mut props = HashMap::new();
                props.insert("children-display".to_owned(), string_owned_value("submenu"));
                Some(props)
            }
            MENU_ITEM_OPEN => {
                let label = if self.window_open {
                    tr(self.lang, "Quorum anzeigen")
                } else {
                    tr(self.lang, "Quorum öffnen")
                };
                Some(standard_menu_props(label))
            }
            MENU_ITEM_HIDE if self.window_open => {
                Some(standard_menu_props(tr(self.lang, "In den Tray ausblenden")))
            }
            MENU_ITEM_NEW_CHAT => Some(standard_menu_props(tr(self.lang, "Neuer Chat"))),
            MENU_ITEM_SEPARATOR => {
                let mut props = HashMap::new();
                props.insert("type".to_owned(), string_owned_value("separator"));
                props.insert("visible".to_owned(), OwnedValue::from(true));
                Some(props)
            }
            MENU_ITEM_QUIT => Some(standard_menu_props(tr(self.lang, "Beenden"))),
            _ => None,
        }
    }

    fn visible_child_ids(&self) -> Vec<i32> {
        let mut ids = Vec::with_capacity(5);
        ids.push(MENU_ITEM_OPEN);
        if self.window_open {
            ids.push(MENU_ITEM_HIDE);
        }
        ids.push(MENU_ITEM_NEW_CHAT);
        ids.push(MENU_ITEM_SEPARATOR);
        ids.push(MENU_ITEM_QUIT);
        ids
    }

    fn build_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: &[&str],
    ) -> Option<MenuLayout> {
        let props = filter_properties(self.menu_item_props(parent_id)?, property_names);
        let children = if parent_id == MENU_ITEM_ROOT && recursion_depth != 0 {
            self.visible_child_ids()
                .into_iter()
                .filter_map(|child_id| {
                    let child_props =
                        filter_properties(self.menu_item_props(child_id)?, property_names);
                    layout_to_owned_value(MenuLayout {
                        id: child_id,
                        properties: child_props,
                        children: Vec::new(),
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        Some(MenuLayout {
            id: parent_id,
            properties: props,
            children,
        })
    }
}

struct StatusNotifierIface {
    state: Arc<Mutex<SharedTrayState>>,
    tx: EventSender<TrayCommand>,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl StatusNotifierIface {
    fn context_menu(&self, _x: i32, _y: i32) -> zbus::fdo::Result<()> {
        Err(zbus::fdo::Error::UnknownMethod(
            "Not supported, use Menu property".to_owned(),
        ))
    }

    fn activate(&self, _x: i32, _y: i32) -> zbus::fdo::Result<()> {
        self.tx.send(TrayCommand::Activate);
        Ok(())
    }

    fn secondary_activate(&self, _x: i32, _y: i32) -> zbus::fdo::Result<()> {
        self.tx.send(TrayCommand::Activate);
        Ok(())
    }

    fn x_ayatana_secondary_activate(&self, _timestamp: u32) -> zbus::fdo::Result<()> {
        self.tx.send(TrayCommand::Activate);
        Ok(())
    }

    fn provide_xdg_activation_token(&self, _token: String) -> zbus::fdo::Result<()> {
        Ok(())
    }

    fn scroll(&self, _delta: i32, _orientation: String) -> zbus::fdo::Result<()> {
        Ok(())
    }

    #[zbus(property)]
    fn category(&self) -> &'static str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &'static str {
        TRAY_ID
    }

    #[zbus(property)]
    fn title(&self) -> &'static str {
        TRAY_TITLE
    }

    #[zbus(property)]
    fn status(&self) -> &'static str {
        "Active"
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> &'static str {
        ""
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(MENU_PATH)
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn icon_name(&self) -> &'static str {
        ""
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<PixmapIcon> {
        self.state
            .lock()
            .map_or_default(|guard| vec![guard.icon.clone()])
    }

    #[zbus(property)]
    fn overlay_icon_name(&self) -> &'static str {
        ""
    }

    #[zbus(property)]
    fn overlay_icon_pixmap(&self) -> Vec<PixmapIcon> {
        Vec::new()
    }

    #[zbus(property)]
    fn attention_icon_name(&self) -> &'static str {
        ""
    }

    #[zbus(property)]
    fn attention_icon_pixmap(&self) -> Vec<PixmapIcon> {
        Vec::new()
    }

    #[zbus(property)]
    fn attention_movie_name(&self) -> &'static str {
        ""
    }

    #[zbus(property)]
    fn tool_tip(&self) -> SniToolTip {
        let (icon_pixmap, description) = self.state.lock().map_or_else(
            |_| (Vec::new(), TRAY_TITLE.to_owned()),
            |guard| (vec![guard.icon.clone()], guard.tooltip.clone()),
        );
        (
            String::new(),
            icon_pixmap,
            TRAY_TITLE.to_owned(),
            description,
        )
    }

    #[zbus(signal)]
    async fn new_title(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_status(emitter: &SignalEmitter<'_>, status: &str) -> zbus::Result<()>;
}

struct DbusMenuIface {
    state: Arc<Mutex<SharedTrayState>>,
    tx: EventSender<TrayCommand>,
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl DbusMenuIface {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &'static str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &'static str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<&str>,
    ) -> zbus::fdo::Result<(u32, MenuLayout)> {
        let guard = self
            .state
            .lock()
            .map_err(|_| zbus::fdo::Error::Failed("Tray state lock poisoned".to_owned()))?;
        let wanted: Vec<&str> = property_names.into_iter().collect();
        let layout = guard
            .build_layout(parent_id, recursion_depth, &wanted)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs("parentId not found".to_owned()))?;
        Ok((guard.revision, layout))
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<&str>,
    ) -> zbus::fdo::Result<Vec<(i32, HashMap<String, OwnedValue>)>> {
        let guard = self
            .state
            .lock()
            .map_err(|_| zbus::fdo::Error::Failed("Tray state lock poisoned".to_owned()))?;
        let wanted: Vec<&str> = property_names.into_iter().collect();
        let target_ids = if ids.is_empty() {
            let mut all = vec![MENU_ITEM_ROOT];
            all.extend(guard.visible_child_ids());
            all
        } else {
            ids
        };
        Ok(target_ids
            .into_iter()
            .filter_map(|id| {
                let props = filter_properties(guard.menu_item_props(id)?, &wanted);
                Some((id, props))
            })
            .collect())
    }

    fn get_property(&self, id: i32, name: &str) -> zbus::fdo::Result<OwnedValue> {
        let guard = self
            .state
            .lock()
            .map_err(|_| zbus::fdo::Error::Failed("Tray state lock poisoned".to_owned()))?;
        let mut props = guard
            .menu_item_props(id)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs("id not found".to_owned()))?;
        props
            .remove(name)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs("property not found".to_owned()))
    }

    fn event(
        &self,
        id: i32,
        event_id: &str,
        _data: OwnedValue,
        _timestamp: u32,
    ) -> zbus::fdo::Result<()> {
        if event_id == "clicked"
            && let Some(cmd) = command_for_menu_item_id(id)
        {
            self.tx.send(cmd);
        }
        Ok(())
    }

    fn event_group(
        &self,
        events: Vec<(i32, String, OwnedValue, u32)>,
    ) -> zbus::fdo::Result<Vec<i32>> {
        let mut unknown = Vec::new();
        for (id, event_id, _data, _timestamp) in events {
            let Some(cmd) = command_for_menu_item_id(id) else {
                if id != MENU_ITEM_ROOT && id != MENU_ITEM_SEPARATOR {
                    unknown.push(id);
                }
                continue;
            };
            if event_id == "clicked" {
                self.tx.send(cmd);
            }
        }
        Ok(unknown)
    }

    fn about_to_show(&self, _id: i32) -> zbus::fdo::Result<bool> {
        Ok(false)
    }

    fn about_to_show_group(&self, ids: Vec<i32>) -> zbus::fdo::Result<(Vec<i32>, Vec<i32>)> {
        let guard = self
            .state
            .lock()
            .map_err(|_| zbus::fdo::Error::Failed("Tray state lock poisoned".to_owned()))?;
        let missing = ids
            .into_iter()
            .filter(|&id| guard.menu_item_props(id).is_none())
            .collect();
        Ok((Vec::new(), missing))
    }

    #[zbus(signal)]
    async fn layout_updated(
        emitter: &SignalEmitter<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;
}

pub struct LinuxTrayHandle {
    conn: Connection,
    state: Arc<Mutex<SharedTrayState>>,
    shutdown: Arc<AtomicBool>,
    watcher_thread: Option<JoinHandle<()>>,
}

impl LinuxTrayHandle {
    pub fn create(
        lang: Lang,
        window_open: bool,
        tooltip: String,
        tx: EventSender<TrayCommand>,
    ) -> Result<Self, String> {
        let icon = rgba_to_argb_pixmap(
            rasterize_quorum_icon_rgba(TRAY_ICON_SIZE),
            TRAY_ICON_SIZE,
            TRAY_ICON_SIZE,
        );
        let state = Arc::new(Mutex::new(SharedTrayState {
            icon,
            lang,
            window_open,
            tooltip,
            revision: 1,
        }));

        let sni = StatusNotifierIface {
            state: Arc::clone(&state),
            tx: tx.clone(),
        };
        let menu = DbusMenuIface {
            state: Arc::clone(&state),
            tx,
        };

        let conn = ConnectionBuilder::session()
            .map_err(|err| format!("D-Bus Session nicht verfügbar: {err}"))?
            .serve_at(SNI_PATH, sni)
            .map_err(|err| format!("SNI-Objekt konnte nicht exportiert werden: {err}"))?
            .serve_at(MENU_PATH, menu)
            .map_err(|err| format!("DBusMenu-Objekt konnte nicht exportiert werden: {err}"))?
            .build()
            .map_err(|err| format!("D-Bus Verbindung fehlgeschlagen: {err}"))?;

        let service_name = acquire_sni_service_name(&conn)?;

        // Register with StatusNotifierWatcher, tolerating non-fatal watcher replies.
        // GNOME's AppIndicator extension can add our icon to the panel and then return
        // `org.gnome.gjs.JSError.ValueError: Invalid element in string array` if any unrelated
        // indicator on the desktop has a null service entry; closing our connection on that
        // reply would tear down our newly added icon and trigger an infinite flicker loop.
        if let Err(err) = register_with_watcher(&conn, &service_name) {
            eprintln!("Quorum tray watcher registration note (keeping SNI alive): {err}");
        }

        let shutdown = Arc::new(AtomicBool::new(false));
        let watcher_thread =
            spawn_watcher_monitor(conn.clone(), service_name, Arc::clone(&shutdown));

        Ok(Self {
            conn,
            state,
            shutdown,
            watcher_thread,
        })
    }

    pub fn sync(&mut self, lang: Lang, window_open: bool, next_tooltip: String) {
        let (menu_changed, tooltip_changed, revision) = {
            let Ok(mut guard) = self.state.lock() else {
                return;
            };
            let menu_changed = guard.lang != lang || guard.window_open != window_open;
            if menu_changed {
                guard.lang = lang;
                guard.window_open = window_open;
                guard.revision = guard.revision.wrapping_add(1).max(1);
            }
            let tooltip_changed = guard.tooltip != next_tooltip;
            if tooltip_changed {
                guard.tooltip = next_tooltip;
            }
            (menu_changed, tooltip_changed, guard.revision)
        };

        if menu_changed {
            let _ = self.conn.emit_signal(
                None::<&str>,
                MENU_PATH,
                "com.canonical.dbusmenu",
                "LayoutUpdated",
                &(revision, 0i32),
            );
        }

        if tooltip_changed {
            let _ = self.conn.emit_signal(
                None::<&str>,
                SNI_PATH,
                "org.kde.StatusNotifierItem",
                "NewToolTip",
                &(),
            );
        }
    }
}

impl Drop for LinuxTrayHandle {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let _ = self.conn.clone().close();
        if let Some(handle) = self.watcher_thread.take() {
            let _ = handle.join();
        }
    }
}

pub fn is_linux_tray_host_available() -> bool {
    let Ok(conn) = Connection::session() else {
        return false;
    };
    if let Ok(reply) = conn.call_method(
        Some(WATCHER_BUS_NAME),
        WATCHER_OBJECT_PATH,
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &(WATCHER_INTERFACE, "IsStatusNotifierHostRegistered"),
    ) && let Ok(val) = reply.body().deserialize::<OwnedValue>()
        && let Ok(registered) = bool::try_from(val)
    {
        return registered;
    }

    // Minimal Wayland trays occasionally own StatusNotifierWatcher without implementing the
    // optional IsStatusNotifierHostRegistered property; fall back to checking bus ownership.
    let Ok(dbus) = DBusProxy::new(&conn) else {
        return false;
    };
    let Ok(bus_name) = BusName::try_from(WATCHER_BUS_NAME) else {
        return false;
    };
    dbus.name_has_owner(bus_name).unwrap_or(false)
}

fn acquire_sni_service_name(conn: &Connection) -> Result<String, String> {
    if !is_sandboxed() {
        let name = format!(
            "org.kde.StatusNotifierItem-{}-{}",
            std::process::id(),
            INSTANCE_COUNTER.fetch_add(1, Ordering::AcqRel)
        );
        if conn.request_name(name.as_str()).is_ok() {
            return Ok(name);
        }
    }
    conn.unique_name()
        .map(|unique| unique.as_str().to_owned())
        .ok_or_else(|| "D-Bus Unique-Name nicht verfügbar".to_owned())
}

fn register_with_watcher(conn: &Connection, service_name: &str) -> Result<(), String> {
    conn.call_method(
        Some(WATCHER_BUS_NAME),
        WATCHER_OBJECT_PATH,
        Some(WATCHER_INTERFACE),
        "RegisterStatusNotifierItem",
        &(service_name,),
    )
    .map(|_| ())
    .map_err(|err| err.to_string())
}

fn spawn_watcher_monitor(
    conn: Connection,
    service_name: String,
    shutdown: Arc<AtomicBool>,
) -> Option<JoinHandle<()>> {
    thread::Builder::new()
        .name("quorum-tray-watcher".to_owned())
        .spawn(move || {
            let Ok(dbus) = DBusProxy::new(&conn) else {
                return;
            };
            let Ok(signals) = dbus.receive_name_owner_changed_with_args(&[(0, WATCHER_BUS_NAME)])
            else {
                return;
            };
            for signal in signals {
                if shutdown.load(Ordering::Acquire) {
                    break;
                }
                let Ok(args) = signal.args() else {
                    continue;
                };
                if args.new_owner().is_some() {
                    let _ = register_with_watcher(&conn, &service_name);
                }
            }
        })
        .ok()
}

fn rgba_to_argb_pixmap(mut rgba: Vec<u8>, width: u32, height: u32) -> PixmapIcon {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1);
    }
    (width as i32, height as i32, rgba)
}

fn standard_menu_props(label: &str) -> HashMap<String, OwnedValue> {
    let mut props = HashMap::new();
    props.insert("label".to_owned(), string_owned_value(label));
    props.insert("enabled".to_owned(), OwnedValue::from(true));
    props.insert("visible".to_owned(), OwnedValue::from(true));
    props
}

fn string_owned_value(text: &str) -> OwnedValue {
    OwnedValue::from(zbus::zvariant::Str::from(text.to_owned()))
}

fn filter_properties(
    mut props: HashMap<String, OwnedValue>,
    property_names: &[&str],
) -> HashMap<String, OwnedValue> {
    if property_names.is_empty() {
        return props;
    }
    props.retain(|key, _| property_names.iter().any(|wanted| *wanted == key));
    props
}

fn layout_to_owned_value(layout: MenuLayout) -> Option<OwnedValue> {
    let structure = StructureBuilder::new()
        .add_field(layout.id)
        .add_field(layout.properties)
        .add_field(layout.children)
        .build()
        .ok()?;
    Value::from(structure).try_into_owned().ok()
}

fn command_for_menu_item_id(id: i32) -> Option<TrayCommand> {
    match id {
        MENU_ITEM_OPEN => Some(TrayCommand::OpenWindow),
        MENU_ITEM_HIDE => Some(TrayCommand::HideWindow),
        MENU_ITEM_NEW_CHAT => Some(TrayCommand::NewChat),
        MENU_ITEM_QUIT => Some(TrayCommand::Quit),
        _ => None,
    }
}

fn is_sandboxed() -> bool {
    if Path::new("/.flatpak-info").exists() {
        return true;
    }
    let cgroup_path = format!("/proc/{}/cgroup", std::process::id());
    std::fs::read_to_string(cgroup_path).is_ok_and(|content| content.contains("snap."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_rgba_pixels_to_network_order_argb() {
        let (width, height, data) = rgba_to_argb_pixmap(vec![10, 20, 30, 255, 1, 2, 3, 128], 2, 1);
        assert_eq!(width, 2);
        assert_eq!(height, 1);
        assert_eq!(data, vec![255, 10, 20, 30, 128, 1, 2, 3]);
    }

    #[test]
    fn builds_dbusmenu_layout_with_expected_signature_and_window_state() {
        assert_eq!(<MenuLayout as Type>::SIGNATURE, "(ia{sv}av)");
        assert_eq!(<PixmapIcon as Type>::SIGNATURE, "(iiay)");
        assert_eq!(<SniToolTip as Type>::SIGNATURE, "(sa(iiay)ss)");

        let mut state = SharedTrayState {
            icon: rgba_to_argb_pixmap(vec![0, 0, 0, 255], 1, 1),
            lang: Lang::De,
            window_open: true,
            tooltip: "Quorum".to_owned(),
            revision: 1,
        };
        let open_layout = state
            .build_layout(MENU_ITEM_ROOT, -1, &[])
            .expect("root layout");
        assert_eq!(open_layout.id, MENU_ITEM_ROOT);
        assert_eq!(open_layout.children.len(), 5);

        state.window_open = false;
        let hidden_layout = state
            .build_layout(MENU_ITEM_ROOT, -1, &[])
            .expect("root layout");
        assert_eq!(hidden_layout.children.len(), 4);
        assert!(state.menu_item_props(MENU_ITEM_HIDE).is_none());
    }

    #[test]
    fn maps_linux_dbusmenu_ids_to_tray_commands() {
        assert!(matches!(
            command_for_menu_item_id(MENU_ITEM_OPEN),
            Some(TrayCommand::OpenWindow)
        ));
        assert!(matches!(
            command_for_menu_item_id(MENU_ITEM_HIDE),
            Some(TrayCommand::HideWindow)
        ));
        assert!(matches!(
            command_for_menu_item_id(MENU_ITEM_NEW_CHAT),
            Some(TrayCommand::NewChat)
        ));
        assert!(matches!(
            command_for_menu_item_id(MENU_ITEM_QUIT),
            Some(TrayCommand::Quit)
        ));
        assert!(command_for_menu_item_id(MENU_ITEM_SEPARATOR).is_none());
    }

    #[test]
    fn dbus_session_roundtrip_serves_sni_and_dbusmenu_and_survives_watcher_error() {
        let Ok(client) = Connection::session() else {
            // Headless CI without a session D-Bus daemon.
            return;
        };
        let (tx, _rx) = crate::state::queue::event_channel();
        let mut tray = LinuxTrayHandle::create(Lang::De, true, "Quorum".to_owned(), tx)
            .expect("LinuxTrayHandle must stay alive even if StatusNotifierWatcher errors");

        let unique = tray
            .conn
            .unique_name()
            .expect("session connection has unique bus name")
            .as_str()
            .to_owned();

        let props_reply = client
            .call_method(
                Some(unique.as_str()),
                SNI_PATH,
                Some("org.freedesktop.DBus.Properties"),
                "GetAll",
                &("org.kde.StatusNotifierItem",),
            )
            .expect("SNI GetAll succeeds");
        let props: HashMap<String, OwnedValue> =
            props_reply.body().deserialize().expect("valid SNI props");
        assert!(props.contains_key("IconPixmap"));
        assert!(props.contains_key("Menu"));
        assert!(props.contains_key("ToolTip"));

        type WireMenuNode = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

        let layout_reply = client
            .call_method(
                Some(unique.as_str()),
                MENU_PATH,
                Some("com.canonical.dbusmenu"),
                "GetLayout",
                &(0i32, -1i32, Vec::<String>::new()),
            )
            .expect("DBusMenu GetLayout succeeds");
        let (rev_open, open_children): (u32, WireMenuNode) = layout_reply
            .body()
            .deserialize()
            .expect("valid menu layout");
        assert_eq!(rev_open, 1);
        assert_eq!(open_children.0, 0);
        assert_eq!(open_children.2.len(), 5);

        // Syncing window_open = false removes the Hide item and bumps revision.
        tray.sync(Lang::En, false, "Quorum · 1 active run".to_owned());
        let layout_reply_2 = client
            .call_method(
                Some(unique.as_str()),
                MENU_PATH,
                Some("com.canonical.dbusmenu"),
                "GetLayout",
                &(0i32, -1i32, Vec::<String>::new()),
            )
            .expect("updated DBusMenu GetLayout succeeds");
        let (rev_hidden, hidden_children): (u32, WireMenuNode) = layout_reply_2
            .body()
            .deserialize()
            .expect("valid updated menu layout");
        assert_eq!(rev_hidden, 2);
        assert_eq!(hidden_children.2.len(), 4);

        // Clicking a menu item over D-Bus dispatches TrayCommand cleanly.
        client
            .call_method(
                Some(unique.as_str()),
                MENU_PATH,
                Some("com.canonical.dbusmenu"),
                "Event",
                &(MENU_ITEM_OPEN, "clicked", Value::from(0i32), 0u32),
            )
            .expect("DBusMenu Event succeeds");

        drop(tray);
    }
}
