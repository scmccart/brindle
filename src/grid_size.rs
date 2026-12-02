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
        Self { cols: 80, rows: 24, cell_width: 8, cell_height: 16 }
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
        size.map_or_else(Self::default, |(cols, rows)| Self { cols, rows, ..Self::default() }.clamped())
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
