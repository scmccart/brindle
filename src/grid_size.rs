//! Grid dimensions in cells and pixels, shared by terminal sessions and
//! remote relay spawn requests.

use alacritty_terminal::event::WindowSize;
use alacritty_terminal::grid::Dimensions;

/// Grid dimensions in cells, plus the cell size in pixels (reported to apps
/// through `TIOCGWINSZ`, used by image protocols and some TUIs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSize {
    pub cols: u16,
    pub rows: u16,
    pub cell_width: u16,
    pub cell_height: u16,
}

impl Default for GridSize {
    fn default() -> Self {
        Self {
            cols: 80,
            rows: 24,
            cell_width: 8,
            cell_height: 16,
        }
    }
}

impl GridSize {
    /// This size within the limits every grid keeps, on the client and in
    /// the server's emulators alike (`emulator::clamped`): `MIN_COLS` to
    /// 2048 columns and 1 to 1024 rows. Where a size comes from outside the
    /// term (a layout, a listing), it goes through here before a grid is
    /// made or resized with it.
    pub fn clamped(self) -> Self {
        let (cols, rows) = brindle_term_core::emulator::clamped(self.cols, self.rows);
        Self { cols, rows, ..self }
    }

    /// The grid a session listed at `size` is attached at: its own size,
    /// so attaching resizes nothing, or the default grid when its listing
    /// gave none (`ListedSession::size`: a core that predates sizes, or a
    /// size outside the grid limits).
    pub fn listed(size: Option<(u16, u16)>) -> Self {
        size.map_or_else(Self::default, |(cols, rows)| {
            Self {
                cols,
                rows,
                ..Self::default()
            }
            .clamped()
        })
    }
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.rows as usize
    }
    fn screen_lines(&self) -> usize {
        self.rows as usize
    }
    fn columns(&self) -> usize {
        self.cols as usize
    }
}

impl From<GridSize> for WindowSize {
    fn from(s: GridSize) -> Self {
        WindowSize {
            num_lines: s.rows,
            num_cols: s.cols,
            cell_width: s.cell_width,
            cell_height: s.cell_height,
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_term_core::emulator::MIN_COLS;

    use super::*;

    #[test]
    fn a_grid_size_is_clamped_to_the_grid_limits_and_its_cells_kept() {
        let narrow = GridSize {
            cols: 1,
            rows: 7,
            cell_width: 9,
            cell_height: 18,
        };
        assert_eq!(
            narrow.clamped(),
            GridSize {
                cols: MIN_COLS,
                rows: 7,
                cell_width: 9,
                cell_height: 18
            }
        );
        let wide = GridSize {
            cols: 120,
            ..narrow
        };
        assert_eq!(wide.clamped(), wide);
        let huge = GridSize {
            cols: u16::MAX,
            rows: u16::MAX,
            ..narrow
        };
        assert_eq!(
            huge.clamped(),
            GridSize {
                cols: 2048,
                rows: 1024,
                cell_width: 9,
                cell_height: 18
            }
        );
        let largest = GridSize {
            cols: 2048,
            rows: 1024,
            ..narrow
        };
        assert_eq!(largest.clamped(), largest);
        assert_eq!(
            GridSize { rows: 0, ..wide }.clamped(),
            GridSize { rows: 1, ..wide }
        );
    }

    #[test]
    fn listed_dimensions_and_window_size_keep_bounds_and_pixels() {
        let default = GridSize::default();
        assert_eq!(GridSize::listed(None), default);
        assert_eq!(
            GridSize::listed(Some((120, 40))),
            GridSize {
                cols: 120,
                rows: 40,
                ..default
            }
        );
        assert_eq!(
            GridSize::listed(Some((65535, 65535))),
            GridSize {
                cols: 2048,
                rows: 1024,
                ..default
            }
        );
        assert_eq!(
            GridSize::listed(Some((0, 0))),
            GridSize {
                cols: MIN_COLS,
                rows: 1,
                ..default
            }
        );

        let size = GridSize {
            cols: 100,
            rows: 35,
            cell_width: 9,
            cell_height: 18,
        };
        assert_eq!(size.columns(), 100);
        assert_eq!(size.screen_lines(), 35);
        assert_eq!(size.total_lines(), 35);

        let window_size = WindowSize::from(size);
        assert_eq!(window_size.num_cols, 100);
        assert_eq!(window_size.num_lines, 35);
        assert_eq!(window_size.cell_width, 9);
        assert_eq!(window_size.cell_height, 18);
    }
}
