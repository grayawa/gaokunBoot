use alloc::vec;
use alloc::vec::Vec;

use uefi::boot::{self, OpenProtocolAttributes, OpenProtocolParams, SearchType};
use uefi::proto::console::pointer::Pointer;
use uefi::proto::console::text::{Input, Key, ScanCode};
use uefi::proto::device_path::DevicePath;
use uefi::{Handle, Identify};

use crate::efi_extra::{
    check_raw_event, init_huawei_touchscreen, AbsolutePointer, SimpleTextInputEx, SCAN_GAOKUN_POWER,
};

#[derive(Clone, Copy, Debug)]
pub enum InputEvent {
    MoveUp,
    MoveDown,
    MoveLeft,
    MoveRight,
    Confirm,
    Cancel,
    SetDefault,
    CycleTimeout,
    ToggleBootMethod,
    ToggleAndroidSlot,
    ToggleLinuxEl2,
    EditCmdline,
    CyclePtrSpeed,
    BiosSetup,
    Reboot,
    PowerOff,
    QuickIndex(usize),
    TextChar(char),
    TextBackspace,
    TextDelete,
    TextCursorLeft,
    TextCursorRight,
    TextHome,
    TextEnd,
    PointerMove,
    /// Pointer click from touchpad/mouse or touchscreen.
    PointerClick {
        x: i32,
        y: i32,
    },
}

fn has_device_path(handle: Handle) -> bool {
    unsafe {
        boot::open_protocol::<DevicePath>(
            OpenProtocolParams {
                handle,
                agent: boot::image_handle(),
                controller: None,
            },
            OpenProtocolAttributes::GetProtocol,
        )
        .is_ok()
    }
}

fn sort_hw_first(handles: Vec<Handle>) -> Vec<Handle> {
    let mut tagged: Vec<(Handle, bool)> = handles
        .into_iter()
        .map(|h| (h, has_device_path(h)))
        .collect();
    tagged.sort_by_key(|&(_, has_dp)| !has_dp);
    tagged.into_iter().map(|(h, _)| h).collect()
}

pub struct InputManager {
    scr_w: i32,
    scr_h: i32,
    text_ex_handles: Vec<Handle>,
    text_handles: Vec<Handle>,
    rel_ptr_handles: Vec<(Handle, bool)>,
    abs_ptr_handles: Vec<(Handle, u64, u64, u64, u64)>,
    /// Per-handle last raw (x, y, buttons) sample
    last_abs: Vec<Option<(u64, u64, u32)>>,
    /// Timestamp (ms) of last accepted touchscreen tap for debounce
    last_touch_tap_ms: u64,
    pub cursor_visible: bool,
    pub cursor_x: i32,
    pub cursor_y: i32,
    pub touch_ready: bool,
    rem_x: i32,
    rem_y: i32,
    scroll_accum: i32,
    prev_rel_left: Vec<bool>,
    prev_rel_right: Vec<bool>,
    last_rel_click_ms: u64,
    last_key_ms: u64,
}

