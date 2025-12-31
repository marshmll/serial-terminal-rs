use std::io::{self, BufRead, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

fn main() -> anyhow::Result<()> {
    let port_name = "/dev/rfcomm0";
    let baud_rate = 38400; // Updated to match your log

    println!("Connecting to {} at {} baud...", port_name, baud_rate);

    let mut port = serialport::new(port_name, baud_rate)
        .timeout(Duration::from_millis(100))
        .open()?;

    // We send 'ATE0' immediately to stop the device from repeating our commands.
    // We also send 'ATL0' to turn off extra linefeeds from the device side,
    // so we can control formatting entirely in Rust.
    println!("Configuring device (Turning off echo)...");
    port.write_all(b"ATE0\r\n")?;
    port.write_all(b"ATL0\r\n")?;
    port.flush()?;

    // Give the device a moment to process settings
    thread::sleep(Duration::from_millis(200));

    // Discard any startup buffer garbage so the terminal starts clean
    let _ = port.clear(serialport::ClearBuffer::All);

    let mut port_reader = port.try_clone().expect("Failed to clone port");
    let running = Arc::new(AtomicBool::new(true));
    let running_clone = running.clone();

    println!("Connected! Output sanitized. (Ctrl+C to exit)");
    println!("----------------------------------------------------");

    // --- READ THREAD (Sanitized) ---
    thread::spawn(move || {
        let mut serial_buf = [0u8; 1024];
        while running_clone.load(Ordering::Relaxed) {
            match port_reader.read(&mut serial_buf) {
                Ok(t) if t > 0 => {
                    // Iterate over received bytes to sanitize them
                    let raw_data = &serial_buf[..t];
                    let mut clean_output = String::new();

                    for &byte in raw_data {
                        match byte {
                            // Device sent Carriage Return (\r) -> We print Newline
                            b'\r' => clean_output.push('\n'),

                            // Device sent Newline (\n) -> We ignore it (to avoid double spacing)
                            // because we already turned \r into \n above.
                            b'\n' => {}

                            // Standard printable characters
                            32..=126 => clean_output.push(byte as char),

                            // Ignore other control characters (cleaning up garbage)
                            _ => {}
                        }
                    }

                    // Print only if we have content
                    if !clean_output.is_empty() {
                        print!("{}", clean_output);
                        io::stdout().flush().unwrap();
                    }
                }
                Ok(_) => {}
                Err(ref e) if e.kind() == io::ErrorKind::TimedOut => {}
                Err(ref e) if e.kind() == io::ErrorKind::BrokenPipe => {
                    eprintln!("Connection lost.");
                    // End the program if the connection is lost
                    running_clone.store(false, Ordering::Relaxed);
                    break;
                }
                Err(e) => {
                    eprintln!("Read error: {}", e);
                    break;
                }
            }
        }
    });

    let stdin = io::stdin();
    let mut input_handle = stdin.lock();
    let mut input_buffer = String::new();

    loop {
        input_buffer.clear();
        match input_handle.read_line(&mut input_buffer) {
            Ok(0) => break,
            Ok(_) => {
                let cmd = input_buffer.trim();
                if cmd.is_empty() {
                    continue;
                }

                // Append \r for the device
                let full_command = format!("{}\r", cmd);

                if let Err(e) = port.write_all(full_command.as_bytes()) {
                    eprintln!("Write error: {}", e);
                    break;
                }
                port.flush()?;
            }
            Err(e) => {
                eprintln!("Stdin error: {}", e);
                break;
            }
        }
    }

    running.store(false, Ordering::Relaxed);
    Ok(())
}
