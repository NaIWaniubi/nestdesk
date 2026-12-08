// shell/system_controls.rs — Control Center 的本机系统控制。
// Core Audio 音量、物理显示器亮度、电源模式、Windows 媒体会话；全部本机 API。
use crate::app::MediaState;
use windows::core::{GUID, HSTRING};
use windows::Win32::Media::Audio::{
    eConsole, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};

const CLSID_MM_DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xbcde0395_e52f_467c_8e3d_c4579291692e);

pub fn volume() -> Option<f32> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&CLSID_MM_DEVICE_ENUMERATOR, None, CLSCTX_INPROC_SERVER).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
        endpoint
            .GetMasterVolumeLevelScalar()
            .ok()
            .map(|v| v.clamp(0.0, 1.0))
    }
}

pub fn set_volume(value: f32) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Some(Ok(enumerator)) = Some(CoCreateInstance::<_, IMMDeviceEnumerator>(
            &CLSID_MM_DEVICE_ENUMERATOR,
            None,
            CLSCTX_INPROC_SERVER,
        )) else {
            return;
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return;
        };
        let Ok(endpoint) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) else {
            return;
        };
        let _ = endpoint.SetMasterVolumeLevelScalar(value.clamp(0.0, 1.0), std::ptr::null());
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PHYSICAL_MONITOR {
    handle: *mut std::ffi::c_void,
    description: [u16; 128],
}

struct Dxva2 {
    _module: *mut std::ffi::c_void,
    get_count: unsafe extern "system" fn(*mut std::ffi::c_void, *mut u32) -> i32,
    get_monitors:
        unsafe extern "system" fn(*mut std::ffi::c_void, u32, *mut PHYSICAL_MONITOR) -> i32,
    get_brightness:
        unsafe extern "system" fn(*mut std::ffi::c_void, *mut u32, *mut u32, *mut u32) -> i32,
    set_brightness: unsafe extern "system" fn(*mut std::ffi::c_void, u32) -> i32,
    destroy: unsafe extern "system" fn(u32, *mut PHYSICAL_MONITOR) -> i32,
}
// HMODULE 与函数指针在进程生命周期内稳定，可跨线程共享
unsafe impl Send for Dxva2 {}
unsafe impl Sync for Dxva2 {}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
    fn GetProcAddress(
        module: *mut std::ffi::c_void,
        name: *const i8,
    ) -> Option<unsafe extern "system" fn()>;
}

fn dxva2() -> Option<&'static Dxva2> {
    use std::sync::OnceLock;
    static DXVA2: OnceLock<Option<Dxva2>> = OnceLock::new();
    DXVA2
        .get_or_init(|| unsafe {
            let name: Vec<u16> = "dxva2.dll"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let module = LoadLibraryW(name.as_ptr());
            if module.is_null() {
                return None;
            }
            let get_count = GetProcAddress(
                module,
                b"GetNumberOfPhysicalMonitorsFromHMON\0".as_ptr() as *const i8,
            )? as usize;
            let get_monitors = GetProcAddress(
                module,
                b"GetPhysicalMonitorsFromHMON\0".as_ptr() as *const i8,
            )? as usize;
            let get_brightness =
                GetProcAddress(module, b"GetMonitorBrightness\0".as_ptr() as *const i8)? as usize;
            let set_brightness =
                GetProcAddress(module, b"SetMonitorBrightness\0".as_ptr() as *const i8)? as usize;
            let destroy =
                GetProcAddress(module, b"DestroyPhysicalMonitors\0".as_ptr() as *const i8)?
                    as usize;
            Some(Dxva2 {
                _module: module,
                get_count: std::mem::transmute(get_count),
                get_monitors: std::mem::transmute(get_monitors),
                get_brightness: std::mem::transmute(get_brightness),
                set_brightness: std::mem::transmute(set_brightness),
                destroy: std::mem::transmute(destroy),
            })
        })
        .as_ref()
}

#[link(name = "user32")]
unsafe extern "system" {
    fn MonitorFromPoint(x: i32, y: i32, flags: u32) -> *mut std::ffi::c_void;
}

fn with_primary_monitor<T>(f: impl FnOnce(&PHYSICAL_MONITOR) -> Option<T>) -> Option<T> {
    let api = dxva2()?;
    unsafe {
        let monitor = MonitorFromPoint(0, 0, 1);
        if monitor.is_null() {
            return None;
        }
        let mut count = 0u32;
        if (api.get_count)(monitor, &mut count) == 0 || count == 0 || count > 16 {
            return None;
        }
        let mut array = vec![
            PHYSICAL_MONITOR {
                handle: std::ptr::null_mut(),
                description: [0u16; 128]
            };
            count as usize
        ];
        if (api.get_monitors)(monitor, count, array.as_mut_ptr()) == 0 {
            return None;
        }
        let result = f(&array[0]);
        (api.destroy)(count, array.as_mut_ptr());
        result
    }
}

