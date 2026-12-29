use super::*;
use crossterm::{
    cursor::Show,
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers as Mods, MouseButton, MouseEvent,
        MouseEventKind,
    },
    execute,
    style::{Attribute, SetAttribute},
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};

struct Restore;

impl Drop for Restore {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            DisableBracketedPaste,
            DisableMouseCapture,
            SetAttribute(Attribute::Reset),
            LeaveAlternateScreen,
            Show
        );
        let _ = terminal::disable_raw_mode();
    }
}

fn key(ev: KeyEvent, application: bool) -> Option<Vec<u8>> {
    use KeyCode::*;
    let control = ev.modifiers.contains(Mods::CONTROL);
    let alt = ev.modifiers.contains(Mods::ALT);
    let shift = ev.modifiers.contains(Mods::SHIFT);
    if ev.kind == KeyEventKind::Release {
        return Some(vec![]);
    }
    // On Unix crossterm decodes the byte 0x1d as Ctrl+5.
    if control && matches!(ev.code, Char(']' | '5')) {
        return None;
    }
    let mut bytes = Vec::new();
    if alt && matches!(ev.code, Char(_) | Enter | Backspace) {
        bytes.push(27)
    }
    match ev.code {
        Char(c) if control && c.is_ascii() => bytes.push(match c {
            '4'..='7' => c as u8 - b'4' + 28,
            _ => c as u8 & 0x1f,
        }),
        Char(c) => bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
        Enter => bytes.push(b'\r'),
        Backspace => bytes.push(127),
        Tab => bytes.push(b'\t'),
        BackTab => bytes.extend_from_slice(b"\x1b[Z"),
        Esc => bytes.push(27),
        Up | Down | Right | Left | Home | End => {
            let modifier = 1 + shift as u8 + 2 * alt as u8 + 4 * control as u8;
            if modifier > 1 {
                bytes.extend_from_slice(format!("\x1b[1;{modifier}").as_bytes());
            } else {
                bytes.extend_from_slice(if application { b"\x1bO" } else { b"\x1b[" });
            }
            bytes.push(match ev.code {
                Up => b'A',
                Down => b'B',
                Right => b'C',
                Left => b'D',
                Home => b'H',
                _ => b'F',
            });
        }
        Delete => bytes.extend_from_slice(b"\x1b[3~"),
        Insert => bytes.extend_from_slice(b"\x1b[2~"),
        PageUp => bytes.extend_from_slice(b"\x1b[5~"),
        PageDown => bytes.extend_from_slice(b"\x1b[6~"),
        F(n @ 1..=4) => bytes.extend_from_slice(&[27, b'O', b'P' + n - 1]),
        F(n @ 5..=12) => bytes.extend_from_slice(
            format!("\x1b[{}~", [15, 17, 18, 19, 20, 21, 23, 24][n as usize - 5]).as_bytes(),
        ),
        _ => {}
    }
    Some(bytes)
}

fn mouse(ev: MouseEvent, enabled: bool, data: &mut Vec<u8>) -> i8 {
    use MouseEventKind::*;
    if !enabled {
        return match ev.kind {
            ScrollUp => 3,
            ScrollDown => -3,
            _ => 0,
        };
    }
    let mut code = match ev.kind {
        Down(b) | Up(b) | Drag(b) => match b {
            MouseButton::Left => 0,
            MouseButton::Middle => 1,
            MouseButton::Right => 2,
        },
        ScrollUp => 64,
        ScrollDown => 65,
        ScrollLeft => 66,
        ScrollRight => 67,
        Moved => return 0,
    };
    if matches!(ev.kind, Drag(_)) {
        code += 32
    }
    if ev.modifiers.contains(Mods::SHIFT) {
        code += 4
    }
    if ev.modifiers.contains(Mods::ALT) {
        code += 8
    }
    if ev.modifiers.contains(Mods::CONTROL) {
        code += 16
    }
    let end = if matches!(ev.kind, Up(_)) { 'm' } else { 'M' };
    data.extend_from_slice(
        format!(
            "\x1b[<{code};{};{}{end}",
            ev.column.saturating_add(1),
            ev.row.saturating_add(1)
        )
        .as_bytes(),
    );
    0
}

