//! Real devices: WASAPI loopback of an output, or a microphone, through cpal.

use std::sync::{Arc, Mutex, PoisonError};

use cpal::FromSample;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use mkrew_protocol::MeetingSource;

use super::audio::{Audio, Devices, RATE, Resampler};

pub struct WindowsDevices;

#[derive(Default)]
struct Shared {
    samples: Vec<f32>,
    error: Option<String>,
}

struct Open {
    stream: Option<cpal::Stream>,
    shared: Arc<Mutex<Shared>>,
}

impl Audio for Open {
    fn take(&mut self) -> Result<Vec<f32>, String> {
        let mut shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        match &shared.error {
            Some(error) => Err(error.clone()),
            None => Ok(std::mem::take(&mut shared.samples)),
        }
    }
}

impl Drop for Open {
    /// Dropping a stream joins its thread and releases COM objects, too slow for the async
    /// threads that drop devices.
    fn drop(&mut self) {
        if let Some(stream) = self.stream.take() {
            // If no thread can start, the closure and its stream are dropped here.
            let _ = std::thread::Builder::new()
                .name("mkrew-audio-drop".into())
                .spawn(move || drop(stream));
        }
    }
}

/// Whether the device stopped delivering. A glitch or a refused priority only costs quality.
fn stops(kind: cpal::ErrorKind) -> bool {
    use cpal::ErrorKind::{DeviceChanged, RealtimeDenied, Xrun};
    !matches!(kind, DeviceChanged | RealtimeDenied | Xrun)
}

fn text(error: cpal::Error) -> String {
    error.to_string()
}

fn names(devices: impl Iterator<Item = cpal::Device>) -> Vec<String> {
    devices
        .filter_map(|d| Some(d.description().ok()?.name().to_owned()))
        .collect()
}

impl Devices for WindowsDevices {
    fn available(&self) -> bool {
        true
    }

    fn list(&self) -> Result<(Vec<String>, Vec<String>), String> {
        let host = cpal::default_host();
        Ok((
            names(host.output_devices().map_err(text)?),
            names(host.input_devices().map_err(text)?),
        ))
    }

    fn open(&self, source: MeetingSource, name: &str) -> Result<Box<dyn Audio>, String> {
        let host = cpal::default_host();
        let device = match (source, name) {
            (MeetingSource::Client, "") => host.default_output_device(),
            (MeetingSource::Me, "") => host.default_input_device(),
            (MeetingSource::Client, _) => named(host.output_devices().map_err(text)?, name),
            (MeetingSource::Me, _) => named(host.input_devices().map_err(text)?, name),
        }
        .ok_or_else(|| match name {
            "" => match source {
                MeetingSource::Client => "No output device found.".to_owned(),
                MeetingSource::Me => "No microphone found.".to_owned(),
            },
            _ => format!("The device \"{name}\" is not connected."),
        })?;
        // An input stream on an output device is a loopback of what it plays.
        let supported = match source {
            MeetingSource::Client => device.default_output_config(),
            MeetingSource::Me => device.default_input_config(),
        }
        .map_err(text)?;
        if supported.sample_rate() < RATE {
            return Err(format!(
                "The device runs at {} Hz; at least {RATE} Hz is needed.",
                supported.sample_rate()
            ));
        }
        let shared = Arc::new(Mutex::new(Shared::default()));
        let config = supported.config();
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&device, config, &shared),
            cpal::SampleFormat::I16 => build::<i16>(&device, config, &shared),
            cpal::SampleFormat::I32 => build::<i32>(&device, config, &shared),
            other => return Err(format!("Unsupported sample format {other:?}.")),
        }
        .map_err(text)?;
        stream.play().map_err(text)?;
        Ok(Box::new(Open {
            stream: Some(stream),
            shared,
        }))
    }
}

fn named(mut devices: impl Iterator<Item = cpal::Device>, name: &str) -> Option<cpal::Device> {
    devices.find(|d| d.description().is_ok_and(|d| d.name() == name))
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    shared: &Arc<Mutex<Shared>>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample,
    f32: FromSample<T>,
{
    let (sink, failed) = (Arc::clone(shared), Arc::clone(shared));
    let channels = usize::from(config.channels.max(1));
    let mut resampler = Resampler::new(config.sample_rate);
    device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let mut shared = sink.lock().unwrap_or_else(PoisonError::into_inner);
            for frame in data.chunks(channels) {
                let sum: f32 = frame.iter().map(|&s| f32::from_sample_(s)).sum();
                resampler.push(sum / frame.len() as f32, &mut shared.samples);
            }
        },
        move |error| {
            if stops(error.kind()) {
                failed.lock().unwrap_or_else(PoisonError::into_inner).error =
                    Some(error.to_string());
            }
        },
        None,
    )
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::{Audio, Open, Shared, stops};

    #[test]
    fn a_lost_device_stays_lost() {
        let mut open = Open {
            stream: None,
            shared: Arc::new(Mutex::new(Shared {
                samples: Vec::new(),
                error: Some("gone".into()),
            })),
        };
        assert_eq!(open.take(), Err("gone".into()));
        assert_eq!(open.take(), Err("gone".into()));
    }

    #[test]
    fn a_glitch_does_not_stop_the_capture() {
        assert!(!stops(cpal::ErrorKind::Xrun));
        assert!(!stops(cpal::ErrorKind::RealtimeDenied));
        assert!(stops(cpal::ErrorKind::StreamInvalidated));
        assert!(stops(cpal::ErrorKind::DeviceNotAvailable));
    }
}