impl InputManager {
    pub fn init(scr_w: usize, scr_h: usize) -> Self {
        let touch_ready = init_huawei_touchscreen().unwrap_or(false);

        let text_ex_handles = sort_hw_first(
            boot::locate_handle_buffer(SearchType::ByProtocol(&SimpleTextInputEx::GUID))
                .map(|b| b.to_vec())
                .unwrap_or_default(),
        );
        let text_handles = sort_hw_first(
            boot::locate_handle_buffer(SearchType::ByProtocol(&Input::GUID))
                .map(|b| b.to_vec())
                .unwrap_or_default(),
        );
        // Only poll concrete hardware SimplePointer handles (skip ConSplitter which explodes delta * 65536).
        // Also record whether Z-axis is supported (mode.resolution[2] != 0): Huawei touchpad reports
        // ResolutionZ == 0 yet puts non-zero Data[3] when left button is held, which UsbMouseDxe reads into dz!
        let rel_raw: Vec<Handle> =
            boot::locate_handle_buffer(SearchType::ByProtocol(&Pointer::GUID))
                .map(|b| {
                    let hw: Vec<Handle> = b
                        .iter()
                        .copied()
                        .filter(|&h| has_device_path(h))
                        .collect();
                    if hw.is_empty() {
                        b.to_vec()
                    } else {
                        hw
                    }
                })
                .unwrap_or_default();

        // Reset, inspect supported axes, and drain any stale relative pointer state before entering UI loop
        let rel_ptr_handles: Vec<(Handle, bool)> = rel_raw
            .into_iter()
            .map(|handle| {
                let mut has_z = false;
                if let Ok(mut proto) = unsafe {
                    boot::open_protocol::<Pointer>(
                        OpenProtocolParams {
                            handle,
                            agent: boot::image_handle(),
                            controller: None,
                        },
                        OpenProtocolAttributes::GetProtocol,
                    )
                } {
                    has_z = proto.mode().resolution[2] != 0;
                    let _ = proto.reset(false);
                    let _ = proto.read_state();
                }
                (handle, has_z)
            })
            .collect();

        let abs_raw: Vec<Handle> =
            boot::locate_handle_buffer(SearchType::ByProtocol(&AbsolutePointer::GUID))
                .map(|b| {
                    b.iter()
                        .copied()
                        .filter(|&h| has_device_path(h))
                        .collect()
                })
                .unwrap_or_default();

        let abs_ptr_handles: Vec<(Handle, u64, u64, u64, u64)> = abs_raw
            .into_iter()
            .filter_map(|handle| {
                let mut ap = unsafe {
                    boot::open_protocol::<AbsolutePointer>(
                        OpenProtocolParams {
                            handle,
                            agent: boot::image_handle(),
                            controller: None,
                        },
                        OpenProtocolAttributes::GetProtocol,
                    )
                }
                .ok()?;
                let _ = ap.reset_device(false);
                let m = ap.mode()?;
                if m.absolute_max_x > m.absolute_min_x && m.absolute_max_y > m.absolute_min_y {
                    Some((
                        handle,
                        m.absolute_min_x,
                        m.absolute_max_x,
                        m.absolute_min_y,
                        m.absolute_max_y,
                    ))
                } else {
                    None
                }
            })
            .collect();

        let prev_rel_left = vec![false; rel_ptr_handles.len()];
        let prev_rel_right = vec![false; rel_ptr_handles.len()];
        let last_abs = vec![None; abs_ptr_handles.len()];
        let has_abs = !abs_ptr_handles.is_empty();

        Self {
            scr_w: scr_w as i32,
            scr_h: scr_h as i32,
            text_ex_handles,
            text_handles,
            rel_ptr_handles,
            abs_ptr_handles,
            last_abs,
            last_touch_tap_ms: 0,
            cursor_visible: false,
            cursor_x: (scr_w / 2) as i32,
            cursor_y: (scr_h / 2) as i32,
            touch_ready: touch_ready && has_abs,
            rem_x: 0,
            rem_y: 0,
            scroll_accum: 0,
            prev_rel_left,
            prev_rel_right,
            last_rel_click_ms: 0,
            last_key_ms: 0,
        }
    }

    /// Flush queued/stale firmware input after booting returns or switching modes.
    pub fn drain_stale(&mut self, now_ms: u64) {
        for &handle in &self.text_ex_handles {
            if let Ok(mut proto) = unsafe {
                boot::open_protocol::<SimpleTextInputEx>(
                    OpenProtocolParams {
                        handle,
                        agent: boot::image_handle(),
                        controller: None,
                    },
                    OpenProtocolAttributes::GetProtocol,
                )
            } {
                while let Ok(Some(_)) = proto.read_key_stroke_ex() {}
            }
        }
        for &handle in &self.text_handles {
            if let Ok(mut proto) = unsafe {
                boot::open_protocol::<Input>(
                    OpenProtocolParams {
                        handle,
                        agent: boot::image_handle(),
                        controller: None,
                    },
                    OpenProtocolAttributes::GetProtocol,
                )
            } {
                while let Ok(Some(_)) = proto.read_key() {}
            }
        }
        for &(handle, _) in &self.rel_ptr_handles {
            if let Ok(mut proto) = unsafe {
                boot::open_protocol::<Pointer>(
                    OpenProtocolParams {
                        handle,
                        agent: boot::image_handle(),
                        controller: None,
                    },
                    OpenProtocolAttributes::GetProtocol,
                )
            } {
                let _ = proto.reset(false);
                let _ = proto.read_state();
            }
        }
        self.prev_rel_left.fill(false);
        self.prev_rel_right.fill(false);
        self.rem_x = 0;
        self.rem_y = 0;
        self.scroll_accum = 0;
        self.last_abs.fill(None);
        self.last_touch_tap_ms = now_ms;
        self.last_rel_click_ms = now_ms;
    }

