//! Связь помощника с Конфигуратором на удалённом сервере.
//!
//! Путь такой: агент на сервере, виртуальный канал внутри RDP, эта DLL в клиенте RDP, именованный
//! канал Windows, помощник. DLL только перекладывает байты и ничего в них не понимает: она живёт
//! в чужой программе, и чем меньше она делает, тем меньше может сломать.
#![cfg(windows)]
mod io;
mod plugin;

pub use io::{Cable, Frames, MAX, listen, pipe_name};
pub use plugin::VirtualChannelGetInstance;

/// Имя виртуального канала. Одинаково в агенте и в DLL.
pub const CHANNEL: windows::core::PCSTR = windows::core::s!("AI1C");
/// Версия разговора агента с помощником.
pub const SPEECH: u64 = 1;
