//! Shows engineering files and what changed between two revisions of one.
//!
//! Bytes and a file name go in, something to draw with egui comes out. Nothing here opens files, runs Git
//! or uses the network, so the desktop application and the website share it.
pub mod art;
pub mod cad;
pub mod cad_view;
pub mod canvas;
mod electrical;
pub mod formats;
mod formats_common;
mod formats_electrical;
mod formats_engineering;
pub mod icons;
mod kicad_board;
#[cfg(test)]
mod kicad_checks;
mod kicad_schematic;
pub mod preview;
pub mod scene;
mod schematic;
mod sexpr;
pub mod sheets;
mod solid;
mod table;
pub mod text;
pub mod theme;
pub mod view;
mod waves;
