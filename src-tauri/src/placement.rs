use serde::{Deserialize, Serialize};
use tauri::{Monitor, PhysicalPosition, PhysicalSize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

impl From<PhysicalPosition<i32>> for Position {
    fn from(p: PhysicalPosition<i32>) -> Self {
        Self { x: p.x, y: p.y }
    }
}
impl From<Position> for PhysicalPosition<i32> {
    fn from(p: Position) -> Self {
        Self { x: p.x, y: p.y }
    }
}

#[derive(Clone, Copy)]
pub struct WorkArea {
    pub p: Position,
    pub w: u32,
    pub h: u32,
    pub snap: i32,
}
impl From<&Monitor> for WorkArea {
    fn from(m: &Monitor) -> Self {
        let area = m.work_area();
        Self {
            p: area.position.into(),
            w: area.size.width,
            h: area.size.height,
            snap: (12.0 * m.scale_factor()).round() as i32,
        }
    }
}

fn span(p: i32, len: u32, limit: i32, room: u32) -> i64 {
    let (p, limit) = (i64::from(p), i64::from(limit));
    ((p + i64::from(len)).min(limit + i64::from(room)) - p.max(limit)).max(0)
}

fn intersect(p: Position, size: PhysicalSize<u32>, area: WorkArea) -> (i64, i64) {
    (
        span(p.x, size.width, area.p.x, area.w),
        span(p.y, size.height, area.p.y, area.h),
    )
}

pub fn usable(p: Position, size: PhysicalSize<u32>, areas: &[WorkArea]) -> bool {
    areas.iter().any(|m| {
        let (w, h) = intersect(p, size, *m);
        w >= i64::from(size.width.min(36)) && h >= i64::from(size.height.min(24))
    })
}

pub fn place(
    p: Position,
    size: PhysicalSize<u32>,
    areas: &[WorkArea],
    primary: WorkArea,
    snap: bool,
) -> Position {
    if !usable(p, size, areas) {
        return Position {
            x: primary
                .p
                .x
                .saturating_add((primary.w.saturating_sub(size.width) / 2) as i32),
            y: primary
                .p
                .y
                .saturating_add((primary.h.saturating_sub(size.height) / 2) as i32),
        };
    }
    if !snap {
        return p;
    }
    let selected = areas
        .iter()
        .max_by_key(|m| {
            let (w, h) = intersect(p, size, **m);
            w * h
        })
        .copied()
        .unwrap_or(primary);
    let edge = |pos: i32, start: i32, room: u32, length: u32| {
        let end = start.saturating_add(room.saturating_sub(length) as i32);
        if pos.abs_diff(start) <= selected.snap as u32 {
            start
        } else if pos.abs_diff(end) <= selected.snap as u32 {
            end
        } else {
            pos
        }
    };
    Position {
        x: edge(p.x, selected.p.x, selected.w, size.width),
        y: edge(p.y, selected.p.y, selected.h, size.height),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snaps_on_left_monitor_and_recovers_to_main_without_it() {
        let main = WorkArea {
            p: Position { x: 0, y: 0 },
            w: 1920,
            h: 1040,
            snap: 12,
        };
        let left = WorkArea {
            p: Position { x: -1600, y: 0 },
            w: 1600,
            h: 900,
            snap: 18,
        };
        let size = PhysicalSize::new(260, 150);
        let spot = Position { x: -1590, y: 745 };
        assert_eq!(
            place(spot, size, &[main, left], main, true),
            Position { x: -1600, y: 750 }
        );
        assert_eq!(
            place(spot, size, &[main], main, false),
            Position { x: 830, y: 445 }
        );
    }
}
