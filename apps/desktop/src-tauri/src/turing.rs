#[cfg(windows)]
use base64::{Engine as _, engine::general_purpose::STANDARD};
#[cfg(windows)]
use png::{ColorType, Decoder, Transformations};
use serde::Serialize;
#[cfg(windows)]
use std::io::Cursor;
use std::time::{Duration, Instant};
use tauri::State;

const WIDTH: usize = 320;
const HEIGHT: usize = 480;
const CHUNK_BYTES: usize = WIDTH * 8;
const HELLO: [u8; 6] = [69; 6];
const DISPLAY_BITMAP: u8 = 197;

#[derive(Clone, Default)]
pub struct TuringDisplay {
    #[cfg(windows)]
    state: std::sync::Arc<std::sync::Mutex<TuringState>>,
}

#[cfg(windows)]
#[derive(Default)]
struct TuringState {
    display: Option<ConnectedDisplay>,
    retry: RetryGate,
}

#[derive(Default)]
struct RetryGate {
    retry_after: Option<Instant>,
}

impl RetryGate {
    fn can_attempt(&mut self, now: Instant) -> bool {
        match self.retry_after {
            Some(retry_after) if now < retry_after => false,
            _ => {
                self.retry_after = None;
                true
            }
        }
    }

    fn failed(&mut self, now: Instant) {
        self.retry_after = Some(now + Duration::from_secs(5));
    }
}

#[cfg(windows)]
struct ConnectedDisplay {
    name: String,
    port: Box<dyn serialport::SerialPort>,
    shown: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DirtyRegion {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

#[derive(Serialize)]
pub struct TuringStatus {
    supported: bool,
    connected: bool,
    port_name: Option<String>,
}

impl TuringDisplay {
    pub fn disconnect(&self) {
        #[cfg(windows)]
        if let Ok(mut state) = self.state.lock() {
            *state = TuringState::default();
        }
    }

    pub fn status(&self) -> TuringStatus {
        #[cfg(windows)]
        {
            if let Ok(state) = self.state.lock() {
                if let Some(display) = state.display.as_ref() {
                    return TuringStatus {
                        supported: true,
                        connected: true,
                        port_name: Some(display.name.clone()),
                    };
                }
            }
            TuringStatus {
                supported: true,
                connected: false,
                port_name: find_turing_port(),
            }
        }
        #[cfg(not(windows))]
        {
            TuringStatus {
                supported: false,
                connected: false,
                port_name: None,
            }
        }
    }

    #[cfg(windows)]
    fn send_rgb565(&self, pixels: &[u8]) -> Result<TuringStatus, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "Tela Turing indisponível".to_owned())?;
        if state.display.is_none() {
            if !state.retry.can_attempt(Instant::now()) {
                return Err("Nova tentativa de conexão Turing em até 5 segundos".into());
            }
            let Some(name) = find_turing_port() else {
                state.retry.failed(Instant::now());
                return Err("Tela Turing não encontrada; nova busca em 5 segundos".into());
            };
            let port = match open_turing_port(&name) {
                Ok(port) => port,
                Err(error) => {
                    state.retry.failed(Instant::now());
                    return Err(error);
                }
            };
            state.display = Some(ConnectedDisplay {
                name,
                port,
                shown: None,
            });
        }

        let result = {
            let display = state.display.as_mut().expect("serial port initialized");
            let regions = match display.shown.as_deref() {
                Some(shown) => dirty_regions(pixels, shown),
                None => vec![DirtyRegion {
                    x: 0,
                    y: 0,
                    width: WIDTH,
                    height: HEIGHT,
                }],
            };
            let result = regions
                .iter()
                .try_for_each(|region| write_region(&mut *display.port, pixels, *region));
            if result.is_ok() && !regions.is_empty() {
                display.shown = Some(pixels.to_vec());
            }
            result
        };
        if let Err(error) = result {
            state.display = None;
            state.retry.failed(Instant::now());
            return Err(format!("Falha ao atualizar a tela Turing: {error}"));
        }
        let display = state.display.as_ref().expect("serial port initialized");
        Ok(TuringStatus {
            supported: true,
            connected: true,
            port_name: Some(display.name.clone()),
        })
    }
}

