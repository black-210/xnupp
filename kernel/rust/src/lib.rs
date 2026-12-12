#![cfg_attr(not(test), no_std)]

mod device;
mod history;
mod log;

use core::arch::asm;
use core::ffi::c_void;
use device::{Bus, DeviceError, DeviceRegistry, Resource};
use history::{CommandHistory, COMMAND_CAPACITY};
use log::{Level, LogRing};

const VGA_ADDRESS: usize = 0xb8000;
const VGA_WIDTH: usize = 80;
const VGA_HEIGHT: usize = 25;
const VGA_COLOR: u8 = 0x1f;
const INPUT_CAPACITY: usize = COMMAND_CAPACITY;
const KEYBOARD_STATUS: u16 = 0x64;
const KEYBOARD_DATA: u16 = 0x60;
const RELEASE_BUILD: &[u8] = b"0.2.0";

#[no_mangle]
pub unsafe extern "C" fn bcmp(left: *const c_void, right: *const c_void, length: usize) -> i32 {
    let left = left.cast::<u8>();
    let right = right.cast::<u8>();
    for index in 0..length {
        let left_byte = unsafe { left.add(index).read() };
        let right_byte = unsafe { right.add(index).read() };
        if left_byte != right_byte {
            return left_byte as i32 - right_byte as i32;
        }
    }
    0
}

#[cfg(not(test))]
#[no_mangle]
pub extern "C" fn rust_eh_personality() {}

#[derive(Debug, PartialEq, Eq)]
enum Command<'a> {
    Empty,
    Help,
    About,
    Version,
    Status,
    Devices,
    DeviceDemo,
    Capabilities,
    Logs,
    History,
    Clear,
    Echo(&'a [u8]),
    Halt,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Character(u8),
    Up,
    Down,
}

fn parse_command(input: &[u8]) -> Command<'_> {
    let mut start = 0;
    let mut end = input.len();

    while start < end && input[start] == b' ' {
        start += 1;
    }
    while end > start && input[end - 1] == b' ' {
        end -= 1;
    }

    let input = &input[start..end];
    if input.is_empty() {
        Command::Empty
    } else if input == b"help" {
        Command::Help
    } else if input == b"about" {
        Command::About
    } else if input == b"version" {
        Command::Version
    } else if input == b"status" {
        Command::Status
    } else if input == b"devices" {
        Command::Devices
    } else if input == b"devices demo" {
        Command::DeviceDemo
    } else if input == b"capabilities" {
        Command::Capabilities
    } else if input == b"logs" {
        Command::Logs
    } else if input == b"history" {
        Command::History
    } else if input == b"clear" {
        Command::Clear
    } else if input == b"halt" {
        Command::Halt
    } else if input == b"echo" {
        Command::Echo(&[])
    } else if input.len() > 5 && input[..5] == *b"echo " {
        Command::Echo(&input[5..])
    } else {
        Command::Unknown
    }
}

fn complete_command(input: &[u8]) -> Option<&'static [u8]> {
    const COMMANDS: [&[u8]; 11] = [
        b"help",
        b"about",
        b"version",
        b"status",
        b"devices",
        b"devices demo",
        b"capabilities",
        b"logs",
        b"history",
        b"clear",
        b"halt",
    ];

    let mut matched = None;
    for command in COMMANDS {
        if input.len() <= command.len() && command[..input.len()] == *input {
            if matched.is_some() {
                return None;
            }
            matched = Some(command);
        }
    }
    matched.filter(|command| command.len() > input.len())
}

struct Console {
    x: usize,
    y: usize,
}

impl Console {
    const fn new() -> Self {
        Self { x: 0, y: 0 }
    }

    fn clear(&mut self) {
        for index in 0..VGA_WIDTH * VGA_HEIGHT {
            self.write_cell(index, b' ');
        }
        self.x = 0;
        self.y = 0;
    }

    fn write_cell(&mut self, index: usize, character: u8) {
        let entry = character as u16 | ((VGA_COLOR as u16) << 8);
        unsafe {
            (VGA_ADDRESS as *mut u16).add(index).write_volatile(entry);
        }
    }

    fn scroll(&mut self) {
        if self.y < VGA_HEIGHT {
            return;
        }

        for row in 1..VGA_HEIGHT {
            for column in 0..VGA_WIDTH {
                let source = row * VGA_WIDTH + column;
                let destination = (row - 1) * VGA_WIDTH + column;
                let cell = unsafe { ((VGA_ADDRESS as *const u16).add(source)).read_volatile() };
                unsafe {
                    ((VGA_ADDRESS as *mut u16).add(destination)).write_volatile(cell);
                }
            }
        }

        for column in 0..VGA_WIDTH {
            self.write_cell((VGA_HEIGHT - 1) * VGA_WIDTH + column, b' ');
        }
        self.y = VGA_HEIGHT - 1;
    }

