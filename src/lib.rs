//! Block Info: a small box about the block or mob under the crosshair.
//!
//! - `runtime`: the config, the box's layout, the command and the settings screen as plain values
//! - `target`: what the crosshair is on, read from the game
//! - `vitals`: mobs' health, from what the server sends
//! - `settings`: the page in Options > Mods
//! - this file: the hooks that connect them to the game
mod runtime;
mod settings;
mod target;
mod vitals;

use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use mod_api::{
    self, ClientHost, ClientPacketBodyEvent, ClientTickPreEvent, Command, CommandEvent,
    ConfigFileError, ConfigPath, Corner, DrawContext, Flow, GuiLayer, GuiLayerDrawEvent,
    GuiLayerPlacement, Hooks, Identifier, KeyConflictContext, KeyRegistration,
    RegisterClientCommandsEvent, RegisterGuiLayersEvent, Registrar, RegistrationContext,
    RenderGuiPostEvent, ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent,
    ScreenRenderPostEvent, SettingChangedEvent, Text,
};
use runtime::{COMMAND, CONFIG_FILE, Config, Draw, ID, KEY_MENU, KEY_TOGGLE, Panel, State};
use vitals::Vitals;

/// The one layer the whole box is drawn in.
const LAYER: &str = "block_info:hud";
/// Shift, control and alt in the input hooks' modifier bits: what a binding can ask for.
const BINDABLE: u32 = 1 | 2 | 4;

/// The box laid out for this frame: where its top left goes, and its scale.
struct Placed {
    panel: Panel,
    at: [f32; 2],
    scale: f32,
}

#[derive(Default)]
struct Mod {
    state: Mutex<State>,
    vitals: Mutex<Vitals>,
    placed: Mutex<Option<Placed>>,
    /// Whether each key was down at the last tick, so its auto-repeat isn't another press.
    down: Mutex<[bool; 2]>,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The config file's text; None when there is none yet.
fn read_config(host: &dyn ClientHost) -> Result<Option<String>, ConfigFileError> {
    match host.config_files().read(&ConfigPath::new(CONFIG_FILE)?) {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(ConfigFileError::NotFound) => Ok(None),
        Err(e) => Err(e),
    }
}

fn write_config(host: &dyn ClientHost, text: &str) -> Result<(), ConfigFileError> {
    host.config_files().write(&ConfigPath::new(CONFIG_FILE)?, text.as_bytes())
}

/// Whether mapping `id` was pressed since the last tick.
fn pressed(host: &mut dyn ClientHost, id: &str, was_down: &mut bool) -> bool {
    let mut clicked = false;
    while host.consume_click(ID, id) {
        clicked = true;
    }
    let down = host.mod_key(ID, id).is_some_and(|(key, _)| host.is_key_down(&key));
    clicked && !std::mem::replace(was_down, down)
}

/// A mapping's key as the screen names it, with its modifiers.
fn hotkey(host: &dyn ClientHost, what: &str, id: &str) -> (String, String) {
    let mut label = String::new();
    if let Some((key, modifiers)) = host.mod_key(ID, id) {
        for (held, name) in [
            (modifiers.control(), "Ctrl + "),
            (modifiers.shift(), "Shift + "),
            (modifiers.alt(), "Alt + "),
        ] {
            if held {
                label.push_str(name);
            }
        }
        label.push_str(&runtime::key_label(&key));
    }
    (what.to_owned(), label)
}

/// Draws `draws` and the item `icons` from `at`, scaled about it.
fn paint<'a>(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    draws: &[Draw],
    icons: impl IntoIterator<Item = &'a (String, [f32; 2])>,
    at: [f32; 2],
    scale: f32,
) {
    let place = |[x, y]: [f32; 2]| [at[0] + x * scale, at[1] + y * scale];
    for d in draws {
        match d {
            Draw::Fill([x, y, w, h], argb) => {
                let [x, y] = place([*x, *y]);
                draw.fill([x, y, w * scale, h * scale], *argb);
            }
            Draw::Text(text, p, rgb, shadow) => {
                draw.text_scaled(text, place(*p), 0xFF00_0000 | rgb, *shadow, scale);
            }
        }
    }
    for (item, p) in icons {
        if let Some(item) = Identifier::parse(item).ok().and_then(|id| host.item_key(&id)) {
            draw.item(item, place(*p), runtime::ICON * scale);
        }
    }
}

impl Mod {
    /// Lays the box out for this frame, or None when there is none to show.
    fn place(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) -> Option<Placed> {
        let state = lock(&self.state);
        let cfg = state.shown(|| host.is_down(ID, KEY_TOGGLE))?;
        // F3's text takes both top corners, so a free one means it is closed.
        if cfg.hide_when_debug && !host.native_corner_shown(Corner::TopLeft) {
            return None;
        }
        let target = target::read(host, cfg, &lock(&self.vitals))?;
        if cfg.hides(&target.id) {
            return None;
        }
        let panel = runtime::panel(cfg, &target, &|t| event.draw.text_width(t))?;
        let size = panel.size.map(|v| v * cfg.scale);
        let screen = event.draw.size();
        let at = match cfg.position.corner() {
            Some(i) => {
                let corner = Corner::ALL[i];
                if !host.native_corner_shown(corner) {
                    return None;
                }
                let (x, y) = event.corners.place(corner, size[0], size[1]);
                runtime::clamp([x + cfg.offset[0], y + cfg.offset[1]], size, screen)
            }
            None => runtime::place(cfg, size, screen),
        };
        Some(Placed { panel, at, scale: cfg.scale })
    }
}