#[cfg(windows)]
fn open_turing_port(name: &str) -> Result<Box<dyn serialport::SerialPort>, String> {
    use std::io::{Read, Write};

    let mut port = serialport::new(name, 115_200)
        .flow_control(serialport::FlowControl::Hardware)
        .timeout(Duration::from_millis(500))
        .open()
        .map_err(|error| format!("Não foi possível abrir {name}: {error}"))?;
    port.write_all(&HELLO).map_err(|error| error.to_string())?;
    let mut reply = [0u8; 6];
    let mut received = 0;
    while received < reply.len() {
        match port.read(&mut reply[received..]) {
            Ok(0) => break,
            Ok(count) => received += count,
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => break,
            Err(error) => return Err(error.to_string()),
        }
    }
    if received == reply.len()
        && (reply.iter().all(|byte| *byte == 2) || reply.iter().all(|byte| *byte == 3))
    {
        return Err("A resolução detectada não corresponde à tela Turing 3,5\"".into());
    }
    Ok(port)
}

#[tauri::command]
pub async fn turing_screen_status(
    screen: State<'_, TuringDisplay>,
) -> Result<TuringStatus, String> {
    let screen = screen.inner().clone();
    tauri::async_runtime::spawn_blocking(move || screen.status())
        .await
        .map_err(|_| "Falha ao consultar a tela Turing".to_owned())
}

#[tauri::command]
pub async fn turing_rescan(screen: State<'_, TuringDisplay>) -> Result<TuringStatus, String> {
    let screen = screen.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        screen.disconnect();
        screen.status()
    })
    .await
    .map_err(|_| "Falha ao procurar a tela Turing".to_owned())
}

#[tauri::command]
pub async fn turing_send_frame(
    frame_png_base64: String,
    screen: State<'_, TuringDisplay>,
) -> Result<TuringStatus, String> {
    if frame_png_base64.len() > 1_000_000 {
        return Err("Quadro da tela excedeu o limite local".into());
    }
    #[cfg(not(windows))]
    {
        let _ = (frame_png_base64, screen);
        return Err("A saída Turing ainda não foi portada para este sistema".into());
    }
    #[cfg(windows)]
    {
        let screen = screen.inner().clone();
        tauri::async_runtime::spawn_blocking(move || {
            let png_bytes = STANDARD
                .decode(frame_png_base64)
                .map_err(|error| error.to_string())?;
            let mut decoder = Decoder::new(Cursor::new(png_bytes));
            decoder.set_transformations(Transformations::IDENTITY);
            let mut reader = decoder.read_info().map_err(|error| error.to_string())?;
            if reader.info().width as usize != WIDTH
                || reader.info().height as usize != HEIGHT
                || reader.info().color_type != ColorType::Rgba
                || reader.info().bit_depth != png::BitDepth::Eight
            {
                return Err("O quadro Turing precisa ser PNG RGBA 320×480".into());
            }
            let buffer_size = reader
                .output_buffer_size()
                .ok_or_else(|| "Tamanho de quadro Turing inválido".to_string())?;
            let mut rgba = vec![0; buffer_size];
            let info = reader
                .next_frame(&mut rgba)
                .map_err(|error| error.to_string())?;
            if info.buffer_size() != WIDTH * HEIGHT * 4 {
                return Err("Tamanho de quadro Turing inválido".into());
            }
            let rgb565 = rgba_to_rgb565(&rgba[..info.buffer_size()]);
            screen.send_rgb565(&rgb565)
        })
        .await
        .map_err(|_| "Falha ao preparar o quadro Turing".to_owned())?
    }
}

