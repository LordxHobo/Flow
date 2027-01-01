//! Which entries a box drawn with the mouse touches. All measures count from the top left of the
//! whole list, also of what is scrolled out of sight.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}
impl Area {
    /// Between two corners, whichever way it was drawn.
    pub fn between(a: (f32, f32), b: (f32, f32)) -> Self {
        Area { left: a.0.min(b.0), top: a.1.min(b.1), right: a.0.max(b.0), bottom: a.1.max(b.1) }
    }
}

/// How entries lie in rows. A list is a grid of one column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub columns: usize,
    /// Of the first entry.
    pub left: f32,
    pub wide: f32,
    pub high: f32,
    /// Between two columns and between two rows.
    pub gap_x: f32,
    pub gap_y: f32,
}

pub fn touched(area: Area, grid: Grid, count: usize) -> Vec<usize> {
    let columns = grid.columns.max(1);
    let span = |from: f32, to: f32, start: f32, size: f32, gap: f32, most: usize| {
        let step = size + gap;
        let first = ((from - start - size) / step).ceil().max(0.) as usize;
        let last = ((to - start) / step).floor();
        if last < 0. { 0..0 } else { first..(last as usize + 1).min(most) }
    };
    let rows = span(area.top, area.bottom, 0., grid.high, grid.gap_y, count.div_ceil(columns));
    let across = span(area.left, area.right, grid.left, grid.wide, grid.gap_x, columns);
    rows.flat_map(|r| across.clone().map(move |c| r * columns + c)).filter(|i| *i < count).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: Grid = Grid { columns: 1, left: 8., wide: 600., high: 38., gap_x: 0., gap_y: 0. };
    const TILES: Grid = Grid { columns: 3, left: 14., wide: 100., high: 154., gap_x: 8., gap_y: 8. };
    fn hit(a: (f32, f32), b: (f32, f32), g: Grid, n: usize) -> Vec<usize> {
        touched(Area::between(a, b), g, n)
    }

    #[test]
    fn rows_of_a_list() {
        assert_eq!(hit((300., 50.), (310., 100.), LIST, 10), [1, 2]);
        assert_eq!(hit((310., 100.), (300., 50.), LIST, 10), [1, 2], "drawn upwards");
        assert_eq!(hit((300., 50.), (300., 9000.), LIST, 4), [1, 2, 3], "past the end");
        assert_eq!(hit((300., 20.), (300., -50.), LIST, 4), [0], "past the start");
        assert!(hit((300., 200.), (400., 300.), LIST, 4).is_empty(), "below everything");
        assert!(hit((0., 0.), (9., 9.), LIST, 0).is_empty());
    }
    #[test]
    fn tiles_of_a_grid() {
        assert_eq!(hit((20., 20.), (130., 30.), TILES, 7), [0, 1]);
        assert_eq!(hit((130., 20.), (400., 200.), TILES, 7), [1, 2, 4, 5]);
        assert_eq!(hit((0., 0.), (900., 900.), TILES, 7), [0, 1, 2, 3, 4, 5, 6]);
        assert!(hit((115., 20.), (120., 30.), TILES, 7).is_empty(), "between two");
        assert_eq!(hit((130., 330.), (400., 400.), TILES, 7), Vec::<usize>::new(), "beside the last one");
    }
}