    fn map_key_text_mode(scan: u16, uni: u16) -> Option<InputEvent> {
        match scan {
            0x0004 => return Some(InputEvent::TextCursorLeft),  // LEFT
            0x0003 => return Some(InputEvent::TextCursorRight), // RIGHT
            0x0005 => return Some(InputEvent::TextHome),        // HOME
            0x0006 => return Some(InputEvent::TextEnd),         // END
            0x0008 => return Some(InputEvent::TextDelete),      // DELETE
            0x0017 => return Some(InputEvent::Cancel),          // ESC
            SCAN_GAOKUN_POWER => return Some(InputEvent::Confirm),
            _ => {}
        }
        match uni {
            0x000D | 0x000A => Some(InputEvent::Confirm),
            0x001B => Some(InputEvent::Cancel),
            0x0008 => Some(InputEvent::TextBackspace),
            0x007F => Some(InputEvent::TextDelete),
            0x0020..=0x007E => Some(InputEvent::TextChar(uni as u8 as char)),
            _ => None,
        }
    }

    fn map_key(scan: u16, uni: u16) -> Option<InputEvent> {
        match scan {
            0x0001 => return Some(InputEvent::MoveUp),          // UP / Volume+
            0x0002 => return Some(InputEvent::MoveDown),        // DOWN / Volume-
            0x0004 => return Some(InputEvent::MoveLeft),        // LEFT
            0x0003 => return Some(InputEvent::MoveRight),       // RIGHT
            SCAN_GAOKUN_POWER => return Some(InputEvent::Confirm), // Hardware Power button
            0x0017 => return Some(InputEvent::Cancel),          // ESC
            0x000C => return Some(InputEvent::BiosSetup),       // F2
            _ => {}
        }
        match uni {
            0x000D | 0x000A | 0x0020 => Some(InputEvent::Confirm), // Enter / Space
            0x001B => Some(InputEvent::Cancel),
            0x006B | 0x004B | 0x0077 | 0x0057 => Some(InputEvent::MoveUp), // k / w
            0x006A | 0x004A => Some(InputEvent::MoveDown),                 // j
            0x006D | 0x004D => Some(InputEvent::ToggleBootMethod),         // m / M
            0x0073 | 0x0053 => Some(InputEvent::ToggleAndroidSlot),        // s / S
            0x0065 | 0x0045 => Some(InputEvent::ToggleLinuxEl2),           // e / E
            0x0063 | 0x0043 => Some(InputEvent::EditCmdline),              // c / C
            0x0076 | 0x0056 => Some(InputEvent::CyclePtrSpeed),            // v / V
            0x0064 | 0x0044 => Some(InputEvent::SetDefault),               // d / D
            0x0074 | 0x0054 => Some(InputEvent::CycleTimeout),             // t / T
            0x0072 | 0x0052 => Some(InputEvent::Reboot),                   // r / R
            0x0070 | 0x0050 => Some(InputEvent::PowerOff),                 // p / P
            0x0031..=0x0039 => Some(InputEvent::QuickIndex((uni - 0x0031) as usize)),
            _ => None,
        }
    }

