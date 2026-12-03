use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::config::{AndroidSlot, BootConfig, BootMethod, TIMEOUT_CHOICES};
use crate::discover::{BootEntry, BootPayload, El2Drivers, OsKind};
use crate::gfx::{Canvas, Color, FontKind, Rect};

// Palette: Midnight Obsidian + Clean Slate Panels
const BG_MAIN: Color = Color::rgb(10, 14, 22);
const BG_BAR: Color = Color::rgb(14, 20, 32);
const BG_SIDEBAR: Color = Color::rgb(13, 19, 30);
const BG_PANEL: Color = Color::rgb(17, 24, 39);
const BG_CARD: Color = Color::rgb(22, 31, 49);
const BG_CARD_SEL: Color = Color::rgb(28, 44, 72);
const BG_CODE: Color = Color::rgb(11, 16, 27);
const BORDER_SUBTLE: Color = Color::rgb(35, 49, 74);
const BORDER_ACCENT: Color = Color::rgb(56, 189, 248);

const TEXT_PRIMARY: Color = Color::rgb(248, 250, 252);
const TEXT_SECONDARY: Color = Color::rgb(148, 163, 184);
const TEXT_MUTED: Color = Color::rgb(100, 116, 139);

const ACCENT_CYAN: Color = Color::rgb(56, 189, 248);
const ACCENT_GREEN: Color = Color::rgb(52, 211, 153);
const ACCENT_AMBER: Color = Color::rgb(251, 191, 36);
const ACCENT_PURPLE: Color = Color::rgb(167, 139, 250);
const ACCENT_RED: Color = Color::rgb(248, 113, 113);

pub const BUILD_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

pub const CMDLINE_PRESETS: [&str; 8] = [
    "loglevel=7",
    "earlycon",
    "init=/bin/sh",
    "single",
    "nomodeset",
    "clk_ignore_unused",
    "pd_ignore_unused",
    "efi=novamap",
];

pub fn payload_override_key(entry: &BootEntry, cfg: &BootConfig) -> String {
    let method = entry.active_method(cfg).as_str();
    let slot = if entry.active_supports_ab(cfg) {
        cfg.android_slot.as_str()
    } else {
        "none"
    };
    let el = if entry.active_supports_el2(cfg) {
        if cfg.linux_el2 {
            "el2"
        } else {
            "el1"
        }
    } else {
        "std"
    };
    format!("{}|{}|{}|{}", entry.id, method, slot, el)
}

#[derive(Clone, Debug)]
pub struct CmdlineEditor {
    pub key: String,
    pub entry_title: String,
    pub context_label: String,
    pub original: String,
    pub text: String,
    pub cursor: usize,
    pub shift: bool,
}

impl CmdlineEditor {
    pub fn new(
        key: String,
        entry_title: String,
        context_label: String,
        original: String,
        initial: String,
    ) -> Self {
        let cursor = initial.len();
        Self {
            key,
            entry_title,
            context_label,
            original,
            text: initial,
            cursor,
            shift: false,
        }
    }

    pub fn insert_char(&mut self, ch: char) {
        if !(' '..='~').contains(&ch) || self.text.len() >= 1024 {
            return;
        }
        let pos = self.cursor.min(self.text.len());
        self.text.insert(pos, ch);
        self.cursor = pos + ch.len_utf8();
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 || self.text.is_empty() {
            return;
        }
        let pos = self.cursor.min(self.text.len());
        if let Some((prev, _)) = self.text[..pos].char_indices().next_back() {
            self.text.remove(prev);
            self.cursor = prev;
        }
    }

    pub fn delete(&mut self) {
        let pos = self.cursor.min(self.text.len());
        if pos < self.text.len() {
            self.text.remove(pos);
        }
    }

    pub fn move_left(&mut self) {
        let pos = self.cursor.min(self.text.len());
        if let Some((prev, _)) = self.text[..pos].char_indices().next_back() {
            self.cursor = prev;
        }
    }

    pub fn move_right(&mut self) {
        let pos = self.cursor.min(self.text.len());
        if let Some(ch) = self.text[pos..].chars().next() {
            self.cursor = pos + ch.len_utf8();
        }
    }

    pub fn move_home(&mut self) {
        self.cursor = 0;
    }