    fn put_byte(&mut self, byte: u8) {
        match byte {
            b'\n' => {
                self.x = 0;
                self.y += 1;
                self.scroll();
            }
            b'\r' => self.x = 0,
            b'\x08' => {
                if self.x > 0 {
                    self.x -= 1;
                    self.write_cell(self.y * VGA_WIDTH + self.x, b' ');
                } else if self.y > 0 {
                    self.y -= 1;
                    self.x = VGA_WIDTH - 1;
                    self.write_cell(self.y * VGA_WIDTH + self.x, b' ');
                }
            }
            byte => {
                self.write_cell(self.y * VGA_WIDTH + self.x, byte);
                self.x += 1;
                if self.x == VGA_WIDTH {
                    self.x = 0;
                    self.y += 1;
                    self.scroll();
                }
            }
        }
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.put_byte(byte);
        }
    }

    fn line(&mut self, bytes: &[u8]) {
        self.write(bytes);
        self.put_byte(b'\n');
    }

    fn write_u32(&mut self, mut value: u32) {
        let mut digits = [0; 10];
        let mut length = 0;
        if value == 0 {
            self.put_byte(b'0');
            return;
        }
        while value != 0 {
            digits[length] = b'0' + (value % 10) as u8;
            value /= 10;
            length += 1;
        }
        while length > 0 {
            length -= 1;
            self.put_byte(digits[length]);
        }
    }
}

fn inb(port: u16) -> u8 {
    let value: u8;
    unsafe {
        asm!(
            "in al, dx",
            in("dx") port,
            out("al") value,
            options(nomem, nostack, preserves_flags)
        );
    }
    value
}

fn halt_cpu() -> ! {
    loop {
        unsafe {
            asm!("cli", "hlt", options(nomem, nostack));
        }
    }
}

fn read_key(extended: &mut bool) -> Option<Key> {
    const KEYMAP: [u8; 58] = [
        0, 27, b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'8', b'9', b'0', b'-', b'=', b'\x08',
        b'\t', b'q', b'w', b'e', b'r', b't', b'y', b'u', b'i', b'o', b'p', b'[', b']', b'\n', 0,
        b'a', b's', b'd', b'f', b'g', b'h', b'j', b'k', b'l', b';', b'\'', b'`', 0, b'\\', b'z',
        b'x', b'c', b'v', b'b', b'n', b'm', b',', b'.', b'/', 0, b'*', 0, b' ',
    ];

    if inb(KEYBOARD_STATUS) & 1 == 0 {
        return None;
    }

    let scancode = inb(KEYBOARD_DATA);
    if scancode == 0xE0 {
        *extended = true;
        return None;
    }
    if *extended {
        *extended = false;
        if scancode & 0x80 != 0 {
            return None;
        }
        return match scancode {
            0x48 => Some(Key::Up),
            0x50 => Some(Key::Down),
            _ => None,
        };
    }
    if scancode & 0x80 != 0 {
        return None;
    }

    KEYMAP
        .get(scancode as usize)
        .copied()
        .filter(|&key| key != 0)
        .map(Key::Character)
}