fn rgba_to_rgb565(rgba: &[u8]) -> Vec<u8> {
    let mut rgb565 = Vec::with_capacity(rgba.len() / 2);
    for pixel in rgba.chunks_exact(4) {
        let packed = ((pixel[0] as u16 & 0xF8) << 8)
            | ((pixel[1] as u16 & 0xFC) << 3)
            | (pixel[2] as u16 >> 3);
        rgb565.extend_from_slice(&packed.to_le_bytes());
    }
    rgb565
}

fn bitmap_command(x: usize, y: usize, width: usize, height: usize) -> [u8; 6] {
    let ex = x + width - 1;
    let ey = y + height - 1;
    [
        (x >> 2) as u8,
        (((x & 3) << 6) + (y >> 4)) as u8,
        (((y & 15) << 4) + (ex >> 6)) as u8,
        (((ex & 63) << 2) + (ey >> 8)) as u8,
        ey as u8,
        DISPLAY_BITMAP,
    ]
}

fn dirty_regions(frame: &[u8], shown: &[u8]) -> Vec<DirtyRegion> {
    const TILE: usize = 16;
    const TILE_BYTES: usize = TILE * 2;
    let tiles_x = WIDTH / TILE;
    let tiles_y = HEIGHT / TILE;
    let mut regions = Vec::new();
    let mut open: Vec<DirtyRegion> = Vec::new();

    for ty in 0..tiles_y {
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut tx = 0;
        while tx < tiles_x {
            if !tile_changed(frame, shown, tx, ty, TILE, TILE_BYTES) {
                tx += 1;
                continue;
            }
            let from = tx;
            let mut last = tx;
            tx += 1;
            while tx < tiles_x {
                if tile_changed(frame, shown, tx, ty, TILE, TILE_BYTES) {
                    last = tx;
                    tx += 1;
                } else if tx + 1 < tiles_x
                    && tile_changed(frame, shown, tx + 1, ty, TILE, TILE_BYTES)
                {
                    tx += 1;
                } else {
                    break;
                }
            }
            runs.push((from, last));
        }

        let mut still_open = Vec::new();
        for (from, to) in runs {
            let x = from * TILE;
            let width = (to - from + 1) * TILE;
            if let Some(index) = open
                .iter()
                .position(|region| region.x == x && region.width == width)
            {
                let mut region = open.remove(index);
                region.height += TILE;
                still_open.push(region);
            } else {
                still_open.push(DirtyRegion {
                    x,
                    y: ty * TILE,
                    width,
                    height: TILE,
                });
            }
        }
        regions.extend(open);
        open = still_open;
    }
    regions.extend(open);

    let changed_bytes: usize = regions
        .iter()
        .map(|region| region.width * region.height * 2)
        .sum();
    if changed_bytes > WIDTH * HEIGHT * 2 * 6 / 10 {
        vec![DirtyRegion {
            x: 0,
            y: 0,
            width: WIDTH,
            height: HEIGHT,
        }]
    } else {
        regions
    }
}

fn tile_changed(
    frame: &[u8],
    shown: &[u8],
    tx: usize,
    ty: usize,
    tile: usize,
    row_bytes: usize,
) -> bool {
    (0..tile).any(|row| {
        let offset = ((ty * tile + row) * WIDTH + tx * tile) * 2;
        frame[offset..offset + row_bytes] != shown[offset..offset + row_bytes]
    })
}

