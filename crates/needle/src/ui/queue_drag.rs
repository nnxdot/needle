//! Dragging a song to a new place in Up next: where it lands, how the other rows make room,
//! and how fast the list scrolls near its edges. The drawing is in panel.rs.

/// Near the top or bottom of the list, this many points, the list scrolls as the row is held.
pub const EDGE: f32 = 44.;
/// The scroll at the very edge, in points per frame.
pub const EDGE_SPEED: f32 = 12.;

/// The place the row would take: the slot under the pointer, `content_y` points from the top
/// of the whole list (scrolled part too).
pub fn target(content_y: f32, row: f32, len: usize) -> usize {
    if len == 0 || row <= 0. {
        return 0;
    }
    ((content_y / row).floor().max(0.) as usize).min(len - 1)
}

/// How far row `index` is drawn from its own place while row `from` is held over `to`: the
/// rows between move one row towards the gap the held row left.
pub fn offset(index: usize, from: usize, to: usize, row: f32) -> f32 {
    if from < to && index > from && index <= to {
        -row
    } else if to < from && index >= to && index < from {
        row
    } else {
        0.
    }
}

/// The rows that `offset` moves for a row held from `from` over `to`.
pub fn moved_rows(from: usize, to: usize) -> std::ops::Range<usize> {
    if from < to {
        from + 1..to + 1
    } else {
        to..from
    }
}

/// The scroll near the list's edges, `y` points from its top in a list `height` high: below
/// zero up, above zero down, faster nearer the edge; 0 away from them.
pub fn edge_speed(y: f32, height: f32) -> f32 {
    let zone = EDGE.min(height / 3.);
    if zone <= 0. {
        0.
    } else if y < zone {
        -EDGE_SPEED * ((zone - y) / zone).min(1.)
    } else if y > height - zone {
        EDGE_SPEED * ((y - (height - zone)) / zone).min(1.)
    } else {
        0.
    }
}

/// The list with the song at `from` moved to `to` (as the player moves it), for the moment
/// before the player's answer comes.
pub fn move_item<T>(list: &mut Vec<T>, from: usize, to: usize) {
    if from < list.len() && to < list.len() && from != to {
        let item = list.remove(from);
        list.insert(to, item);
    }
}

#[cfg(test)]
mod tests {
    use super::{edge_speed, move_item, moved_rows, offset, target};

    #[test]
    fn the_row_lands_in_the_slot_under_the_pointer() {
        assert_eq!(target(-30., 48., 10), 0);
        assert_eq!(target(10., 48., 10), 0);
        assert_eq!(target(47.9, 48., 10), 0);
        assert_eq!(target(48., 48., 10), 1);
        assert_eq!(target(48. * 9.5, 48., 10), 9);
        assert_eq!(target(10_000., 48., 10), 9);
        assert_eq!(target(10., 48., 0), 0);
    }

    #[test]
    fn the_rows_between_make_room() {
        // Row 2 held over row 5: rows 3, 4, 5 go up one row; the others stay.
        let up: Vec<f32> = (0..7).map(|i| offset(i, 2, 5, 48.)).collect();
        assert_eq!(up, [0., 0., 0., -48., -48., -48., 0.]);
        // Row 5 held over row 1 (to be next but one): rows 1 to 4 go down one row.
        let down: Vec<f32> = (0..7).map(|i| offset(i, 5, 1, 48.)).collect();
        assert_eq!(down, [0., 48., 48., 48., 48., 0., 0.]);
        // Held over its own place: nothing moves.
        assert!((0..7).all(|i| offset(i, 3, 3, 48.) == 0.));
        assert_eq!(moved_rows(2, 5), 3..6);
        assert_eq!(moved_rows(5, 1), 1..5);
        assert!(moved_rows(3, 3).is_empty());
    }

    #[test]
    fn the_list_scrolls_near_its_edges_only() {
        assert!(edge_speed(0., 400.) < -11.9);
        assert!(edge_speed(20., 400.) < 0.);
        assert_eq!(edge_speed(200., 400.), 0.);
        assert!(edge_speed(390., 400.) > 0.);
        assert!(edge_speed(420., 400.) > 11.9, "below the list: the fastest");
        assert!(
            edge_speed(-50., 400.) < -11.9,
            "above the list: the fastest"
        );
        // A short list keeps a middle where it does not scroll.
        assert_eq!(edge_speed(30., 90.), 0.);
    }

    #[test]
    fn the_list_moves_as_the_player_moves_it() {
        let mut list = vec!["a", "b", "c", "d"];
        move_item(&mut list, 3, 0);
        assert_eq!(list, ["d", "a", "b", "c"]);
        move_item(&mut list, 0, 2);
        assert_eq!(list, ["a", "b", "d", "c"]);
        move_item(&mut list, 9, 0);
        assert_eq!(list, ["a", "b", "d", "c"]);
    }
}