    pub fn move_end(&mut self) {
        self.cursor = self.text.len();
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    pub fn reset_original(&mut self) {
        self.text = self.original.clone();
        self.cursor = self.text.len();
    }

    pub fn has_token(&self, token: &str) -> bool {
        self.text.split_whitespace().any(|w| w == token)
    }

    pub fn toggle_token(&mut self, token: &str) {
        if self.has_token(token) {
            let kept: Vec<&str> = self
                .text
                .split_whitespace()
                .filter(|&w| w != token)
                .collect();
            self.text = kept.join(" ");
        } else {
            let trimmed = self.text.trim_end();
            if trimmed.is_empty() {
                self.text = String::from(token);
            } else {
                self.text = format!("{} {}", trimmed, token);
            }
        }
        self.cursor = self.text.len();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarSel {
    Entry(usize),
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusPane {
    Sidebar,
    SettingsPane,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingFocus {
    Timeout,
    DefaultEntry,
    EntryGrouping,
    PtrSpeed,
    BiosSetup,
    Reboot,
    Shutdown,
    BackToMenu,
}

const SETTINGS_ORDER: [SettingFocus; 8] = [
    SettingFocus::Timeout,
    SettingFocus::DefaultEntry,
    SettingFocus::EntryGrouping,
    SettingFocus::PtrSpeed,
    SettingFocus::BiosSetup,
    SettingFocus::Reboot,
    SettingFocus::Shutdown,
    SettingFocus::BackToMenu,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickAction {
    SelectEntry(usize),
    OpenSettings,
    BootSelected,
    SetSelectedDefault,
    SetBootMethod(BootMethod),
    SetAndroidSlot(AndroidSlot),
    SetLinuxEl2(bool),
    OpenCmdlineEditor,
    ResetCmdline,
    EditorKey(char),
    EditorBackspace,
    EditorLeft,
    EditorRight,
    EditorToggleShift,
    EditorClear,
    EditorReset,
    EditorTogglePreset(usize),
    EditorApply,
    EditorApplyAndBoot,
    EditorCancel,
    SetTimeout(u8),
    CycleDefault,
    SetGrouping(bool),
    SetPtrSpeed(u8),
    BiosSetup,
    Reboot,
    Shutdown,
    BackToMenu,
}

pub struct UiState {
    pub entry_count: usize,
    pub sidebar_sel: SidebarSel,
    pub last_entry_idx: usize,
    pub focus: FocusPane,
    pub setting_idx: usize,
    pub scroll_top: usize,
    pub device_name: String,
    pub bios_ver: String,
    pub current_el: u8,
    pub touch_ready: bool,
    pub toast: Option<(String, bool)>,
    pub countdown_ms: Option<u64>,
    pub countdown_total_ms: u64,
    pub hit_boxes: Vec<(Rect, ClickAction)>,
    pub progress_bar_rect: Rect,
    pub timer_pill_rect: Rect,
    pub cmdline_overrides: Vec<(String, String)>,
    pub cmdline_editor: Option<CmdlineEditor>,
}

impl UiState {
    pub fn new(
        entry_count: usize,
        initial_entry: usize,
        device_name: String,
        bios_ver: String,
        current_el: u8,
        touch_ready: bool,
        timeout_secs: u8,
    ) -> Self {
        let initial = if entry_count > 0 {
            initial_entry.min(entry_count - 1)
        } else {
            0
        };
        let sidebar_sel = if entry_count > 0 {
            SidebarSel::Entry(initial)
        } else {
            SidebarSel::Settings
        };
        let total_ms = (timeout_secs as u64) * 1000;
        let countdown_ms = if timeout_secs > 0 && entry_count > 0 {
            Some(total_ms)
        } else {
            None
        };

        Self {
            entry_count,
            sidebar_sel,
            last_entry_idx: initial,
            focus: FocusPane::Sidebar,
            setting_idx: 0,
            scroll_top: 0,
            device_name,
            bios_ver,
            current_el,
            touch_ready,
            toast: None,
            countdown_ms,
            countdown_total_ms: total_ms,
            hit_boxes: Vec::new(),
            progress_bar_rect: Rect::new(0, 108, 2560, 6),
            timer_pill_rect: Rect::new(2300, 30, 210, 48),
            cmdline_overrides: Vec::new(),
            cmdline_editor: None,
        }
    }

    pub fn get_cmdline_override(&self, key: &str) -> Option<&str> {
        self.cmdline_overrides
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn set_cmdline_override(&mut self, key: String, val: String, original: &str) {
        if val == original {
            self.clear_cmdline_override(&key);
            return;
        }
        if let Some((_, existing)) = self.cmdline_overrides.iter_mut().find(|(k, _)| k == &key) {
            *existing = val;
        } else {
            self.cmdline_overrides.push((key, val));
        }
    }

    pub fn clear_cmdline_override(&mut self, key: &str) {
        self.cmdline_overrides.retain(|(k, _)| k != key);
    }

    pub fn cancel_countdown(&mut self) {
        self.countdown_ms = None;
    }

    pub fn current_setting(&self) -> SettingFocus {
        SETTINGS_ORDER[self.setting_idx % SETTINGS_ORDER.len()]
    }

    pub fn move_up(&mut self) {
        match self.focus {
            FocusPane::Sidebar => {
                if self.entry_count == 0 {
                    self.sidebar_sel = SidebarSel::Settings;
                    return;
                }
                match self.sidebar_sel {
                    SidebarSel::Entry(0) => self.sidebar_sel = SidebarSel::Settings,
                    SidebarSel::Entry(i) => {
                        self.sidebar_sel = SidebarSel::Entry(i - 1);
                        self.last_entry_idx = i - 1;
                    }
                    SidebarSel::Settings => {
                        let last = self.entry_count - 1;
                        self.sidebar_sel = SidebarSel::Entry(last);
                        self.last_entry_idx = last;
                    }
                }
            }
            FocusPane::SettingsPane => {
                if self.setting_idx == 0 {
                    self.setting_idx = SETTINGS_ORDER.len() - 1;
                } else {
                    self.setting_idx -= 1;
                }
            }
        }
    }

    pub fn move_down(&mut self) {
        match self.focus {
            FocusPane::Sidebar => {
                if self.entry_count == 0 {
                    self.sidebar_sel = SidebarSel::Settings;
                    return;
                }
                match self.sidebar_sel {
                    SidebarSel::Entry(i) if i + 1 < self.entry_count => {
                        self.sidebar_sel = SidebarSel::Entry(i + 1);
                        self.last_entry_idx = i + 1;
                    }
                    SidebarSel::Entry(_) => self.sidebar_sel = SidebarSel::Settings,
                    SidebarSel::Settings => {
                        self.sidebar_sel = SidebarSel::Entry(0);
                        self.last_entry_idx = 0;
                    }
                }
            }
            FocusPane::SettingsPane => {
                self.setting_idx = (self.setting_idx + 1) % SETTINGS_ORDER.len();
            }
        }
    }

    pub fn hit_test(&self, x: i32, y: i32) -> Option<ClickAction> {
        for &(rect, action) in self.hit_boxes.iter().rev() {
            if rect.contains(x, y) {
                return Some(action);
            }
        }
        None
    }

    fn os_accent(kind: OsKind) -> Color {
        match kind {
            OsKind::Windows => ACCENT_CYAN,
            OsKind::Android => ACCENT_GREEN,
            OsKind::Linux => ACCENT_AMBER,
            OsKind::Tools => ACCENT_PURPLE,
            OsKind::Generic => TEXT_SECONDARY,
        }
    }

    fn default_label(&self, entries: &[BootEntry], cfg: &BootConfig) -> String {
        if cfg.default_id == "@last" {
            return String::from("Remember Last Booted");
        }
        if cfg.default_id.is_empty() {
            return entries
                .first()
                .map(|e| format!("First ({})", e.title))
                .unwrap_or_else(|| String::from("First Entry"));
        }
        entries
            .iter()
            .find(|e| e.id == cfg.default_id)
            .map(|e| e.title.clone())
            .unwrap_or_else(|| cfg.default_id.clone())
    }

    fn is_entry_default(entry: &BootEntry, idx: usize, cfg: &BootConfig) -> bool {
        if cfg.default_id.is_empty() {
            idx == 0
        } else if cfg.default_id == "@last" {
            !cfg.last_booted_id.is_empty() && entry.id == cfg.last_booted_id
        } else {
            entry.id == cfg.default_id
        }
    }

    /// Partial-rect update for countdown progress bar + header timer pill (<1ms Blt, never blocks touch!).
    pub fn render_countdown_only(&self, canvas: &mut Canvas, cfg: &BootConfig) {
        // 1. Thin 6px progress bar
        let r = self.progress_bar_rect;
        canvas.fill_rect(r.x, r.y, r.w, r.h, Color::rgb(20, 30, 48));
        if let Some(rem) = self.countdown_ms {
            if let Some(fill_w) = (rem * r.w as u64).checked_div(self.countdown_total_ms) {
                canvas.fill_rect(r.x, r.y, fill_w as usize, r.h, ACCENT_CYAN);
            }
        }
        canvas.present_rect(r.x, r.y, r.w, r.h);

        // 2. Small top-right countdown pill
        let tp = self.timer_pill_rect;
        canvas.fill_rect(tp.x, tp.y, tp.w, tp.h, BG_BAR);
        self.draw_timer_pill(canvas, cfg);
        canvas.present_rect(tp.x, tp.y, tp.w, tp.h);
    }

    fn draw_timer_pill(&self, canvas: &mut Canvas, cfg: &BootConfig) {
        let tp = self.timer_pill_rect;
        let text = match self.countdown_ms {
            Some(ms) => format!("Auto {}s", ms.div_ceil(1000)),
            None => {
                if cfg.timeout_secs == 0 {
                    String::from("Manual")
                } else {
                    format!("Paused ({}s)", cfg.timeout_secs)
                }
            }
        };
        let active = self.countdown_ms.is_some();
        canvas.fill_rounded_rect(
            tp.x,
            tp.y,
            tp.w,
            tp.h,
            12,
            if active {
                Color::rgb(18, 44, 68)
            } else {
                BG_CARD
            },
        );
        canvas.stroke_rounded_rect(
            tp.x,
            tp.y,
            tp.w,
            tp.h,
            12,
            1,
            if active { ACCENT_CYAN } else { BORDER_SUBTLE },
        );
        let tw = canvas.measure_text(FontKind::Mono, &text);
        canvas.draw_text(
            FontKind::Mono,
            tp.x + tp.w.saturating_sub(tw) / 2,
            tp.y + 10,
            &text,
            if active { ACCENT_CYAN } else { TEXT_SECONDARY },
        );
    }

    /// Render the full wireframe layout:
    ///   Top Bar:  [Logo] gaokunBoot                         Device info & Build info | Timer
    ///   Left:     Main Boot Menu (OS cards only) + bottom-pinned [Settings] button
    ///   Right:    OS specific info & Settings   OR   GaokunBoot Settings
    pub fn render(
        &mut self,
        canvas: &mut Canvas,
        entries: &[BootEntry],
        cfg: &BootConfig,
        el2_drivers: &El2Drivers,
    ) {
        self.hit_boxes.clear();
        let w = canvas.w;
        let h = canvas.h;
        canvas.clear(BG_MAIN);

        let header_h = 108usize;
        let bar_h = 6usize;
        let body_y = header_h + bar_h;
        let body_h = h.saturating_sub(body_y);
        let sidebar_w = (w * 29 / 100).clamp(320, 760).min(w / 2);

        self.progress_bar_rect = Rect::new(0, header_h, w, bar_h);

        // =========================================================================
        // 1. TOP BAR (Logo + Title on Left | Device info & Build info on Right)
        // =========================================================================
        canvas.fill_rect(0, 0, w, header_h, BG_BAR);
        canvas.fill_rect(0, header_h - 1, w, 1, BORDER_SUBTLE);

        // Custom vector logo + brand title
        canvas.draw_brand_logo(32, 20, 68);
        canvas.draw_text(FontKind::Large, 120, 18, "gaokunBoot", TEXT_PRIMARY);

        // Top-right timer pill (fixed box for fast dirty-rect updates!)
        let timer_w = 196usize;
        self.timer_pill_rect = Rect::new(w - 36 - timer_w, 30, timer_w, 48);
        self.draw_timer_pill(canvas, cfg);

        // Device info & Build info right next to timer pill
        let touch_tag = if self.touch_ready {
            "Touch ON"
        } else {
            "Touch OFF"
        };
        let info_str = format!(
            "{}  |  {}  |  EL{}  |  {}  |  gaokunBoot {}",
            self.device_name, self.bios_ver, self.current_el, touch_tag, BUILD_VERSION
        );
        let info_w = canvas.measure_text(FontKind::Mono, &info_str);
        let info_x = self.timer_pill_rect.x.saturating_sub(28 + info_w);
        canvas.draw_text(FontKind::Mono, info_x, 40, &info_str, TEXT_SECONDARY);

        // Thin progress bar right below top bar
        let r = self.progress_bar_rect;
        canvas.fill_rect(r.x, r.y, r.w, r.h, Color::rgb(20, 30, 48));
        if let Some(rem) = self.countdown_ms {
            if let Some(fill_w) = (rem * r.w as u64).checked_div(self.countdown_total_ms) {
                canvas.fill_rect(r.x, r.y, fill_w as usize, r.h, ACCENT_CYAN);
            }
        }

        // =========================================================================
        // 2. LEFT SIDEBAR (Main Boot Menu + Bottom-Pinned Settings Button)
        // =========================================================================
        canvas.fill_rect(0, body_y, sidebar_w, body_h, BG_SIDEBAR);
        canvas.fill_rect(sidebar_w, body_y, 2, body_h, BORDER_SUBTLE);

        let sb_pad = 28usize;
        let sb_inner_w = sidebar_w - sb_pad * 2;

        // Bottom-pinned Settings button geometry
        let settings_btn_h = 98usize;
        let settings_btn_y = h - sb_pad - settings_btn_h;
        let settings_rect = Rect::new(sb_pad, settings_btn_y, sb_inner_w, settings_btn_h);

        // Main Boot Menu container area
        let menu_top = body_y + 28;
        let menu_bottom = settings_btn_y - 28;

        canvas.draw_text(
            FontKind::Mono,
            sb_pad + 6,
            menu_top,
            &format!("MAIN BOOT MENU  ({})", entries.len()),
            TEXT_MUTED,
        );

        let list_start_y = menu_top + 42;
        let card_h = 126usize;
        let card_gap = 16usize;
        let max_visible = ((menu_bottom.saturating_sub(list_start_y)) + card_gap) / (card_h + card_gap);
        let max_visible = max_visible.max(1);

        if let SidebarSel::Entry(idx) = self.sidebar_sel {
            if idx < self.scroll_top {
                self.scroll_top = idx;
            } else if idx >= self.scroll_top + max_visible {
                self.scroll_top = idx + 1 - max_visible;
            }
        }

        let mut cy = list_start_y;
        for (idx, entry) in entries.iter().enumerate().skip(self.scroll_top) {
            if cy + card_h > menu_bottom {
                canvas.draw_text(
                    FontKind::Mono,
                    sb_pad + 12,
                    menu_bottom.saturating_sub(28),
                    "... more entries below ...",
                    TEXT_MUTED,
                );
                break;
            }

            let is_sel = self.sidebar_sel == SidebarSel::Entry(idx);
            let accent = Self::os_accent(entry.kind);
            let card_rect = Rect::new(sb_pad, cy, sb_inner_w, card_h);
            self.hit_boxes.push((card_rect, ClickAction::SelectEntry(idx)));

            canvas.fill_rounded_rect(
                card_rect.x,
                card_rect.y,
                card_rect.w,
                card_rect.h,
                20,
                if is_sel { BG_CARD_SEL } else { BG_CARD },
            );
            if is_sel {
                canvas.stroke_rounded_rect(
                    card_rect.x,
                    card_rect.y,
                    card_rect.w,
                    card_rect.h,
                    20,
                    3,
                    accent,
                );
                canvas.fill_rounded_rect(
                    card_rect.x + 12,
                    card_rect.y + 24,
                    8,
                    card_rect.h - 48,
                    4,
                    accent,
                );
            } else {
                canvas.stroke_rounded_rect(
                    card_rect.x,
                    card_rect.y,
                    card_rect.w,
                    card_rect.h,
                    20,
                    1,
                    BORDER_SUBTLE,
                );
            }

            // Vector OS Icon
            canvas.draw_os_icon(card_rect.x + 32, card_rect.y + 27, 72, entry.kind);

            // Title & live subtitle
            let tx = card_rect.x + 124;
            let is_def = Self::is_entry_default(entry, idx, cfg);
            let def_reserve = if is_def { 112 } else { 20 };
            canvas.draw_text_ellipsis(
                FontKind::Ui,
                tx,
                card_rect.y + 22,
                card_rect.w.saturating_sub(124 + def_reserve),
                &entry.title,
                TEXT_PRIMARY,
            );

            let mut sub = if entry.has_both_methods() {
                format!("{} | {}", entry.active_variant(cfg).label, entry.volume_label)
            } else {
                entry.subtitle.clone()
            };
            if entry.active_supports_ab(cfg) {
                sub = format!("{} | {}", cfg.android_slot.label(), sub);
            }
            if entry.active_supports_el2(cfg) {
                let el_tag = if cfg.linux_el2 { "EL2" } else { "EL1" };
                sub = format!("{} | {}", sub, el_tag);
            }
            canvas.draw_text_ellipsis(
                FontKind::Mono,
                tx,
                card_rect.y + 74,
                card_rect.w.saturating_sub(124 + 20),
                &sub,
                TEXT_SECONDARY,
            );

            if is_def {
                let dx = card_rect.x + card_rect.w - 102;
                canvas.fill_rounded_rect(dx, card_rect.y + 26, 84, 34, 8, Color::rgb(18, 54, 44));
                canvas.stroke_rounded_rect(dx, card_rect.y + 26, 84, 34, 8, 1, ACCENT_GREEN);
                canvas.draw_text(FontKind::Mono, dx + 14, card_rect.y + 29, "DEF", ACCENT_GREEN);
            }

            cy += card_h + card_gap;
        }

        // Divider above pinned Settings button
        canvas.fill_rect(sb_pad, settings_btn_y - 16, sb_inner_w, 1, BORDER_SUBTLE);

        // Bottom-pinned Settings Button (matches wireframe!)
        let settings_active = self.sidebar_sel == SidebarSel::Settings;
        canvas.fill_rounded_rect(
            settings_rect.x,
            settings_rect.y,
            settings_rect.w,
            settings_rect.h,
            20,
            if settings_active {
                BG_CARD_SEL
            } else {
                BG_CARD
            },
        );
        canvas.stroke_rounded_rect(
            settings_rect.x,
            settings_rect.y,
            settings_rect.w,
            settings_rect.h,
            20,
            if settings_active { 3 } else { 1 },
            if settings_active {
                ACCENT_CYAN
            } else {
                BORDER_SUBTLE
            },
        );
        canvas.draw_os_icon(settings_rect.x + 28, settings_rect.y + 21, 56, OsKind::Tools);
        canvas.draw_text(
            FontKind::Ui,
            settings_rect.x + 106,
            settings_rect.y + 26,
            "Settings",
            if settings_active {
                ACCENT_CYAN
            } else {
                TEXT_PRIMARY
            },
        );
        let st_hint = if self.focus == FocusPane::SettingsPane {
            "Active"
        } else {
            "gaokunBoot"
        };
        let shw = canvas.measure_text(FontKind::Mono, st_hint);
        canvas.draw_text(
            FontKind::Mono,
            settings_rect.x + settings_rect.w - shw - 28,
            settings_rect.y + 35,
            st_hint,
            if settings_active {
                ACCENT_CYAN
            } else {
                TEXT_MUTED
            },
        );
        self.hit_boxes.push((settings_rect, ClickAction::OpenSettings));

        // =========================================================================
        // 3. RIGHT MAIN PANE: OS specific info & Settings  OR  GaokunBoot Settings
        // =========================================================================
        let right_x = sidebar_w + 2;
        let right_w = w - right_x;
        let pad = 52usize;
        let px = right_x + pad;
        let py = body_y + 40;
        let pw = right_w - pad * 2;
        let ph = body_h - 40 - 36;

        match self.sidebar_sel {
            SidebarSel::Entry(e_idx) if e_idx < entries.len() => {
                self.render_os_pane(canvas, px, py, pw, ph, e_idx, &entries[e_idx], cfg, el2_drivers);
            }
            _ => {
                self.render_settings_pane(canvas, px, py, pw, ph, entries, cfg);
            }
        }

        if let Some(editor) = self.cmdline_editor.clone() {
            self.render_cmdline_editor_modal(canvas, &editor);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_os_pane(
        &mut self,
        canvas: &mut Canvas,
        px: usize,
        py: usize,
        pw: usize,
        ph: usize,
        e_idx: usize,
        entry: &BootEntry,
        cfg: &BootConfig,
        el2_drivers: &El2Drivers,
    ) {
        let accent = Self::os_accent(entry.kind);
        let is_def = Self::is_entry_default(entry, e_idx, cfg);
        let active_method = entry.active_method(cfg);
        let active_variant = entry.active_variant(cfg);
        let active_payload = entry.active_payload(cfg);
        let has_both = entry.has_both_methods();
        let supports_ab = entry.active_supports_ab(cfg);
        let supports_el2 = entry.active_supports_el2(cfg);

        // Hero Row
        canvas.draw_os_icon(px, py, 112, entry.kind);
        let hx = px + 144;
        canvas.draw_text_ellipsis(
            FontKind::Large,
            hx,
            py - 4,
            pw.saturating_sub(144),
            &entry.title,
            TEXT_PRIMARY,
        );

        let badge_y = py + 70;
        let mut bx = hx;
        bx = Self::draw_pill(canvas, bx, badge_y, entry.kind.label(), accent);
        bx = Self::draw_pill(
            canvas,
            bx + 12,
            badge_y,
            entry.mode_label(cfg),
            TEXT_SECONDARY,
        );
        if supports_ab {
            bx = Self::draw_pill(canvas, bx + 12, badge_y, cfg.android_slot.label(), ACCENT_GREEN);
        }
        if is_def {
            let _ = Self::draw_pill(canvas, bx + 12, badge_y, "DEFAULT", ACCENT_CYAN);
        }

        let mut cy = py + 140;
        canvas.fill_rect(px, cy, pw, 2, BORDER_SUBTLE);
        cy += 28;

        // OS-Specific Settings Section (matches wireframe "OS specific info & Settings")
        canvas.draw_text(FontKind::Mono, px, cy, "OS SPECIFIC SETTINGS", TEXT_MUTED);
        cy += 38;

        if has_both {
            let row_h = 84usize;
            canvas.fill_rounded_rect(px, cy, pw, row_h, 18, BG_PANEL);
            canvas.stroke_rounded_rect(px, cy, pw, row_h, 18, 1, BORDER_SUBTLE);
            canvas.draw_text(FontKind::Ui, px + 28, cy + 19, "Boot Method  [M]", TEXT_PRIMARY);

            let seg_w = 270usize;
            let seg_h = 58usize;
            let seg_y = cy + 13;
            let r_right = Rect::new(px + pw - 20 - seg_w, seg_y, seg_w, seg_h);
            let r_left = Rect::new(r_right.x - 16 - seg_w, seg_y, seg_w, seg_h);

            let (left_m, left_lbl, right_m, right_lbl) = if entry.kind == OsKind::Android {
                (
                    BootMethod::Chainload,
                    entry.chainload_label(),
                    BootMethod::DirectStub,
                    entry.direct_label(),
                )
            } else {
                (
                    BootMethod::DirectStub,
                    entry.direct_label(),
                    BootMethod::Chainload,
                    entry.chainload_label(),
                )
            };

            Self::draw_seg_ui(
                canvas,
                r_left,
                left_lbl,
                active_method == left_m,
                accent,
            );
            Self::draw_seg_ui(
                canvas,
                r_right,
                right_lbl,
                active_method == right_m,
                accent,
            );
            self.hit_boxes
                .push((r_left, ClickAction::SetBootMethod(left_m)));
            self.hit_boxes
                .push((r_right, ClickAction::SetBootMethod(right_m)));
            cy += row_h + 16;
        }

        if supports_ab {
            let row_h = 84usize;
            canvas.fill_rounded_rect(px, cy, pw, row_h, 18, BG_PANEL);
            canvas.stroke_rounded_rect(px, cy, pw, row_h, 18, 1, BORDER_SUBTLE);
            canvas.draw_text(FontKind::Ui, px + 28, cy + 19, "Android Slot  [S]", TEXT_PRIMARY);

            let seg_w = 240usize;
            let seg_h = 58usize;
            let seg_y = cy + 13;
            let r_b = Rect::new(px + pw - 20 - seg_w, seg_y, seg_w, seg_h);
            let r_a = Rect::new(r_b.x - 16 - seg_w, seg_y, seg_w, seg_h);
            Self::draw_seg_ui(
                canvas,
                r_a,
                "Slot A (_a)",
                cfg.android_slot == AndroidSlot::A,
                ACCENT_GREEN,
            );
            Self::draw_seg_ui(
                canvas,
                r_b,
                "Slot B (_b)",
                cfg.android_slot == AndroidSlot::B,
                ACCENT_GREEN,
            );
            self.hit_boxes
                .push((r_a, ClickAction::SetAndroidSlot(AndroidSlot::A)));
            self.hit_boxes
                .push((r_b, ClickAction::SetAndroidSlot(AndroidSlot::B)));
            cy += row_h + 16;
        }

        if supports_el2 {
            let row_h = 84usize;
            canvas.fill_rounded_rect(px, cy, pw, row_h, 18, BG_PANEL);
            canvas.stroke_rounded_rect(px, cy, pw, row_h, 18, 1, BORDER_SUBTLE);
            canvas.draw_text(FontKind::Ui, px + 28, cy + 19, "Privilege Level  [E]", TEXT_PRIMARY);

            let entry_has_slbounce = active_variant
                .el2_drivers
                .iter()
                .chain(active_variant.drivers.iter())
                .any(|d| d.to_ascii_lowercase().contains("slbounce"));
            let drv_lbl = if el2_drivers.is_ready() || entry_has_slbounce {
                if entry.has_paired_el2(cfg) {
                    ("Paired EL1/EL2 Ready", ACCENT_GREEN)
                } else {
                    ("slbounce.efi Ready", ACCENT_GREEN)
                }
            } else {
                ("Put slbounce.efi in \\EFI\\gaokunBoot\\drivers\\", ACCENT_AMBER)
            };
            let seg_w = 240usize;
            let seg_h = 58usize;
            let seg_y = cy + 13;
            let r_2 = Rect::new(px + pw - 20 - seg_w, seg_y, seg_w, seg_h);
            let r_1 = Rect::new(r_2.x - 16 - seg_w, seg_y, seg_w, seg_h);
            let drv_x = px + 390;
            if r_1.x > drv_x + 40 {
                canvas.draw_text_ellipsis(
                    FontKind::Mono,
                    drv_x,
                    cy + 28,
                    r_1.x.saturating_sub(drv_x + 18),
                    drv_lbl.0,
                    drv_lbl.1,
                );
            }
            Self::draw_seg_ui(canvas, r_1, "EL1 (QHEE)", !cfg.linux_el2, ACCENT_CYAN);
            Self::draw_seg_ui(canvas, r_2, "EL2 (KVM)", cfg.linux_el2, ACCENT_AMBER);
            self.hit_boxes.push((r_1, ClickAction::SetLinuxEl2(false)));
            self.hit_boxes.push((r_2, ClickAction::SetLinuxEl2(true)));
            cy += row_h + 16;
        }

        if !has_both && !supports_ab && !supports_el2 {
            let row_h = 74usize;
            canvas.fill_rounded_rect(px, cy, pw, row_h, 16, BG_PANEL);
            canvas.stroke_rounded_rect(px, cy, pw, row_h, 16, 1, BORDER_SUBTLE);
            let note = match entry.kind {
                OsKind::Windows => "Windows ARM64 UEFI Chainload  |  Preserves original HUAWEI / Qualcomm ACPI tables",
                OsKind::Tools => "UEFI Utility / Fastboot Tool  |  Direct EFI application launch",
                _ => "Standard UEFI Boot Target",
            };
            canvas.draw_text_ellipsis(FontKind::Mono, px + 26, cy + 23, pw - 52, note, TEXT_SECONDARY);
            cy += row_h + 16;
        }

        // OS Info Card
        cy += 8;
        canvas.draw_text(FontKind::Mono, px, cy, "BOOT TARGET DETAILS", TEXT_MUTED);
        cy += 38;

        let btn_h = 94usize;
        let btn_y = py + ph - btn_h;
        let toast_h = if self.toast.is_some() { 64 } else { 0 };
        let info_bottom = btn_y.saturating_sub(24 + toast_h);

        if info_bottom > cy + 120 {
            let card_h = info_bottom - cy;
            canvas.fill_rounded_rect(px, cy, pw, card_h, 22, BG_PANEL);
            canvas.stroke_rounded_rect(px, cy, pw, card_h, 22, 1, BORDER_SUBTLE);

            let mut iy = cy + 28;
            let ix = px + 32;
            let iw = pw - 64;

            let active_src = entry.active_source_id(cfg);
            let active_ver = entry.active_version(cfg);
            iy = Self::draw_kv(
                canvas,
                ix,
                iy,
                iw,
                "Source",
                &format!("{}  ({})", entry.volume_label, active_src),
            );
            if !active_ver.is_empty() {
                iy = Self::draw_kv(canvas, ix, iy, iw, "Version", active_ver);
            }

            let options_str: &str;
            match active_payload {
                BootPayload::Efi { path, options } => {
                    iy = Self::draw_kv(canvas, ix, iy, iw, "EFI Image", path);
                    options_str = options;
                }
                BootPayload::Linux {
                    kernel,
                    initrd,
                    devicetree,
                    el2_devicetree,
                    options,
                } => {
                    iy = Self::draw_kv(canvas, ix, iy, iw, "Kernel", kernel);
                    let dtb_disp = if cfg.linux_el2 && el2_devicetree.is_some() {
                        el2_devicetree.as_deref()
                    } else {
                        devicetree.as_deref()
                    };
                    if let Some(dtb) = dtb_disp {
                        iy = Self::draw_kv(canvas, ix, iy, iw, "DeviceTree", dtb);
                    }
                    if let Some(rd) = initrd {
                        iy = Self::draw_kv(canvas, ix, iy, iw, "Initrd", rd);
                    }
                    options_str = options;
                }
            }

            // Boot options well (interactive: tap or press [C] to edit session cmdline)
            iy += 10;
            let well_bottom = cy + card_h - 24;
            if well_bottom > iy + 64 {
                let wh = well_bottom - iy;
                let ov_key = payload_override_key(entry, cfg);
                let ov_val = self.get_cmdline_override(&ov_key).map(String::from);
                let is_modified = ov_val.is_some();
                let effective_opts = ov_val.unwrap_or_else(|| String::from(options_str));

                canvas.fill_rounded_rect(ix, iy, iw, wh, 14, BG_CODE);
                canvas.stroke_rounded_rect(
                    ix,
                    iy,
                    iw,
                    wh,
                    14,
                    if is_modified { 2 } else { 1 },
                    if is_modified { ACCENT_AMBER } else { BORDER_SUBTLE },
                );
                // Push broader well hitbox first so smaller header buttons win reverse-order hit_test
                self.hit_boxes
                    .push((Rect::new(ix, iy, iw, wh), ClickAction::OpenCmdlineEditor));

                let hdr_x = ix + 20;
                let hdr_y = iy + 14;
                canvas.draw_text(FontKind::Mono, hdr_x, hdr_y, "BOOT OPTIONS / CMDLINE", TEXT_MUTED);
                if is_modified {
                    let lbl_w = canvas.measure_text(FontKind::Mono, "BOOT OPTIONS / CMDLINE");
                    let _ = Self::draw_pill(
                        canvas,
                        hdr_x + lbl_w + 16,
                        iy + 9,
                        "MODIFIED",
                        ACCENT_AMBER,
                    );
                }

                // Compact Edit / Reset pill buttons in top-right corner of well
                let edit_w = 136usize;
                let btn_top = iy + 9;
                let edit_rect = Rect::new(ix + iw - 16 - edit_w, btn_top, edit_w, 38);
                canvas.fill_rounded_rect(edit_rect.x, edit_rect.y, edit_rect.w, edit_rect.h, 10, BG_CARD);
                canvas.stroke_rounded_rect(
                    edit_rect.x,
                    edit_rect.y,
                    edit_rect.w,
                    edit_rect.h,
                    10,
                    1,
                    ACCENT_CYAN,
                );
                let elbl = "Edit [C]";
                let elw = canvas.measure_text(FontKind::Mono, elbl);
                canvas.draw_text(
                    FontKind::Mono,
                    edit_rect.x + edit_rect.w.saturating_sub(elw) / 2,
                    edit_rect.y + 5,
                    elbl,
                    ACCENT_CYAN,
                );
                self.hit_boxes
                    .push((edit_rect, ClickAction::OpenCmdlineEditor));

                if is_modified {
                    let rst_w = 104usize;
                    let rst_rect = Rect::new(edit_rect.x - 10 - rst_w, btn_top, rst_w, 38);
                    canvas.fill_rounded_rect(
                        rst_rect.x,
                        rst_rect.y,
                        rst_rect.w,
                        rst_rect.h,
                        10,
                        BG_CARD,
                    );
                    canvas.stroke_rounded_rect(
                        rst_rect.x,
                        rst_rect.y,
                        rst_rect.w,
                        rst_rect.h,
                        10,
                        1,
                        ACCENT_AMBER,
                    );
                    let rlbl = "Reset";
                    let rlw = canvas.measure_text(FontKind::Mono, rlbl);
                    canvas.draw_text(
                        FontKind::Mono,
                        rst_rect.x + rst_rect.w.saturating_sub(rlw) / 2,
                        rst_rect.y + 5,
                        rlbl,
                        ACCENT_AMBER,
                    );
                    self.hit_boxes.push((rst_rect, ClickAction::ResetCmdline));
                }

                let max_lines = (wh.saturating_sub(62)) / (FontKind::Mono.line_height() + 4);
                let disp = if effective_opts.is_empty() {
                    "<none - tap or press [C] to add options>"
                } else {
                    &effective_opts
                };
                canvas.draw_wrapped_text(
                    FontKind::Mono,
                    ix + 20,
                    iy + 52,
                    iw - 40,
                    max_lines.max(1),
                    disp,
                    if effective_opts.is_empty() {
                        TEXT_MUTED
                    } else if is_modified {
                        ACCENT_AMBER
                    } else {
                        TEXT_SECONDARY
                    },
                );
            }
        }

        // Toast Banner
        if let Some((ref msg, is_err)) = self.toast {
            let ty = btn_y - 60;
            Self::draw_toast(canvas, px, ty, pw, msg, is_err);
        }

        // Bottom Touch-Friendly Primary Action Buttons
        let boot_w = (pw - 24) * 62 / 100;
        let def_w = pw - 24 - boot_w;

        let boot_rect = Rect::new(px, btn_y, boot_w, btn_h);
        canvas.fill_rounded_rect(boot_rect.x, boot_rect.y, boot_rect.w, boot_rect.h, 20, accent);
        let blbl = format!("Boot {}   [Power / Enter]", entry.title);
        let blw = canvas.measure_text(FontKind::Ui, &blbl).min(boot_rect.w - 48);
        canvas.draw_text_ellipsis(
            FontKind::Ui,
            boot_rect.x + boot_rect.w.saturating_sub(blw) / 2,
            boot_rect.y + 24,
            boot_rect.w - 48,
            &blbl,
            BG_MAIN,
        );
        self.hit_boxes.push((boot_rect, ClickAction::BootSelected));

        let def_rect = Rect::new(px + boot_w + 24, btn_y, def_w, btn_h);
        canvas.fill_rounded_rect(def_rect.x, def_rect.y, def_rect.w, def_rect.h, 20, BG_CARD);
        canvas.stroke_rounded_rect(
            def_rect.x,
            def_rect.y,
            def_rect.w,
            def_rect.h,
            20,
            2,
            if is_def { ACCENT_GREEN } else { BORDER_ACCENT },
        );
        let dlbl = if is_def {
            "Default Entry  [D]"
        } else {
            "Set as Default  [D]"
        };
        let dlw = canvas.measure_text(FontKind::Ui, dlbl);
        canvas.draw_text(
            FontKind::Ui,
            def_rect.x + def_rect.w.saturating_sub(dlw) / 2,
            def_rect.y + 24,
            dlbl,
            if is_def { ACCENT_GREEN } else { TEXT_PRIMARY },
        );
        self.hit_boxes.push((def_rect, ClickAction::SetSelectedDefault));
    }

    #[allow(clippy::too_many_arguments)]
    fn render_settings_pane(
        &mut self,
        canvas: &mut Canvas,
        px: usize,
        py: usize,
        pw: usize,
        ph: usize,
        entries: &[BootEntry],
        cfg: &BootConfig,
    ) {
        let in_pane = self.focus == FocusPane::SettingsPane;
        let active_setting = self.current_setting();

        // Title
        canvas.draw_text(FontKind::Large, px, py - 4, "GaokunBoot Settings", TEXT_PRIMARY);
        canvas.draw_text(
            FontKind::Mono,
            px,
            py + 70,
            "All changes save automatically to UEFI NVRAM  |  Tap any option or use Vol+/- & Power",
            TEXT_SECONDARY,
        );

        let mut cy = py + 116;
        canvas.fill_rect(px, cy, pw, 2, BORDER_SUBTLE);
        cy += 24;

        // Row 1: Auto-Boot Timeout
        let row_h = 104usize;
        let row_gap = 18usize;
        let r1_focus = in_pane && active_setting == SettingFocus::Timeout;
        Self::draw_setting_frame(canvas, Rect::new(px, cy, pw, row_h), r1_focus, ACCENT_CYAN);
        canvas.draw_text(FontKind::Ui, px + 32, cy + 14, "Auto-Boot Timeout  [T]", TEXT_PRIMARY);
        canvas.draw_text(
            FontKind::Mono,
            px + 32,
            cy + 64,
            &format!("Current: {}", cfg.timeout_label()),
            TEXT_SECONDARY,
        );
        let seg_w = 148usize;
        let seg_h = 58usize;
        let seg_gap = 14usize;
        let total_seg_w = TIMEOUT_CHOICES.len() * seg_w + (TIMEOUT_CHOICES.len() - 1) * seg_gap;
        let seg_x0 = px + pw - 28 - total_seg_w;
        for (i, &secs) in TIMEOUT_CHOICES.iter().enumerate() {
            let r = Rect::new(seg_x0 + i * (seg_w + seg_gap), cy + 23, seg_w, seg_h);
            let lbl = if secs == 0 {
                String::from("Off")
            } else {
                format!("{}s", secs)
            };
            Self::draw_seg_ui(canvas, r, &lbl, cfg.timeout_secs == secs, ACCENT_CYAN);
            self.hit_boxes.push((r, ClickAction::SetTimeout(secs)));
        }
        cy += row_h + row_gap;

        // Row 2: Default Boot Entry
        let r2_focus = in_pane && active_setting == SettingFocus::DefaultEntry;
        Self::draw_setting_frame(canvas, Rect::new(px, cy, pw, row_h), r2_focus, ACCENT_GREEN);
        canvas.draw_text(FontKind::Ui, px + 32, cy + 14, "Default Boot Entry", TEXT_PRIMARY);
        let def_lbl = self.default_label(entries, cfg);
        canvas.draw_text_ellipsis(
            FontKind::Mono,
            px + 32,
            cy + 64,
            pw.saturating_sub(360),
            &format!("Current: {}", def_lbl),
            ACCENT_GREEN,
        );
        let cyc_rect = Rect::new(px + pw - 28 - 280, cy + 23, 280, 58);
        Self::draw_seg_ui(canvas, cyc_rect, "Cycle Default", true, ACCENT_GREEN);
        self.hit_boxes.push((cyc_rect, ClickAction::CycleDefault));
        cy += row_h + row_gap;

        // Row 3: Entry Grouping (Clean Merged OS cards vs Raw All Entries)
        let r_grp_focus = in_pane && active_setting == SettingFocus::EntryGrouping;
        Self::draw_setting_frame(canvas, Rect::new(px, cy, pw, row_h), r_grp_focus, ACCENT_PURPLE);
        canvas.draw_text(FontKind::Ui, px + 32, cy + 14, "Menu Entry Grouping", TEXT_PRIMARY);
        let grp_desc = if cfg.group_entries {
            "Clean: merges Chainload + Direct Stub & A/B slots into 1 card per OS"
        } else {
            "Raw: lists every individual BLS .conf & EFI target separately"
        };
        canvas.draw_text_ellipsis(
            FontKind::Mono,
            px + 32,
            cy + 64,
            pw.saturating_sub(560),
            grp_desc,
            TEXT_SECONDARY,
        );
        let g_w = 228usize;
        let g_raw = Rect::new(px + pw - 28 - g_w, cy + 23, g_w, 58);
        let g_clean = Rect::new(g_raw.x - 14 - g_w, cy + 23, g_w, 58);
        Self::draw_seg_ui(canvas, g_clean, "Grouped", cfg.group_entries, ACCENT_PURPLE);
        Self::draw_seg_ui(canvas, g_raw, "Raw (All)", !cfg.group_entries, ACCENT_AMBER);
        self.hit_boxes.push((g_clean, ClickAction::SetGrouping(true)));
        self.hit_boxes.push((g_raw, ClickAction::SetGrouping(false)));
        cy += row_h + row_gap;

        // Row 4: Touchpad / Mouse Pointer Speed (1..5)
        let r3_focus = in_pane && active_setting == SettingFocus::PtrSpeed;
        Self::draw_setting_frame(canvas, Rect::new(px, cy, pw, row_h), r3_focus, ACCENT_CYAN);
        canvas.draw_text(FontKind::Ui, px + 32, cy + 14, "Touchpad Pointer Speed  [V]", TEXT_PRIMARY);
        canvas.draw_text(
            FontKind::Mono,
            px + 32,
            cy + 64,
            cfg.ptr_speed_label(),
            TEXT_SECONDARY,
        );
        let sp_w = 112usize;
        let sp_gap = 12usize;
        let sp_total = 5 * sp_w + 4 * sp_gap;
        let sp_x0 = px + pw - 28 - sp_total;
        for level in 1..=5u8 {
            let r = Rect::new(
                sp_x0 + ((level - 1) as usize) * (sp_w + sp_gap),
                cy + 23,
                sp_w,
                58,
            );
            let lbl = format!("{}", level);
            Self::draw_seg_ui(canvas, r, &lbl, cfg.ptr_speed == level, ACCENT_CYAN);
            self.hit_boxes.push((r, ClickAction::SetPtrSpeed(level)));
        }
        cy += row_h + 28;

        // Section: Firmware & Power Actions (3 big touch cards side by side!)
        canvas.draw_text(FontKind::Mono, px, cy, "FIRMWARE & POWER", TEXT_MUTED);
        cy += 34;

        let act_gap = 22usize;
        let act_w = (pw - act_gap * 2) / 3;
        let act_h = 124usize;

        let actions = [
            (
                SettingFocus::BiosSetup,
                ClickAction::BiosSetup,
                ACCENT_PURPLE,
                "UEFI BIOS Setup",
                "Enter Huawei BIOS [F2]",
            ),
            (
                SettingFocus::Reboot,
                ClickAction::Reboot,
                ACCENT_AMBER,
                "Reboot Device",
                "UEFI Cold Reset [R]",
            ),
            (
                SettingFocus::Shutdown,
                ClickAction::Shutdown,
                ACCENT_RED,
                "Power Off",
                "ACPI Shutdown [P]",
            ),
        ];

        for (i, (sf, ca, acc, title, sub)) in actions.iter().enumerate() {
            let r = Rect::new(px + i * (act_w + act_gap), cy, act_w, act_h);
            let focused = in_pane && active_setting == *sf;
            canvas.fill_rounded_rect(r.x, r.y, r.w, r.h, 20, if focused { BG_CARD_SEL } else { BG_PANEL });
            canvas.stroke_rounded_rect(r.x, r.y, r.w, r.h, 20, if focused { 3 } else { 2 }, *acc);
            canvas.draw_text(FontKind::Ui, r.x + 28, r.y + 26, title, *acc);
            canvas.draw_text(FontKind::Mono, r.x + 28, r.y + 82, sub, TEXT_SECONDARY);
            self.hit_boxes.push((r, *ca));
        }

        // Bottom Back button + Toast
        let back_h = 84usize;
        let back_y = py + ph - back_h;

        if let Some((ref msg, is_err)) = self.toast {
            Self::draw_toast(canvas, px, back_y - 62, pw, msg, is_err);
        }

        let back_focus = in_pane && active_setting == SettingFocus::BackToMenu;
        let back_rect = Rect::new(px, back_y, 440, back_h);
        canvas.fill_rounded_rect(
            back_rect.x,
            back_rect.y,
            back_rect.w,
            back_rect.h,
            18,
            if back_focus { BG_CARD_SEL } else { BG_CARD },
        );
        canvas.stroke_rounded_rect(
            back_rect.x,
            back_rect.y,
            back_rect.w,
            back_rect.h,
            18,
            if back_focus { 3 } else { 1 },
            if back_focus { ACCENT_CYAN } else { BORDER_SUBTLE },
        );
        canvas.draw_text(
            FontKind::Ui,
            back_rect.x + 36,
            back_rect.y + 19,
            "<  Back to Boot Menu",
            if back_focus { ACCENT_CYAN } else { TEXT_PRIMARY },
        );
        self.hit_boxes.push((back_rect, ClickAction::BackToMenu));

        // Helpful legend at bottom right
        let hint = "Vol+/-: Move   Power/Enter: Apply   ESC: Back";
        let hw = canvas.measure_text(FontKind::Mono, hint);
        canvas.draw_text(FontKind::Mono, px + pw - hw, back_y + 28, hint, TEXT_MUTED);
    }

    fn render_cmdline_editor_modal(&mut self, canvas: &mut Canvas, editor: &CmdlineEditor) {
        // Clear underlying hitboxes so taps only interact with modal controls
        self.hit_boxes.clear();

        let w = canvas.w;
        let h = canvas.h;
        canvas.clear(BG_MAIN);

        let mw = w.saturating_sub(120).min(2240);
        let mh = h.saturating_sub(80).min(1380);
        let mx = (w.saturating_sub(mw)) / 2;
        let my = (h.saturating_sub(mh)) / 2;

        canvas.fill_rounded_rect(mx, my, mw, mh, 26, BG_PANEL);
        canvas.stroke_rounded_rect(mx, my, mw, mh, 26, 3, ACCENT_CYAN);

        let pad = 40usize;
        let ix = mx + pad;
        let iw = mw.saturating_sub(pad * 2);
        let mut cy = my + 28;

        // Modal Header
        canvas.draw_text(
            FontKind::Large,
            ix,
            cy,
            "Edit Boot Options / Cmdline",
            TEXT_PRIMARY,
        );
        let scope_note = "Session-only (reboot restores .conf)";
        let sw = canvas.measure_text(FontKind::Mono, scope_note);
        canvas.draw_text(
            FontKind::Mono,
            ix + iw.saturating_sub(sw),
            cy + 18,
            scope_note,
            TEXT_MUTED,
        );
        cy += 68;

        let sub = format!("{}   |   {}", editor.entry_title, editor.context_label);
        canvas.draw_text_ellipsis(FontKind::Mono, ix, cy, iw, &sub, ACCENT_CYAN);
        cy += 38;
        canvas.fill_rect(ix, cy, iw, 2, BORDER_SUBTLE);
        cy += 18;

        // Editable Text Well with Mono grid wrapping & cursor indicator
        let box_h = 204usize.min(mh / 5);
        canvas.fill_rounded_rect(ix, cy, iw, box_h, 16, BG_CODE);
        canvas.stroke_rounded_rect(ix, cy, iw, box_h, 16, 2, ACCENT_CYAN);

        let cw = canvas.measure_text(FontKind::Mono, "M").max(1);
        let inner_w = iw.saturating_sub(40);
        let cols = (inner_w / cw).max(16);
        let lh = FontKind::Mono.line_height() + 6;
        let max_vis_lines = ((box_h.saturating_sub(28)) / lh).max(1);

        // Compute character lines (with byte spans) and cursor (row, col)
        let cursor_pos = editor.cursor.min(editor.text.len());
        let mut lines: Vec<&str> = Vec::new();
        let mut line_start = 0usize;
        let mut col_cnt = 0usize;
        let mut cursor_row = 0usize;
        let mut cursor_col = 0usize;

        for (bidx, ch) in editor.text.char_indices() {
            if bidx == cursor_pos {
                cursor_row = lines.len();
                cursor_col = col_cnt;
            }
            if ch == '\n' {
                lines.push(&editor.text[line_start..bidx]);
                line_start = bidx + 1;
                col_cnt = 0;
                continue;
            }
            if col_cnt >= cols {
                lines.push(&editor.text[line_start..bidx]);
                line_start = bidx;
                col_cnt = 0;
                if bidx == cursor_pos {
                    cursor_row = lines.len();
                    cursor_col = 0;
                }
            }
            col_cnt += 1;
        }
        if cursor_pos >= editor.text.len() {
            cursor_row = lines.len();
            cursor_col = col_cnt;
        }
        lines.push(&editor.text[line_start..]);

        let first_line = cursor_row.saturating_sub(max_vis_lines.saturating_sub(1));
        if editor.text.is_empty() {
            canvas.draw_text(
                FontKind::Mono,
                ix + 20,
                cy + 16,
                "<empty - type on keyboard or tap keys below>",
                TEXT_MUTED,
            );
        } else {
            for (vis_idx, line) in lines
                .iter()
                .skip(first_line)
                .take(max_vis_lines)
                .enumerate()
            {
                canvas.draw_text(
                    FontKind::Mono,
                    ix + 20,
                    cy + 16 + vis_idx * lh,
                    line,
                    TEXT_PRIMARY,
                );
            }
        }
        // Draw caret bar at exact cursor position
        if cursor_row >= first_line && cursor_row < first_line + max_vis_lines {
            let cur_x = ix + 20 + cursor_col * cw;
            let cur_y = cy + 16 + (cursor_row - first_line) * lh;
            canvas.fill_rect(cur_x, cur_y, 3, FontKind::Mono.line_height(), ACCENT_CYAN);
        }
        cy += box_h + 16;

        // Quick Kernel Flag Toggle Chips
        canvas.draw_text(FontKind::Mono, ix, cy, "QUICK FLAGS (TAP TO TOGGLE)", TEXT_MUTED);
        cy += 30;
        let chip_gap = 12usize;
        let chip_h = 52usize;
        let chip_w = (iw.saturating_sub(chip_gap * (CMDLINE_PRESETS.len() - 1))) / CMDLINE_PRESETS.len();
        for (idx, preset) in CMDLINE_PRESETS.iter().enumerate() {
            let r = Rect::new(ix + idx * (chip_w + chip_gap), cy, chip_w, chip_h);
            let active = editor.has_token(preset);
            canvas.fill_rounded_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                12,
                if active { Color::rgb(18, 54, 44) } else { BG_CARD },
            );
            canvas.stroke_rounded_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                12,
                if active { 2 } else { 1 },
                if active { ACCENT_GREEN } else { BORDER_SUBTLE },
            );
            let pw_txt = canvas.measure_text(FontKind::Mono, preset).min(r.w.saturating_sub(12));
            canvas.draw_text_ellipsis(
                FontKind::Mono,
                r.x + r.w.saturating_sub(pw_txt) / 2,
                r.y + 12,
                r.w.saturating_sub(12),
                preset,
                if active { ACCENT_GREEN } else { TEXT_SECONDARY },
            );
            self.hit_boxes.push((r, ClickAction::EditorTogglePreset(idx)));
        }
        cy += chip_h + 18;

        // Compact Touch QWERTY + Punctuation Keyboard
        let btn_h = 84usize;
        let btn_y = my + mh - 28 - btn_h;
        let kb_bottom = btn_y.saturating_sub(22);
        let kb_gap = 10usize;
        let row_h = ((kb_bottom.saturating_sub(cy + kb_gap * 4)) / 5).clamp(44, 76);

        let rows_count = 5usize;
        if cy + rows_count * row_h + (rows_count - 1) * kb_gap <= kb_bottom {
            // Row 0: Digits & kernel cmdline symbols
            let r0_keys: [char; 16] = if editor.shift {
                ['!', '@', '#', '$', '%', '^', '&', '*', '(', ')', '+', ',', ';', '~', '?', '"']
            } else {
                ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0', '-', '=', '_', '/', '.', ':']
            };
            let kw0 = (iw.saturating_sub(kb_gap * (r0_keys.len() - 1))) / r0_keys.len();
            for (i, &ch) in r0_keys.iter().enumerate() {
                let r = Rect::new(ix + i * (kw0 + kb_gap), cy, kw0, row_h);
                let s = format!("{}", ch);
                Self::draw_key_cap(canvas, r, &s, false, ACCENT_CYAN);
                self.hit_boxes.push((r, ClickAction::EditorKey(ch)));
            }
            cy += row_h + kb_gap;

            // Row 1: q w e r t y u i o p
            let r1_keys = ['q', 'w', 'e', 'r', 't', 'y', 'u', 'i', 'o', 'p'];
            let kw1 = (iw.saturating_sub(kb_gap * (r1_keys.len() - 1))) / r1_keys.len();
            for (i, &base) in r1_keys.iter().enumerate() {
                let ch = if editor.shift { base.to_ascii_uppercase() } else { base };
                let r = Rect::new(ix + i * (kw1 + kb_gap), cy, kw1, row_h);
                let s = format!("{}", ch);
                Self::draw_key_cap(canvas, r, &s, false, ACCENT_CYAN);
                self.hit_boxes.push((r, ClickAction::EditorKey(ch)));
            }
            cy += row_h + kb_gap;

            // Row 2: a s d f g h j k l + Bksp (2 units)
            let r2_keys = ['a', 's', 'd', 'f', 'g', 'h', 'j', 'k', 'l'];
            let unit2 = (iw.saturating_sub(kb_gap * 10)) / 11;
            for (i, &base) in r2_keys.iter().enumerate() {
                let ch = if editor.shift { base.to_ascii_uppercase() } else { base };
                let r = Rect::new(ix + i * (unit2 + kb_gap), cy, unit2, row_h);
                let s = format!("{}", ch);
                Self::draw_key_cap(canvas, r, &s, false, ACCENT_CYAN);
                self.hit_boxes.push((r, ClickAction::EditorKey(ch)));
            }
            let bk_x = ix + r2_keys.len() * (unit2 + kb_gap);
            let bk_w = (ix + iw).saturating_sub(bk_x);
            let bk_r = Rect::new(bk_x, cy, bk_w, row_h);
            Self::draw_key_cap(canvas, bk_r, "Bksp", false, ACCENT_AMBER);
            self.hit_boxes.push((bk_r, ClickAction::EditorBackspace));
            cy += row_h + kb_gap;

            // Row 3: Shift + z x c v b n m + < + >
            let r3_keys = ['z', 'x', 'c', 'v', 'b', 'n', 'm'];
            let unit3 = (iw.saturating_sub(kb_gap * 9)) / 11;
            let shift_w = unit3 + unit3 / 2;
            let shift_r = Rect::new(ix, cy, shift_w, row_h);
            Self::draw_key_cap(canvas, shift_r, "Shift", editor.shift, ACCENT_CYAN);
            self.hit_boxes.push((shift_r, ClickAction::EditorToggleShift));

            let mut kx = shift_r.x + shift_r.w + kb_gap;
            for &base in &r3_keys {
                let ch = if editor.shift { base.to_ascii_uppercase() } else { base };
                let r = Rect::new(kx, cy, unit3, row_h);
                let s = format!("{}", ch);
                Self::draw_key_cap(canvas, r, &s, false, ACCENT_CYAN);
                self.hit_boxes.push((r, ClickAction::EditorKey(ch)));
                kx += unit3 + kb_gap;
            }
            let rem_w = (ix + iw).saturating_sub(kx + kb_gap);
            let nav_w = rem_w / 2;
            let left_r = Rect::new(kx, cy, nav_w, row_h);
            let right_r = Rect::new(left_r.x + left_r.w + kb_gap, cy, (ix + iw).saturating_sub(left_r.x + left_r.w + kb_gap), row_h);
            Self::draw_key_cap(canvas, left_r, "<", false, TEXT_SECONDARY);
            Self::draw_key_cap(canvas, right_r, ">", false, TEXT_SECONDARY);
            self.hit_boxes.push((left_r, ClickAction::EditorLeft));
            self.hit_boxes.push((right_r, ClickAction::EditorRight));
            cy += row_h + kb_gap;

            // Row 4: Clear + Space + Reset
            let side_w = (iw / 5).max(160);
            let clr_r = Rect::new(ix, cy, side_w, row_h);
            let rst_r = Rect::new(ix + iw - side_w, cy, side_w, row_h);
            let spc_x = clr_r.x + clr_r.w + kb_gap;
            let spc_r = Rect::new(spc_x, cy, rst_r.x.saturating_sub(spc_x + kb_gap), row_h);
            Self::draw_key_cap(canvas, clr_r, "Clear", false, ACCENT_RED);
            Self::draw_key_cap(canvas, spc_r, "Space", false, ACCENT_CYAN);
            Self::draw_key_cap(canvas, rst_r, "Reset", false, ACCENT_AMBER);
            self.hit_boxes.push((clr_r, ClickAction::EditorClear));
            self.hit_boxes.push((spc_r, ClickAction::EditorKey(' ')));
            self.hit_boxes.push((rst_r, ClickAction::EditorReset));
        }

        // Modal Footer Actions
        let act_gap = 18usize;
        let apply_boot_w = iw * 28 / 100;
        let apply_w = iw * 28 / 100;
        let rst_btn_w = iw * 20 / 100;
        let cancel_w = iw.saturating_sub(apply_boot_w + apply_w + rst_btn_w + act_gap * 3);

        let r_apply = Rect::new(ix, btn_y, apply_w, btn_h);
        let r_boot = Rect::new(r_apply.x + r_apply.w + act_gap, btn_y, apply_boot_w, btn_h);
        let r_rst = Rect::new(r_boot.x + r_boot.w + act_gap, btn_y, rst_btn_w, btn_h);
        let r_cancel = Rect::new(r_rst.x + r_rst.w + act_gap, btn_y, cancel_w, btn_h);

        Self::draw_modal_btn(canvas, r_apply, "Apply  [Enter]", ACCENT_CYAN, true);
        Self::draw_modal_btn(canvas, r_boot, "Apply & Boot", ACCENT_GREEN, true);
        Self::draw_modal_btn(canvas, r_rst, "Reset Default", ACCENT_AMBER, false);
        Self::draw_modal_btn(canvas, r_cancel, "Cancel  [Esc]", TEXT_SECONDARY, false);

        self.hit_boxes.push((r_apply, ClickAction::EditorApply));
        self.hit_boxes.push((r_boot, ClickAction::EditorApplyAndBoot));
        self.hit_boxes.push((r_rst, ClickAction::EditorReset));
        self.hit_boxes.push((r_cancel, ClickAction::EditorCancel));
    }

    fn draw_key_cap(canvas: &mut Canvas, rect: Rect, label: &str, active: bool, accent: Color) {
        if active {
            canvas.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 12, accent);
        } else {
            canvas.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 12, BG_CARD);
            canvas.stroke_rounded_rect(rect.x, rect.y, rect.w, rect.h, 12, 1, BORDER_SUBTLE);
        }
        let tw = canvas.measure_text(FontKind::Ui, label);
        let y_off = rect.h.saturating_sub(FontKind::Ui.line_height()) / 2;
        canvas.draw_text(
            FontKind::Ui,
            rect.x + rect.w.saturating_sub(tw) / 2,
            rect.y + y_off,
            label,
            if active { BG_MAIN } else { TEXT_PRIMARY },
        );
    }

    fn draw_modal_btn(canvas: &mut Canvas, rect: Rect, label: &str, accent: Color, filled: bool) {
        if filled {
            canvas.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 18, accent);
        } else {
            canvas.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 18, BG_CARD);
            canvas.stroke_rounded_rect(rect.x, rect.y, rect.w, rect.h, 18, 2, accent);
        }
        let tw = canvas.measure_text(FontKind::Ui, label).min(rect.w.saturating_sub(24));
        let y_off = rect.h.saturating_sub(FontKind::Ui.line_height()) / 2;
        canvas.draw_text_ellipsis(
            FontKind::Ui,
            rect.x + rect.w.saturating_sub(tw) / 2,
            rect.y + y_off,
            rect.w.saturating_sub(24),
            label,
            if filled { BG_MAIN } else { TEXT_PRIMARY },
        );
    }

    pub fn render_launching(&self, canvas: &mut Canvas, title: &str, detail: &str) {
        canvas.clear(BG_MAIN);
        let box_w = 1040usize.min(canvas.w - 120);
        let box_h = 280usize;
        let bx = (canvas.w - box_w) / 2;
        let by = (canvas.h - box_h) / 2;
        canvas.fill_rounded_rect(bx, by, box_w, box_h, 28, BG_PANEL);
        canvas.stroke_rounded_rect(bx, by, box_w, box_h, 28, 3, ACCENT_CYAN);

        let heading = format!("Launching {}...", title);
        let hw = canvas.measure_text(FontKind::Large, &heading);
        canvas.draw_text(
            FontKind::Large,
            bx + box_w.saturating_sub(hw) / 2,
            by + 64,
            &heading,
            TEXT_PRIMARY,
        );
        let dw = canvas.measure_text(FontKind::Mono, detail);
        canvas.draw_text_ellipsis(
            FontKind::Mono,
            bx + box_w.saturating_sub(dw.min(box_w - 80)) / 2,
            by + 166,
            box_w - 80,
            detail,
            TEXT_SECONDARY,
        );
        canvas.present_full();
    }

    fn draw_setting_frame(canvas: &mut Canvas, rect: Rect, focused: bool, accent: Color) {
        canvas.fill_rounded_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            20,
            if focused { BG_CARD_SEL } else { BG_PANEL },
        );
        canvas.stroke_rounded_rect(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            20,
            if focused { 3 } else { 1 },
            if focused { accent } else { BORDER_SUBTLE },
        );
    }

    fn draw_seg_ui(canvas: &mut Canvas, rect: Rect, label: &str, active: bool, accent: Color) {
        if active {
            canvas.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 14, accent);
        } else {
            canvas.fill_rounded_rect(rect.x, rect.y, rect.w, rect.h, 14, BG_CARD);
            canvas.stroke_rounded_rect(rect.x, rect.y, rect.w, rect.h, 14, 1, BORDER_SUBTLE);
        }
        let tw = canvas.measure_text(FontKind::Ui, label);
        let y_off = rect.h.saturating_sub(FontKind::Ui.line_height()) / 2;
        canvas.draw_text(
            FontKind::Ui,
            rect.x + rect.w.saturating_sub(tw) / 2,
            rect.y + y_off,
            label,
            if active { BG_MAIN } else { TEXT_PRIMARY },
        );
    }

    fn draw_toast(canvas: &mut Canvas, x: usize, y: usize, w: usize, msg: &str, is_err: bool) {
        let (bg, fg) = if is_err {
            (Color::rgb(64, 20, 26), ACCENT_RED)
        } else {
            (Color::rgb(16, 52, 40), ACCENT_GREEN)
        };
        canvas.fill_rounded_rect(x, y, w, 48, 12, bg);
        canvas.stroke_rounded_rect(x, y, w, 48, 12, 1, fg);
        canvas.draw_text_ellipsis(FontKind::Mono, x + 20, y + 10, w - 40, msg, fg);
    }

    fn draw_pill(canvas: &mut Canvas, x: usize, y: usize, label: &str, color: Color) -> usize {
        let tw = canvas.measure_text(FontKind::Mono, label);
        let w = tw + 28;
        canvas.fill_rounded_rect(x, y, w, 38, 10, BG_CODE);
        canvas.stroke_rounded_rect(x, y, w, 38, 10, 1, color);
        canvas.draw_text(FontKind::Mono, x + 14, y + 5, label, color);
        x + w
    }

    fn draw_kv(canvas: &mut Canvas, x: usize, y: usize, max_w: usize, key: &str, val: &str) -> usize {
        let key_w = 170usize;
        canvas.draw_text(FontKind::Mono, x, y, key, TEXT_MUTED);
        canvas.draw_text_ellipsis(
            FontKind::Mono,
            x + key_w,
            y,
            max_w.saturating_sub(key_w),
            val,
            TEXT_PRIMARY,
        );
        y + FontKind::Mono.line_height() + 12
    }
}