#[cfg(windows)]
fn write_region(
    port: &mut dyn serialport::SerialPort,
    frame: &[u8],
    region: DirtyRegion,
) -> std::io::Result<()> {
    port.write_all(&bitmap_command(
        region.x,
        region.y,
        region.width,
        region.height,
    ))?;
    if region.x == 0 && region.width == WIDTH {
        let start = region.y * WIDTH * 2;
        let end = start + region.height * WIDTH * 2;
        for chunk in frame[start..end].chunks(CHUNK_BYTES) {
            port.write_all(chunk)?;
        }
    } else {
        let mut pixels = Vec::with_capacity(region.width * region.height * 2);
        for row in region.y..region.y + region.height {
            let start = (row * WIDTH + region.x) * 2;
            pixels.extend_from_slice(&frame[start..start + region.width * 2]);
        }
        for chunk in pixels.chunks(CHUNK_BYTES) {
            port.write_all(chunk)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank_frame() -> Vec<u8> {
        vec![0; WIDTH * HEIGHT * 2]
    }

    #[test]
    fn hello_packet_matches_the_legacy_protocol() {
        assert_eq!(HELLO, [0x45; 6]);
    }

    #[test]
    fn full_frame_bitmap_command_matches_the_legacy_protocol() {
        assert_eq!(
            bitmap_command(0, 0, WIDTH, HEIGHT),
            [0, 0, 4, 253, 223, DISPLAY_BITMAP]
        );
    }

    #[test]
    fn partial_bitmap_command_matches_the_legacy_coordinates() {
        assert_eq!(
            bitmap_command(16, 32, 16, 16),
            [4, 2, 0, 124, 47, DISPLAY_BITMAP]
        );
    }

    #[test]
    fn rgba_conversion_matches_legacy_rgb565_little_endian() {
        let rgba = [
            255, 0, 0, 255, // red
            0, 255, 0, 255, // green
            0, 0, 255, 255, // blue
            255, 255, 255, 255, // white
        ];
        assert_eq!(
            rgba_to_rgb565(&rgba),
            [0x00, 0xF8, 0xE0, 0x07, 0x1F, 0x00, 0xFF, 0xFF]
        );
        assert_eq!(
            rgba_to_rgb565(&vec![0; WIDTH * HEIGHT * 4]).len(),
            WIDTH * HEIGHT * 2
        );
    }

    #[test]
    fn reconnect_attempt_waits_five_seconds_after_failure() {
        let now = Instant::now();
        let mut retry = RetryGate::default();
        assert!(retry.can_attempt(now));
        retry.failed(now);
        assert!(!retry.can_attempt(now + Duration::from_secs(4)));
        assert!(retry.can_attempt(now + Duration::from_secs(5)));
    }

    #[test]
    fn unchanged_frame_produces_no_serial_regions() {
        let frame = blank_frame();
        assert!(dirty_regions(&frame, &frame).is_empty());
    }

    #[test]
    fn one_pixel_change_updates_its_whole_16_pixel_tile() {
        let shown = blank_frame();
        let mut frame = shown.clone();
        frame[(17 * WIDTH + 33) * 2] = 1;

        assert_eq!(
            dirty_regions(&frame, &shown),
            vec![DirtyRegion {
                x: 32,
                y: 16,
                width: 16,
                height: 16,
            }]
        );
    }

    #[test]
    fn adjacent_tiles_merge_and_vertical_runs_stack() {
        let shown = blank_frame();
        let mut frame = shown.clone();
        for ty in 2..4 {
            for tx in 3..5 {
                frame[(ty * 16 * WIDTH + tx * 16) * 2] = 1;
            }
        }

        assert_eq!(
            dirty_regions(&frame, &shown),
            vec![DirtyRegion {
                x: 48,
                y: 32,
                width: 32,
                height: 32,
            }]
        );
    }

    #[test]
    fn broad_changes_fall_back_to_one_full_frame() {
        let shown = blank_frame();
        let mut frame = shown.clone();
        for y in 0..HEIGHT {
            for x in 0..WIDTH * 3 / 4 {
                frame[(y * WIDTH + x) * 2] = 1;
            }
        }

        assert_eq!(
            dirty_regions(&frame, &shown),
            vec![DirtyRegion {
                x: 0,
                y: 0,
                width: WIDTH,
                height: HEIGHT,
            }]
        );
    }
}

#[cfg(windows)]
fn find_turing_port() -> Option<String> {
    serialport::available_ports()
        .ok()?
        .into_iter()
        .find_map(|port| match port.port_type {
            serialport::SerialPortType::UsbPort(info)
                if info.vid == 0x1A86 && info.pid == 0x5722 =>
            {
                Some(port.port_name)
            }
            _ => None,
        })
}

#[cfg(not(windows))]
fn find_turing_port() -> Option<String> {
    None
}
