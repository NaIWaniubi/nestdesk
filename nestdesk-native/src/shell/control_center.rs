// shell/control_center.rs — Control Center 状态刷新与动作。
use super::system_controls;
use crate::app::ControlCenterState;

pub fn refresh(state: &mut ControlCenterState) {
    state.volume = system_controls::volume();
    state.brightness = system_controls::brightness();
    state.power_mode = system_controls::power_mode();
    state.media = system_controls::media_state();
}

pub fn set_volume(state: &mut ControlCenterState, value: f32) {
    system_controls::set_volume(value);
    state.volume = Some(value.clamp(0.0, 1.0));
}

pub fn set_brightness(state: &mut ControlCenterState, value: u8) {
    system_controls::set_brightness(value);
    state.brightness = Some(value.min(100));
}

pub fn cycle_power_mode(state: &mut ControlCenterState) {
    let next = (state.power_mode + 1) % 3;
    system_controls::set_power_mode(next);
    state.power_mode = next;
}

pub fn media(command: system_controls::MediaCommand) {
    system_controls::media_command(command);
}
