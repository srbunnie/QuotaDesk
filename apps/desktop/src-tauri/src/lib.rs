use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{
    Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
};

mod antigravity;
#[cfg(test)]
#[path = "../build_metadata.rs"]
mod build_metadata;
mod claude;
mod claude_hooks;
mod claude_usage;
mod codex;
mod codex_projection;
mod codex_rpc;
mod connections;
mod credential_store;
mod diagnostics;
mod figma;
mod history;
mod local_tools;
mod mcp;
mod panel_position;
mod panel_watch;
mod profile_storage;
mod provider_core;
mod quota_export;
mod renewals;
mod startup;
mod turing;
mod updates;
mod weather;

#[cfg(all(windows, not(debug_assertions), feature = "windows-autostart"))]
pub fn unregister_startup_for_uninstall(app_name: &str) -> Result<(), String> {
    startup::unregister_for_uninstall(app_name)
}

const PROVIDER_ORDER: [&str; 6] = [
    "codex",
    "claude",
    "magnific",
    "antigravity",
    "figma",
    "openrouter",
];
const LEGACY_DEFAULT_PROVIDER_ORDER: [&str; 6] = [
    "codex",
    "claude",
    "antigravity",
    "magnific",
    "figma",
    "openrouter",
];

#[derive(Serialize)]
struct LocalProfile {
    profile: &'static str,
}

#[derive(Clone, Serialize)]
struct ProviderStatus {
    id: &'static str,
    name: &'static str,
    state: &'static str,
    detail: String,
    source: String,
    updated_at: Option<String>,
}