    /// Poll all input devices.
    /// `ptr_speed_num`: fixed-point multiplier over 20.
    /// `now_ms`: monotonic elapsed loop time in ms for debouncing and palm-rejection.
    /// `text_input_mode`: when true, printable keys and Left/Right/Backspace go to the cmdline editor.
    pub fn poll(
        &mut self,
        ptr_speed_num: i32,
        now_ms: u64,
        text_input_mode: bool,
    ) -> Vec<InputEvent> {
        let mut events = Vec::new();

        // 1. SimpleTextInputEx (Vol+, Vol-, Power 0x0102, magnetic keyboard, USB keyboard)
        for &handle in &self.text_ex_handles {
            if let Ok(mut proto) = unsafe {
                boot::open_protocol::<SimpleTextInputEx>(
                    OpenProtocolParams {
                        handle,
                        agent: boot::image_handle(),
                        controller: None,
                    },
                    OpenProtocolAttributes::GetProtocol,
                )
            } {
                while let Ok(Some(kd)) = proto.read_key_stroke_ex() {
                    let ev = if text_input_mode {
                        Self::map_key_text_mode(kd.key.scan_code, kd.key.unicode_char)
                    } else {
                        Self::map_key(kd.key.scan_code, kd.key.unicode_char)
                    };
                    if let Some(ev) = ev {
                        self.last_key_ms = now_ms;
                        events.push(ev);
                    }
                }
            }
        }

        // 2. Fallback SimpleTextInput
        for &handle in &self.text_handles {
            if let Ok(mut proto) = unsafe {
                boot::open_protocol::<Input>(
                    OpenProtocolParams {
                        handle,
                        agent: boot::image_handle(),
                        controller: None,
                    },
                    OpenProtocolAttributes::GetProtocol,
                )
            } {
                while let Ok(Some(key)) = proto.read_key() {
                    let ev = if text_input_mode {
                        match key {
                            Key::Special(ScanCode::LEFT) => Some(InputEvent::TextCursorLeft),
                            Key::Special(ScanCode::RIGHT) => Some(InputEvent::TextCursorRight),
                            Key::Special(ScanCode::HOME) => Some(InputEvent::TextHome),
                            Key::Special(ScanCode::END) => Some(InputEvent::TextEnd),
                            Key::Special(ScanCode::DELETE) => Some(InputEvent::TextDelete),
                            Key::Special(ScanCode::ESCAPE) => Some(InputEvent::Cancel),
                            Key::Special(sc) if sc.0 == SCAN_GAOKUN_POWER => {
                                Some(InputEvent::Confirm)
                            }
                            Key::Printable(ch) => Self::map_key_text_mode(0, u16::from(ch)),
                            _ => None,
                        }
                    } else {
                        match key {
                            Key::Special(ScanCode::UP) => Some(InputEvent::MoveUp),
                            Key::Special(ScanCode::DOWN) => Some(InputEvent::MoveDown),
                            Key::Special(ScanCode::LEFT) => Some(InputEvent::MoveLeft),
                            Key::Special(ScanCode::RIGHT) => Some(InputEvent::MoveRight),
                            Key::Special(ScanCode::ESCAPE) => Some(InputEvent::Cancel),
                            Key::Special(ScanCode::FUNCTION_2) => Some(InputEvent::BiosSetup),
                            Key::Special(sc) if sc.0 == SCAN_GAOKUN_POWER => {
                                Some(InputEvent::Confirm)
                            }
                            Key::Printable(ch) => Self::map_key(0, u16::from(ch)),
                            _ => None,
                        }
                    };
                    if let Some(e) = ev {
                        self.last_key_ms = now_ms;
                        events.push(e);
                    }
                }
            }
        }

        // 3. Hardware SimplePointer (Magnetic Touchpad / USB Mouse) with smooth sub-pixel scaling
        let mut moved = false;
        let mut clicked = false;
        let denom = 20;
        let click_allowed = now_ms >= 300 && now_ms.saturating_sub(self.last_key_ms) >= 200;

        for (idx, &(handle, has_z)) in self.rel_ptr_handles.iter().enumerate() {
            if let Ok(mut proto) = unsafe {
                boot::open_protocol::<Pointer>(
                    OpenProtocolParams {
                        handle,
                        agent: boot::image_handle(),
                        controller: None,
                    },
                    OpenProtocolAttributes::GetProtocol,
                )
            } {
                if let Ok(Some(st)) = proto.read_state() {
                    let dx = st.relative_movement[0];
                    let dy = st.relative_movement[1];
                    let dz = st.relative_movement[2];

                    // Drop corrupt/glitch HID spike packets
                    if dx.abs() > 400 || dy.abs() > 400 {
                        continue;
                    }

                    if dx != 0 || dy != 0 {
                        let sx = dx * ptr_speed_num + self.rem_x;
                        let sy = dy * ptr_speed_num + self.rem_y;
                        let step_x = sx / denom;
                        let step_y = sy / denom;
                        self.rem_x = sx % denom;
                        self.rem_y = sy % denom;

                        if step_x != 0 || step_y != 0 {
                            self.cursor_x = (self.cursor_x + step_x).clamp(0, self.scr_w - 1);
                            self.cursor_y = (self.cursor_y + step_y).clamp(0, self.scr_h - 1);
                            self.cursor_visible = true;
                            moved = true;
                        }
                    }

                    // Per UEFI §12.5, ignore Z-axis if ResolutionZ == 0 (or while mouse button is held)
                    if has_z && dz != 0 && dz.abs() <= 100 && !st.button[0] && !st.button[1] {
                        self.scroll_accum += dz;
                        if self.scroll_accum >= 10 {
                            events.push(InputEvent::MoveDown);
                            self.scroll_accum = 0;
                        } else if self.scroll_accum <= -10 {
                            events.push(InputEvent::MoveUp);
                            self.scroll_accum = 0;
                        }
                    } else if !has_z || st.button[0] || st.button[1] {
                        self.scroll_accum = 0;
                    }

                    let left = st.button[0];
                    let prev_left = self.prev_rel_left[idx];
                    self.prev_rel_left[idx] = left;
                    if left
                        && !prev_left
                        && click_allowed
                        && now_ms.saturating_sub(self.last_rel_click_ms) >= 200
                    {
                        self.last_rel_click_ms = now_ms;
                        self.cursor_visible = true;
                        clicked = true;
                    }

                    let right = st.button[1];
                    let prev_right = self.prev_rel_right[idx];
                    self.prev_rel_right[idx] = right;
                    if right
                        && !prev_right
                        && click_allowed
                        && now_ms.saturating_sub(self.last_rel_click_ms) >= 200
                    {
                        self.last_rel_click_ms = now_ms;
                        events.push(InputEvent::Cancel);
                    }
                }
            }
        }
        if moved {
            events.push(InputEvent::PointerMove);
        }
        if clicked {
            events.push(InputEvent::PointerClick {
                x: self.cursor_x,
                y: self.cursor_y,
            });
        }

        // 4. Native Touchscreen via AbsolutePointer (Huawei I2cTouchPanel 25Hz polling)
        //    - Finger down reports buttons=0x07 (bit 0 = 1), finger up reports buttons=0x04 (bit 0 = 0).
        //    - Fire strictly on genuine 0 -> 1 press edges with 300ms startup settle & 250ms debounce
        //      to eliminate phantom release/drift clicks.
        //    - Touch hides the mouse arrow cursor so we avoid unnecessary GOP.Blt overhead during touch.
        for (i, &(handle, min_x, max_x, min_y, max_y)) in self.abs_ptr_handles.iter().enumerate() {
            if let Ok(mut proto) = unsafe {
                boot::open_protocol::<AbsolutePointer>(
                    OpenProtocolParams {
                        handle,
                        agent: boot::image_handle(),
                        controller: None,
                    },
                    OpenProtocolAttributes::GetProtocol,
                )
            } {
                let _ = check_raw_event(proto.wait_for_input);
                if let Ok(Some(st)) = proto.read_state() {
                    let cur = (st.current_x, st.current_y, st.active_buttons);
                    let prev = self.last_abs[i];
                    self.last_abs[i] = Some(cur);

                    let Some((_prev_x, _prev_y, prev_btn)) = prev else {
                        // Seed initial idle sample without firing a phantom tap
                        continue;
                    };
                    if cur == (_prev_x, _prev_y, prev_btn) {
                        continue;
                    }

                    let is_down = (st.active_buttons & 0x1) != 0;
                    let was_down = (prev_btn & 0x1) != 0;
                    let normal_press = is_down && !was_down;

                    if normal_press
                        && now_ms >= 300
                        && now_ms.saturating_sub(self.last_touch_tap_ms) >= 250
                    {
                        self.last_touch_tap_ms = now_ms;
                        let px = ((st.current_x.saturating_sub(min_x)) * (self.scr_w as u64)
                            / (max_x - min_x)) as i32;
                        let py = ((st.current_y.saturating_sub(min_y)) * (self.scr_h as u64)
                            / (max_y - min_y)) as i32;
                        self.cursor_x = px.clamp(0, self.scr_w - 1);
                        self.cursor_y = py.clamp(0, self.scr_h - 1);
                        self.cursor_visible = false; // Touch hides arrow cursor for snappier Blt!
                        events.push(InputEvent::PointerClick {
                            x: self.cursor_x,
                            y: self.cursor_y,
                        });
                    }
                }
            }
        }

        events
    }
}
