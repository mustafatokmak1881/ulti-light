use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rustfft::{num_complex::Complex, FftPlanner};
use std::io::Write;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use clap::Parser;

#[derive(Parser, Debug)]
#[command(name = "ultilight_bridge")]
#[command(about = "System audio → FFT → Serial → ESP32-C3 Master Dongle (ESP-NOW)")]
struct Args {
    /// Serial port (e.g. COM3 or /dev/ttyUSB0). Empty = auto-detect.
    #[arg(short, long, default_value = "")]
    port: String,

    /// Baud rate
    #[arg(short, long, default_value_t = 115200)]
    baud: u32,
}

const FFT_SIZE: usize = 512;
const HEADER: u8 = 0xAA;
const FOOTER: u8 = 0x55;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    println!("--- ULTILIGHT PC Audio Bridge (ESP-NOW Master) ---");

    // --- Serial port ---
    let port_name = if args.port.is_empty() {
        find_serial_port().ok_or("No serial port found. Specify with --port COM3")?
    } else {
        args.port.clone()
    };

    println!("Serial: {} @ {} baud", port_name, args.baud);
    let mut port = serialport::new(&port_name, args.baud)
        .timeout(Duration::from_millis(20))
        .open()?;

    // --- Audio device ---
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or("No default input device (enable Stereo Mix / Loopback)?")?;

    let config = device.default_input_config()?;
    let sample_rate = config.sample_rate().0 as f32;
    let channels = config.channels() as usize;
    println!(
        "Audio: {} ch, {} Hz, {:?}",
        channels,
        sample_rate,
        config.sample_format()
    );

    let (tx, rx) = mpsc::channel::<Vec<f32>>();

    let err_fn = |err| eprintln!("Audio stream error: {}", err);

    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => build_stream::<f32>(&device, &config.into(), tx, channels, err_fn)?,
        cpal::SampleFormat::I16 => build_stream::<i16>(&device, &config.into(), tx, channels, err_fn)?,
        cpal::SampleFormat::U16 => build_stream::<u16>(&device, &config.into(), tx, channels, err_fn)?,
        _ => return Err("Unsupported sample format".into()),
    };

    stream.play()?;
    println!("Listening → FFT → serial...");

    // --- FFT ---
    let mut planner = FftPlanner::new();
    let fft = planner.plan_fft_forward(FFT_SIZE);

    let mut last_send = Instant::now();
    let min_interval = Duration::from_millis(8); // ~125 FPS max

    loop {
        // Drop old frames, keep only latest
        let mut latest = None;
        while let Ok(samples) = rx.try_recv() {
            latest = Some(samples);
        }
        let Some(raw) = latest else {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };

        if last_send.elapsed() < min_interval {
            continue;
        }

        // Downmix to mono
        let mono: Vec<f32> = if channels == 1 {
            raw
        } else {
            raw.chunks(channels)
                .map(|c| c.iter().sum::<f32>() / channels as f32)
                .collect()
        };

        if mono.len() < FFT_SIZE {
            continue;
        }

        let mut input: Vec<Complex<f32>> = mono[..FFT_SIZE]
            .iter()
            .map(|&s| Complex { re: s, im: 0.0 })
            .collect();

        fft.process(&mut input);

        // Frequency bands (approx)
        // Bass:  ~20-150 Hz
        // Mid:   ~150-2000 Hz
        // Treble:~2000-8000 Hz
        let bin_hz = sample_rate / FFT_SIZE as f32;

        let bass_end = (150.0 / bin_hz) as usize;
        let mid_end = (2000.0 / bin_hz) as usize;
        let treb_end = (8000.0 / bin_hz).min((FFT_SIZE / 2) as f32) as usize;

        let bass = band_energy(&input, 1, bass_end.max(2));
        let mid = band_energy(&input, bass_end, mid_end.max(bass_end + 1));
        let treb = band_energy(&input, mid_end, treb_end.max(mid_end + 1));

        // Simple gain (tune as needed)
        let b = (bass * 12.0).clamp(0.0, 255.0) as u8;
        let m = (mid * 8.0).clamp(0.0, 255.0) as u8;
        let t = (treb * 6.0).clamp(0.0, 255.0) as u8;

        let packet = [HEADER, b, m, t, FOOTER];
        if let Err(e) = port.write_all(&packet) {
            eprintln!("Serial write error: {} (dongle unplugged?)", e);
        }

        last_send = Instant::now();
    }
}

fn band_energy(spectrum: &[Complex<f32>], start: usize, end: usize) -> f32 {
    let end = end.min(spectrum.len());
    if start >= end {
        return 0.0;
    }
    spectrum[start..end].iter().map(|c| c.norm()).sum::<f32>() / (end - start) as f32
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    tx: mpsc::Sender<Vec<f32>>,
    channels: usize,
    err_fn: impl Fn(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream, Box<dyn std::error::Error>>
where
    T: cpal::Sample + cpal::SizedSample + Send + 'static,
    f32: cpal::FromSample<T>,
{
    let mut buffer = Vec::with_capacity(FFT_SIZE * channels);

    let stream = device.build_input_stream(
        config,
        move |data: &[T], _| {
            for &sample in data {
                buffer.push(sample.to_sample::<f32>());
                if buffer.len() >= FFT_SIZE * channels {
                    let chunk: Vec<f32> = buffer.drain(..FFT_SIZE * channels).collect();
                    let _ = tx.send(chunk);
                }
            }
        },
        err_fn,
        None,
    )?;
    Ok(stream)
}

fn find_serial_port() -> Option<String> {
    serialport::available_ports()
        .ok()?
        .into_iter()
        .find(|p| {
            let name = p.port_name.to_lowercase();
            name.contains("usb") || name.contains("com") || name.contains("tty")
        })
        .map(|p| p.port_name)
}