#[derive(Serialize)]
struct ProviderStatuses {
    providers: Vec<ProviderStatus>,
    checked_at: u64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct WindowPreferences {
    schema_version: u8,
    always_on_top: bool,
    position_locked: bool,
    compact: bool,
    scene_mode: String,
    background_mode: String,
    animate_personas: bool,
    animate_monitors: bool,
    turing_enabled: bool,
    turing_landscape: bool,
    turing_show_personas: bool,
    turing_providers_per_page: u8,
    turing_show_header: bool,
    turing_text_scale: String,
    turing_page_seconds: u8,
    turing_visible_providers: Vec<String>,
    notify_pending: bool,
    sound_on_attention: bool,
    notify_renewals: bool,
    refresh_interval_seconds: u8,
    dock_enabled: bool,
    dock_pinned: bool,
    dock_edge: String,
    dock_monitor: Option<String>,
    dock_style: String,
    dock_offset: f64,
    antigravity_group: Option<String>,
    weather_enabled: bool,
    weather_city: Option<String>,
    weather_latitude: Option<f64>,
    weather_longitude: Option<f64>,
    weather_unit: String,
    /// Per tool: "icon", "state" or "full" (the WinForms card "Nível visual"); missing means full.
    card_density: std::collections::BTreeMap<String, String>,
    /// Per tool: quota windows the card leaves out ("five_hour", "weekly", "api_cost", "credits", "other").
    hidden_windows: std::collections::BTreeMap<String, Vec<String>>,
    show_five_hour: bool,
    show_weekly: bool,
    credit_display_mode: String,
    provider_order: Vec<String>,
    visible_providers: Vec<String>,
    show_header: bool,
    ui_scale: f64,
    border_glow: String,
    text_font: String,
    title_font: String,
    x: Option<i32>,
    y: Option<i32>,
}

struct WindowPreferencesState {
    file: Arc<PreferencesFile>,
}

struct PreferencesFile {
    preferences: Mutex<WindowPreferences>,
    path: PathBuf,
    saving: Mutex<()>,
    save_queued: AtomicBool,
}

impl PreferencesFile {
    fn lock(&self) -> MutexGuard<'_, WindowPreferences> {
        self.preferences
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Replaces the file in one step, so a crash or power cut never leaves half of it.
    fn save(&self) -> Result<(), String> {
        let _saving = self
            .saving
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let contents =
            serde_json::to_vec_pretty(&*self.lock()).map_err(|error| error.to_string())?;
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let pending = self.path.with_extension("tmp");
        fs::File::create(&pending)
            .and_then(|mut file| {
                std::io::Write::write_all(&mut file, &contents)?;
                file.sync_all()
            })
            .and_then(|()| fs::rename(&pending, &self.path))
            .map_err(|error| error.to_string())
    }
}

impl WindowPreferencesState {
    fn new(path: PathBuf) -> Self {
        let mut preferences: WindowPreferences = match fs::read(&path) {
            Ok(contents) => serde_json::from_slice(&contents).unwrap_or_else(|_| {
                // The next save would erase it; keep what can still be recovered by hand.
                let _ = fs::rename(&path, path.with_extension("invalid.json"));
                WindowPreferences::default()
            }),
            Err(_) => WindowPreferences::default(),
        };
        if preferences.schema_version < 1 {
            // The first Loft prototype used a full-size window and saved its position.
            preferences.x = None;
            preferences.y = None;
        }
        if preferences.provider_order.is_empty() {
            preferences.provider_order = PROVIDER_ORDER.iter().map(|id| (*id).to_owned()).collect();
        }
        if preferences.schema_version < 10
            && preferences.provider_order == LEGACY_DEFAULT_PROVIDER_ORDER.map(str::to_owned)
        {
            preferences.provider_order = PROVIDER_ORDER.iter().map(|id| (*id).to_owned()).collect();
        }
        if preferences.visible_providers.is_empty() && preferences.schema_version < 2 {
            preferences.visible_providers =
                PROVIDER_ORDER.iter().map(|id| (*id).to_owned()).collect();
        }
        preferences.provider_order = normalize_provider_order(preferences.provider_order)
            .unwrap_or_else(|_| PROVIDER_ORDER.iter().map(|id| (*id).to_owned()).collect());
        preferences.visible_providers = normalize_visible_providers(preferences.visible_providers)
            .unwrap_or_else(|_| PROVIDER_ORDER.iter().map(|id| (*id).to_owned()).collect());
        if preferences.schema_version < 5 {
            preferences.notify_pending = true;
        }
        if preferences.schema_version < 6 {
            preferences.notify_renewals = true;
        }
        if preferences.schema_version < 7 {
            preferences.refresh_interval_seconds = 15;
        }
        if preferences.schema_version < 8 {
            preferences.sound_on_attention = false;
        }
        if preferences.schema_version < 9 {
            preferences.dock_edge = "right".into();
            preferences.dock_style = "notch".into();
        }
        if preferences.schema_version < 11 {
            preferences.scene_mode = "loft".into();
            preferences.background_mode = "dynamic".into();
            preferences.animate_personas = true;
            preferences.animate_monitors = true;
            preferences.weather_enabled = false;
            preferences.weather_city = None;
            preferences.weather_latitude = None;
            preferences.weather_longitude = None;
        }
        if preferences.schema_version < 12 {
            preferences.show_header = true;
            preferences.ui_scale = 1.0;
            preferences.border_glow = "normal".into();
            preferences.text_font = "roboto".into();
            preferences.title_font = "exo2".into();
        }
        if preferences.schema_version < 13 {
            preferences.show_five_hour = true;
            preferences.show_weekly = true;
            preferences.credit_display_mode = "both".into();
            preferences.dock_offset = 0.5;
        }
        if preferences.schema_version < 14 {
            preferences.turing_show_personas = true;
            preferences.turing_providers_per_page = 3;
            preferences.turing_show_header = true;
            preferences.turing_text_scale = "normal".into();
            preferences.turing_page_seconds = 8;
            preferences.turing_visible_providers = Vec::new();
        }
        preferences.turing_providers_per_page =
            normalize_turing_providers_per_page(preferences.turing_providers_per_page).unwrap_or(3);
        preferences.turing_text_scale = normalize_turing_text_scale(&preferences.turing_text_scale)
            .unwrap_or_else(|_| "normal".into());
        preferences.turing_page_seconds =
            normalize_turing_page_seconds(preferences.turing_page_seconds).unwrap_or(8);
        preferences.turing_visible_providers =
            normalize_visible_providers(preferences.turing_visible_providers).unwrap_or_default();
        preferences.credit_display_mode =
            normalize_credit_display_mode(&preferences.credit_display_mode)
                .unwrap_or_else(|_| "both".into());
        preferences.ui_scale = normalize_ui_scale(preferences.ui_scale).unwrap_or(1.0);
        preferences.weather_unit =
            normalize_weather_unit(&preferences.weather_unit).unwrap_or_else(|_| "c".into());
        preferences.border_glow =
            normalize_border_glow(&preferences.border_glow).unwrap_or_else(|_| "normal".into());
        preferences.text_font =
            normalize_text_font(&preferences.text_font).unwrap_or_else(|_| "roboto".into());
        preferences.title_font =
            normalize_title_font(&preferences.title_font).unwrap_or_else(|_| "exo2".into());
        preferences.scene_mode =
            normalize_scene_mode(&preferences.scene_mode).unwrap_or_else(|_| "loft".into());
        preferences.background_mode = normalize_background_mode(&preferences.background_mode)
            .unwrap_or_else(|_| "dynamic".into());
        if preferences
            .weather_city
            .as_deref()
            .is_none_or(str::is_empty)
            || preferences.weather_latitude.is_none()
            || preferences.weather_longitude.is_none()
        {
            preferences.weather_enabled = false;
        }
        preferences.dock_edge =
            normalize_dock_edge(&preferences.dock_edge).unwrap_or_else(|_| "right".into());
        preferences.dock_style =
            normalize_dock_style(&preferences.dock_style).unwrap_or_else(|_| "notch".into());
        preferences.dock_offset = 0.5;
        preferences.refresh_interval_seconds =
            normalize_refresh_interval(preferences.refresh_interval_seconds).unwrap_or(15);
        preferences.schema_version = 14;
        Self {
            file: Arc::new(PreferencesFile {
                preferences: Mutex::new(preferences),
                path,
                saving: Mutex::new(()),
                save_queued: AtomicBool::new(false),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, WindowPreferences> {
        self.file.lock()
    }

    fn save(&self) -> Result<(), String> {
        self.file.save()
    }

    /// For window events, which run on the interface thread: moves are gathered for a moment
    /// and written elsewhere, always ending with the last position.
    fn remember_position(&self, x: i32, y: i32) {
        if !self.set_position(x, y) || self.file.save_queued.swap(true, Ordering::AcqRel) {
            return;
        }
        let file = Arc::clone(&self.file);
        tauri::async_runtime::spawn_blocking(move || {
            std::thread::sleep(Duration::from_millis(400));
            file.save_queued.store(false, Ordering::Release);
            let _ = file.save();
        });
    }

    /// False when nothing changed.
    fn set_position(&self, x: i32, y: i32) -> bool {
        if panel_position::is_minimized(x, y) {
            return false;
        }
        let mut preferences = self.lock();
        let changed = (preferences.x, preferences.y) != (Some(x), Some(y));
        preferences.x = Some(x);
        preferences.y = Some(y);
        changed
    }

    fn remember_pin(&self, pinned: bool) -> Result<(), String> {
        self.lock().always_on_top = pinned;
        self.save()
    }

    fn remember_position_locked(&self, locked: bool) -> Result<(), String> {
        self.lock().position_locked = locked;
        self.save()
    }

    fn remember_compact(&self, compact: bool) -> Result<(), String> {
        self.lock().compact = compact;
        self.save()
    }

    fn remember_visual_preferences(
        &self,
        scene_mode: &str,
        background_mode: &str,
        animate_personas: bool,
        animate_monitors: bool,
    ) -> Result<WindowPreferences, String> {
        let scene_mode = normalize_scene_mode(scene_mode)?;
        let background_mode = normalize_background_mode(background_mode)?;
        {
            let mut preferences = self.lock();
            preferences.scene_mode = scene_mode;
            preferences.background_mode = background_mode;
            preferences.animate_personas = animate_personas;
            preferences.animate_monitors = animate_monitors;
        }
        self.save()?;
        Ok(self.snapshot())
    }

    fn remember_look_preferences(
        &self,
        look: LookPreferences,
    ) -> Result<WindowPreferences, String> {
        let ui_scale = normalize_ui_scale(look.ui_scale)?;
        let border_glow = normalize_border_glow(&look.border_glow)?;
        let text_font = normalize_text_font(&look.text_font)?;
        let title_font = normalize_title_font(&look.title_font)?;
        {
            let mut preferences = self.lock();
            preferences.show_header = look.show_header;
            preferences.ui_scale = ui_scale;
            preferences.border_glow = border_glow;
            preferences.text_font = text_font;
            preferences.title_font = title_font;
        }
        self.save()?;
        Ok(self.snapshot())
    }

    fn remember_weather_location(
        &self,
        location: weather::WeatherLocation,
    ) -> Result<WindowPreferences, String> {
        {
            let mut preferences = self.lock();
            preferences.weather_city = Some(location.city);
            preferences.weather_latitude = Some(location.latitude);
            preferences.weather_longitude = Some(location.longitude);
            // Picking a place is the user asking for its weather, so it switches the weather on.
            preferences.weather_enabled = true;
        }
        self.save()?;
        Ok(self.snapshot())
    }

    fn remember_card_preferences(
        &self,
        provider: &str,
        density: &str,
        hidden_windows: Vec<String>,
    ) -> Result<WindowPreferences, String> {
        let provider = provider.trim().to_ascii_lowercase();
        if !PROVIDER_ORDER.contains(&provider.as_str()) {
            return Err("Ferramenta desconhecida".into());
        }
        if !matches!(density, "icon" | "state" | "full") {
            return Err("Nível visual inválido".into());
        }
        let mut kinds = Vec::new();
        for kind in hidden_windows {
            if !matches!(
                kind.as_str(),
                "five_hour" | "weekly" | "credits" | "api_cost" | "other"
            ) {
                return Err("Janela de cota inválida".into());
            }
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        {
            let mut preferences = self.lock();
            if density == "full" {
                preferences.card_density.remove(&provider);
            } else {
                preferences
                    .card_density
                    .insert(provider.clone(), density.into());
            }
            if kinds.is_empty() {
                preferences.hidden_windows.remove(&provider);
            } else {
                preferences.hidden_windows.insert(provider, kinds);
            }
        }
        self.save()?;
        Ok(self.snapshot())
    }

    fn remember_quota_display_preferences(
        &self,
        show_five_hour: bool,
        show_weekly: bool,
        credit_display_mode: &str,
    ) -> Result<WindowPreferences, String> {
        let credit_display_mode = normalize_credit_display_mode(credit_display_mode)?;
        {
            let mut preferences = self.lock();
            preferences.show_five_hour = show_five_hour;
            preferences.show_weekly = show_weekly;
            preferences.credit_display_mode = credit_display_mode;
        }
        self.save()?;
        Ok(self.snapshot())
    }

    fn remember_weather_unit(&self, unit: &str) -> Result<String, String> {
        let unit = normalize_weather_unit(unit)?;
        self.lock().weather_unit = unit.clone();
        self.save()?;
        Ok(unit)
    }

    fn remember_weather_enabled(&self, enabled: bool) -> Result<bool, String> {
        {
            let mut preferences = self.lock();
            if enabled
                && (preferences.weather_city.is_none()
                    || preferences.weather_latitude.is_none()
                    || preferences.weather_longitude.is_none())
            {
                return Err("Escolha um local antes de ligar o clima.".into());
            }
            preferences.weather_enabled = enabled;
        }
        self.save()?;
        Ok(enabled)
    }

    fn remember_turing_enabled(&self, enabled: bool) -> Result<(), String> {
        self.lock().turing_enabled = enabled;
        self.save()
    }

    fn remember_turing_landscape(&self, landscape: bool) -> Result<(), String> {
        self.lock().turing_landscape = landscape;
        self.save()
    }

    fn remember_turing_preferences(
        &self,
        turing: TuringDisplayPreferences,
    ) -> Result<WindowPreferences, String> {
        let providers_per_page = normalize_turing_providers_per_page(turing.providers_per_page)?;
        let text_scale = normalize_turing_text_scale(&turing.text_scale)?;
        let page_seconds = normalize_turing_page_seconds(turing.page_seconds)?;
        let visible_providers = normalize_visible_providers(turing.visible_providers)?;
        {
            let mut preferences = self.lock();
            preferences.turing_show_personas = turing.show_personas;
            preferences.turing_providers_per_page = providers_per_page;
            preferences.turing_show_header = turing.show_header;
            preferences.turing_text_scale = text_scale;
            preferences.turing_page_seconds = page_seconds;
            preferences.turing_visible_providers = visible_providers;
        }
        self.save()?;
        Ok(self.snapshot())
    }

    fn remember_pending_notifications(&self, enabled: bool) -> Result<(), String> {
        self.lock().notify_pending = enabled;
        self.save()
    }

    fn remember_attention_sound(&self, enabled: bool) -> Result<(), String> {
        self.lock().sound_on_attention = enabled;
        self.save()
    }

    fn remember_renewal_notifications(&self, enabled: bool) -> Result<(), String> {
        self.lock().notify_renewals = enabled;
        self.save()
    }

    fn remember_refresh_interval(&self, seconds: u8) -> Result<u8, String> {
        let seconds = normalize_refresh_interval(seconds)?;
        self.lock().refresh_interval_seconds = seconds;
        self.save()?;
        Ok(seconds)
    }

    fn remember_dock_settings(
        &self,
        enabled: bool,
        pinned: bool,
        edge: String,
        monitor: Option<String>,
        style: String,
    ) -> Result<(), String> {
        let edge = normalize_dock_edge(&edge)?;
        let style = normalize_dock_style(&style)?;
        {
            let mut preferences = self.lock();
            preferences.dock_enabled = enabled;
            preferences.dock_pinned = pinned;
            preferences.dock_edge = edge;
            preferences.dock_monitor = monitor;
            preferences.dock_style = style;
        }
        self.save()
    }

    fn remember_dock_placement(
        &self,
        edge: &str,
        monitor: Option<String>,
        offset: f64,
    ) -> Result<(), String> {
        let edge = normalize_dock_edge(edge)?;
        {
            let mut preferences = self.lock();
            preferences.dock_edge = edge;
            preferences.dock_monitor = monitor;
            preferences.dock_offset = normalize_dock_offset(offset);
        }
        self.save()
    }

    fn remember_dock_style(&self, style: &str) -> Result<(), String> {
        let style = normalize_dock_style(style)?;
        self.lock().dock_style = style;
        self.save()
    }

    fn remember_dock_enabled(&self, enabled: bool) -> Result<(), String> {
        self.lock().dock_enabled = enabled;
        self.save()
    }

    fn remember_dock_pinned(&self, pinned: bool) -> Result<(), String> {
        self.lock().dock_pinned = pinned;
        self.save()
    }

    fn remember_antigravity_group(&self, group: Option<String>) -> Result<Option<String>, String> {
        let group = group
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        if group
            .as_ref()
            .is_some_and(|value| value.chars().count() > 80 || value.chars().any(char::is_control))
        {
            return Err("Nome do grupo Antigravity inválido".into());
        }
        self.lock().antigravity_group = group.clone();
        self.save()?;
        Ok(group)
    }

    fn remember_provider_preferences(
        &self,
        order: Vec<String>,
        visible: Vec<String>,
    ) -> Result<WindowPreferences, String> {
        let order = normalize_provider_order(order)?;
        let visible = normalize_visible_providers(visible)?;
        {
            let mut preferences = self.lock();
            preferences.provider_order = order;
            preferences.visible_providers = visible;
        }
        self.save()?;
        Ok(self.snapshot())
    }

    fn snapshot(&self) -> WindowPreferences {
        let preferences = self.lock();
        WindowPreferences {
            schema_version: preferences.schema_version,
            always_on_top: preferences.always_on_top,
            position_locked: preferences.position_locked,
            compact: preferences.compact,
            scene_mode: preferences.scene_mode.clone(),
            background_mode: preferences.background_mode.clone(),
            animate_personas: preferences.animate_personas,
            animate_monitors: preferences.animate_monitors,
            turing_enabled: preferences.turing_enabled,
            turing_landscape: preferences.turing_landscape,
            turing_show_personas: preferences.turing_show_personas,
            turing_providers_per_page: preferences.turing_providers_per_page,
            turing_show_header: preferences.turing_show_header,
            turing_text_scale: preferences.turing_text_scale.clone(),
            turing_page_seconds: preferences.turing_page_seconds,
            turing_visible_providers: preferences.turing_visible_providers.clone(),
            notify_pending: preferences.notify_pending,
            sound_on_attention: preferences.sound_on_attention,
            notify_renewals: preferences.notify_renewals,
            refresh_interval_seconds: preferences.refresh_interval_seconds,
            dock_enabled: preferences.dock_enabled,
            dock_pinned: preferences.dock_pinned,
            dock_edge: preferences.dock_edge.clone(),
            dock_monitor: preferences.dock_monitor.clone(),
            dock_style: preferences.dock_style.clone(),
            dock_offset: preferences.dock_offset,
            antigravity_group: preferences.antigravity_group.clone(),
            weather_enabled: preferences.weather_enabled,
            weather_city: preferences.weather_city.clone(),
            weather_latitude: preferences.weather_latitude,
            weather_longitude: preferences.weather_longitude,
            weather_unit: preferences.weather_unit.clone(),
            card_density: preferences.card_density.clone(),
            hidden_windows: preferences.hidden_windows.clone(),
            show_five_hour: preferences.show_five_hour,
            show_weekly: preferences.show_weekly,
            credit_display_mode: preferences.credit_display_mode.clone(),
            provider_order: preferences.provider_order.clone(),
            visible_providers: preferences.visible_providers.clone(),
            show_header: preferences.show_header,
            ui_scale: preferences.ui_scale,
            border_glow: preferences.border_glow.clone(),
            text_font: preferences.text_font.clone(),
            title_font: preferences.title_font.clone(),
            x: preferences.x,
            y: preferences.y,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TuringDisplayPreferences {
    show_personas: bool,
    providers_per_page: u8,
    show_header: bool,
    text_scale: String,
    page_seconds: u8,
    visible_providers: Vec<String>,
}

fn normalize_turing_providers_per_page(count: u8) -> Result<u8, String> {
    match count {
        1..=3 => Ok(count),
        _ => Err("Quantidade de providers por tela inválida para o Turing".into()),
    }
}

fn normalize_turing_text_scale(scale: &str) -> Result<String, String> {
    match scale.trim().to_ascii_lowercase().as_str() {
        "normal" | "large" | "xlarge" => Ok(scale.trim().to_ascii_lowercase()),
        _ => Err("Tamanho de texto inválido para o Turing".into()),
    }
}

fn normalize_turing_page_seconds(seconds: u8) -> Result<u8, String> {
    match seconds {
        0 | 5 | 8 | 12 | 20 => Ok(seconds),
        _ => Err("Intervalo de troca de página inválido para o Turing".into()),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LookPreferences {
    show_header: bool,
    ui_scale: f64,
    border_glow: String,
    text_font: String,
    title_font: String,
}

const UI_SCALES: [f64; 5] = [0.8, 0.9, 1.0, 1.1, 1.2];

fn normalize_credit_display_mode(mode: &str) -> Result<String, String> {
    match mode {
        "credits" | "api_cost" | "both" => Ok(mode.into()),
        _ => Err("Modo de exibição de créditos e API inválido".into()),
    }
}

fn normalize_ui_scale(scale: f64) -> Result<f64, String> {
    UI_SCALES
        .iter()
        .copied()
        .find(|allowed| (allowed - scale).abs() < 0.001)
        .ok_or_else(|| "Escala inválida".into())
}

fn normalize_weather_unit(unit: &str) -> Result<String, String> {
    match unit {
        "c" | "f" => Ok(unit.into()),
        _ => Err("Unidade de temperatura inválida".into()),
    }
}

fn normalize_border_glow(glow: &str) -> Result<String, String> {
    match glow {
        "none" | "soft" | "normal" => Ok(glow.into()),
        _ => Err("Brilho das bordas inválido".into()),
    }
}

fn normalize_text_font(font: &str) -> Result<String, String> {
    match font {
        "roboto" | "jetbrains" | "system" => Ok(font.into()),
        _ => Err("Fonte do texto inválida".into()),
    }
}

fn normalize_title_font(font: &str) -> Result<String, String> {
    match font {
        "exo2" | "roboto" | "jetbrains" => Ok(font.into()),
        _ => Err("Fonte dos títulos inválida".into()),
    }
}

fn normalize_scene_mode(mode: &str) -> Result<String, String> {
    match mode {
        "loft" | "retro" | "cards" => Ok(mode.into()),
        _ => Err("Visual do painel inválido".into()),
    }
}

fn normalize_background_mode(mode: &str) -> Result<String, String> {
    match mode {
        "dynamic" | "night" => Ok(mode.into()),
        _ => Err("Plano de fundo inválido".into()),
    }
}

fn normalize_refresh_interval(seconds: u8) -> Result<u8, String> {
    if matches!(seconds, 15 | 30 | 60) {
        Ok(seconds)
    } else {
        Err("Intervalo de atualização inválido".into())
    }
}

fn normalize_dock_edge(edge: &str) -> Result<String, String> {
    match edge.trim().to_ascii_lowercase().as_str() {
        "left" | "right" | "top" | "bottom" => Ok(edge.trim().to_ascii_lowercase()),
        _ => Err("Escolha uma borda válida para a barra lateral".into()),
    }
}

/// Position along the edge as a share of the work area; unset or invalid values fall back to the centre.
fn normalize_dock_offset(offset: f64) -> f64 {
    if !offset.is_finite() || offset <= 0.0 {
        0.5
    } else {
        offset.clamp(0.02, 0.98)
    }
}

fn normalize_dock_style(style: &str) -> Result<String, String> {
    match style.trim().to_ascii_lowercase().as_str() {
        "notch" | "classic" => Ok(style.trim().to_ascii_lowercase()),
        _ => Err("Escolha um estilo válido para a barra lateral".into()),
    }
}

fn normalize_provider_order(order: Vec<String>) -> Result<Vec<String>, String> {
    let order = order
        .into_iter()
        .map(|id| id.trim().to_ascii_lowercase())
        .collect::<Vec<_>>();
    let unique = order.iter().collect::<std::collections::HashSet<_>>();
    if order.len() != PROVIDER_ORDER.len()
        || unique.len() != PROVIDER_ORDER.len()
        || order
            .iter()
            .any(|id| !PROVIDER_ORDER.contains(&id.as_str()))
    {
        return Err("A ordem deve conter cada um dos seis providers uma única vez".into());
    }
    Ok(order)
}

fn normalize_visible_providers(visible: Vec<String>) -> Result<Vec<String>, String> {
    let mut normalized = Vec::new();
    for id in visible.into_iter().map(|id| id.trim().to_ascii_lowercase()) {
        if !PROVIDER_ORDER.contains(&id.as_str()) {
            return Err(
                "A lista de providers visíveis contém um identificador desconhecido".into(),
            );
        }
        if !normalized.contains(&id) {
            normalized.push(id);
        }
    }
    Ok(normalized)
}

#[tauri::command]
fn local_profile() -> LocalProfile {
    LocalProfile {
        profile: "opensource-dev",
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrayGaugeInput {
    accent: String,
    remaining: Option<f64>,
    state: String,
    density: String,
    /// The balance is the last known one, not a current reading.
    #[serde(default)]
    stale: bool,
}

const STALE_GAUGE_RGB: (u8, u8, u8) = (104, 110, 150);
/// `NOTIFYICONDATAW.szTip` holds 128 UTF-16 units including the terminator, which the tray
/// library does not add when the text fills the buffer.
const TRAY_TOOLTIP_LIMIT: usize = 127;

fn fit_tray_tooltip(text: &str) -> String {
    let mut units = 0;
    text.chars()
        .take_while(|character| {
            units += character.len_utf16();
            units <= TRAY_TOOLTIP_LIMIT
        })
        .collect()
}

#[derive(Default)]
struct TrayIconCacheState(Mutex<String>);

fn parse_color_rgb(input: &str) -> (u8, u8, u8) {
    let trimmed = input.trim();
    if let Some(hex) = trimmed.strip_prefix('#') {
        if hex.len() == 6 {
            if let (Ok(r), Ok(g), Ok(b)) = (
                u8::from_str_radix(&hex[0..2], 16),
                u8::from_str_radix(&hex[2..4], 16),
                u8::from_str_radix(&hex[4..6], 16),
            ) {
                return (r, g, b);
            }
        }
    }
    if let Some(inner) = trimmed
        .strip_prefix("rgb(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let parts: Vec<_> = inner
            .split(',')
            .filter_map(|p| p.trim().parse::<u8>().ok())
            .collect();
        if parts.len() == 3 {
            return (parts[0], parts[1], parts[2]);
        }
    }
    (104, 110, 150)
}

fn mix_rgb(a: (u8, u8, u8), b: (u8, u8, u8), weight_b: f64) -> (u8, u8, u8) {
    let w = weight_b.clamp(0.0, 1.0);
    let mix = |ca: u8, cb: u8| -> u8 {
        ((f64::from(ca) * (1.0 - w) + f64::from(cb) * w).round() as i32).clamp(0, 255) as u8
    };
    (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

fn point_in_rounded_rect(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> bool {
    if px < x || py < y || px >= x + w || py >= y + h {
        return false;
    }
    let radius = r.max(0.0).min(w / 2.0).min(h / 2.0);
    let cx = if px < x + radius {
        x + radius
    } else if px > x + w - radius {
        x + w - radius
    } else {
        return true;
    };
    let cy = if py < y + radius {
        y + radius
    } else if py > y + h - radius {
        y + h - radius
    } else {
        return true;
    };
    let dx = px - cx;
    let dy = py - cy;
    dx * dx + dy * dy <= radius * radius
}

/// Renders the QuotaDesk tray badge (dark rounded tile, light border, vertical quota gauges) as RGBA bytes.
fn render_tray_icon_rgba(size: u32, gauges: &[TrayGaugeInput]) -> Vec<u8> {
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    let border = (size / 16).max(1) as f32;
    let radius = if size <= 32 {
        (size / 6).max(2) as f32
    } else {
        s / 5.0
    };
    let inner_radius = (radius - border).max(1.0);
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            if !point_in_rounded_rect(px, py, 0.0, 0.0, s, s, radius) {
                continue;
            }
            let inside = point_in_rounded_rect(
                px,
                py,
                border,
                border,
                s - 2.0 * border,
                s - 2.0 * border,
                inner_radius,
            );
            let idx = ((y * size + x) * 4) as usize;
            let (r, g, b) = if inside {
                (10, 12, 20)
            } else {
                (236, 239, 246)
            };
            pixels[idx..idx + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }

    let fallback = [
        TrayGaugeInput {
            accent: "#249eff".into(),
            remaining: Some(100.0),
            state: "idle".into(),
            density: "full".into(),
            stale: false,
        },
        TrayGaugeInput {
            accent: "#ff6b16".into(),
            remaining: Some(100.0),
            state: "idle".into(),
            density: "full".into(),
            stale: false,
        },
    ];
    let list = if gauges.is_empty() {
        &fallback[..]
    } else {
        gauges
    };
    let count = list.len().max(1) as u32;
    let pad = (size / 16).max(1) + (size / 8).max(1);
    let inner = size.saturating_sub(2 * pad).max(1);
    let mut gap = if count >= 4 && size <= 32 {
        (size / 14).max(1)
    } else {
        (size / 10).max(1)
    };
    let mut bar_w_signed = (inner as i32 - gap as i32 * (count as i32 - 1)) / count as i32;
    if bar_w_signed < 2 {
        gap = 1;
        bar_w_signed = ((inner as i32 - (count as i32 - 1)) / count as i32).max(1);
    }
    let bar_w = bar_w_signed as u32;
    let total_w = bar_w * count + gap * (count - 1);
    let x0 = (size.saturating_sub(total_w)) / 2;
    let top = pad;
    let height = inner;
    let track_alpha = if size <= 32 {
        70.0 / 255.0
    } else {
        60.0 / 255.0
    };

    let mut put_rect = |rx: u32, ry: u32, rw: u32, rh: u32, rgb: (u8, u8, u8)| {
        for y in ry..(ry + rh).min(size) {
            for x in rx..(rx + rw).min(size) {
                let idx = ((y * size + x) * 4) as usize;
                if pixels[idx + 3] == 0 {
                    continue;
                }
                pixels[idx..idx + 4].copy_from_slice(&[rgb.0, rgb.1, rgb.2, 255]);
            }
        }
    };

    for (i, gauge) in list.iter().enumerate() {
        let bx = x0 + i as u32 * (bar_w + gap);
        let accent = parse_color_rgb(&gauge.accent);
        let track_rgb = mix_rgb((10, 12, 20), accent, track_alpha);
        put_rect(bx, top, bar_w, height, track_rgb);

        if gauge.density == "state" {
            let state_rgb = match gauge.state.as_str() {
                "working" => (60, 255, 170),
                "waiting" => (255, 190, 70),
                "idle" => (150, 85, 255),
                _ => (104, 110, 150),
            };
            let marker_h = if size <= 32 { 3 } else { 4 };
            put_rect(bx, top, bar_w, marker_h.min(height), state_rgb);
        } else if gauge.density != "icon" {
            if let Some(remaining) = gauge.remaining.filter(|v| v.is_finite()) {
                let clamped = remaining.clamp(0.0, 100.0);
                let mut h = ((height as f64 * clamped / 100.0).round() as u32).min(height);
                if clamped > 0.0 {
                    h = h.max(1);
                }
                if h > 0 {
                    let base = if gauge.stale {
                        STALE_GAUGE_RGB
                    } else if clamped <= 10.0 {
                        (255, 72, 110)
                    } else {
                        accent
                    };
                    let top_rgb = mix_rgb(base, (255, 255, 255), 0.30);
                    let bottom_rgb = mix_rgb(base, (0, 0, 0), 0.10);
                    let fill_top = top + height - h;
                    for dy in 0..h {
                        let t = if height <= 1 {
                            0.0
                        } else {
                            (height - h + dy) as f64 / (height - 1) as f64
                        };
                        let rgb = mix_rgb(top_rgb, bottom_rgb, t);
                        put_rect(bx, fill_top + dy, bar_w, 1, rgb);
                    }
                }
            }
        }
    }
    pixels
}

#[tauri::command]
fn set_tray_gauges(
    gauges: Vec<TrayGaugeInput>,
    tooltip: Option<String>,
    tray: tauri::State<'_, tauri::tray::TrayIcon>,
    cache: tauri::State<'_, TrayIconCacheState>,
) -> Result<(), String> {
    let key = format!(
        "{}|{}",
        gauges
            .iter()
            .map(|g| format!(
                "{}:{}:{}:{}:{}",
                g.accent,
                g.remaining.map(|v| format!("{v:.0}")).unwrap_or_default(),
                g.state,
                g.density,
                g.stale
            ))
            .collect::<Vec<_>>()
            .join(";"),
        tooltip.as_deref().unwrap_or("")
    );
    let mut last = cache
        .0
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if *last == key {
        return Ok(());
    }
    // Remembered only once Windows took both, or a momentary failure would freeze the icon.
    last.clear();
    let rgba = render_tray_icon_rgba(32, &gauges);
    tray.set_icon(Some(tauri::image::Image::new_owned(rgba, 32, 32)))
        .map_err(|_| "Não foi possível atualizar o ícone da bandeja".to_owned())?;
    if let Some(tip) = tooltip {
        tray.set_tooltip(Some(fit_tray_tooltip(&tip)))
            .map_err(|_| "Não foi possível atualizar a dica da bandeja".to_owned())?;
    }
    *last = key;
    Ok(())
}

#[derive(Serialize)]
struct AppBuildInfo {
    version: &'static str,
    target: &'static str,
    build_epoch: &'static str,
    commit: Option<&'static str>,
    channel: Option<&'static str>,
    startup_setting_available: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DockMonitorOption {
    id: String,
    label: String,
}

fn is_main_panel_window(label: &str) -> bool {
    label == "main"
}

fn dock_monitor_id(monitor: &tauri::Monitor) -> String {
    if let Some(name) = monitor.name() {
        return name.clone();
    }
    let position = monitor.position();
    let size = monitor.size();
    format!(
        "{}x{}@{},{}",
        size.width, size.height, position.x, position.y
    )
}

#[tauri::command]
fn edge_dock_monitors(window: WebviewWindow) -> Result<Vec<DockMonitorOption>, String> {
    window
        .available_monitors()
        .map_err(|_| "Não foi possível listar os monitores disponíveis".to_owned())
        .map(|monitors| {
            monitors
                .iter()
                .enumerate()
                .map(|(index, monitor)| {
                    let size = monitor.size();
                    let label = monitor
                        .name()
                        .cloned()
                        .unwrap_or_else(|| format!("Monitor {}", index + 1));
                    DockMonitorOption {
                        id: dock_monitor_id(monitor),
                        label: format!("{} · {} × {}", label, size.width, size.height),
                    }
                })
                .collect()
        })
}

fn dock_bounds(
    monitor: &tauri::Monitor,
    preferences: &WindowPreferences,
    expanded: bool,
) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    let area = monitor.work_area();
    let x = area.position.x;
    let y = area.position.y;
    let work_width = area.size.width;
    let work_height = area.size.height;
    let horizontal = matches!(preferences.dock_edge.as_str(), "top" | "bottom");
    let thickness = if expanded {
        if preferences.dock_style == "classic" {
            220
        } else {
            88
        }
    } else {
        10
    };
    let extent = if horizontal {
        (work_width.min(720) as i32).max(260)
    } else {
        (work_height.min(640) as i32).max(260)
    };
    let (width, height) = if horizontal {
        (extent as u32, thickness as u32)
    } else {
        (thickness as u32, extent as u32)
    };
    let left = match preferences.dock_edge.as_str() {
        "left" => x,
        "right" => x + work_width as i32 - width as i32,
        _ => x + (work_width as i32 - width as i32) / 2,
    };
    let top = match preferences.dock_edge.as_str() {
        "top" => y,
        "bottom" => y + work_height as i32 - height as i32,
        _ => y + (work_height as i32 - height as i32) / 2,
    };
    (
        PhysicalPosition::new(left, top),
        PhysicalSize::new(width, height),
    )
}

// Minimal ("notch") dock, in logical pixels, matching legacy WinForms `NotchForm.cs`:
// 72 px body (10 px slim when collapsed), 14 px concave ears, 12 px outer padding, 78 px per tool.
// Keep in step with `dock.js`.
const NOTCH_PAD: f64 = 12.0;
const NOTCH_EAR: f64 = 14.0;
const NOTCH_SLIM: f64 = 10.0;
const NOTCH_THICK: f64 = 72.0;
const NOTCH_CELL: f64 = 78.0;

/// Logical (thickness out of the edge, length along it) of the minimal dock without its card.
fn notch_size(preferences: &WindowPreferences, expanded: bool) -> (f64, f64) {
    let count = preferences.visible_providers.len().max(1) as f64;
    let length = NOTCH_PAD * 2.0 + NOTCH_CELL * count;
    if expanded {
        (NOTCH_THICK, length + NOTCH_EAR * 2.0)
    } else {
        (NOTCH_SLIM, length)
    }
}

#[derive(Clone)]
struct CachedDockMonitor {
    monitor_pref: Option<String>,
    checked_at: Instant,
    work_area: tauri::PhysicalRect<i32, u32>,
    scale_factor: f64,
}

#[derive(Default)]
struct DockLayoutCache(Mutex<DockLayoutState>);

#[derive(Default)]
struct DockLayoutState {
    monitor: Option<CachedDockMonitor>,
    last_rect: Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>,
}

impl DockLayoutCache {
    fn invalidate(&self) {
        let mut state = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.monitor = None;
        state.last_rect = None;
    }

    fn monitor_geometry(
        &self,
        main: &WebviewWindow,
        preferences: &WindowPreferences,
    ) -> Result<(tauri::PhysicalRect<i32, u32>, f64), String> {
        {
            let state = self
                .0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(cached) = state.monitor.as_ref() {
                if cached.monitor_pref == preferences.dock_monitor
                    && cached.checked_at.elapsed() < std::time::Duration::from_secs(5)
                {
                    return Ok((cached.work_area, cached.scale_factor));
                }
            }
        }
        let monitor = preferred_dock_monitor(main, preferences)?;
        let work_area = *monitor.work_area();
        let scale_factor = monitor.scale_factor();
        let mut state = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.monitor = Some(CachedDockMonitor {
            monitor_pref: preferences.dock_monitor.clone(),
            checked_at: Instant::now(),
            work_area,
            scale_factor,
        });
        Ok((work_area, scale_factor))
    }

    fn apply_rect(
        &self,
        window: &WebviewWindow,
        position: PhysicalPosition<i32>,
        size: PhysicalSize<u32>,
    ) -> Result<(), String> {
        let mut state = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((prev_pos, prev_size)) = state.last_rect {
            if prev_pos == position && prev_size == size {
                return Ok(());
            }
            if prev_size != size {
                window
                    .set_size(size)
                    .map_err(|_| "Não foi possível redimensionar a barra lateral".to_owned())?;
            }
            if prev_pos != position {
                window
                    .set_position(position)
                    .map_err(|_| "Não foi possível posicionar a barra lateral".to_owned())?;
            }
        } else {
            window
                .set_size(size)
                .map_err(|_| "Não foi possível redimensionar a barra lateral".to_owned())?;
            window
                .set_position(position)
                .map_err(|_| "Não foi possível posicionar a barra lateral".to_owned())?;
        }
        state.last_rect = Some((position, size));
        Ok(())
    }
}

/// Window rectangle for a dock of the given logical size against `edge`, centred along it.
fn dock_rect_from_area(
    area: &tauri::PhysicalRect<i32, u32>,
    scale: f64,
    edge: &str,
    _offset: f64,
    cross: f64,
    main: f64,
) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    let (area_x, area_y) = (area.position.x, area.position.y);
    let (area_w, area_h) = (area.size.width as i32, area.size.height as i32);
    let horizontal = matches!(edge, "top" | "bottom");
    let (logical_w, logical_h) = if horizontal {
        (main, cross)
    } else {
        (cross, main)
    };
    let width = ((logical_w * scale).round() as i32).clamp(1, area_w.max(1));
    let height = ((logical_h * scale).round() as i32).clamp(1, area_h.max(1));
    let along = |start: i32, length: i32, size: i32| {
        let centre = start + length / 2;
        (centre - size / 2).clamp(start, start + (length - size).max(0))
    };
    let (left, top) = match edge {
        "left" => (area_x, along(area_y, area_h, height)),
        "top" => (along(area_x, area_w, width), area_y),
        "bottom" => (along(area_x, area_w, width), area_y + area_h - height),
        _ => (area_x + area_w - width, along(area_y, area_h, height)),
    };
    (
        PhysicalPosition::new(left, top),
        PhysicalSize::new(width as u32, height as u32),
    )
}

fn dock_rect(
    monitor: &tauri::Monitor,
    edge: &str,
    offset: f64,
    cross: f64,
    main: f64,
) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    dock_rect_from_area(
        monitor.work_area(),
        monitor.scale_factor(),
        edge,
        offset,
        cross,
        main,
    )
}

fn preferred_dock_monitor(
    main: &WebviewWindow,
    preferences: &WindowPreferences,
) -> Result<tauri::Monitor, String> {
    let monitors = main
        .available_monitors()
        .map_err(|_| "Não foi possível consultar os monitores disponíveis".to_owned())?;
    let primary = main.primary_monitor().ok().flatten();
    monitors
        .iter()
        .find(|monitor| {
            preferences.dock_monitor.as_deref() == Some(dock_monitor_id(monitor).as_str())
        })
        .or_else(|| {
            primary.as_ref().and_then(|primary| {
                monitors
                    .iter()
                    .find(|monitor| dock_monitor_id(monitor) == dock_monitor_id(primary))
            })
        })
        .or_else(|| monitors.first())
        .cloned()
        .ok_or_else(|| "Nenhum monitor disponível para posicionar a barra".to_owned())
}

fn place_edge_dock(
    dock: &WebviewWindow,
    main: &WebviewWindow,
    preferences: &WindowPreferences,
    expanded: bool,
) -> Result<(), String> {
    let monitor = preferred_dock_monitor(main, preferences)?;
    let monitor = &monitor;
    let open = expanded || preferences.dock_pinned;
    let (position, size) = if preferences.dock_style == "notch" {
        let (cross, along) = notch_size(preferences, open);
        dock_rect(
            monitor,
            &preferences.dock_edge,
            preferences.dock_offset,
            cross,
            along,
        )
    } else {
        dock_bounds(monitor, preferences, open)
    };
    dock.set_size(size)
        .map_err(|_| "Não foi possível redimensionar a barra lateral".to_owned())?;
    dock.set_position(position)
        .map_err(|_| "Não foi possível posicionar a barra lateral".to_owned())
}

#[tauri::command]
async fn set_edge_dock_settings(
    enabled: bool,
    pinned: bool,
    edge: String,
    monitor: Option<String>,
    style: String,
    app: tauri::AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<WindowPreferences, String> {
    let edge = normalize_dock_edge(&edge)?;
    let style = normalize_dock_style(&style)?;
    let monitor_ids = window
        .available_monitors()
        .map_err(|_| "Não foi possível consultar os monitores disponíveis".to_owned())?
        .iter()
        .map(dock_monitor_id)
        .collect::<Vec<_>>();
    let monitor = monitor.filter(|id| monitor_ids.contains(id));
    let mut candidate = state.snapshot();
    candidate.dock_enabled = enabled;
    candidate.dock_pinned = pinned;
    candidate.dock_edge = edge.clone();
    candidate.dock_monitor = monitor.clone();
    candidate.dock_style = style.clone();

    if enabled {
        if let Some(dock) = app.get_webview_window("edge-dock") {
            place_edge_dock(&dock, &window, &candidate, pinned)?;
        } else {
            create_edge_dock(&app, &window, &candidate)?;
        }
    } else if let Some(dock) = app.get_webview_window("edge-dock") {
        dock.close()
            .map_err(|_| "Não foi possível fechar a barra lateral".to_owned())?;
    }
    state.remember_dock_settings(enabled, pinned, edge, monitor, style)?;
    if let Some(dock) = app.get_webview_window("edge-dock") {
        let _ = dock.emit("quotadesk:dock-refresh", ());
    }
    app.state::<DockLayoutCache>().invalidate();
    Ok(state.snapshot())
}

#[tauri::command]
async fn edge_dock_set_expanded(
    expanded: bool,
    app: tauri::AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, WindowPreferencesState>,
    cache: tauri::State<'_, DockLayoutCache>,
) -> Result<(), String> {
    if window.label() != "edge-dock" {
        return Err("Operação não autorizada".into());
    }
    let main = app
        .get_webview_window("main")
        .ok_or_else(|| "Janela principal do QuotaDesk indisponível".to_owned())?;
    let preferences = state.snapshot();
    if preferences.dock_style == "notch" {
        let open = expanded || preferences.dock_pinned;
        let (cross, along) = notch_size(&preferences, open);
        let (area, scale) = cache.monitor_geometry(&main, &preferences)?;
        let (position, size) = dock_rect_from_area(
            &area,
            scale,
            &preferences.dock_edge,
            preferences.dock_offset,
            cross,
            along,
        );
        cache.apply_rect(&window, position, size)
    } else {
        cache.invalidate();
        place_edge_dock(&window, &main, &preferences, expanded)
    }
}

#[tauri::command]
fn edge_dock_set_pinned(
    pinned: bool,
    app: tauri::AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, WindowPreferencesState>,
    cache: tauri::State<'_, DockLayoutCache>,
) -> Result<bool, String> {
    state.remember_dock_pinned(pinned)?;
    cache.invalidate();
    let main = app
        .get_webview_window("main")
        .ok_or_else(|| "Janela principal do QuotaDesk indisponível".to_owned())?;
    place_edge_dock(&window, &main, &state.snapshot(), pinned)?;
    Ok(pinned)
}

/// The minimal dock asks for room for its hover bubble; size is logical and capped to sane bounds.
#[tauri::command]
async fn edge_dock_set_layout(
    cross: f64,
    along: f64,
    app: tauri::AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, WindowPreferencesState>,
    cache: tauri::State<'_, DockLayoutCache>,
) -> Result<(), String> {
    if window.label() != "edge-dock" {
        return Err("Operação não autorizada".into());
    }
    if !cross.is_finite() || !along.is_finite() {
        return Err("Tamanho inválido para a barra".into());
    }
    let main = app
        .get_webview_window("main")
        .ok_or_else(|| "Janela principal do QuotaDesk indisponível".to_owned())?;
    let preferences = state.snapshot();
    let (area, scale) = cache.monitor_geometry(&main, &preferences)?;
    let (position, size) = dock_rect_from_area(
        &area,
        scale,
        &preferences.dock_edge,
        preferences.dock_offset,
        cross.clamp(NOTCH_SLIM, 900.0),
        along.clamp(40.0, 1600.0),
    );
    cache.apply_rect(&window, position, size)
}

/// Where the pointer grabbed the dock, in physical pixels from the window corner, while dragging.
#[derive(Default)]
struct DockDrag(Mutex<Option<(f64, f64)>>);

#[tauri::command]
fn edge_dock_drag_start(
    window: WebviewWindow,
    drag: tauri::State<'_, DockDrag>,
) -> Result<(), String> {
    let cursor = window
        .cursor_position()
        .map_err(|error| error.to_string())?;
    let origin = window.outer_position().map_err(|error| error.to_string())?;
    *drag
        .0
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((
        cursor.x - f64::from(origin.x),
        cursor.y - f64::from(origin.y),
    ));
    Ok(())
}

#[tauri::command]
fn edge_dock_drag_move(
    window: WebviewWindow,
    drag: tauri::State<'_, DockDrag>,
) -> Result<(), String> {
    let Some((grab_x, grab_y)) = *drag
        .0
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
    else {
        return Ok(());
    };
    let cursor = window
        .cursor_position()
        .map_err(|error| error.to_string())?;
    window
        .set_position(PhysicalPosition::new(
            (cursor.x - grab_x).round() as i32,
            (cursor.y - grab_y).round() as i32,
        ))
        .map_err(|error| error.to_string())
}

/// Nearest work-area edge to a point; the dock always stays centred on that edge.
fn snap_to_edge(area: &tauri::PhysicalRect<i32, u32>, x: f64, y: f64) -> (&'static str, f64) {
    let left = f64::from(area.position.x);
    let top = f64::from(area.position.y);
    let width = f64::from(area.size.width.max(1));
    let height = f64::from(area.size.height.max(1));
    let distances = [
        ("left", (x - left).abs()),
        ("right", (left + width - x).abs()),
        ("top", (y - top).abs()),
        ("bottom", (top + height - y).abs()),
    ];
    let edge = distances
        .iter()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(edge, _)| *edge)
        .unwrap_or("right");
    (edge, 0.5)
}

/// Drop: snap to the nearest edge of the monitor under the pointer and remember the spot along it.
#[tauri::command]
fn edge_dock_drag_end(
    app: tauri::AppHandle,
    window: WebviewWindow,
    drag: tauri::State<'_, DockDrag>,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<WindowPreferences, String> {
    let grabbed = drag
        .0
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take();
    let main = app
        .get_webview_window("main")
        .ok_or_else(|| "Janela principal do QuotaDesk indisponível".to_owned())?;
    if grabbed.is_some() {
        let cursor = window
            .cursor_position()
            .map_err(|error| error.to_string())?;
        let monitors = main
            .available_monitors()
            .map_err(|_| "Não foi possível consultar os monitores disponíveis".to_owned())?;
        let under = monitors.iter().find(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            cursor.x >= f64::from(position.x)
                && cursor.x < f64::from(position.x) + f64::from(size.width)
                && cursor.y >= f64::from(position.y)
                && cursor.y < f64::from(position.y) + f64::from(size.height)
        });
        if let Some(monitor) = under {
            let (edge, offset) = snap_to_edge(monitor.work_area(), cursor.x, cursor.y);
            state.remember_dock_placement(edge, Some(dock_monitor_id(monitor)), offset)?;
        }
    }
    let preferences = state.snapshot();
    app.state::<DockLayoutCache>().invalidate();
    place_edge_dock(&window, &main, &preferences, true)?;
    let _ = main.emit("quotadesk:dock-changed", ());
    Ok(preferences)
}

/// Right click on the dock: a small native menu with the dock's own options.
#[tauri::command]
fn edge_dock_context_menu(
    app: tauri::AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<(), String> {
    let preferences = state.snapshot();
    let error = |_| "Não foi possível abrir o menu da barra".to_owned();
    let pin = CheckMenuItem::with_id(
        &app,
        "dock-pin",
        "Manter a barra aberta",
        true,
        preferences.dock_pinned,
        None::<&str>,
    )
    .map_err(error)?;
    let open =
        MenuItem::with_id(&app, "dock-open", "Abrir painel", true, None::<&str>).map_err(error)?;
    let style_label = if preferences.dock_style == "notch" {
        "Usar a barra expandida"
    } else {
        "Usar a barra minimalista"
    };
    let style =
        MenuItem::with_id(&app, "dock-style", style_label, true, None::<&str>).map_err(error)?;
    let center = MenuItem::with_id(
        &app,
        "dock-center",
        "Centralizar na borda",
        true,
        None::<&str>,
    )
    .map_err(error)?;
    let off = MenuItem::with_id(&app, "dock-off", "Desligar a barra", true, None::<&str>)
        .map_err(error)?;
    let separator = PredefinedMenuItem::separator(&app).map_err(error)?;
    let menu =
        Menu::with_items(&app, &[&pin, &open, &style, &center, &separator, &off]).map_err(error)?;
    window.popup_menu(&menu).map_err(error)
}

/// Applies a choice from the dock's right-click menu.
fn handle_dock_menu(app: &tauri::AppHandle, id: &str) {
    let (Some(main), Some(dock)) = (
        app.get_webview_window("main"),
        app.get_webview_window("edge-dock"),
    ) else {
        return;
    };
    let state = app.state::<WindowPreferencesState>();
    let current = state.snapshot();
    let result = match id {
        "dock-pin" => state.remember_dock_pinned(!current.dock_pinned),
        "dock-open" => {
            show_panel(&main);
            return;
        }
        "dock-style" => state.remember_dock_style(if current.dock_style == "notch" {
            "classic"
        } else {
            "notch"
        }),
        "dock-center" => {
            state.remember_dock_placement(&current.dock_edge, current.dock_monitor.clone(), 0.5)
        }
        "dock-off" => {
            if state.remember_dock_enabled(false).is_ok() {
                let _ = dock.close();
                let _ = main.emit("quotadesk:dock-changed", ());
            }
            return;
        }
        _ => return,
    };
    if result.is_ok() {
        let preferences = state.snapshot();
        app.state::<DockLayoutCache>().invalidate();
        let _ = place_edge_dock(&dock, &main, &preferences, false);
        let _ = dock.emit("quotadesk:dock-refresh", ());
        let _ = main.emit("quotadesk:dock-changed", ());
    }
}

#[tauri::command]
fn edge_dock_open_panel(app: tauri::AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "Janela principal do QuotaDesk indisponível".to_owned())?;
    show_panel(&window);
    Ok(())
}

fn create_edge_dock(
    app: &tauri::AppHandle,
    main: &WebviewWindow,
    preferences: &WindowPreferences,
) -> Result<WebviewWindow, String> {
    let dock = WebviewWindowBuilder::new(app, "edge-dock", WebviewUrl::App("dock.html".into()))
        .title("QuotaDesk · Barra lateral")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focusable(false)
        .visible(false)
        .inner_size(10.0, 300.0)
        .build()
        .map_err(|_| "Não foi possível criar a janela opcional da barra lateral".to_owned())?;
    place_edge_dock(&dock, main, preferences, preferences.dock_pinned)?;
    dock.show()
        .map_err(|_| "Não foi possível mostrar a barra lateral".to_owned())?;
    Ok(dock)
}

#[tauri::command]
fn app_build_info() -> AppBuildInfo {
    AppBuildInfo {
        version: env!("CARGO_PKG_VERSION"),
        target: match (std::env::consts::OS, std::env::consts::ARCH) {
            ("windows", "x86_64") => "Windows x64",
            ("windows", "aarch64") => "Windows ARM64",
            ("macos", "x86_64") => "macOS Intel",
            ("macos", "aarch64") => "macOS Apple Silicon",
            ("linux", "x86_64") => "Linux x64",
            ("linux", "aarch64") => "Linux ARM64",
            ("windows", _) => "Windows",
            ("macos", _) => "macOS",
            ("linux", _) => "Linux",
            _ => "Outro",
        },
        build_epoch: env!("QDESK_BUILD_EPOCH"),
        commit: non_empty_option(env!("QDESK_COMMIT")),
        channel: non_empty_option(env!("QDESK_CHANNEL")),
        startup_setting_available: cfg!(all(
            windows,
            not(debug_assertions),
            feature = "windows-autostart"
        )),
    }
}

fn non_empty_option(value: &'static str) -> Option<&'static str> {
    (!value.is_empty()).then_some(value)
}

#[tauri::command]
async fn provider_statuses(app: tauri::AppHandle, force: bool) -> Result<ProviderStatuses, String> {
    let app_for_worker = app.clone();
    let force_for_worker = force;
    tauri::async_runtime::spawn_blocking(move || {
        let figma = app_for_worker.state::<figma::FigmaHealthCache>();
        let claude_hooks = app_for_worker.state::<claude_hooks::ClaudeHooks>();
        let database = app_for_worker.state::<connections::LocalDatabase>();
        let mcp_cache = app_for_worker.state::<mcp::McpQuotaCache>();
        let force = force_for_worker;
        let now = std::time::SystemTime::now();
        let codex = codex_status(now);
        let claude_sub_enabled = database.has_enabled_connection("claude", "subscription");
        let claude_api_enabled = database.has_enabled_connection("claude", "api");
        let claude_snapshot = if claude_sub_enabled {
            claude::cached_plan_history(force)
        } else {
            codex::QuotaSnapshot::default()
        };
        let claude = claude_status(
            claude_sub_enabled || claude_api_enabled,
            claude_snapshot,
            claude_hooks.activity(now),
        );
        let (openrouter_state, openrouter_detail) =
            mcp_cache.connection_status(&database, "openrouter");
        let providers = vec![
            codex,
            claude,
            ProviderStatus {
                id: "magnific",
                name: "Magnific",
                state: "unknown",
                detail: "Integração pausada".into(),
                source: "Consulta indisponível".into(),
                updated_at: None,
            },
            ProviderStatus {
                id: "openrouter",
                name: "OpenRouter",
                state: openrouter_state,
                detail: openrouter_detail,
                source: "MCP OAuth · get-credits".into(),
                updated_at: None,
            },
        ];
        let mut providers = providers;
        let health = figma.snapshot();
        providers.push(figma_status(health));
        ProviderStatuses {
            providers,
            checked_at: now
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        }
    })
    .await
    .map_err(|_| "Falha ao consultar estados dos provedores".to_owned())
}

#[tauri::command]
async fn refresh_figma_health(
    state: tauri::State<'_, figma::FigmaHealthCache>,
) -> Result<figma::FigmaHealthSnapshot, String> {
    state.refresh_if_due().await;
    Ok(state.snapshot())
}

#[tauri::command]
async fn mcp_quota(
    provider_id: String,
    database: tauri::State<'_, connections::LocalDatabase>,
    cache: tauri::State<'_, mcp::McpQuotaCache>,
    export: tauri::State<'_, std::sync::Arc<quota_export::QuotaExport>>,
) -> Result<codex::QuotaByAccount, String> {
    let request = (provider_id == "openrouter")
        .then(|| export.start(quotadesk_quota_reader::Provider::OpenRouter))
        .flatten();
    let quota = cache.read_provider(&database, &provider_id).await;
    if let Some(request) = request {
        for (connection, snapshot) in &quota.accounts {
            export.balance(&request, connection, snapshot);
        }
    }
    let pid = provider_id.trim().to_ascii_lowercase();
    history::record_snapshot_in_background(&database, &pid, None, &quota.card);
    Ok(quota)
}

#[tauri::command]
async fn connect_provider(
    id: String,
    app: tauri::AppHandle,
    database: tauri::State<'_, connections::LocalDatabase>,
    cache: tauri::State<'_, mcp::McpQuotaCache>,
) -> Result<codex::QuotaSnapshot, String> {
    let connection = database
        .list()?
        .into_iter()
        .find(|connection| connection.id == id)
        .ok_or_else(|| "Conexão local não encontrada".to_owned())?;
    let export = app.state::<std::sync::Arc<quota_export::QuotaExport>>();
    let mut account_change = None;
    let changing = || {
        account_change = Some(
            export.connection_changed(&database, quotadesk_quota_reader::Provider::OpenRouter),
        );
        let _ = app.emit("quotadesk:login-changing", &connection.id);
    };
    let result = cache.connect(&database, &connection, changing).await;
    let changed = account_change.is_some();
    drop(account_change);
    if changed
        && let Some(request) = export.start(quotadesk_quota_reader::Provider::OpenRouter)
        && let Ok(snapshot) = &result
    {
        export.balance(&request, &connection.id, snapshot);
    }
    result
}

#[tauri::command]
async fn usage_history(
    provider_id: String,
    range_hours: u32,
    database: tauri::State<'_, connections::LocalDatabase>,
) -> Result<Vec<history::UsageHistoryPoint>, String> {
    let provider_id = provider_id.trim().to_ascii_lowercase();
    if !PROVIDER_ORDER.contains(&provider_id.as_str())
        && !["cursor", "kimi", "opencode", "figma", "magnific"].contains(&provider_id.as_str())
    {
        return Err("Provider desconhecido".into());
    }
    let hours = range_hours.clamp(1, 24 * 90);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let since = now - (hours as i64) * 3600;
    let database = database.inner().clone();
    // Off the UI thread: the table is shared with the quota recorders.
    tauri::async_runtime::spawn_blocking(move || {
        history::query_history(&database, &provider_id, since, 5000)
    })
    .await
    .map_err(|_| "Falha ao ler o histórico local".to_owned())?
}

#[tauri::command]
async fn codex_token_usage(range_hours: u32) -> Result<codex::CodexTokenUsageReport, String> {
    // The file read can wait on a lock held by Codex; keep it off the UI thread.
    tauri::async_runtime::spawn_blocking(move || codex::read_token_usage_report(range_hours))
        .await
        .map_err(|_| "Falha ao ler os totais locais do Codex".to_owned())?
}

#[tauri::command]
async fn codex_quota(
    force: bool,
    database: tauri::State<'_, connections::LocalDatabase>,
    state: tauri::State<'_, codex::CodexQuotaCache>,
    notifications: tauri::State<'_, renewals::RenewalNotifications>,
) -> Result<codex::QuotaSnapshot, String> {
    let enabled = || database.has_enabled_connection("codex", "subscription");
    let Some(()) = while_enabled(enabled, state.refresh_if_due(force, enabled)).await else {
        return Ok(codex::QuotaSnapshot {
            error: Some("Adicione e ative uma conexão de assinatura do Codex".into()),
            sequence: codex::next_sequence(),
            ..codex::QuotaSnapshot::default()
        });
    };
    let snapshot = state.snapshot();
    let measured = snapshot.without_notice();
    notifications.observe("codex", "Codex", &measured);
    history::record_snapshot_in_background(&database, "codex", None, &measured);
    Ok(snapshot)
}

/// `None` when the connection is off, also if the owner turned it off or removed it during the
/// reading: the result must not bring the balance back.
async fn while_enabled<T>(
    enabled: impl Fn() -> bool,
    reading: impl std::future::Future<Output = T>,
) -> Option<T> {
    if !enabled() {
        return None;
    }
    let result = reading.await;
    enabled().then_some(result)
}

/// Which readings a background tick makes. The visible panel makes its own.
#[derive(Debug, PartialEq)]
struct BackgroundTick {
    /// Local files and the Codex app-server: every second minute.
    quick: bool,
    /// Sources that start a heavier process or use the network: every fifth minute.
    slow: bool,
}

impl BackgroundTick {
    fn new(tick: u64, panel_visible: bool) -> Self {
        // The panel reads everything once as it loads, so the first ticks can wait.
        Self {
            quick: !panel_visible && tick % 2 == 1,
            slow: !panel_visible && tick % 5 == 4,
        }
    }
}

/// Tells the hidden panel to repaint the tray icon from the caches just filled.
fn announce_background_reading(app: &tauri::AppHandle, providers: &[&str]) {
    let _ = app.emit_to("main", "quotadesk:background-reading", providers);
}

/// An unexpected failure in one reading must not end all the following ones.
fn start_background_subscription_polling(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let _ = tauri::async_runtime::spawn(poll_subscriptions(app.clone())).await;
            tokio::time::sleep(quota_export::POLL_INTERVAL).await;
        }
    });
}

async fn poll_subscriptions(app: tauri::AppHandle) {
    let mut interval = tokio::time::interval(quota_export::POLL_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut checks = tokio::time::interval(quota_export::CHECK_INTERVAL);
    checks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    use quotadesk_quota_reader::Provider;
    let mut ticks = 0u64;
    loop {
        let export = app.state::<std::sync::Arc<quota_export::QuotaExport>>();
        tokio::select! {
            _ = interval.tick() => {}
            _ = checks.tick() => {
                export.retry();
                for turn in export.due() {
                    // What the panel has just read does not put this one off.
                    match turn.provider {
                        Provider::Codex => app.state::<codex::CodexQuotaCache>().make_due(),
                        Provider::Antigravity => {
                            app.state::<antigravity::AntigravityQuotaCache>().make_due();
                        }
                        Provider::OpenRouter => app.state::<mcp::McpQuotaCache>().make_due(),
                        // `claude_usage` follows the renewals by itself.
                        Provider::Claude => {}
                    }
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        read_in_background(app, turn.provider, turn.requested).await;
                        drop(turn);
                    });
                }
                continue;
            }
        }
        let panel_visible = app
            .get_webview_window("main")
            .is_some_and(|window| window.is_visible().unwrap_or(true));
        let due = BackgroundTick::new(ticks, panel_visible);
        ticks = ticks.wrapping_add(1);
        // Hidden or not: the page also draws the tray icon.
        panel_watch::check_in_background(&app, false);
        export.poll(&app.state::<connections::LocalDatabase>());
        let visible = app
            .state::<WindowPreferencesState>()
            .snapshot()
            .visible_providers;
        let shows = |id: &str| visible.iter().any(|provider| provider == id);
        for (provider, id, due) in [
            (Provider::Codex, "codex", due.quick),
            (Provider::Claude, "claude", due.quick),
            (Provider::Antigravity, "antigravity", due.slow),
            (Provider::OpenRouter, "openrouter", due.slow),
        ] {
            if due && shows(id) {
                tauri::async_runtime::spawn(read_in_background(app.clone(), provider, false));
            }
        }
    }
}

/// One reading of a provider, for whoever is not looking at its card. When it was `requested`,
/// `claude_usage` does not wait for its own pace either.
pub(crate) async fn read_in_background(
    app: tauri::AppHandle,
    provider: quotadesk_quota_reader::Provider,
    requested: bool,
) {
    use quotadesk_quota_reader::Provider;
    let id = match provider {
        Provider::Codex => {
            let _ = codex_quota(false, app.state(), app.state(), app.state()).await;
            "codex"
        }
        Provider::Claude => {
            let database = app.state::<connections::LocalDatabase>();
            let enabled = || database.has_enabled_connection("claude", "subscription");
            let export = app.state::<std::sync::Arc<quota_export::QuotaExport>>();
            let reading = read_claude_plan(requested, &export);
            if let Some(snapshot) = while_enabled(enabled, reading).await {
                let measured = snapshot.without_notice();
                app.state::<renewals::RenewalNotifications>().observe(
                    "claude",
                    "Claude Code",
                    &measured,
                );
                history::record_snapshot_in_background(&database, "claude", None, &measured);
            }
            "claude"
        }
        Provider::Antigravity => {
            let _ = antigravity_quota(false, app.state(), app.state(), app.state()).await;
            "antigravity"
        }
        Provider::OpenRouter => {
            let _ = mcp_quota("openrouter".into(), app.state(), app.state(), app.state()).await;
            "openrouter"
        }
    };
    announce_background_reading(&app, &[id]);
}

async fn read_claude_plan(force: bool, export: &quota_export::QuotaExport) -> codex::QuotaSnapshot {
    let request = export.start(quotadesk_quota_reader::Provider::Claude);
    let snapshot = claude::plan_history(force).await;
    if let Some(request) = request {
        export.snapshot(request, &snapshot);
    }
    snapshot
}

#[tauri::command]
async fn claude_quota(
    force: bool,
    database: tauri::State<'_, connections::LocalDatabase>,
    api_cost: tauri::State<'_, connections::AnthropicCostCache>,
    export: tauri::State<'_, std::sync::Arc<quota_export::QuotaExport>>,
    notifications: tauri::State<'_, renewals::RenewalNotifications>,
) -> Result<ClaudeQuota, String> {
    let on = |option| database.has_enabled_connection("claude", option);
    let versions = || (claude::version(), api_cost.version());
    let (db, cost_cache, on, export) = (&*database, &*api_cost, &on, &**export);
    let read = |force| async move {
        // The cost comes from the network and may take long; the plan limits are read after it.
        let cost = while_enabled(|| on("api"), cost_cache.read_enabled(db, force)).await;
        let plan = while_enabled(|| on("subscription"), read_claude_plan(force, export)).await;
        (plan, cost)
    };
    let ((plan, cost), sequence) = numbered_reading(force, versions, read).await;
    if plan.is_none() && cost.is_none() {
        let nothing = codex::QuotaSnapshot {
            error: Some("Adicione e ative uma conexão do Claude / Anthropic".into()),
            ..codex::QuotaSnapshot::default()
        };
        return Ok(ClaudeQuota {
            card: nothing,
            ..ClaudeQuota::new(None, None)
        }
        .numbered(sequence));
    }
    if let Some(plan) = &plan {
        notifications.observe("claude", "Claude Code", &plan.without_notice());
    }
    let quota = ClaudeQuota::new(plan, cost.flatten());
    // The plan limits are recorded even when only the cost failed.
    history::record_snapshot_in_background(&database, "claude", None, &quota.card.without_notice());
    Ok(quota.numbered(sequence))
}

/// For an answer made of parts kept in different places. The number is taken between two equal
/// versions, so a higher number never carries an older part: if anything was stored or an
/// account changed in between, the parts are taken again, now from what is kept.
async fn numbered_reading<V: PartialEq, R: std::future::Future>(
    mut force: bool,
    versions: impl Fn() -> V,
    read: impl Fn(bool) -> R,
) -> (R::Output, Option<u64>) {
    loop {
        let before = versions();
        let reading = read(force).await;
        let sequence = codex::next_sequence();
        if before == versions() {
            return (reading, sequence);
        }
        force = false;
    }
}

/// The card joins the plan limits and the API cost. The subscription also goes on its own, so
/// that its account is never called connected because of the cost, nor old because of it.
#[derive(serde::Serialize)]
struct ClaudeQuota {
    #[serde(flatten)]
    card: codex::QuotaSnapshot,
    #[serde(skip_serializing_if = "Option::is_none")]
    subscription: Option<codex::QuotaSnapshot>,
    /// The API accounts, by connection id.
    accounts: std::collections::BTreeMap<String, codex::QuotaSnapshot>,
}

impl ClaudeQuota {
    fn numbered(mut self, sequence: Option<u64>) -> Self {
        self.card.sequence = sequence;
        self
    }

    fn new(plan: Option<codex::QuotaSnapshot>, cost: Option<codex::QuotaByAccount>) -> Self {
        let mut card = plan.clone().unwrap_or_default();
        let mut accounts = std::collections::BTreeMap::new();
        if let Some(codex::QuotaByAccount {
            card: cost,
            accounts: by_account,
        }) = cost
        {
            accounts = by_account;
            card.windows.extend(cost.windows);
            // An old cost makes the card old, dated by it; a current one does not change the
            // date of the plan limits next to it.
            if cost.stale || card.checked_at.is_none() {
                card.checked_at = codex::older(card.checked_at, cost.checked_at);
                card.source_updated_at =
                    codex::older(card.source_updated_at, cost.source_updated_at);
            }
            card.last_attempt_at = card.last_attempt_at.max(cost.last_attempt_at);
            card.stale |= cost.stale;
            if card.error.is_none() {
                card.error = cost.error.map(|error| format!("Custo da API: {error}"));
            }
        }
        Self {
            card,
            subscription: plan,
            accounts,
        }
    }
}

#[tauri::command]
fn claude_pending_sessions(
    hooks: tauri::State<'_, claude_hooks::ClaudeHooks>,
) -> Vec<claude_hooks::PendingSession> {
    hooks.pending_sessions(std::time::SystemTime::now())
}

#[tauri::command]
async fn antigravity_quota(
    force: bool,
    database: tauri::State<'_, connections::LocalDatabase>,
    cache: tauri::State<'_, antigravity::AntigravityQuotaCache>,
    export: tauri::State<'_, std::sync::Arc<quota_export::QuotaExport>>,
) -> Result<antigravity::AntigravitySnapshot, String> {
    let enabled = || database.has_enabled_connection("antigravity", "subscription");
    let request = export.start(quotadesk_quota_reader::Provider::Antigravity);
    let Some(()) = while_enabled(enabled, cache.refresh_if_due(force, enabled)).await else {
        return Ok(antigravity::AntigravitySnapshot {
            quota: codex::QuotaSnapshot {
                error: Some("Adicione e ative uma conexão local do Antigravity".into()),
                sequence: codex::next_sequence(),
                ..codex::QuotaSnapshot::default()
            },
            activity_state: "unknown".into(),
            activity_detail: "Ative a conexão para consultar limites locais".into(),
            source_state: antigravity::SOURCE_DISABLED.into(),
        });
    };
    let snapshot = cache.snapshot();
    if let Some(request) = request {
        export.snapshot(request, &snapshot.quota);
    }
    history::record_snapshot_in_background(&database, "antigravity", None, &snapshot.quota);
    Ok(snapshot)
}

fn claude_status(
    enabled: bool,
    snapshot: codex::QuotaSnapshot,
    activity: claude_hooks::ClaudeActivity,
) -> ProviderStatus {
    let quota_detail = if !enabled {
        "Conexão de assinatura desativada".to_owned()
    } else if snapshot.windows.is_empty() {
        snapshot
            .error
            .unwrap_or_else(|| "Histórico local do Claude sem cotas disponíveis".into())
    } else if snapshot.stale {
        "Amostra local de cota desatualizada".into()
    } else {
        "Cotas de assinatura locais disponíveis".into()
    };
    let checked_at = activity.updated_at.or_else(|| {
        snapshot.checked_at.and_then(|seconds| {
            u64::try_from(seconds)
                .ok()
                .map(|seconds| std::time::UNIX_EPOCH + Duration::from_secs(seconds))
        })
    });
    ProviderStatus {
        id: "claude",
        name: "Claude Code",
        state: activity.state,
        detail: format!("{} · {}", activity.detail, quota_detail),
        source: format!("{} · amostras locais de cota", activity.source),
        updated_at: checked_at.and_then(|time| {
            time.duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|duration| duration.as_secs().to_string())
        }),
    }
}

fn figma_status(health: figma::FigmaHealthSnapshot) -> ProviderStatus {
    ProviderStatus {
        id: "figma",
        name: "Figma Agent",
        state: if health.service_state == "operational" {
            "idle"
        } else {
            "unknown"
        },
        detail: format!("{} · {}", health.label, health.detail),
        source: "Status público global do Figma · não consulta conta ou créditos".into(),
        updated_at: health.checked_at.map(|time| time.to_string()),
    }
}

fn codex_status(now: std::time::SystemTime) -> ProviderStatus {
    let home = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs_home().join(".codex"));
    let sessions = home.join("sessions");
    let files = match recent_session_files(&sessions, now) {
        Ok(files) => files,
        Err(_) => {
            return ProviderStatus {
                id: "codex",
                name: "Codex",
                state: "idle",
                detail: "Nenhuma sessão local encontrada".into(),
                source: "Pasta local de sessões do Codex".into(),
                updated_at: None,
            };
        }
    };

    let mut best: Option<(u64, &'static str, &'static str)> = None;
    for path in files {
        let modified = match path.metadata().and_then(|metadata| metadata.modified()) {
            Ok(time) => time,
            Err(_) => continue,
        };
        let age = now.duration_since(modified).unwrap_or_default();
        let Some(markers) = inspect_codex_tail(&path) else {
            continue;
        };
        let (state, detail) = codex_state(&markers, age);
        let timestamp = modified
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if best
            .as_ref()
            .is_none_or(|(previous, _, _)| timestamp > *previous)
        {
            best = Some((timestamp, state, detail));
        }
    }

    match best {
        Some((timestamp, state, detail)) => ProviderStatus {
            id: "codex",
            name: "Codex",
            state,
            detail: detail.into(),
            source: "Marcadores de eventos nos logs locais · conteúdo não armazenado".into(),
            updated_at: Some(timestamp.to_string()),
        },
        None => ProviderStatus {
            id: "codex",
            name: "Codex",
            state: "idle",
            detail: "Nenhuma sessão recente".into(),
            source: "Pasta local de sessões do Codex".into(),
            updated_at: None,
        },
    }
}

fn codex_state(markers: &CodexMarkers, age: Duration) -> (&'static str, &'static str) {
    if markers.approval > markers.started && markers.approval > markers.ended {
        ("waiting", "Aguardando sua aprovação")
    } else if markers.started > markers.ended && age < Duration::from_secs(15 * 60) {
        ("working", "Executando tarefa")
    } else if markers.ended > 0 && age < Duration::from_secs(15 * 60) {
        ("waiting", "Tarefa concluída · aguardando você")
    } else if markers.started == 0 && age < CODEX_ACTIVE_WRITE {
        // A long turn pushes its task_started marker out of the 96 KiB tail within seconds; a file still
        // being written with no start or end marker in view is a task in progress.
        ("working", "Executando tarefa")
    } else {
        ("idle", "Sem atividade recente")
    }
}

/// How recently a session file must have been written to count as an ongoing turn without markers in view.
const CODEX_ACTIVE_WRITE: Duration = Duration::from_secs(3 * 60);

struct CodexMarkers {
    started: usize,
    ended: usize,
    approval: usize,
}

fn inspect_codex_tail(path: &Path) -> Option<CodexMarkers> {
    let mut file = fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let take = length.min(96 * 1024);
    file.seek(SeekFrom::Start(length.saturating_sub(take)))
        .ok()?;
    let mut bytes = vec![0; take as usize];
    file.read_exact(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let last = |marker: &str| text.rfind(marker).map(|at| at + 1).unwrap_or(0);
    Some(CodexMarkers {
        started: text
            .rfind("\"type\":\"task_started\"")
            .map(|at| at + 1)
            .unwrap_or(0),
        ended: [
            text.rfind("\"type\":\"task_complete\""),
            text.rfind("\"type\":\"turn_aborted\""),
        ]
        .into_iter()
        .flatten()
        .max()
        .map(|at| at + 1)
        .unwrap_or(0),
        approval: [
            last("_approval_request\""),
            last("\"type\":\"request_user_input\""),
        ]
        .into_iter()
        .max()
        .unwrap_or(0),
    })
}

fn recent_session_files(root: &Path, now: std::time::SystemTime) -> Result<Vec<PathBuf>, ()> {
    if !root.is_dir() {
        return Err(());
    }
    let mut pending = vec![root.to_path_buf()];
    let mut files = Vec::new();
    let mut inspected = 0usize;
    while let Some(directory) = pending.pop().filter(|_| inspected < 2_000) {
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            inspected += 1;
            if inspected > 2_000 {
                break;
            }
            let path = entry.path();
            let kind = match entry.file_type() {
                Ok(kind) => kind,
                Err(_) => continue,
            };
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file()
                && path
                    .extension()
                    .is_some_and(|extension| extension == "jsonl")
            {
                let recent = path
                    .metadata()
                    .and_then(|metadata| metadata.modified())
                    .ok()
                    .is_some_and(|modified| {
                        now.duration_since(modified).unwrap_or_default()
                            < Duration::from_secs(3 * 24 * 60 * 60)
                    });
                if recent {
                    files.push(path);
                }
            }
        }
    }
    files.sort_by_key(|path| {
        path.metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
    });
    if files.len() > 12 {
        files.drain(..files.len() - 12);
    }
    Ok(files)
}

fn dirs_home() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_default()
}

#[tauri::command]
fn window_preferences(state: tauri::State<'_, WindowPreferencesState>) -> WindowPreferences {
    state.snapshot()
}

#[tauri::command]
fn set_provider_preferences(
    order: Vec<String>,
    visible_providers: Vec<String>,
    window: WebviewWindow,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<WindowPreferences, String> {
    let preferences = state.remember_provider_preferences(order, visible_providers)?;
    let size = panel_size(&preferences);
    window.set_size(size).map_err(|error| error.to_string())?;
    position_near_tray(&window, &preferences, size);
    Ok(preferences)
}

#[tauri::command]
fn set_visual_preferences(
    scene_mode: String,
    background_mode: String,
    animate_personas: bool,
    animate_monitors: bool,
    window: WebviewWindow,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<WindowPreferences, String> {
    let preferences = state.remember_visual_preferences(
        &scene_mode,
        &background_mode,
        animate_personas,
        animate_monitors,
    )?;
    let size = panel_size(&preferences);
    window.set_size(size).map_err(|error| error.to_string())?;
    position_near_tray(&window, &preferences, size);
    Ok(preferences)
}

#[tauri::command]
fn set_look_preferences(
    look: LookPreferences,
    window: WebviewWindow,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<WindowPreferences, String> {
    let preferences = state.remember_look_preferences(look)?;
    // Native page zoom keeps the CSS viewport at the designed size while the window grows with it.
    window
        .set_zoom(preferences.ui_scale)
        .map_err(|error| error.to_string())?;
    let size = panel_size(&preferences);
    window.set_size(size).map_err(|error| error.to_string())?;
    position_near_tray(&window, &preferences, size);
    Ok(preferences)
}

/// Opens one of the published QuotaDesk guides; only fixed pages are allowed, never a URL from the UI.
#[tauri::command]
fn open_guide(topic: String) -> Result<(), String> {
    let page = match topic.as_str() {
        "add-provider" => "add-provider",
        "agent-quotas" => "agent-quotas",
        "connect-antigravity" => "connect-antigravity",
        "connect-claude" => "connect-claude",
        "connect-codex" => "connect-codex",
        "connect-figma" => "connect-figma",
        "connect-magnific" => "connect-magnific",
        "connect-openrouter" => "connect-openrouter",
        "settings" => "settings",
        _ => return Err("Guia desconhecido".into()),
    };
    mcp::open_external_url(&format!(
        "https://srbunnie.github.io/QuotaDesk/docs/{page}.html"
    ))
}

/// Name search for the weather place; nothing is saved until the user picks a result.
#[tauri::command]
async fn search_weather_places(
    query: String,
    language: Option<String>,
) -> Result<Vec<weather::WeatherLocation>, String> {
    let _ = (query, language);
    Err("Clima online pausado durante a revisão de privacidade".into())
}

/// Saves a place picked from the search or typed as coordinates; it makes no network request.
#[tauri::command]
fn set_weather_location(
    city: String,
    latitude: f64,
    longitude: f64,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<WindowPreferences, String> {
    let location = weather::checked_location(&city, latitude, longitude)?;
    state.remember_weather_location(location)
}

/// The card's "⋯" menu: detail level and visible quota windows for one tool.
#[tauri::command]
fn set_card_preferences(
    provider: String,
    density: String,
    hidden_windows: Vec<String>,
    app: tauri::AppHandle,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<WindowPreferences, String> {
    let saved = state.remember_card_preferences(&provider, &density, hidden_windows)?;
    if let Some(dock) = app.get_webview_window("edge-dock") {
        let _ = dock.emit("quotadesk:dock-refresh", ());
    }
    Ok(saved)
}

#[tauri::command]
fn set_quota_display_preferences(
    show_five_hour: bool,
    show_weekly: bool,
    credit_display_mode: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<WindowPreferences, String> {
    let saved = state.remember_quota_display_preferences(
        show_five_hour,
        show_weekly,
        &credit_display_mode,
    )?;
    if let Some(dock) = app.get_webview_window("edge-dock") {
        let _ = dock.emit("quotadesk:dock-refresh", ());
    }
    Ok(saved)
}

struct ModalOpenState(Arc<AtomicBool>);

fn forget_open_modal(app: &tauri::AppHandle) {
    app.state::<ModalOpenState>()
        .0
        .store(false, Ordering::Release);
}

#[tauri::command]
fn set_panel_modal_open(open: bool, state: tauri::State<'_, ModalOpenState>) {
    state.0.store(open, Ordering::Release);
}

#[tauri::command]
fn set_weather_unit(
    unit: String,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<String, String> {
    state.remember_weather_unit(&unit)
}

#[tauri::command]
fn set_weather_enabled(
    enabled: bool,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<bool, String> {
    if enabled {
        return Err("Clima online pausado durante a revisão de privacidade".into());
    }
    state.remember_weather_enabled(false)
}

#[tauri::command]
fn refresh_weather() -> Option<weather::WeatherSnapshot> {
    None
}

#[tauri::command]
fn set_always_on_top(
    enabled: bool,
    window: WebviewWindow,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<bool, String> {
    window
        .set_always_on_top(enabled)
        .map_err(|error| error.to_string())?;
    state.remember_pin(enabled)?;
    Ok(enabled)
}

#[tauri::command]
fn set_position_locked(
    locked: bool,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<bool, String> {
    state.remember_position_locked(locked)?;
    Ok(locked)
}

#[tauri::command]
fn exit_application(app: tauri::AppHandle) {
    app.exit(0);
}

#[tauri::command]
fn ui_demo_mode() -> bool {
    std::env::args().any(|argument| argument == "--mock-ui")
        || std::env::var("QUOTADESK_UI_MOCK").is_ok_and(|value| value == "1")
}

#[tauri::command]
fn set_turing_landscape(
    landscape: bool,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<bool, String> {
    state.remember_turing_landscape(landscape)?;
    Ok(landscape)
}

#[tauri::command]
fn set_turing_preferences(
    turing: TuringDisplayPreferences,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<WindowPreferences, String> {
    state.remember_turing_preferences(turing)
}

#[tauri::command]
fn set_pending_notifications(
    enabled: bool,
    preferences: tauri::State<'_, WindowPreferencesState>,
    hooks: tauri::State<'_, claude_hooks::ClaudeHooks>,
) -> Result<bool, String> {
    preferences.remember_pending_notifications(enabled)?;
    hooks.set_notify_pending(enabled);
    Ok(enabled)
}

#[tauri::command]
fn set_attention_sound(
    enabled: bool,
    preferences: tauri::State<'_, WindowPreferencesState>,
    hooks: tauri::State<'_, claude_hooks::ClaudeHooks>,
) -> Result<bool, String> {
    preferences.remember_attention_sound(enabled)?;
    hooks.set_sound_on_attention(enabled);
    Ok(enabled)
}

#[tauri::command]
fn set_renewal_notifications(
    enabled: bool,
    preferences: tauri::State<'_, WindowPreferencesState>,
    notifications: tauri::State<'_, renewals::RenewalNotifications>,
) -> Result<bool, String> {
    preferences.remember_renewal_notifications(enabled)?;
    notifications.set_enabled(enabled);
    Ok(enabled)
}

#[tauri::command]
fn set_refresh_interval(
    seconds: u8,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<u8, String> {
    state.remember_refresh_interval(seconds)
}

#[tauri::command]
fn set_compact(
    enabled: bool,
    window: WebviewWindow,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<bool, String> {
    let mut preferences = state.snapshot();
    preferences.compact = enabled;
    let size = panel_size(&preferences);
    window.set_size(size).map_err(|error| error.to_string())?;
    position_near_tray(&window, &preferences, size);
    state.remember_compact(enabled)?;
    Ok(enabled)
}

#[tauri::command]
fn minimize_panel(window: WebviewWindow) -> Result<(), String> {
    let _ = window.emit("quotadesk:panel-hidden", ());
    window.hide().map_err(|error| error.to_string())
}

#[tauri::command]
fn hide_panel(
    window: WebviewWindow,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<(), String> {
    remember_webview_position(&window, &state);
    let _ = window.emit("quotadesk:panel-hidden", ());
    window.hide().map_err(|error| error.to_string())
}

#[tauri::command]
fn turing_benchmark_enabled() -> bool {
    std::env::args().any(|argument| argument == "--turing-sim")
}

#[tauri::command]
fn set_turing_enabled(
    enabled: bool,
    state: tauri::State<'_, WindowPreferencesState>,
    screen: tauri::State<'_, turing::TuringDisplay>,
) -> Result<bool, String> {
    state.remember_turing_enabled(enabled)?;
    if !enabled {
        screen.disconnect();
    }
    Ok(enabled)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TuringSimulatorFrame {
    data_url: String,
    width: u32,
    height: u32,
    page: u32,
    total_pages: u32,
}

#[tauri::command]
async fn open_turing_simulator(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<(), String> {
    if caller.label() != "main" {
        return Err("Operação não autorizada".into());
    }
    if let Some(window) = app.get_webview_window("turing-preview") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        let _ = app.emit_to("main", "quotadesk:turing-sim-opened", ());
        return Ok(());
    }
    let landscape = state.snapshot().turing_landscape;
    let (w, h) = if landscape {
        (480.0, 356.0)
    } else {
        (320.0, 516.0)
    };
    let window = WebviewWindowBuilder::new(
        &app,
        "turing-preview",
        WebviewUrl::App("turing-preview.html".into()),
    )
    .title("QuotaDesk · Simulador Turing 3,5\"")
    .background_color(tauri::window::Color(5, 10, 16, 255))
    .decorations(true)
    .resizable(false)
    .inner_size(w, h)
    .build()
    .map_err(|_| "Não foi possível abrir o simulador da tela Turing".to_owned())?;
    let _ = window.set_focus();
    let _ = app.emit_to("main", "quotadesk:turing-sim-opened", ());
    Ok(())
}

#[tauri::command]
async fn resize_turing_simulator(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    width: f64,
    height: f64,
) -> Result<(), String> {
    if caller.label() != "turing-preview" {
        return Err("Operação não autorizada".into());
    }
    let Some(window) = app.get_webview_window("turing-preview") else {
        return Ok(());
    };
    if !width.is_finite()
        || !height.is_finite()
        || width < 240.0
        || height < 240.0
        || width > 960.0
        || height > 1020.0
    {
        return Err("Tamanho inválido para o simulador Turing".into());
    }
    window
        .set_size(tauri::LogicalSize::new(width, height))
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn turing_simulator_ready(
    caller: WebviewWindow,
    app: tauri::AppHandle,
) -> Result<(), String> {
    if caller.label() != "turing-preview" {
        return Err("Operação não autorizada".into());
    }
    let _ = app.emit_to("main", "quotadesk:turing-sim-ready", ());
    Ok(())
}

#[tauri::command]
async fn turing_simulator_step(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    delta: i32,
) -> Result<(), String> {
    if caller.label() != "turing-preview" {
        return Err("Operação não autorizada".into());
    }
    let _ = app.emit_to("main", "quotadesk:turing-sim-step", delta);
    Ok(())
}

#[tauri::command]
async fn turing_simulator_frame(
    caller: WebviewWindow,
    app: tauri::AppHandle,
    data_url: String,
    width: u32,
    height: u32,
    page: u32,
    total_pages: u32,
) -> Result<(), String> {
    if caller.label() != "main" {
        return Err("Operação não autorizada".into());
    }
    if data_url.len() > 2_000_000
        || !data_url.starts_with("data:image/png;base64,")
        || !(240..=960).contains(&width)
        || !(240..=960).contains(&height)
        || page == 0
        || total_pages == 0
    {
        return Err("Quadro inválido para o simulador Turing".into());
    }
    let _ = app.emit_to(
        "turing-preview",
        "quotadesk:turing-sim-frame",
        TuringSimulatorFrame {
            data_url,
            width,
            height,
            page,
            total_pages,
        },
    );
    Ok(())
}

#[tauri::command]
fn set_antigravity_group(
    group: Option<String>,
    state: tauri::State<'_, WindowPreferencesState>,
) -> Result<Option<String>, String> {
    state.remember_antigravity_group(group)
}

fn show_panel(window: &WebviewWindow) {
    let _ = window.unminimize();
    bring_panel_back_on_screen(window);
    let _ = window.show();
    let _ = window.set_focus();
    let _ = window.emit("quotadesk:panel-shown", ());
    panel_watch::check_in_background(window.app_handle(), true);
}

/// A monitor may have been unplugged or rescaled while the panel was hidden.
fn bring_panel_back_on_screen(window: &WebviewWindow) {
    let (Ok(position), Ok(size)) = (window.outer_position(), window.outer_size()) else {
        return;
    };
    let screens = panel_screens(window);
    if screens.is_empty() || panel_position::is_reachable(&screens, position, size) {
        return;
    }
    let preferences = window.state::<WindowPreferencesState>().snapshot();
    place_panel(window, Some(position), panel_size(&preferences));
}

fn remember_window_position(window: &tauri::Window, state: &WindowPreferencesState) {
    if let Ok(position) = window.outer_position() {
        state.remember_position(position.x, position.y);
    }
}

fn remember_webview_position(window: &WebviewWindow, state: &WindowPreferencesState) {
    if let Ok(position) = window.outer_position() {
        state.remember_position(position.x, position.y);
    }
}

fn panel_size(preferences: &WindowPreferences) -> tauri::LogicalSize<f64> {
    let width = panel_width(preferences.visible_providers.len());
    // The retro look needs room for its taller plate (1494×381) and the original, taller cards.
    let height = if preferences.compact || preferences.scene_mode == "cards" {
        350.0
    } else if preferences.scene_mode == "retro" {
        610.0
    } else {
        494.0
    };
    let scale = normalize_ui_scale(preferences.ui_scale).unwrap_or(1.0);
    tauri::LogicalSize::new(width * scale, height * scale)
}

fn panel_width(visible_count: usize) -> f64 {
    match visible_count {
        0 | 1 => 340.0,
        2 => 600.0,
        _ => 888.0,
    }
}

fn position_near_tray(
    window: &WebviewWindow,
    preferences: &WindowPreferences,
    logical_size: tauri::LogicalSize<f64>,
) {
    let saved = preferences
        .x
        .zip(preferences.y)
        .map(|(x, y)| PhysicalPosition::new(x, y));
    place_panel(window, saved, logical_size);
}

fn panel_screens(window: &WebviewWindow) -> Vec<panel_position::Screen> {
    window
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(panel_position::Screen::from)
        .collect()
}

fn place_panel(
    window: &WebviewWindow,
    saved: Option<PhysicalPosition<i32>>,
    logical_size: tauri::LogicalSize<f64>,
) {
    let position = saved
        .and_then(|saved| panel_position::restore(&panel_screens(window), saved, logical_size))
        .or_else(|| {
            let primary = window.primary_monitor().ok().flatten()?;
            Some(panel_position::default_place(
                &panel_position::Screen::from(&primary),
                logical_size,
            ))
        });
    if let Some(position) = position {
        let _ = window.set_position(position);
    }
}

#[cfg(test)]
mod codex_activity_tests {
    use super::{CodexMarkers, codex_state};
    use std::time::Duration;

    fn markers(started: usize, ended: usize, approval: usize) -> CodexMarkers {
        CodexMarkers {
            started,
            ended,
            approval,
        }
    }

    #[test]
    fn a_long_turn_stays_working_after_its_start_marker_leaves_the_tail() {
        let recent = Duration::from_secs(5);
        assert_eq!(codex_state(&markers(0, 0, 0), recent).0, "working");
        assert_eq!(
            codex_state(&markers(0, 0, 0), Duration::from_secs(10 * 60)).0,
            "idle"
        );
        assert_eq!(codex_state(&markers(10, 0, 0), recent).0, "working");
        assert_eq!(codex_state(&markers(10, 20, 0), recent).0, "waiting");
        assert_eq!(codex_state(&markers(10, 0, 30), recent).0, "waiting");
        assert_eq!(codex_state(&markers(0, 20, 0), recent).0, "waiting");
        assert_eq!(
            codex_state(&markers(10, 20, 0), Duration::from_secs(20 * 60)).0,
            "idle"
        );
    }
}

#[cfg(test)]
mod reading_tests {
    use super::{ClaudeQuota, codex, numbered_reading, while_enabled};
    use std::cell::Cell;

    fn snapshot(label: &str, at: i64) -> codex::QuotaSnapshot {
        codex::QuotaSnapshot {
            windows: vec![codex::QuotaWindow {
                label: label.into(),
                group: None,
                amount: None,
                used_percent: 72.0,
                resets_at: None,
            }],
            checked_at: Some(at),
            ..codex::QuotaSnapshot::default()
        }
    }

    #[test]
    fn a_reading_that_ends_after_the_connection_is_turned_off_is_discarded() {
        tauri::async_runtime::block_on(async {
            let on = Cell::new(true);
            assert_eq!(while_enabled(|| on.get(), async { 72 }).await, Some(72));
            let turned_off_meanwhile = async {
                on.set(false);
                72
            };
            assert_eq!(while_enabled(|| on.get(), turned_off_meanwhile).await, None);
            // Off from the start: nothing is read at all.
            let read = async { panic!("read with the connection off") };
            assert_eq!(while_enabled(|| on.get(), read).await, None::<i32>);
        });
    }

    #[test]
    fn a_higher_number_never_carries_an_older_part() {
        tauri::async_runtime::block_on(async {
            // The cost, the plan and how many times one of them was stored.
            let (cost, plan, version) = (Cell::new(456), Cell::new(72), Cell::new(0));
            let store = |part: &Cell<i32>, value| {
                part.set(value);
                version.set(version.get() + 1);
            };
            let other_number = Cell::new(None);
            let forced = Cell::new(0);
            let read = |force| {
                let (cost, plan, other_number) = (&cost, &plan, &other_number);
                let (store, forced) = (&store, &forced);
                async move {
                    if force {
                        forced.set(forced.get() + 1);
                        store(cost, 457);
                    }
                    let read_cost = cost.get();
                    // While this one waits for the plan, another reading stores a newer cost
                    // and answers first.
                    if other_number.get().is_none() {
                        store(cost, 7);
                        other_number.set(codex::next_sequence());
                    }
                    (read_cost, plan.get())
                }
            };
            let (reading, number) = numbered_reading(true, || version.get(), read).await;
            assert_eq!(reading, (7, 72));
            assert!(number > other_number.get());
            // The provider is asked only once, however many times the parts are taken again.
            assert_eq!(forced.get(), 1);
        });
    }

    #[test]
    fn the_subscription_state_does_not_depend_on_the_api_cost() {
        let failed = codex::QuotaSnapshot {
            error: Some("sem amostras".into()),
            ..codex::QuotaSnapshot::default()
        };
        // The card has the cost to show; the subscription still has nothing.
        let of = |cost: codex::QuotaSnapshot| {
            let accounts = [("api".to_owned(), cost.clone())].into();
            Some(codex::QuotaByAccount {
                card: cost,
                accounts,
            })
        };
        let quota = ClaudeQuota::new(Some(failed), of(snapshot("Custo da API", 10)));
        let json = serde_json::to_value(&quota).unwrap();
        assert_eq!(
            json["accounts"]["api"]["windows"][0]["label"],
            "Custo da API"
        );
        assert_eq!(json["windows"][0]["label"], "Custo da API");
        assert_eq!(json["error"], "sem amostras");
        assert_eq!(json["subscription"]["windows"].as_array().unwrap().len(), 0);
        assert_eq!(json["subscription"]["error"], "sem amostras");

        // An old cost makes the card old, not the subscription.
        let mut cost = snapshot("Custo da API", 10);
        cost.stale = true;
        cost.error = Some("sem resposta".into());
        let quota = ClaudeQuota::new(Some(snapshot("5 horas", 100)), of(cost));
        assert!(quota.card.stale);
        assert_eq!(quota.card.checked_at, Some(10));
        assert_eq!(
            quota.card.error.as_deref(),
            Some("Custo da API: sem resposta")
        );
        let plan = quota.subscription.unwrap();
        assert_eq!((plan.stale, plan.checked_at), (false, Some(100)));
        assert!(plan.error.is_none());
    }

    #[test]
    fn a_notice_next_to_current_windows_is_not_a_failure() {
        let mut noticed = snapshot("5 horas", 100);
        noticed.error = Some("aviso".into());
        assert!(noticed.without_notice().error.is_none());
        noticed.stale = true;
        assert!(noticed.without_notice().error.is_some());
        noticed.windows.clear();
        noticed.stale = false;
        assert!(noticed.without_notice().error.is_some());
    }
}

#[cfg(test)]
mod preference_tests {
    use super::{
        LEGACY_DEFAULT_PROVIDER_ORDER, PROVIDER_ORDER, WindowPreferences, WindowPreferencesState,
        app_build_info, is_main_panel_window, normalize_border_glow, normalize_dock_edge,
        normalize_dock_style, normalize_provider_order, normalize_refresh_interval,
        normalize_text_font, normalize_title_font, normalize_ui_scale, normalize_visible_providers,
        panel_size, panel_width,
    };

    #[test]
    fn look_preferences_accept_only_known_values_and_scale_the_panel() {
        assert_eq!(normalize_ui_scale(1.2), Ok(1.2));
        assert!(normalize_ui_scale(3.0).is_err());
        assert!(normalize_border_glow("neon").is_err());
        assert!(normalize_text_font("Comic Sans").is_err());
        assert_eq!(normalize_title_font("exo2"), Ok("exo2".into()));

        let path = std::env::temp_dir().join(format!(
            "quotadesk-look-migration-{}.json",
            std::process::id()
        ));
        std::fs::write(&path, r#"{"schema_version":11}"#).expect("write look fixture");
        let state = WindowPreferencesState::new(path.clone());
        let migrated = state.snapshot();
        assert!(migrated.show_header);
        assert_eq!(migrated.ui_scale, 1.0);
        assert_eq!(migrated.border_glow, "normal");
        let mut scaled = migrated;
        scaled.ui_scale = 1.2;
        let size = panel_size(&scaled);
        assert!((size.height - 494.0 * 1.2).abs() < 0.01);
        std::fs::remove_file(path).expect("remove look fixture");
    }

    #[test]
    fn card_preferences_accept_only_known_tools_levels_and_windows() {
        let path = std::env::temp_dir().join(format!(
            "quotadesk-card-preferences-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let state = WindowPreferencesState::new(path.clone());
        let saved = state
            .remember_card_preferences("codex", "state", vec!["weekly".into(), "weekly".into()])
            .expect("valid card preferences");
        assert_eq!(
            saved.card_density.get("codex").map(String::as_str),
            Some("state")
        );
        assert_eq!(
            saved.hidden_windows.get("codex"),
            Some(&vec!["weekly".to_owned()])
        );
        let reset = state
            .remember_card_preferences("codex", "full", vec![])
            .expect("back to full");
        assert!(reset.card_density.is_empty() && reset.hidden_windows.is_empty());
        assert!(
            state
                .remember_card_preferences("unknown", "full", vec![])
                .is_err()
        );
        assert!(
            state
                .remember_card_preferences("codex", "tiny", vec![])
                .is_err()
        );
        assert!(
            state
                .remember_card_preferences("codex", "full", vec!["daily".into()])
                .is_err()
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn dock_offset_defaults_to_the_centre_and_stays_on_screen() {
        assert_eq!(super::normalize_dock_offset(0.0), 0.5);
        assert_eq!(super::normalize_dock_offset(f64::NAN), 0.5);
        assert_eq!(super::normalize_dock_offset(1.4), 0.98);
        assert_eq!(super::normalize_dock_offset(0.25), 0.25);
    }

    #[test]
    fn dropping_the_dock_snaps_to_the_nearest_edge_and_centers_along_it() {
        let area = tauri::PhysicalRect {
            position: tauri::PhysicalPosition::new(0, 0),
            size: tauri::PhysicalSize::new(1920, 1040),
        };
        let (edge, offset) = super::snap_to_edge(&area, 480.0, 1030.0);
        assert_eq!(edge, "bottom");
        assert!((offset - 0.5).abs() < 0.001);
        let (edge, offset) = super::snap_to_edge(&area, 5.0, 520.0);
        assert_eq!(edge, "left");
        assert!((offset - 0.5).abs() < 0.001);
    }

    #[test]
    fn minimal_dock_grows_with_the_number_of_tools() {
        let mut preferences = WindowPreferences::default();
        preferences.visible_providers = vec!["codex".into(), "claude".into(), "antigravity".into()];
        preferences.dock_edge = "right".into();
        assert_eq!(super::notch_size(&preferences, false), (10.0, 258.0));
        let (thick, along) = super::notch_size(&preferences, true);
        assert_eq!(thick, 72.0);
        assert!((along - (258.0 + 28.0)).abs() < 0.001);
        preferences.dock_edge = "bottom".into();
        assert_eq!(super::notch_size(&preferences, true), (72.0, 286.0));
    }

    #[test]
    fn picking_a_weather_place_switches_the_weather_on() {
        let path = std::env::temp_dir().join(format!(
            "quotadesk-weather-place-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let state = WindowPreferencesState::new(path.clone());
        let place = crate::weather::checked_location("Nairóbi · Quênia", -1.2921, 36.8219)
            .expect("valid place");
        let saved = state.remember_weather_location(place).expect("save place");
        assert!(saved.weather_enabled);
        assert_eq!(saved.weather_latitude, Some(-1.29));
        assert_eq!(saved.weather_unit, "c");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn debug_build_cannot_change_windows_startup() {
        if cfg!(debug_assertions) {
            assert!(!app_build_info().startup_setting_available);
        }
    }

    #[test]
    fn build_info_identifies_version_target_and_compilation_time() {
        let info = app_build_info();
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert!(!info.target.is_empty());
        assert!(info.build_epoch.parse::<u64>().is_ok());
        if let Ok(expected_epoch) = std::env::var("SOURCE_DATE_EPOCH") {
            assert_eq!(info.build_epoch, expected_epoch);
        }
    }

    #[test]
    fn panel_lifecycle_events_do_not_capture_edge_dock() {
        assert!(is_main_panel_window("main"));
        assert!(!is_main_panel_window("edge-dock"));
        assert!(!is_main_panel_window("settings"));
    }

    #[test]
    fn accepts_complete_provider_order_case_insensitively() {
        let order = PROVIDER_ORDER.iter().map(|id| id.to_uppercase()).collect();
        let normalized = normalize_provider_order(order).expect("valid provider order");
        assert_eq!(normalized, PROVIDER_ORDER.map(str::to_owned));
    }

    #[test]
    fn rejects_missing_duplicate_and_unknown_providers() {
        assert!(normalize_provider_order(vec!["codex".into()]).is_err());
        assert!(
            normalize_provider_order(vec![
                "codex".into(),
                "codex".into(),
                "claude".into(),
                "antigravity".into(),
                "magnific".into(),
                "figma".into()
            ])
            .is_err()
        );
        assert!(
            normalize_provider_order(vec![
                "codex".into(),
                "claude".into(),
                "antigravity".into(),
                "magnific".into(),
                "figma".into(),
                "unknown".into()
            ])
            .is_err()
        );
    }

    #[test]
    fn visibility_allows_empty_and_deduplicates_known_providers() {
        assert!(normalize_visible_providers(Vec::new()).unwrap().is_empty());
        assert_eq!(
            normalize_visible_providers(vec!["CLAUDE".into(), "claude".into()]).unwrap(),
            vec!["claude"]
        );
        assert!(normalize_visible_providers(vec!["unknown".into()]).is_err());
    }

    #[test]
    fn floating_panel_width_tracks_visible_provider_count() {
        assert_eq!(panel_width(0), 340.0);
        assert_eq!(panel_width(1), 340.0);
        assert_eq!(panel_width(2), 600.0);
        assert_eq!(panel_width(3), 888.0);
    }

    #[test]
    fn default_provider_order_places_creatives_in_the_reference_slot() {
        let legacy = LEGACY_DEFAULT_PROVIDER_ORDER.map(str::to_owned);
        let path = std::env::temp_dir().join(format!(
            "quotadesk-provider-order-migration-{}.json",
            std::process::id()
        ));
        let contents = serde_json::json!({ "schema_version": 9, "provider_order": legacy });
        std::fs::write(&path, contents.to_string()).expect("write isolated preference fixture");
        let migrated = WindowPreferencesState::new(path.clone()).snapshot();
        // Later migrations (11: Loft scene and weather, 12: look, 13: quota display & centered dock, 14: Turing layout customization) run too; the provider order is what this test is about.
        assert_eq!(migrated.schema_version, 14);
        assert!(migrated.show_five_hour);
        assert!(migrated.show_weekly);
        assert_eq!(migrated.credit_display_mode, "both");
        assert_eq!(migrated.dock_offset, 0.5);
        assert!(migrated.turing_show_personas);
        assert_eq!(migrated.turing_providers_per_page, 3);
        assert!(migrated.turing_show_header);
        assert_eq!(migrated.turing_text_scale, "normal");
        assert_eq!(migrated.turing_page_seconds, 8);
        assert!(migrated.turing_visible_providers.is_empty());
        assert_eq!(migrated.provider_order, PROVIDER_ORDER.map(str::to_owned));
        std::fs::remove_file(path).expect("remove isolated preference fixture");
    }

    #[test]
    fn full_panel_height_matches_the_original_floating_panel() {
        // A first run loads preferences through the state, which shows every provider (not the empty derived Default).
        let path = std::env::temp_dir().join(format!(
            "quotadesk-panel-size-first-run-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let state = WindowPreferencesState::new(path);
        let size = panel_size(&state.lock());
        assert_eq!(size.width, 888.0);
        assert_eq!(size.height, 494.0);
    }

    #[test]
    fn refresh_interval_is_limited_to_supported_values() {
        assert_eq!(normalize_refresh_interval(15).unwrap(), 15);
        assert_eq!(normalize_refresh_interval(30).unwrap(), 30);
        assert_eq!(normalize_refresh_interval(60).unwrap(), 60);
        assert!(normalize_refresh_interval(0).is_err());
        assert!(normalize_refresh_interval(14).is_err());
        assert!(normalize_refresh_interval(120).is_err());
    }

    #[test]
    fn edge_dock_accepts_only_supported_edges_and_styles() {
        for edge in ["left", "right", "top", "bottom"] {
            assert_eq!(normalize_dock_edge(edge).unwrap(), edge);
        }
        for style in ["notch", "classic"] {
            assert_eq!(normalize_dock_style(style).unwrap(), style);
        }
        assert!(normalize_dock_edge("center").is_err());
        assert!(normalize_dock_style("unknown").is_err());
    }

    #[test]
    fn prior_local_preferences_receive_safe_edge_dock_defaults() {
        let path = std::env::temp_dir().join(format!(
            "quotadesk-dock-preferences-{}.json",
            std::process::id()
        ));
        std::fs::write(
            &path,
            r#"{"schema_version":8,"visible_providers":["codex"]}"#,
        )
        .unwrap();
        let state = WindowPreferencesState::new(path.clone());
        let preferences = state.snapshot();
        assert!(!preferences.dock_enabled);
        assert!(!preferences.dock_pinned);
        assert_eq!(preferences.dock_edge, "right");
        assert_eq!(preferences.dock_style, "notch");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn claude_status_combines_hook_activity_with_subscription_freshness() {
        let activity = || crate::claude_hooks::ClaudeActivity {
            state: "waiting",
            detail: "Precisa da sua permissão".into(),
            source: "Hooks locais do Claude Code".into(),
            updated_at: None,
        };
        let disabled =
            super::claude_status(false, crate::codex::QuotaSnapshot::default(), activity());
        assert_eq!(disabled.state, "waiting");
        assert!(disabled.detail.contains("desativada"));
        assert!(disabled.detail.contains("permissão"));

        let current = super::claude_status(
            true,
            crate::codex::QuotaSnapshot {
                windows: vec![crate::codex::QuotaWindow {
                    label: "Semanal".into(),
                    group: None,
                    amount: None,
                    used_percent: 20.0,
                    resets_at: None,
                }],
                ..crate::codex::QuotaSnapshot::default()
            },
            activity(),
        );
        assert!(current.detail.contains("disponíveis"));
        assert!(current.detail.contains("permissão"));

        let stale = super::claude_status(
            true,
            crate::codex::QuotaSnapshot {
                windows: vec![crate::codex::QuotaWindow {
                    label: "Semanal".into(),
                    group: None,
                    amount: None,
                    used_percent: 20.0,
                    resets_at: None,
                }],
                stale: true,
                ..crate::codex::QuotaSnapshot::default()
            },
            activity(),
        );
        assert!(stale.detail.contains("desatualizada"));
    }

    #[test]
    fn figma_operational_status_survives_general_provider_refresh() {
        let mut health = crate::figma::FigmaHealthSnapshot::default();
        health.service_state = "operational".into();
        health.label = "Serviço OK".into();
        let status = super::figma_status(health);
        assert_eq!(status.state, "idle");
        assert!(status.detail.contains("Serviço OK"));
    }

    #[test]
    fn hidden_panel_keeps_every_source_read_and_the_visible_one_reads_for_itself() {
        let due = |tick| super::BackgroundTick::new(tick, false);
        let hour: Vec<_> = (0..60).map(due).collect();
        assert_eq!(hour.iter().filter(|tick| tick.quick).count(), 30);
        assert_eq!(hour.iter().filter(|tick| tick.slow).count(), 12);
        assert!(!hour[0].quick && !hour[0].slow);
        assert!((0..60).all(|tick| {
            let visible = super::BackgroundTick::new(tick, true);
            !visible.quick && !visible.slow
        }));
    }

    #[test]
    fn tray_tooltip_always_leaves_room_for_the_windows_terminator() {
        assert_eq!(super::fit_tray_tooltip("Codex: 0%"), "Codex: 0%");
        let long = super::fit_tray_tooltip(&"ã".repeat(300));
        assert_eq!(long.encode_utf16().count(), 127);
        // A surrogate pair is never cut in half.
        let pairs = super::fit_tray_tooltip(&"🧠".repeat(100));
        assert_eq!(pairs.encode_utf16().count(), 126);
    }

    #[test]
    fn stale_balance_is_drawn_without_the_provider_color() {
        let draw = |stale| {
            super::render_tray_icon_rgba(
                32,
                &[super::TrayGaugeInput {
                    accent: "#ff0000".into(),
                    remaining: Some(100.0),
                    state: "idle".into(),
                    density: "full".into(),
                    stale,
                }],
            )
        };
        let centre = (16 * 32 + 16) * 4;
        let (current, stale) = (draw(false), draw(true));
        assert!(current[centre] > current[centre + 2]);
        assert!(stale[centre] < stale[centre + 2]);
    }

    #[test]
    fn damaged_preferences_are_set_aside_and_saving_replaces_the_file() {
        let folder = std::env::temp_dir().join(format!("quotadesk-prefs-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("window-state.json");
        std::fs::write(&path, b"{\"compact\": tr").unwrap();
        let state = WindowPreferencesState::new(path.clone());
        assert_eq!(
            std::fs::read(folder.join("window-state.invalid.json")).unwrap(),
            b"{\"compact\": tr"
        );
        state.set_position(40, 50);
        state.save().unwrap();
        // What Windows reports for a minimized window must not become the saved place.
        state.set_position(-32_000, -32_000);
        state.save().unwrap();
        let saved = WindowPreferencesState::new(path).snapshot();
        assert_eq!((saved.x, saved.y), (Some(40), Some(50)));
        assert!(!folder.join("window-state.tmp").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn tray_icon_renderer_draws_distinct_provider_bars() {
        let gauges = vec![
            super::TrayGaugeInput {
                accent: "#249eff".into(),
                remaining: Some(90.0),
                state: "working".into(),
                density: "full".into(),
                stale: false,
            },
            super::TrayGaugeInput {
                accent: "#ff6b16".into(),
                remaining: Some(5.0),
                state: "idle".into(),
                density: "full".into(),
                stale: false,
            },
        ];
        let rgba = super::render_tray_icon_rgba(32, &gauges);
        assert_eq!(rgba.len(), 32 * 32 * 4);
        // Corner pixel outside the rounded frame stays transparent.
        assert_eq!(rgba[3], 0);
        // Top border frame at (16, 0) is light grey-white.
        let top_idx = (16 * 4) as usize;
        assert_eq!(&rgba[top_idx..top_idx + 4], &[236, 239, 246, 255]);
    }

    #[test]
    fn turing_preferences_validate_ranges_and_persist_cleanly() {
        assert_eq!(super::normalize_turing_providers_per_page(1).unwrap(), 1);
        assert_eq!(super::normalize_turing_providers_per_page(3).unwrap(), 3);
        assert!(super::normalize_turing_providers_per_page(0).is_err());
        assert!(super::normalize_turing_providers_per_page(4).is_err());
        assert_eq!(
            super::normalize_turing_text_scale("XLARGE").unwrap(),
            "xlarge"
        );
        assert!(super::normalize_turing_text_scale("tiny").is_err());
        assert_eq!(super::normalize_turing_page_seconds(0).unwrap(), 0);
        assert_eq!(super::normalize_turing_page_seconds(12).unwrap(), 12);
        assert!(super::normalize_turing_page_seconds(3).is_err());

        let path = std::env::temp_dir().join(format!(
            "quotadesk-turing-prefs-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let state = WindowPreferencesState::new(path.clone());
        let saved = state
            .remember_turing_preferences(super::TuringDisplayPreferences {
                show_personas: false,
                providers_per_page: 2,
                show_header: false,
                text_scale: "xlarge".into(),
                page_seconds: 12,
                visible_providers: vec!["CODEX".into(), "claude".into(), "codex".into()],
            })
            .expect("save turing prefs");
        assert!(!saved.turing_show_personas);
        assert_eq!(saved.turing_providers_per_page, 2);
        assert!(!saved.turing_show_header);
        assert_eq!(saved.turing_text_scale, "xlarge");
        assert_eq!(saved.turing_page_seconds, 12);
        assert_eq!(saved.turing_visible_providers, vec!["codex", "claude"]);

        let reloaded = WindowPreferencesState::new(path.clone()).snapshot();
        assert!(!reloaded.turing_show_personas);
        assert_eq!(reloaded.turing_providers_per_page, 2);
        assert_eq!(reloaded.turing_visible_providers, vec!["codex", "claude"]);
        std::fs::remove_file(path).expect("remove isolated turing preference fixture");
    }
}

fn open_profile(legacy: &Path, data_dir: &Path) -> Result<connections::LocalDatabase, String> {
    profile_storage::migrate_existing_profile(legacy, data_dir)?;
    fs::create_dir_all(data_dir)
        .map_err(|error| format!("A pasta local do QuotaDesk não pôde ser criada: {error}"))?;
    let database_path = data_dir.join("quotadesk.sqlite3");
    profile_storage::validate_existing_profile(&database_path)?;
    connections::LocalDatabase::open(database_path)
        .map_err(|error| format!("O banco local do QuotaDesk não pôde ser aberto: {error}"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    let open_on_start = std::env::args().any(|argument| argument == "--open");
    let ignore_initial_blur = Arc::new(AtomicBool::new(open_on_start));
    let main_panel_focused = Arc::new(AtomicBool::new(false));
    let modal_open = Arc::new(AtomicBool::new(false));
    let main_panel_focused_for_event = Arc::clone(&main_panel_focused);
    let ignore_initial_blur_for_event = Arc::clone(&ignore_initial_blur);
    let modal_open_for_event = Arc::clone(&modal_open);
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        if let Some(window) = app.get_webview_window("main") {
            show_panel(&window);
        }
    }));
    #[cfg(feature = "native-notifications")]
    let builder = builder.plugin(tauri_plugin_notification::init());
    builder
        .invoke_handler(tauri::generate_handler![
            local_profile,
            app_build_info,
            updates::check_app_update,
            updates::open_app_releases,
            updates::open_provider_update_guide,
            provider_statuses,
            refresh_figma_health,
            quota_export::agent_access,
            quota_export::set_agent_access,
            quota_export::link_codex_account,
            mcp_quota,
            connect_provider,
            usage_history,
            codex_token_usage,
            codex_quota,
            claude_quota,
            claude::configure_claude_status_line,
            claude::claude_t3_source_enabled,
            claude::set_claude_t3_source,
            claude_pending_sessions,
            antigravity_quota,
            local_tools::local_tools,
            panel_watch::panel_alive,
            diagnostics::app_diagnostics,
            connections::connection_catalog,
            connections::provider_connections,
            connections::save_provider_connection,
            connections::set_provider_connection_enabled,
            connections::remove_provider_connection,
            connections::verify_provider_connection,
            turing::turing_screen_status,
            turing::turing_rescan,
            turing::turing_send_frame,
            window_preferences,
            set_provider_preferences,
            set_visual_preferences,
            set_look_preferences,
            open_guide,
            search_weather_places,
            set_weather_location,
            set_weather_unit,
            set_card_preferences,
            set_quota_display_preferences,
            set_panel_modal_open,
            set_tray_gauges,
            set_weather_enabled,
            refresh_weather,
            set_always_on_top,
            set_position_locked,
            exit_application,
            ui_demo_mode,
            set_turing_landscape,
            set_turing_preferences,
            set_pending_notifications,
            set_attention_sound,
            set_renewal_notifications,
            set_refresh_interval,
            set_compact,
            set_turing_enabled,
            open_turing_simulator,
            resize_turing_simulator,
            turing_simulator_ready,
            turing_simulator_step,
            turing_simulator_frame,
            set_antigravity_group,
            startup::startup_is_enabled,
            startup::startup_set_enabled,
            edge_dock_monitors,
            set_edge_dock_settings,
            edge_dock_set_expanded,
            edge_dock_set_pinned,
            edge_dock_open_panel,
            edge_dock_set_layout,
            edge_dock_drag_start,
            edge_dock_drag_move,
            edge_dock_drag_end,
            edge_dock_context_menu,
            minimize_panel,
            hide_panel,
            turing_benchmark_enabled
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let legacy_data_dir = app.path().app_data_dir()?;
            let data_dir = app.path().app_local_data_dir()?;
            let database = match open_profile(&legacy_data_dir, &data_dir) {
                Ok(database) => database,
                Err(reason) => {
                    // The page would ask for data that will never exist.
                    for window in app.webview_windows().into_values() {
                        let _ = window.destroy();
                    }
                    diagnostics::explain_failed_start(&reason);
                    std::process::exit(1);
                }
            };
            diagnostics::record_failures_in(&data_dir);
            // Claude Code's statusLine (exact limits) writes claude-limits.json here; keep its script next to it.
            claude::set_data_dir(data_dir.clone(), database.claude_account_since());
            let _ = claude::install_status_line_script(&data_dir);

            let preferences_state = WindowPreferencesState::new(data_dir.join("window-state.json"));
            let preferences = preferences_state.snapshot();
            app.manage(preferences_state);
            app.manage(claude_hooks::ClaudeHooks::start(
                app.handle().clone(),
                preferences.notify_pending,
                preferences.sound_on_attention,
            ));
            app.manage(renewals::RenewalNotifications::new(
                app.handle().clone(),
                preferences.notify_renewals,
            ));
            let export = std::sync::Arc::new(quota_export::QuotaExport::new(
                data_dir.join("quota-reader"),
            ));
            export.poll(&database);
            app.manage(database);
            app.manage(codex::CodexQuotaCache::with_export(export.clone()));
            app.manage(export);
            app.manage(antigravity::AntigravityQuotaCache::default());
            app.manage(figma::FigmaHealthCache::default());
            app.manage(mcp::McpQuotaCache::default());
            app.manage(connections::AnthropicCostCache::default());
            app.manage(ModalOpenState(Arc::clone(&modal_open)));
            app.manage(panel_watch::PanelWatch::default());
            app.manage(TrayIconCacheState::default());
            app.manage(turing::TuringDisplay::default());
            app.manage(DockDrag::default());
            app.manage(DockLayoutCache::default());
            if let Some(window) = app.get_webview_window("main") {
                let size = panel_size(&preferences);
                let _ = window.set_zoom(preferences.ui_scale);
                let _ = window.set_size(size);
                position_near_tray(&window, &preferences, size);
                let _ = window.set_always_on_top(preferences.always_on_top);
            }

            let open = MenuItem::with_id(app, "open", "Abrir QuotaDesk", true, None::<&str>)?;
            let settings = MenuItem::with_id(app, "settings", "Configurações", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &settings, &quit])?;
            let icon = app.default_window_icon().expect("default app icon").clone();
            let tray = TrayIconBuilder::new()
                .icon(icon)
                .tooltip("QuotaDesk")
                .menu(&menu)
                .show_menu_on_left_click(true)
                .build(app)?;
            app.manage(tray);
            // Creating a window lets the panel's page run its first commands, so everything
            // they use must be registered before this point.
            if preferences.dock_enabled {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = create_edge_dock(app.handle(), &window, &preferences);
                }
            }
            if open_on_start {
                if let Some(window) = app.get_webview_window("main") {
                    show_panel(&window);
                }
            }
            start_background_subscription_polling(app.handle().clone());
            Ok(())
        })
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => {
                if let Some(window) = app.get_webview_window("main") {
                    show_panel(&window);
                }
            }
            "settings" => {
                if let Some(window) = app.get_webview_window("main") {
                    show_panel(&window);
                    let _ = window.emit("quotadesk:open-settings", ());
                }
            }
            id if id.starts_with("dock-") => handle_dock_menu(app, id),
            "quit" => {
                if let Some(window) = app.get_webview_window("main") {
                    let state = app.state::<WindowPreferencesState>();
                    remember_webview_position(&window, &state);
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_window_event(move |window, event| match event {
            WindowEvent::Moved(position) if is_main_panel_window(window.label()) => {
                window
                    .state::<WindowPreferencesState>()
                    .remember_position(position.x, position.y);
            }
            WindowEvent::Focused(true) if is_main_panel_window(window.label()) => {
                main_panel_focused_for_event.store(true, Ordering::Release);
            }
            WindowEvent::Focused(false) if is_main_panel_window(window.label()) => {
                if ignore_initial_blur_for_event.swap(false, Ordering::AcqRel) {
                    main_panel_focused_for_event.store(false, Ordering::Release);
                    return;
                }
                if !main_panel_focused_for_event.swap(false, Ordering::AcqRel) {
                    return;
                }
                let state = window.state::<WindowPreferencesState>();
                remember_window_position(window, &state);
                if !state.lock().always_on_top && !modal_open_for_event.load(Ordering::Acquire) {
                    let _ = window.emit("quotadesk:panel-hidden", ());
                    let _ = window.hide();
                }
            }
            WindowEvent::CloseRequested { api, .. } if is_main_panel_window(window.label()) => {
                api.prevent_close();
                let state = window.state::<WindowPreferencesState>();
                remember_window_position(window, &state);
                let _ = window.emit("quotadesk:panel-hidden", ());
                let _ = window.hide();
            }
            WindowEvent::Destroyed if window.label() == "turing-preview" => {
                let _ = window
                    .app_handle()
                    .emit_to("main", "quotadesk:turing-sim-closed", ());
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            // Every way out passes here, and a position may still be waiting to be written.
            if matches!(event, tauri::RunEvent::Exit) {
                let _ = app.state::<WindowPreferencesState>().save();
            }
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen {
                has_visible_windows: false,
                ..
            } = event
            {
                if let Some(window) = app.get_webview_window("main") {
                    show_panel(&window);
                }
            }
        });
}
