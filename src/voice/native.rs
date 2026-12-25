//! Input-only CPAL adapter. Only open() is allowed to configure or start a stream.
use super::{Device, Devices, Failure, Meter, capture};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, Sample, SampleFormat, SizedSample};
use std::sync::{Arc, mpsc::SyncSender};
use std::time::Duration;

#[cfg(all(test, target_os = "linux"))]
mod linux_test;

fn host() -> Result<cpal::Host, Failure> {
    // default_host() panics on ALSA initialization failures (e.g. broken .asoundrc).
    #[cfg(target_os = "linux")]
    {
        cpal::host_from_id(cpal::HostId::Alsa).map_err(failure)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(cpal::default_host())
    }
}

fn monitor(s: &str) -> bool {
    let name = s.to_lowercase();
    [
        "loopback",
        "snd_aloop",
        ".monitor",
        "monitor of ",
        "stereo mix",
        "what u hear",
        "стерео микшер",
        "стереомикшер",
        "blackhole",
    ]
    .iter()
    .any(|term| name.contains(term))
}

fn describe(input: &cpal::Device) -> Result<Device, Failure> {
    let id = input.id().map_err(failure)?;
    let desc = input.description().map_err(failure)?;
    // CPAL allows recording the system mix by opening an output as an input on
    // both WASAPI and CoreAudio. Reject those endpoints and known monitor aliases.
    // ALSA leaves the default route's direction unknown until a caller opens it.
    let alsa_default = cfg!(target_os = "linux")
        && id.id() == "default"
        && desc.direction() == cpal::DeviceDirection::Unknown;
    if (!desc.supports_input() && !alsa_default)
        || matches!(
            desc.device_type(),
            cpal::DeviceType::Speaker | cpal::DeviceType::Headphones | cpal::DeviceType::Virtual
        )
        || matches!(id.id(), "null" | "discard")
        || monitor(id.id())
        || monitor(desc.name())
    {
        return Err(Failure::Unsupported);
    }
    Ok(Device {
        id: id.to_string(),
        name: desc.name().into(),
    })
}

pub(super) fn devices() -> Result<Devices, Failure> {
    let host = host()?;
    // In particular, default_input_config() would open ALSA PCMs. Use only
    // the endpoint metadata and skip devices unplugged during enumeration.
    let inputs = host
        .input_devices()
        .map_err(failure)?
        .filter_map(|input| describe(&input).ok())
        .collect();
    let default = host
        .default_input_device()
        .and_then(|d| d.id().ok())
        .map(|id| id.to_string());
    Ok(Devices { inputs, default })
}

fn select(host: &cpal::Host, selected: Option<&str>) -> Result<cpal::Device, Failure> {
    let device = match selected {
        // Match a fresh capture endpoint by stable ID, never by its friendly name.
        // Never feed an ID from a preferences file directly to a native driver.
        Some(id) => host
            .input_devices()
            .map_err(failure)?
            .find(|dev| dev.id().is_ok_and(|value| value.to_string() == id))
            .ok_or(Failure::Disconnected)?,
        None => host.default_input_device().ok_or(Failure::Unavailable)?,
    };
    describe(&device)?;
    Ok(device)
}

#[cfg(target_os = "macos")]
fn authorize() -> Result<(), Failure> {
    unsafe extern "C" {
        fn videron_microphone_access() -> std::ffi::c_int;
    }
    // SAFETY: The Objective-C helper takes no pointers, owns all callback
    // state, and runs its own autorelease pool on the input worker.
    match unsafe { videron_microphone_access() } {
        0 => Ok(()),
        1 => Err(Failure::Denied),
        2 => Err(Failure::Unsupported),
        3 => Err(Failure::Timeout),
        _ => Err(Failure::Backend),
    }
}

pub(super) fn open(
    selected: Option<&str>,
    meter: Arc<Meter>,
) -> Result<impl Sized + use<>, Failure> {
    open_input(selected, meter, None)
}

pub(super) fn open_input(
    selected: Option<&str>,
    meter: Arc<Meter>,
    output: Option<SyncSender<capture::Chunk>>,
) -> Result<impl Sized + use<>, Failure> {
    if meter.cancelled() {
        return Err(Failure::Unavailable);
    }
    let host = host()?;
    let device = select(&host, selected)?;
    #[cfg(target_os = "macos")]
    {
        if meter.cancelled() {
            return Err(Failure::Unavailable);
        }
        authorize()?;
    }
    if meter.cancelled() {
        return Err(Failure::Unavailable);
    }
    let config = device.default_input_config().map_err(failure)?;
    if meter.cancelled() {
        return Err(Failure::Unavailable);
    }
    let build = match config.sample_format() {
        SampleFormat::I8 => build::<i8>,
        SampleFormat::I16 => build::<i16>,
        SampleFormat::I24 => build::<cpal::I24>,
        SampleFormat::I32 => build::<i32>,
        SampleFormat::I64 => build::<i64>,
        SampleFormat::U8 => build::<u8>,
        SampleFormat::U16 => build::<u16>,
        SampleFormat::U24 => build::<cpal::U24>,
        SampleFormat::U32 => build::<u32>,
        SampleFormat::U64 => build::<u64>,
        SampleFormat::F32 => build::<f32>,
        SampleFormat::F64 => build::<f64>,
        _ => return Err(Failure::Unsupported),
    };
    // The device check never allocates a recording queue or a resampler.
    let encoder = output
        .map(|tx| {
            capture::Encoder::new(config.sample_rate(), config.channels(), meter.clone(), tx)
                .map(Box::new)
        })
        .transpose()?;
    let stream = build(&device, config.config(), meter.clone(), encoder)?;
    if meter.cancelled() {
        return Err(Failure::Unavailable);
    }
    stream.play().map_err(failure)?;
    Ok(stream)
}

