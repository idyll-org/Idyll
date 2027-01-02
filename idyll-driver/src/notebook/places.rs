//! Where the start screen's parts go, for the size the terminal has: a box
//! for each of the main options, and the list of recent notebooks beside
//! them, or under them where the screen is narrow. Where it is short the
//! boxes lose their second line, then their borders.

use ratatui::layout::Rect;

/// How many main options there are, each with a box.
pub const BOXES: usize = 5;

/// The least width the list is beside the boxes at.
const BESIDE: u16 = 72;

/// The least width of a box, for the longest name in it.
const NARROWEST: u16 = 28;

/// The least width of a box with room for what it opens.
const ROOMY: u16 = 30;

/// The rows kept for a list under the boxes: its border, and three
/// notebooks.
const UNDER: u16 = 5;

/// What a box shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// its name, and under it what it opens
    Full,
    /// its name
    Name,
    /// one row, with no border
    Row,
}

impl Look {
    fn height(self) -> u16 {
        match self {
            Look::Full => 4,
            Look::Name => 3,
            Look::Row => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Places {
    /// each option's box, a row at a time
    pub boxes: [Rect; BOXES],
    pub look: Look,
    /// how many boxes are side by side
    pub columns: usize,
    pub list: Rect,
    /// whether the list is beside the boxes, rather than under them
    pub beside: bool,
}

/// How the boxes may be arranged: the columns, what each shows, and the
/// rows between one and the next.
type Shape = (usize, Look, u16);

fn height((columns, look, gap): Shape) -> u16 {
    let rows = BOXES.div_ceil(columns) as u16;
    rows * look.height() + (rows - 1) * gap
}

impl Places {
    /// The places in `area`, the list holding `notebooks`.
    pub fn new(area: Rect, notebooks: usize) -> Places {
        let beside = area.width >= BESIDE;
        // the first that fits, or else the last
        let shapes: &[Shape] = if beside {
            &[(1, Look::Full, 1), (1, Look::Full, 0), (1, Look::Name, 0), (2, Look::Name, 0), (1, Look::Row, 0)]
        } else if area.width > 2 * ROOMY {
            &[(2, Look::Full, 0), (2, Look::Name, 0), (1, Look::Row, 0)]
        } else if area.width > 2 * NARROWEST {
            &[(2, Look::Name, 0), (1, Look::Row, 0)]
        } else {
            &[(1, Look::Full, 0), (1, Look::Name, 0), (1, Look::Row, 0)]
        };
        let room = if beside { area.height } else { area.height.saturating_sub(UNDER) };
        let shape = shapes.iter().copied().find(|&s| height(s) <= room).unwrap_or(shapes[shapes.len() - 1]);
        let (columns, look, gap) = shape;
        let width = match (beside, columns) {
            (true, 1) => (area.width * 2 / 5).clamp(32, 44),
            (true, _) => NARROWEST,
            (false, 1) => area.width,
            (false, _) => (area.width - 1) / 2,
        };
        let boxes = std::array::from_fn(|i| {
            let (row, column) = ((i / columns) as u16, (i % columns) as u16);
            Rect { x: area.x + column * (width + 1), y: area.y + row * (look.height() + gap), width, height: look.height() }.intersection(area)
        });
        // as tall as the boxes it is beside, or taller when it has more
        let across = columns as u16 * (width + 1) - 1;
        let wanted = u16::try_from(notebooks.max(1)).unwrap_or(u16::MAX).saturating_add(2);
        let list = if beside {
            Rect { x: area.x + across + 1, y: area.y, width: area.width - across - 1, height: wanted.max(height(shape)) }
        } else {
            Rect { x: area.x, y: area.y + height(shape), width: across, height: wanted }
        };
        Places { boxes, look, columns, list: list.intersection(area), beside }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(width: u16, height: u16, notebooks: usize) -> Places {
        Places::new(Rect { x: 0, y: 2, width, height }, notebooks)
    }

    #[test]
    fn the_list_is_beside_the_boxes_and_ends_where_they_do() {
        let p = at(100, 30, 5);
        assert!(p.beside);
        assert_eq!((p.look, p.columns), (Look::Full, 1));
        assert_eq!(p.list.y, p.boxes[0].y);
        assert_eq!(p.list.bottom(), p.boxes[BOXES - 1].bottom());
        assert!(p.list.x > p.boxes[0].right());
        assert_eq!(p.list.right(), 100);
        // more notebooks than the boxes are tall take what room there is
        assert_eq!(at(100, 30, 25).list.height, 27);
        assert_eq!(at(100, 30, 99).list.height, 30);
    }

    #[test]
    fn a_narrow_screen_has_the_list_under_the_boxes_two_by_two_then_one_by_one() {
        let p = at(64, 30, 5);
        assert!(!p.beside);
        assert_eq!((p.look, p.columns), (Look::Full, 2));
        assert_eq!(p.list.y, p.boxes[BOXES - 1].bottom());
        assert_eq!(p.list.right(), p.boxes[1].right(), "their right edges in line");
        // (five boxes: the last alone on its row, under the first)
        assert_eq!(p.boxes[4].x, p.boxes[0].x);
        let p = at(40, 30, 5);
        assert_eq!((p.look, p.columns), (Look::Full, 1));
    }

    #[test]
    fn a_short_screen_has_smaller_boxes() {
        assert_eq!((at(100, 21, 5).look, at(100, 21, 5).columns), (Look::Full, 1));
        assert_eq!((at(100, 16, 5).look, at(100, 16, 5).columns), (Look::Name, 1));
        assert_eq!((at(100, 10, 5).look, at(100, 10, 5).columns), (Look::Name, 2));
        assert_eq!((at(100, 5, 5).look, at(100, 5, 5).columns), (Look::Row, 1));
        assert_eq!((at(64, 14, 5).look, at(64, 14, 5).columns), (Look::Name, 2));
        assert_eq!(at(40, 10, 5).look, Look::Row);
    }

    #[test]
    fn at_every_size_the_boxes_are_even_and_nothing_overlaps_or_leaves_the_screen() {
        for (width, height, notebooks) in (1..160).flat_map(|w| (1..40).flat_map(move |h| [0, 3, 80].map(|n| (w, h, n)))) {
            let area = Rect { x: 0, y: 2, width, height };
            let p = Places::new(area, notebooks);
            let parts: Vec<Rect> = p.boxes.iter().copied().chain([p.list]).filter(|r| !r.is_empty()).collect();
            for (i, a) in parts.iter().enumerate() {
                assert_eq!(a.intersection(area), *a, "{width}x{height}: {a:?} is on the screen");
                assert!(parts[i + 1..].iter().all(|b| !a.intersects(*b)), "{width}x{height}: {p:?}");
            }
            assert!(p.boxes.iter().all(|b| b.width == p.boxes[0].width), "{width}x{height}: {p:?}");
            if height >= 9 {
                assert!(p.boxes.iter().all(|b| b.height == p.look.height()), "{width}x{height}: {p:?}");
                assert!(p.list.height >= 3, "{width}x{height}: room for a notebook: {p:?}");
            }
        }
    }
}
