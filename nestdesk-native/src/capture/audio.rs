use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const BAND_COUNT: usize = crate::app::AUDIO_BAND_COUNT;
const WINDOW_FRAMES: usize = 2048;
const MAX_PACKET_FRAMES: usize = 96_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioSnapshot {
    pub bands: [u8; BAND_COUNT],
    pub peak: u8,
    pub silent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PcmFormat {
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub block_align: u16,
    pub encoding: PcmEncoding,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PcmEncoding {
    Float32,
    Pcm16,
    Pcm24,
    Pcm32,
}

impl PcmFormat {
    pub fn new(
        sample_rate: u32,
        channels: u16,
        bits_per_sample: u16,
        block_align: u16,
        encoding: PcmEncoding,
    ) -> Option<Self> {
        let bytes_per_sample = bits_per_sample.checked_div(8)?;
        if !(8_000..=192_000).contains(&sample_rate)
            || !(1..=8).contains(&channels)
            || !matches!(
                (encoding, bits_per_sample),
                (PcmEncoding::Float32, 32)
                    | (PcmEncoding::Pcm16, 16)
                    | (PcmEncoding::Pcm24, 24)
                    | (PcmEncoding::Pcm32, 32)
            )
            || block_align != channels.checked_mul(bytes_per_sample)?
        {
            return None;
        }
        Some(Self {
            sample_rate,
            channels,
            bits_per_sample,
            block_align,
            encoding,
        })
    }

    pub fn decode_mono(self, bytes: &[u8]) -> Option<Vec<f32>> {
        let frame_count = bytes.len() / self.block_align as usize;
        if frame_count == 0
            || frame_count > MAX_PACKET_FRAMES
            || !bytes.len().is_multiple_of(self.block_align as usize)
        {
            return None;
        }
        let bytes_per_sample = (self.bits_per_sample / 8) as usize;
        let mut mono = Vec::with_capacity(frame_count);
        for frame in bytes.chunks_exact(self.block_align as usize) {
            let mut sum = 0.0f32;
            for channel in 0..self.channels as usize {
                let start = channel * bytes_per_sample;
                let sample = &frame[start..start + bytes_per_sample];
                let value = match self.encoding {
                    PcmEncoding::Float32 => f32::from_le_bytes(sample.try_into().ok()?),
                    PcmEncoding::Pcm16 => {
                        i16::from_le_bytes(sample.try_into().ok()?) as f32 / 32768.0
                    }
                    PcmEncoding::Pcm24 => {
                        let raw = (sample[0] as i32)
                            | ((sample[1] as i32) << 8)
                            | ((sample[2] as i32) << 16);
                        let signed = (raw << 8) >> 8;
                        signed as f32 / 8_388_608.0
                    }
                    PcmEncoding::Pcm32 => {
                        i32::from_le_bytes(sample.try_into().ok()?) as f32 / 2_147_483_648.0
                    }
                };
                if !value.is_finite() {
                    return None;
                }
                sum += value.clamp(-1.0, 1.0);
            }
            mono.push(sum / self.channels as f32);
        }
        Some(mono)
    }
}

#[derive(Default)]
pub struct SpectrumAnalyzer {
    samples: Vec<f32>,
    smoothed: [f32; BAND_COUNT],
}

impl SpectrumAnalyzer {
    pub fn push(&mut self, samples: &[f32], sample_rate: u32) -> Option<AudioSnapshot> {
        if !(8_000..=192_000).contains(&sample_rate)
            || samples.iter().any(|sample| !sample.is_finite())
        {
            return None;
        }
        self.samples
            .extend(samples.iter().map(|sample| sample.clamp(-1.0, 1.0)));
        if self.samples.len() > WINDOW_FRAMES * 2 {
            let excess = self.samples.len() - WINDOW_FRAMES * 2;
            self.samples.drain(..excess);
        }
        if self.samples.len() < WINDOW_FRAMES {
            return None;
        }
        let window = &self.samples[self.samples.len() - WINDOW_FRAMES..];
        let rms = (window.iter().map(|sample| sample * sample).sum::<f32>() / WINDOW_FRAMES as f32)
            .sqrt();
        let silent = rms < 0.000_05;
        let mut bands = [0u8; BAND_COUNT];
        if !silent {
            for (index, out) in bands.iter_mut().enumerate() {
                let min_hz = 45.0f32;
                let max_hz = (sample_rate as f32 * 0.45).min(12_000.0).max(min_hz * 1.1);
                let frequency =
                    min_hz * (max_hz / min_hz).powf(index as f32 / (BAND_COUNT - 1) as f32);
                let omega = std::f32::consts::TAU * frequency / sample_rate as f32;
                let coeff = 2.0 * omega.cos();
                let mut q1 = 0.0f32;
                let mut q2 = 0.0f32;
                for (frame, sample) in window.iter().enumerate() {
                    let hann = 0.5
                        - 0.5
                            * (std::f32::consts::TAU * frame as f32 / (WINDOW_FRAMES - 1) as f32)
                                .cos();
                    let q0 = sample * hann + coeff * q1 - q2;
                    q2 = q1;
                    q1 = q0;
                }
                let power = (q1 * q1 + q2 * q2 - coeff * q1 * q2).max(0.0);
                let amplitude = (power.sqrt() * 2.0 / WINDOW_FRAMES as f32).clamp(0.0, 1.0);
                let db = if amplitude > 0.0 {
                    20.0 * amplitude.log10()
                } else {
                    -72.0
                };
                let normalized = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
                self.smoothed[index] = self.smoothed[index] * 0.62 + normalized * 0.38;
                *out = (self.smoothed[index] * 255.0).round() as u8;
            }
        } else {
            for (out, smooth) in bands.iter_mut().zip(self.smoothed.iter_mut()) {
                *smooth *= 0.55;
                *out = (*smooth * 255.0).round() as u8;
            }
        }
        Some(AudioSnapshot {
            bands,
            peak: (window
                .iter()
                .map(|sample| sample.abs())
                .fold(0.0f32, f32::max)
                .clamp(0.0, 1.0)
                * 255.0)
                .round() as u8,
            silent,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum AudioWorkerStatus {
    Starting = 0,
    Running = 1,
    Unavailable = 2,
}

pub struct AudioWorker {
    stop: Arc<AtomicBool>,
    status: Arc<std::sync::atomic::AtomicU8>,
    latest_snapshot: Arc<std::sync::Mutex<Option<AudioSnapshot>>>,
    thread: Option<JoinHandle<()>>,
}

impl AudioWorker {
    pub fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let status = Arc::new(std::sync::atomic::AtomicU8::new(
            AudioWorkerStatus::Starting as u8,
        ));
        let thread_status = status.clone();
        let latest_snapshot = Arc::new(std::sync::Mutex::new(None));
        let thread_latest = latest_snapshot.clone();
        let thread = thread::Builder::new()
            .name("nestdesk-audio-loopback".into())
            .spawn(move || {
                #[cfg(windows)]
                wasapi::capture_loop(&thread_stop, &thread_status, &thread_latest);
                #[cfg(not(windows))]
                {
                    let _ = thread_latest;
                    while !thread_stop.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(50));
                    }
                }
                thread_status.store(AudioWorkerStatus::Unavailable as u8, Ordering::Release);
            })
            .ok();
        if thread.is_none() {
            status.store(AudioWorkerStatus::Unavailable as u8, Ordering::Release);
        }
        Self {
            stop,
            status,
            latest_snapshot,
            thread,
        }
    }

    pub fn latest(&self) -> Option<AudioSnapshot> {
        self.latest_snapshot.lock().ok()?.take()
    }

    pub fn status(&self) -> AudioWorkerStatus {
        match self.status.load(Ordering::Acquire) {
            1 => AudioWorkerStatus::Running,
            2 => AudioWorkerStatus::Unavailable,
            _ => AudioWorkerStatus::Starting,
        }
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for AudioWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(windows)]
mod wasapi {
    use super::*;
    use windows::core::GUID;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
        WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };

    const CLSID_MM_DEVICE_ENUMERATOR: GUID =
        GUID::from_u128(0xbcde0395_e52f_467c_8e3d_c4579291692e);
    const WAVE_FORMAT_EXTENSIBLE: u16 = 0xfffe;
    const WAVE_FORMAT_PCM: u16 = 1;
    const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
    const KSDATAFORMAT_SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
    const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID =
        GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

    pub(super) fn capture_loop(
        stop: &AtomicBool,
        status: &std::sync::atomic::AtomicU8,
        latest: &std::sync::Mutex<Option<AudioSnapshot>>,
    ) {
        let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if initialized.is_err() {
            return;
        }
        let _uninitialize = ComUninitialize;
        let Ok(enumerator) = (unsafe {
            CoCreateInstance::<_, IMMDeviceEnumerator>(
                &CLSID_MM_DEVICE_ENUMERATOR,
                None,
                CLSCTX_INPROC_SERVER,
            )
        }) else {
            return;
        };
        let Ok(device) = (unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }) else {
            return;
        };
        let Ok(client) = (unsafe { device.Activate::<IAudioClient>(CLSCTX_ALL, None) }) else {
            return;
        };
        let Ok(mix_ptr) = (unsafe { client.GetMixFormat() }) else {
            return;
        };
        if mix_ptr.is_null() {
            return;
        }
        let mix = unsafe { std::ptr::read_unaligned(mix_ptr) };
        let format = match unsafe { parse_format(mix_ptr, mix) } {
            Some(format) => format,
            None => {
                unsafe { CoTaskMemFree(Some(mix_ptr.cast())) };
                return;
            }
        };
        let initialized = unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                10_000_000,
                0,
                mix_ptr,
                None,
            )
        };
        unsafe { CoTaskMemFree(Some(mix_ptr.cast())) };
        if initialized.is_err() {
            return;
        }
        let Ok(capture) = (unsafe { client.GetService::<IAudioCaptureClient>() }) else {
            return;
        };
        if unsafe { client.Start() }.is_err() {
            return;
        }
        status.store(AudioWorkerStatus::Running as u8, Ordering::Release);
        let _stop = StopClient(client);
        let mut analyzer = SpectrumAnalyzer::default();
        let mut last_publish = Instant::now();
        while !stop.load(Ordering::Acquire) {
            let Ok(packet_frames) = (unsafe { capture.GetNextPacketSize() }) else {
                break;
            };
            if packet_frames == 0 {
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            let mut data = std::ptr::null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;
            if unsafe { capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None) }.is_err()
            {
                break;
            }
            if frames as usize <= MAX_PACKET_FRAMES {
                let byte_len = frames as usize * format.block_align as usize;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                let bytes = if silent {
                    vec![0u8; byte_len]
                } else if data.is_null() {
                    Vec::new()
                } else {
                    unsafe { std::slice::from_raw_parts(data, byte_len) }.to_vec()
                };
                if let Some(samples) = format.decode_mono(&bytes) {
                    if let Some(snapshot) = analyzer.push(&samples, format.sample_rate) {
                        if last_publish.elapsed() >= Duration::from_millis(40) {
                            if let Ok(mut slot) = latest.lock() {
                                *slot = Some(snapshot);
                            }
                            last_publish = Instant::now();
                        }
                    }
                }
            }
            if unsafe { capture.ReleaseBuffer(frames) }.is_err() {
                break;
            }
        }
    }

    unsafe fn parse_format(ptr: *mut WAVEFORMATEX, format: WAVEFORMATEX) -> Option<PcmFormat> {
        let encoding = match format.wFormatTag {
            WAVE_FORMAT_IEEE_FLOAT => PcmEncoding::Float32,
            WAVE_FORMAT_PCM => match format.wBitsPerSample {
                16 => PcmEncoding::Pcm16,
                24 => PcmEncoding::Pcm24,
                32 => PcmEncoding::Pcm32,
                _ => return None,
            },
            WAVE_FORMAT_EXTENSIBLE if format.cbSize >= 22 => {
                let ext = std::ptr::read_unaligned(ptr.cast::<WAVEFORMATEXTENSIBLE>());
                match ext.SubFormat {
                    KSDATAFORMAT_SUBTYPE_IEEE_FLOAT => PcmEncoding::Float32,
                    KSDATAFORMAT_SUBTYPE_PCM => match format.wBitsPerSample {
                        16 => PcmEncoding::Pcm16,
                        24 => PcmEncoding::Pcm24,
                        32 => PcmEncoding::Pcm32,
                        _ => return None,
                    },
                    _ => return None,
                }
            }
            _ => return None,
        };
        PcmFormat::new(
            format.nSamplesPerSec,
            format.nChannels,
            format.wBitsPerSample,
            format.nBlockAlign,
            encoding,
        )
    }

    struct ComUninitialize;
    impl Drop for ComUninitialize {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    struct StopClient(IAudioClient);
    impl Drop for StopClient {
        fn drop(&mut self) {
            let _ = unsafe { self.0.Stop() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcm_decoding_downmixes_channels_and_rejects_invalid_samples() {
        let format = PcmFormat::new(48_000, 2, 16, 4, PcmEncoding::Pcm16).unwrap();
        let samples = format.decode_mono(&[0x00, 0x40, 0x00, 0xc0]).unwrap();
        assert_eq!(samples.len(), 1);
        assert!(samples[0].abs() < 0.001);
        let float = PcmFormat::new(48_000, 1, 32, 4, PcmEncoding::Float32).unwrap();
        assert!(float.decode_mono(&f32::NAN.to_le_bytes()).is_none());
    }

    #[test]
    fn analyzer_finds_a_tone_and_silence_decays() {
        let mut analyzer = SpectrumAnalyzer::default();
        let sample_rate = 48_000u32;
        let tone: Vec<f32> = (0..WINDOW_FRAMES)
            .map(|index| {
                (std::f32::consts::TAU * 1_000.0 * index as f32 / sample_rate as f32).sin() * 0.8
            })
            .collect();
        let snapshot = analyzer.push(&tone, sample_rate).unwrap();
        assert!(!snapshot.silent);
        let peak = snapshot.bands.iter().copied().max().unwrap();
        assert!(peak > 30, "expected visible 1kHz energy, got {peak}");
        let mut silence = snapshot;
        for _ in 0..5 {
            silence = analyzer
                .push(&vec![0.0; WINDOW_FRAMES], sample_rate)
                .unwrap();
        }
        assert!(silence.silent);
        assert!(silence.bands.iter().all(|band| *band < 40));
    }

    #[test]
    fn format_validation_rejects_bad_alignment_and_extreme_rates() {
        assert!(PcmFormat::new(48_000, 2, 16, 2, PcmEncoding::Pcm16).is_none());
        assert!(PcmFormat::new(1_000, 2, 16, 4, PcmEncoding::Pcm16).is_none());
    }
}
