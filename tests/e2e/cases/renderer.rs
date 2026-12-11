//! The renderer GPUI picks on Linux (OpenSpec change `gpui-0-3`): Vulkan
//! where a Vulkan device is, else OpenGL ES through EGL. `scripts/with-xvfb`
//! points the Vulkan loader at lavapipe, so every other case draws through
//! Vulkan; the case here takes Vulkan away.

use super::cells;
use crate::brindle::{Run, theme};
use crate::{Ctx, Outcome, Result, ensure};

/// With no Vulkan driver (the loader's driver lists name a file that isn't
/// there), the window still opens and draws through GL: the log names the
/// GL adapter gpui chose, and a red cell printed at column 5 of row 2 is
/// red where the dumped grid says it is, as in `dump-grid-geometry`.
pub fn gl_without_vulkan(ctx: &Ctx) -> Result<Outcome> {
    let none = ctx.dir.join("no-vulkan-driver.json");
    let none = none.to_str().ok_or("the case directory isn't UTF-8")?;
    let print = r"clear; printf '\012\012     \033[41m \033[0m\012'\r";
    let out = Run::new(ctx, "gl")
        .env("VK_DRIVER_FILES", none)
        .env("VK_ICD_FILENAMES", none)
        .env("RUST_LOG", "brindle=info,gpui_renderer_wgpu=info,warn")
        .send(print)
        .capture_at(3.5)
        .dump_at(5.0)
        .run()?;
    let log = std::fs::read_to_string(ctx.dir.join("gl.log")).map_err(|e| format!("gl.log: {e}"))?;
    let selected: Vec<&str> = log.lines().filter(|line| line.contains("Selected GPU adapter")).collect();
    ensure!(
        selected.len() == 1 && selected[0].ends_with("(Gl)"),
        "the adapters selected were {selected:?}, expected one GL adapter; see gl.log"
    );
    let image = out.image.as_ref().ok_or("no capture")?;
    let cells = cells(&out)?;
    let red = cells.rect(5, 2, 1, 1);
    let area = ((red.x1 - red.x0) * (red.y1 - red.y0)) as usize;
    image.expect("cell 5,2", red, theme::RED, area * 3 / 4)?;
    image.expect_none("cell 6,2", cells.rect(6, 2, 1, 1), theme::RED)?;
    Ok(Outcome::Pass)
}
