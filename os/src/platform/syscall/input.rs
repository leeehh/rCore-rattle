use crate::kernel::input;
use crate::platform::drivers::chardev::UART;
use crate::platform::drivers::{KEYBOARD_DEVICE, MOUSE_DEVICE};

pub fn sys_event_get() -> isize {
    let keys = !KEYBOARD_DEVICE.is_empty();
    match input::select(keys, !keys && !MOUSE_DEVICE.is_empty()) {
        input::KEYBOARD => KEYBOARD_DEVICE.read_event() as isize,
        input::MOUSE => MOUSE_DEVICE.read_event() as isize,
        _ => 0,
    }
}

pub fn sys_key_pressed() -> isize {
    input::key_pressed(UART.read_buffer_is_empty()) as isize
}
