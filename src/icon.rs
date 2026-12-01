//! Draws the tray icon: two vertical bars (CPU left, RAM right) on a dark tile.

use ksni::Icon;

const SIZE: i32 = 32;
const RADIUS: i32 = 6;
const BAR_TOP: i32 = 4;
const BAR_BOTTOM: i32 = 28; // exclusive
const LEFT_BAR: (i32, i32) = (5, 14); // x range, end exclusive
const RIGHT_BAR: (i32, i32) = (18, 27);

type Rgb = (u8, u8, u8);

const BG: Rgb = (32, 34, 37);
const TRACK: Rgb = (72, 75, 80);
const OFFLINE_TRACK: Rgb = (110, 52, 52);
const GREEN: Rgb = (76, 175, 80);
const AMBER: Rgb = (255, 179, 0);
const RED: Rgb = (229, 57, 53);
const OFFLINE_X: Rgb = (229, 57, 53);

fn level_color(frac: f64, warn: f64) -> Rgb {
    if frac >= 0.95 {
        RED
    } else if frac >= warn {
        AMBER
    } else {
        GREEN
    }
}

/// Inside the rounded tile? Corners are quarter circles of `RADIUS`.
fn in_tile(x: i32, y: i32) -> bool {
    let cx = if x < RADIUS {
        RADIUS
    } else if x >= SIZE - RADIUS {
        SIZE - RADIUS - 1
    } else {
        return true;
    };
    let cy = if y < RADIUS {
        RADIUS
    } else if y >= SIZE - RADIUS {
        SIZE - RADIUS - 1
    } else {
        return true;
    };
    let (dx, dy) = (x - cx, y - cy);
    dx * dx + dy * dy <= RADIUS * RADIUS
}

/// `cpu`/`mem` are 0.0..=1.0, or `None` when the node is unreachable.
pub fn render(cpu: Option<f64>, mem: Option<f64>, warn: f64) -> Icon {
    let offline = cpu.is_none() || mem.is_none();
    let track = if offline { OFFLINE_TRACK } else { TRACK };
    let height = (BAR_BOTTOM - BAR_TOP) as f64;

    let fill = |f: Option<f64>| -> (i32, Rgb) {
        match f {
            Some(f) => {
                let f = f.clamp(0.0, 1.0);
                let px = (f * height).round() as i32;
                let px = if f > 0.0 { px.max(1) } else { 0 };
                (BAR_BOTTOM - px, level_color(f, warn))
            }
            None => (BAR_BOTTOM, TRACK),
        }
    };
    let (cpu_top, cpu_col) = fill(cpu);
    let (mem_top, mem_col) = fill(mem);

    let mut data = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (a, (r, g, b)) = if !in_tile(x, y) {
                (0, (0, 0, 0))
            } else if offline && (x - y).abs() <= 1 && (6..26).contains(&x) {
                (255, OFFLINE_X)
            } else if (BAR_TOP..BAR_BOTTOM).contains(&y)
                && (LEFT_BAR.0..LEFT_BAR.1).contains(&x)
            {
                (255, if y >= cpu_top { cpu_col } else { track })
            } else if (BAR_TOP..BAR_BOTTOM).contains(&y)
                && (RIGHT_BAR.0..RIGHT_BAR.1).contains(&x)
            {
                (255, if y >= mem_top { mem_col } else { track })
            } else {
                (240, BG)
            };
            // StatusNotifierItem pixmaps are ARGB32, network byte order.
            data.extend_from_slice(&[a, r, g, b]);
        }
    }
    Icon {
        width: SIZE,
        height: SIZE,
        data,
    }
}