pub fn brightness() -> Option<u8> {
    let api = dxva2()?;
    with_primary_monitor(|m| unsafe {
        let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
        if (api.get_brightness)(m.handle, &mut min, &mut cur, &mut max) == 0 || max <= min {
            return None;
        }
        Some(
            ((cur - min) as f32 / (max - min) as f32 * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8,
        )
    })
}

pub fn set_brightness(value: u8) {
    let Some(api) = dxva2() else {
        return;
    };
    with_primary_monitor(|m| unsafe {
        let (mut min, mut _cur, mut max) = (0u32, 0u32, 0u32);
        if (api.get_brightness)(m.handle, &mut min, &mut _cur, &mut max) == 0 || max <= min {
            return None;
        }
        let v = min + ((value.min(100) as f32 / 100.0) * (max - min) as f32).round() as u32;
        (api.set_brightness)(m.handle, v);
        Some(())
    });
}

struct Powrprof {
    _module: *mut std::ffi::c_void,
    get_active: unsafe extern "system" fn(*mut std::ffi::c_void, *mut *mut GUID) -> u32,
    set_active: unsafe extern "system" fn(*mut std::ffi::c_void, *const GUID) -> u32,
    free_memory: unsafe extern "system" fn(*mut std::ffi::c_void) -> u32,
}
unsafe impl Send for Powrprof {}
unsafe impl Sync for Powrprof {}

fn powrprof() -> Option<&'static Powrprof> {
    use std::sync::OnceLock;
    static POWRPROF: OnceLock<Option<Powrprof>> = OnceLock::new();
    POWRPROF
        .get_or_init(|| unsafe {
            let name: Vec<u16> = "powrprof.dll"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let module = LoadLibraryW(name.as_ptr());
            if module.is_null() {
                return None;
            }
            let get_active =
                GetProcAddress(module, b"PowerGetActiveScheme\0".as_ptr() as *const i8)? as usize;
            let set_active =
                GetProcAddress(module, b"PowerSetActiveScheme\0".as_ptr() as *const i8)? as usize;
            let free_memory =
                GetProcAddress(module, b"PowerFreeMemory\0".as_ptr() as *const i8)? as usize;
            Some(Powrprof {
                _module: module,
                get_active: std::mem::transmute(get_active),
                set_active: std::mem::transmute(set_active),
                free_memory: std::mem::transmute(free_memory),
            })
        })
        .as_ref()
}

const BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
const HIGH_PERFORMANCE: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9b85_6d63a5d0b3ea);
const POWER_SAVER: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);

pub fn power_mode() -> usize {
    let Some(api) = powrprof() else {
        return 0;
    };
    unsafe {
        let mut guid = std::ptr::null_mut();
        if (api.get_active)(std::ptr::null_mut(), &mut guid) != 0 || guid.is_null() {
            return 0;
        }
        let active = *guid;
        (api.free_memory)(guid as *mut _);
        if active == HIGH_PERFORMANCE {
            2
        } else if active == POWER_SAVER {
            1
        } else {
            0
        }
    }
}

pub fn set_power_mode(mode: usize) {
    let Some(api) = powrprof() else {
        return;
    };
    let guid = match mode {
        2 => HIGH_PERFORMANCE,
        1 => POWER_SAVER,
        _ => BALANCED,
    };
    unsafe {
        (api.set_active)(std::ptr::null_mut(), &guid);
    }
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub enum MediaCommand {
    PlayPause,
    Next,
    Previous,
    Stop,
}

pub fn media_state() -> Option<MediaState> {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .ok()?
        .get()
        .ok()?;
    let session: GlobalSystemMediaTransportControlsSession = manager.GetCurrentSession().ok()?;
    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let info = session.GetPlaybackInfo().ok()?;
    Some(MediaState {
        title: props
            .Title()
            .ok()
            .map(|s: HSTRING| s.to_string())
            .unwrap_or_default(),
        artist: props
            .Artist()
            .ok()
            .map(|s: HSTRING| s.to_string())
            .unwrap_or_default(),
        playing: info.PlaybackStatus().ok()
            == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing),
    })
}

pub fn media_command(command: MediaCommand) {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;
    let Some(manager) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .ok()
        .and_then(|op| op.get().ok())
    else {
        return;
    };
    let Ok(session) = manager.GetCurrentSession() else {
        return;
    };
    let _ = match command {
        MediaCommand::PlayPause => session.TryTogglePlayPauseAsync().and_then(|op| op.get()),
        MediaCommand::Next => session.TrySkipNextAsync().and_then(|op| op.get()),
        MediaCommand::Previous => session.TrySkipPreviousAsync().and_then(|op| op.get()),
        MediaCommand::Stop => session.TryStopAsync().and_then(|op| op.get()),
    };
}
