# Executable entry points

Cargo builds the terminal executable from `../main.rs`. This directory contains the optional native desktop executable. It dispatches commands through the same Rust library on a background thread. The Windows build opens as a GUI application. The eframe window and Rust path handling are shared across desktop platforms.