fn build<T: SizedSample>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    meter: Arc<Meter>,
    mut encoder: Option<Box<capture::Encoder>>,
) -> Result<cpal::Stream, Failure>
where
    f32: FromSample<T>,
{
    let errors = meter.clone();
    let recording = encoder.is_some();
    device
        .build_input_stream(
            config,
            move |samples: &[T], _| {
                if meter.cancelled() || meter.failure.get().is_some() {
                    return;
                }
                if let Some(writer) = &mut encoder {
                    writer.push(samples);
                } else {
                    meter.push(samples.iter().copied().map(f32::from_sample));
                }
            },
            move |error| {
                // A dropped input buffer can be ignored by the level meter,
                // but must not silently splice two parts of a dictation.
                if recording && error.kind() == ErrorKind::Xrun {
                    errors.fail(Failure::Overrun)
                } else if let Some(reason) = stream_failure(error) {
                    errors.fail(reason)
                }
            },
            Some(Duration::from_secs(3)),
        )
        .map_err(failure)
}

fn stream_failure(error: cpal::Error) -> Option<Failure> {
    match error.kind() {
        // CPAL automatically follows the default route. A transient overrun or
        // a denied real-time priority boost is not loss of microphone access.
        ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied | ErrorKind::Xrun => None,
        _ => Some(failure(error)),
    }
}

fn failure(error: cpal::Error) -> Failure {
    let message = error.message().unwrap_or_default();
    match error.kind() {
        ErrorKind::PermissionDenied => Failure::Denied,
        ErrorKind::DeviceBusy => Failure::Busy,
        ErrorKind::HostUnavailable => Failure::Unavailable,
        ErrorKind::UnsupportedConfig
        | ErrorKind::UnsupportedOperation
        | ErrorKind::InvalidInput => Failure::Unsupported,
        // CPAL 0.18.2 surfaces WASAPI E_ACCESSDENIED as an unclassified I/O
        // error. The OS message is localized but the HRESULT is stable.
        ErrorKind::BackendError
            if message.contains("0x80070005")
                || message.contains("os error -2147024891")
                || (cfg!(windows) && message.contains("os error 5)")) =>
        {
            Failure::Denied
        }
        _ if message.contains("timed out")
            || message.contains("timeout waiting")
            || message.contains("os error -2147023436") =>
        {
            Failure::Timeout
        }
        ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated => Failure::Disconnected,
        _ => Failure::Backend,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguishes_input_failures_from_recoverable_notifications() {
        for (kind, expected) in [
            (ErrorKind::DeviceChanged, None),
            (ErrorKind::Xrun, None),
            (ErrorKind::RealtimeDenied, None),
            (ErrorKind::PermissionDenied, Some(Failure::Denied)),
            (ErrorKind::DeviceBusy, Some(Failure::Busy)),
            (ErrorKind::HostUnavailable, Some(Failure::Unavailable)),
            (ErrorKind::DeviceNotAvailable, Some(Failure::Disconnected)),
            (ErrorKind::StreamInvalidated, Some(Failure::Disconnected)),
            (ErrorKind::UnsupportedConfig, Some(Failure::Unsupported)),
            (ErrorKind::BackendError, Some(Failure::Backend)),
        ] {
            assert_eq!(stream_failure(cpal::Error::new(kind)), expected);
        }
        let denied = cpal::Error::with_message(
            ErrorKind::BackendError,
            "Отказано в доступе. (os error -2147024891)",
        );
        assert_eq!(failure(denied), Failure::Denied);
        let timeout = cpal::Error::with_message(
            ErrorKind::DeviceNotAvailable,
            "Sample rate update timed out",
        );
        assert_eq!(failure(timeout), Failure::Timeout);
    }

    #[test]
    fn excludes_known_mix_inputs() {
        for name in [
            "Stereo Mix (Realtek)",
            "Стерео микшер",
            "alsa_output.usb.monitor",
            "hw:CARD=Loopback,DEV=0",
            "BlackHole 2ch",
        ] {
            assert!(monitor(name));
        }
        assert!(!monitor("Microphone (USB Monitor)"));
    }
}