fn execute<const CAPACITY: usize>(
    console: &mut Console,
    input: &[u8],
    devices: &mut DeviceRegistry<CAPACITY>,
    logs: &mut LogRing<16>,
    history: &CommandHistory<8>,
) {
    match parse_command(input) {
        Command::Empty => {}
        Command::Help => {
            console.line(
                b"Commands: help, about, version, status, devices, devices demo, capabilities, logs, history, echo, clear, halt",
            );
        }
        Command::About => {
            console.write(b"xnu++ native provider v");
            console.line(RELEASE_BUILD);
            console.line(b"Freestanding i386; fixed-size input, no heap required.");
        }
        Command::Version => {
            console.write(b"xnu++ native provider v");
            console.line(RELEASE_BUILD);
        }
        Command::Status => {
            console.line(b"Kernel: xnu++ | Architecture: i386 | Shell: Rust");
            console.write(b"Device registry entries: ");
            console.write_u32(devices.len() as u32);
            console.write(b" | Log entries: ");
            console.write_u32(logs.len() as u32);
            console.write(b" | Overwritten: ");
            console.write_u32(logs.dropped());
            console.put_byte(b'\n');
            console.line(b"Input: 128 bytes | History: 8 | Shell allocations: none");
        }
        Command::Devices => {
            if devices.is_empty() {
                console.line(b"No devices discovered; hardware enumeration is unavailable.");
            } else {
                for device in devices.iter() {
                    console.write(b"id=");
                    console.write_u32(device.id);
                    console.write(b" bus=");
                    console.write(device.bus.label());
                    console.write(b" state=");
                    console.write(device.state.label());
                    console.write(b" resources=");
                    console.write_u32(device.resources().count() as u32);
                    console.put_byte(b'\n');
                }
            }
        }
        Command::DeviceDemo => simulate_device(console, devices, logs),
        Command::Capabilities => {
            console.line(b"Architecture: i386");
            console.line(b"Console: VGA text mode");
            console.line(b"Input: PS/2 polling");
            console.line(b"Device model: bounded registry; no hardware drivers");
        }
        Command::Logs => {
            if logs.is_empty() {
                console.line(b"No diagnostic events recorded.");
            } else {
                for entry in logs.iter() {
                    console.write(entry.level.label());
                    console.write(b": ");
                    console.write(entry.message());
                    if entry.truncated {
                        console.write(b" [truncated]");
                    }
                    console.put_byte(b'\n');
                }
                console.write(b"Overwritten entries: ");
                console.write_u32(logs.dropped());
                console.put_byte(b'\n');
            }
        }
        Command::History => {
            if history.is_empty() {
                console.line(b"No commands in history.");
            } else {
                for index in 0..history.len() {
                    console.write_u32(index as u32 + 1);
                    console.write(b": ");
                    if let Some(command) = history.get(index) {
                        console.line(command);
                    }
                }
            }
        }
        Command::Clear => console.clear(),
        Command::Echo(text) => console.line(text),
        Command::Halt => halt_cpu(),
        Command::Unknown => {
            logs.push(Level::Warning, b"unknown shell command");
            console.line(b"Unknown command. Type 'help' for available commands.");
        }
    }
}

fn simulate_device<const CAPACITY: usize>(
    console: &mut Console,
    devices: &mut DeviceRegistry<CAPACITY>,
    logs: &mut LogRing<16>,
) {
    const DEVICE_ID: u32 = u32::MAX;
    let resources = [Resource::new(0x1000, 0x100)];

    if let Err(error) = devices.register(DEVICE_ID, Bus::Virtio, &resources) {
        report_device_error(console, logs, error);
        return;
    }

    console.line(b"Simulating a virtio lifecycle; no hardware is accessed.");
    logs.push(Level::Info, b"virtio lifecycle simulation started");
    report_device_state(console, devices, DEVICE_ID);

    if !transition_and_print(console, logs, devices.attach(DEVICE_ID), b"attached") {
        return;
    }
    if !transition_and_print(console, logs, devices.suspend(DEVICE_ID), b"suspended") {
        return;
    }
    if !transition_and_print(console, logs, devices.resume(DEVICE_ID), b"attached") {
        return;
    }
    if !transition_and_print(console, logs, devices.fail(DEVICE_ID), b"failed") {
        return;
    }

    match devices.unregister(DEVICE_ID) {
        Ok(()) => {
            console.line(b"  simulated device removed.");
            logs.push(Level::Info, b"virtio lifecycle simulation completed");
        }
        Err(error) => report_device_error(console, logs, error),
    }
}

fn transition_and_print(
    console: &mut Console,
    logs: &mut LogRing<16>,
    result: Result<(), DeviceError>,
    state: &[u8],
) -> bool {
    match result {
        Ok(()) => {
            console.write(b"  state: ");
            console.line(state);
            logs.push(Level::Info, state);
            true
        }
        Err(error) => {
            report_device_error(console, logs, error);
            false
        }
    }
}

fn report_device_state<const CAPACITY: usize>(
    console: &mut Console,
    devices: &DeviceRegistry<CAPACITY>,
    id: u32,
) {
    if let Some(device) = devices.iter().find(|device| device.id == id) {
        console.write(b"  state: ");
        console.line(device.state.label());
    }
}

fn report_device_error(console: &mut Console, logs: &mut LogRing<16>, error: DeviceError) {
    console.write(b"Device operation failed: ");
    console.line(error.label());
    logs.push(Level::Error, error.label());
}

fn prompt(console: &mut Console) {
    console.write(b"xnupp> ");
}