/// The config file, the page in Options > Mods and chat follow the state.
fn sync(host: &mut dyn ClientHost, state: &Mutex<State>) {
    let mut s = lock(state);
    if let Some(text) = s.take_unsaved()
        && let Err(e) = write_config(host, &text)
    {
        s.save_failed(&e.to_string());
    }
    if s.wants_load() {
        s.load(read_config(host).map_err(|e| e.to_string()));
    }
    for (key, value) in s.take_changed_settings() {
        let kept = host.setting(ID, key).or_else(|| Config::default().setting(key));
        if kept.as_deref() != Some(&value) {
            host.set_setting(ID, key, &value);
        }
    }
    if host.local_player().is_some() {
        let notes = s.take_notes();
        drop(s);
        say(host, notes);
    }
}

fn say(host: &mut dyn ClientHost, lines: Vec<String>) {
    for line in lines {
        // Refused only for components nested deeper than plain text ever is.
        let _ = host.chat_line(Text::literal(line));
    }
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        settings::register(r);
        for (id, key) in [
            (KEY_TOGGLE, runtime::DEFAULT_TOGGLE),
            (KEY_MENU, runtime::DEFAULT_MENU),
        ] {
            r.register_key_mapping(
                KeyRegistration::new(id, key)
                    .label(&format!("block_info.key.{id}"))
                    .context(KeyConflictContext::InGame),
            );
        }
    }

    /// Above the boss bars: the game places the corners' boxes (`render_gui_post`) right before.
    fn register_gui_layers(&self, _: &RegistrationContext, event: &mut RegisterGuiLayersEvent<'_>) {
        event.layers.push(GuiLayer {
            id: LAYER.into(),
            placement: GuiLayerPlacement::Above("minecraft:boss_overlay".into()),
        });
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        let (toggle, menu) = {
            let mut down = lock(&self.down);
            let [toggle_down, menu_down] = &mut *down;
            (pressed(host, KEY_TOGGLE, toggle_down), pressed(host, KEY_MENU, menu_down))
        };
        let playing = host.playing();
        let (open, close) = {
            let mut s = lock(&self.state);
            if toggle {
                s.toggle_key();
            }
            // `/blockinfo menu` waits for chat to close.
            (menu || (playing && s.take_open()), s.take_close())
        };
        if close {
            host.mod_screen_close(ID);
        }
        if open && host.mod_screen_open(ID) {
            lock(&self.state).open_menu();
        }
        sync(host, &self.state);
    }

    /// The row the player changed on the page goes to the config and its file.
    fn setting_changed(&self, host: &mut dyn ClientHost, event: &mut SettingChangedEvent<'_>) {
        let value = host.setting(ID, event.key);
        lock(&self.state).setting_changed(event.key, value);
    }

    fn register_client_commands(
        &self,
        _: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        event.commands.push(Command::new(COMMAND));
        for word in runtime::COMMAND_WORDS {
            event.commands.push(Command::new(&format!("{COMMAND} {word}")));
        }
        event.commands.push(Command::new(&format!("{COMMAND} set <key:word> <value:text>")));
    }

    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        let Some(chat) = lock(&self.state).command(event.command) else {
            return Flow::Continue;
        };
        say(host, chat);
        Flow::Cancel
    }

    fn client_packet_body(&self, host: &mut dyn ClientHost, event: &mut ClientPacketBodyEvent<'_>) {
        static ATTRIBUTE: LazyLock<Option<[Identifier; 2]>> = LazyLock::new(|| {
            let id = |text| Identifier::parse(text).ok();
            Some([id("minecraft:attribute")?, id("minecraft:max_health")?])
        });
        if event.packet.id.namespace() != "minecraft" {
            return;
        }
        lock(&self.vitals).packet(event.packet.id.path(), event.body, || {
            let [registry, name] = ATTRIBUTE.as_ref()?;
            host.registry_protocol_id(registry, name)
        });
    }

    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        let placed = self.place(host, event);
        *lock(&self.placed) = placed;
    }

    fn gui_layer_draw(&self, host: &dyn ClientHost, event: &mut GuiLayerDrawEvent<'_>) {
        if event.layer != LAYER {
            return;
        }
        if let Some(Placed { panel, at, scale }) = lock(&self.placed).take() {
            paint(host, event.draw, &panel.draws, &panel.icon, at, scale);
        }
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if host.mod_screen() != Some(ID) {
            return;
        }
        let hotkeys = [
            hotkey(host, "Show / hide", KEY_TOGGLE),
            hotkey(host, "Open this menu", KEY_MENU),
        ];
        let (draws, icons) = lock(&self.state).menu(
            event.draw.size(),
            event.screen.mouse,
            &|t| event.draw.text_width(t),
            &hotkeys,
        );
        paint(host, event.draw, &draws, &icons, [0.0, 0.0], 1.0);
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        if host.mod_screen() != Some(ID) {
            return Flow::Continue;
        }
        if event.button == 0 {
            lock(&self.state).menu_click(event.screen.mouse);
        }
        Flow::Cancel
    }

    /// The menu key closes the screen, Escape does as over any other; the rest do nothing.
    fn screen_key_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        if host.mod_screen() != Some(ID) || event.key == "key.keyboard.escape" {
            return Flow::Continue;
        }
        let menu = host.mod_key(ID, KEY_MENU).is_some_and(|(key, modifiers)| {
            key == event.key && modifiers.bits & BINDABLE == event.modifiers & BINDABLE
        });
        if menu && !event.repeat {
            lock(&self.state).act(runtime::Action::Close);
        }
        Flow::Cancel
    }
}
