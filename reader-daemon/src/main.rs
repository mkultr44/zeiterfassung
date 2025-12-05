use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use evdev::{Device, InputEventKind, Key};
use log::{error, info, warn};
use reqwest::blocking::Client;
use serde::Serialize;

#[derive(Parser, Debug)]
#[command(
    name = "huthcard-reader",
    about = "USB Magnetkartenleser-Bridge für Huthcard"
)]
struct Args {
    /// Pfad zum Input-Device (z. B. /dev/input/by-id/...)
    #[arg(long, env = "READER_DEVICE", default_value = "/dev/input/event0")]
    device: String,
    /// URL des Swipe-Endpunktes des Servers
    #[arg(
        long,
        env = "HUTHCARD_ENDPOINT",
        default_value = "http://127.0.0.1:8080/api/swipe"
    )]
    endpoint: String,
    /// Sekunden zwischen erneuten Verbindungsversuchen, falls der Reader getrennt wurde
    #[arg(long, env = "READER_RETRY_SECS", default_value_t = 5)]
    retry_secs: u64,
}

#[derive(Debug, Serialize)]
struct SwipePayload<'a> {
    card_id: &'a str,
}

fn main() -> Result<()> {
    env_logger::init();
    let args = Args::parse();
    let client = Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .context("konnte HTTP Client nicht initialisieren")?;

    loop {
        match run_reader(&args, &client) {
            Ok(_) => thread::sleep(Duration::from_secs(args.retry_secs)),
            Err(err) => {
                error!("{}", err);
                thread::sleep(Duration::from_secs(args.retry_secs));
            }
        }
    }
}

fn run_reader(args: &Args, client: &Client) -> Result<()> {
    info!("öffne Kartenleser {}", args.device);
    let mut device = Device::open(&args.device)
        .with_context(|| format!("konnte Gerät {} nicht öffnen", args.device))?;

    let mut interpreter = KeyInterpreter::default();

    loop {
        for event in device.fetch_events()? {
            if let InputEventKind::Key(key) = event.kind() {
                interpreter.handle_key(event.value(), key, |value| {
                    if !value.is_empty() {
                        if let Err(err) = post_card(client, &args.endpoint, value) {
                            error!("konnte swipe nicht senden: {err}");
                        }
                    }
                });
            }
        }
    }
}

fn post_card(client: &Client, endpoint: &str, card_id: &str) -> Result<()> {
    info!("sende swipe {card_id}");
    let response = client
        .post(endpoint)
        .json(&SwipePayload { card_id })
        .send()
        .context("HTTP Anfrage fehlgeschlagen")?;

    let status = response.status();
    if !status.is_success() {
        let body = response.text().unwrap_or_else(|_| "<leer>".into());
        warn!("Server antwortete mit {}: {}", status, body);
    }

    Ok(())
}

#[derive(Default)]
struct KeyInterpreter {
    buffer: String,
    shift: bool,
}

impl KeyInterpreter {
    fn handle_key<F>(&mut self, value: i32, key: Key, mut on_submit: F)
    where
        F: FnMut(&str),
    {
        match key {
            Key::KEY_LEFTSHIFT | Key::KEY_RIGHTSHIFT => {
                self.shift = value != 0;
                return;
            }
            Key::KEY_ENTER | Key::KEY_KPENTER => {
                if value == 1 {
                    let payload = self.buffer.trim().to_string();
                    self.buffer.clear();
                    on_submit(&payload);
                }
                return;
            }
            Key::KEY_BACKSPACE => {
                if value == 1 {
                    self.buffer.pop();
                }
                return;
            }
            _ => {}
        }

        if value != 1 {
            return;
        }

        if let Some(ch) = map_key(key, self.shift) {
            self.buffer.push(ch);
        }
    }
}

fn map_key(key: Key, shift: bool) -> Option<char> {
    let ch = match key {
        Key::KEY_0 | Key::KEY_KP0 => '0',
        Key::KEY_1 | Key::KEY_KP1 => '1',
        Key::KEY_2 | Key::KEY_KP2 => '2',
        Key::KEY_3 | Key::KEY_KP3 => '3',
        Key::KEY_4 | Key::KEY_KP4 => '4',
        Key::KEY_5 | Key::KEY_KP5 => '5',
        Key::KEY_6 | Key::KEY_KP6 => '6',
        Key::KEY_7 | Key::KEY_KP7 => '7',
        Key::KEY_8 | Key::KEY_KP8 => '8',
        Key::KEY_9 | Key::KEY_KP9 => '9',
        Key::KEY_A => letter('a', shift),
        Key::KEY_B => letter('b', shift),
        Key::KEY_C => letter('c', shift),
        Key::KEY_D => letter('d', shift),
        Key::KEY_E => letter('e', shift),
        Key::KEY_F => letter('f', shift),
        Key::KEY_G => letter('g', shift),
        Key::KEY_H => letter('h', shift),
        Key::KEY_I => letter('i', shift),
        Key::KEY_J => letter('j', shift),
        Key::KEY_K => letter('k', shift),
        Key::KEY_L => letter('l', shift),
        Key::KEY_M => letter('m', shift),
        Key::KEY_N => letter('n', shift),
        Key::KEY_O => letter('o', shift),
        Key::KEY_P => letter('p', shift),
        Key::KEY_Q => letter('q', shift),
        Key::KEY_R => letter('r', shift),
        Key::KEY_S => letter('s', shift),
        Key::KEY_T => letter('t', shift),
        Key::KEY_U => letter('u', shift),
        Key::KEY_V => letter('v', shift),
        Key::KEY_W => letter('w', shift),
        Key::KEY_X => letter('x', shift),
        Key::KEY_Y => letter('y', shift),
        Key::KEY_Z => letter('z', shift),
        Key::KEY_MINUS => {
            if shift {
                '_'
            } else {
                '-'
            }
        }
        Key::KEY_EQUAL => {
            if shift {
                '+'
            } else {
                '='
            }
        }
        Key::KEY_DOT => {
            if shift {
                ':'
            } else {
                '.'
            }
        }
        Key::KEY_COMMA => {
            if shift {
                ';'
            } else {
                ','
            }
        }
        Key::KEY_SLASH => {
            if shift {
                '?'
            } else {
                '/'
            }
        }
        Key::KEY_BACKSLASH => {
            if shift {
                '|'
            } else {
                '\\'
            }
        }
        _ => return None,
    };

    Some(ch)
}

fn letter(base: char, shift: bool) -> char {
    if shift {
        base.to_ascii_uppercase()
    } else {
        base
    }
}