pub(super) fn interact(mut stream: TcpStream) -> Result<()> {
    terminal::enable_raw_mode()?;
    let _restore = Restore;
    let mut out = io::stdout();
    execute!(
        out,
        EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste
    )?;
    let (mut cols, mut rows) = terminal::size()?;
    let mut data = Vec::new();
    let mut scroll = 0_i8;
    let mut detach = false;
    loop {
        ensure!(data.len() <= MAX_INPUT, "Pega menos de 128 KiB a la vez");
        let mut request = Vec::with_capacity(9 + data.len());
        request.extend_from_slice(&rows.to_be_bytes());
        request.extend_from_slice(&cols.to_be_bytes());
        request.push(scroll as u8);
        request.extend_from_slice(&(data.len() as u32).to_be_bytes());
        request.append(&mut data);
        scroll = 0;
        if let Err(e) = stream.write_all(&request) {
            if closed(&e) {
                break;
            }
            return Err(e.into());
        }
        let [flags] = match read(&mut stream) {
            Ok(header) => header,
            Err(e) if closed(&e) => break,
            Err(e) => return Err(e.into()),
        };
        let size = u32::from_be_bytes(read(&mut stream)?) as usize;
        ensure!(size <= MAX_FRAME, "Respuesta demasiado grande");
        if size > 0 {
            let mut frame = vec![0; size];
            stream.read_exact(&mut frame)?;
            out.write_all(&frame)?;
            out.flush()?;
        }
        if detach {
            break;
        }
        let mut wait = Duration::from_millis(32);
        while data.len() < 4096 && event::poll(wait)? {
            wait = Duration::ZERO;
            match event::read()? {
                Event::Key(ev) => match key(ev, flags & 1 != 0) {
                    None if data.is_empty() => return Ok(()),
                    None => {
                        // Forward earlier keystrokes from the same buffered read first.
                        detach = true;
                        break;
                    }
                    Some(bytes) => data.extend(bytes),
                },
                Event::Mouse(ev) => {
                    scroll = scroll.saturating_add(mouse(ev, flags & 4 != 0, &mut data))
                }
                Event::Resize(c, r) => {
                    cols = c;
                    rows = r;
                }
                Event::Paste(s) => {
                    if flags & 2 != 0 {
                        data.extend_from_slice(b"\x1b[200~")
                    }
                    data.extend_from_slice(s.as_bytes());
                    if flags & 2 != 0 {
                        data.extend_from_slice(b"\x1b[201~")
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn closed(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::UnexpectedEof
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_preserve_shell_control_and_reserve_detach() {
        let send = |code, mods| key(KeyEvent::new(code, mods), false);
        assert_eq!(send(KeyCode::Char('5'), Mods::CONTROL), None);
        assert_eq!(send(KeyCode::Char(']'), Mods::CONTROL), None);
        assert_eq!(send(KeyCode::Char('c'), Mods::CONTROL), Some(vec![3]));
        assert_eq!(
            send(KeyCode::Char('ñ'), Mods::NONE).unwrap(),
            "ñ".as_bytes()
        );
        assert_eq!(send(KeyCode::Left, Mods::CONTROL).unwrap(), b"\x1b[1;5D");
        assert_eq!(
            key(KeyEvent::new(KeyCode::Up, Mods::NONE), true).unwrap(),
            b"\x1bOA"
        );
    }
    #[test]
    fn wheel_scrolls_locally_until_the_app_requests_mouse() {
        let event = MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: 5,
            row: 2,
            modifiers: Mods::NONE,
        };
        let mut bytes = vec![];
        assert_eq!(mouse(event, false, &mut bytes), 3);
        assert!(bytes.is_empty());
        assert_eq!(mouse(event, true, &mut bytes), 0);
        assert_eq!(bytes, b"\x1b[<64;6;3M");
    }
}