#[no_mangle]
pub extern "C" fn xnuxx_rust_shell_run() -> ! {
    let mut console = Console::new();
    let mut input = [0; INPUT_CAPACITY];
    let mut length = 0;
    let mut devices = DeviceRegistry::<8>::new();
    let mut logs = LogRing::<16>::new();
    let mut history = CommandHistory::<8>::new();
    let mut extended = false;

    console.clear();
    console.line(b"xnu++ native shell (Rust)");
    console.line(b"Type 'help' to list commands.");
    logs.push(Level::Info, b"Rust shell started");
    prompt(&mut console);

    loop {
        if let Some(key) = read_key(&mut extended) {
            match key {
                Key::Character(b'\n') => {
                    console.put_byte(b'\n');
                    history.push(&input[..length]);
                    execute(
                        &mut console,
                        &input[..length],
                        &mut devices,
                        &mut logs,
                        &history,
                    );
                    length = 0;
                    history.reset_navigation();
                    prompt(&mut console);
                }
                Key::Character(b'\x08') if length > 0 => {
                    history.reset_navigation();
                    length -= 1;
                    console.put_byte(b'\x08');
                }
                Key::Character(b'\t') => {
                    if let Some(completion) = complete_command(&input[..length]) {
                        history.reset_navigation();
                        replace_input(&mut console, &mut input, &mut length, completion);
                        if length < input.len() {
                            input[length] = b' ';
                            length += 1;
                            console.put_byte(b' ');
                        }
                    }
                }
                Key::Up => {
                    if let Some(command) = history.previous(&input[..length]) {
                        replace_input(&mut console, &mut input, &mut length, command);
                    }
                }
                Key::Down => {
                    if let Some(command) = history.next() {
                        replace_input(&mut console, &mut input, &mut length, command);
                    }
                }
                Key::Character(byte) if (b' '..=b'~').contains(&byte) => {
                    if length < input.len() {
                        history.reset_navigation();
                        input[length] = byte;
                        length += 1;
                        console.put_byte(byte);
                    } else {
                        history.reset_navigation();
                        console.line(b"Input too long; maximum is 128 bytes.");
                        length = 0;
                        prompt(&mut console);
                    }
                }
                _ => {}
            }
        }

        fn replace_input(
            console: &mut Console,
            input: &mut [u8; INPUT_CAPACITY],
            length: &mut usize,
            replacement: &[u8],
        ) {
            while *length > 0 {
                *length -= 1;
                console.put_byte(b'\x08');
            }
            *length = core::cmp::min(input.len(), replacement.len());
            input[..*length].copy_from_slice(&replacement[..*length]);
            console.write(&input[..*length]);
        }

        unsafe {
            asm!("pause", options(nomem, nostack, preserves_flags));
        }
    }
}

#[cfg(not(test))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    halt_cpu()
}

#[cfg(test)]
extern crate std;

#[cfg(test)]
mod tests {
    use super::{complete_command, parse_command, Command};

    #[test]
    fn parses_commands_and_trims_outer_spaces() {
        assert_eq!(parse_command(b" help "), Command::Help);
        assert_eq!(parse_command(b"about"), Command::About);
        assert_eq!(parse_command(b"version"), Command::Version);
        assert_eq!(parse_command(b"status"), Command::Status);
        assert_eq!(parse_command(b"devices"), Command::Devices);
        assert_eq!(parse_command(b"devices demo"), Command::DeviceDemo);
        assert_eq!(parse_command(b"capabilities"), Command::Capabilities);
        assert_eq!(parse_command(b"logs"), Command::Logs);
        assert_eq!(parse_command(b"history"), Command::History);
        assert_eq!(parse_command(b"clear"), Command::Clear);
        assert_eq!(parse_command(b"halt"), Command::Halt);
    }

    #[test]
    fn tab_completion_only_returns_unambiguous_prefixes() {
        assert_eq!(complete_command(b"ver"), Some(&b"version"[..]));
        assert_eq!(complete_command(b"devices d"), Some(&b"devices demo"[..]));
        assert_eq!(complete_command(b"dev"), None);
        assert_eq!(complete_command(b"devices"), None);
        assert_eq!(complete_command(b"version"), None);
        assert_eq!(complete_command(b"unknown"), None);
    }

    #[test]
    fn echo_preserves_internal_spaces_and_empty_payload() {
        assert_eq!(
            parse_command(b"echo hello  world"),
            Command::Echo(b"hello  world")
        );
        assert_eq!(parse_command(b"echo"), Command::Echo(b""));
    }

    #[test]
    fn rejects_unknown_commands_and_handles_empty_input() {
        assert_eq!(parse_command(b""), Command::Empty);
        assert_eq!(parse_command(b"   "), Command::Empty);
        assert_eq!(parse_command(b"helpful"), Command::Unknown);
        assert_eq!(parse_command(b"shutdown"), Command::Unknown);
    }
}
