mod details;

use super::*;
use details::Card;
use ratatui::{
    layout::{Constraint, Direction, Layout, Margin},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, List, ListState, Paragraph, Wrap},
    Frame,
};

const BASE: Color = Color::Rgb(11, 20, 35);
const PANEL: Color = Color::Rgb(17, 30, 48);
const EDGE: Color = Color::Rgb(67, 93, 122);
const TEXT: Color = Color::Rgb(227, 236, 248);
const MUTED: Color = Color::Rgb(164, 187, 212);

fn bold(color: Color) -> Style {
    Style::default().fg(color).add_modifier(Modifier::BOLD)
}

fn panel(title: &str, color: Color) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .style(Style::default().fg(TEXT).bg(PANEL))
        .title(Span::styled(format!(" {title} "), bold(color)))
        .border_style(Style::default().fg(EDGE))
}

fn list(
    frame: &mut Frame,
    area: Rect,
    heading: &str,
    items: Vec<String>,
    index: usize,
    color: Color,
) -> (Rect, usize) {
    let mut block = panel(heading, color);
    let inner = block.inner(area);
    if items.len() > usize::from(inner.height) {
        block = block.title_bottom(
            Line::styled(
                format!(" {} / {} ", index + 1, items.len()),
                Style::default().fg(MUTED),
            )
            .right_aligned(),
        );
    }
    let mut state = ListState::default().with_selected((!items.is_empty()).then_some(index));
    let widget = List::new(items)
        .block(block)
        .highlight_style(bold(BASE).bg(color))
        .highlight_symbol("› ");
    frame.render_stateful_widget(widget, area, &mut state);
    (inner, state.offset())
}

fn status(row: &Value) -> String {
    match row["status"].as_str() {
        Some("done") => "✓ Hecha",
        Some("pending" | "todo") => "○ Pendiente",
        Some("in_progress") => "▶ En curso",
        Some("failed") => "! Falló",
        Some("blocked") => "! Bloqueada",
        Some("review" | "needs_review") => "◇ Revisión",
        Some("paused" | "stopped" | "pausa") => "Ⅱ En pausa",
        Some("unconfirmed" | "attention" | "atención") => "! Atención",
        Some(status) => return clean(status),
        None => "Sin estado",
    }
    .into()
}

impl Desk {
    fn list_items(&self) -> (String, Vec<String>) {
        let v = self.current();
        match self.mode {
            Mode::Categories => (
                "Categorías".into(),
                CATEGORIES
                    .iter()
                    .enumerate()
                    .map(|(i, c)| format!("{:02}  {}", i + 1, c.name()))
                    .collect(),
            ),
            Mode::Actions | Mode::Find => {
                let heading = if self.mode == Mode::Find {
                    let tail = self
                        .search
                        .char_indices()
                        .rev()
                        .nth(usize::from(self.hit.body.width / 4))
                        .map_or(0, |(i, _)| i);
                    format!("Buscar · {}▏", &self.search[tail..])
                } else {
                    "Acciones".into()
                };
                (
                    heading,
                    self.matches()
                        .iter()
                        .map(|entry| entry.name.to_string())
                        .collect(),
                )
            }
            Mode::Inbox => (
                "Avisos".into(),
                self.queue()
                    .iter()
                    .map(|(i, a)| format!("{} · {}", self.views[*i].folder, a.text))
                    .collect(),
            ),
            Mode::Sessions => (
                "Sesiones".into(),
                v.monitor
                    .sessions
                    .iter()
                    .map(|row| {
                        let state = match row["state"].as_str() {
                            Some("running") if row["attached"] == true => "conectada",
                            Some("running") => "activa",
                            Some("stale") => "inactiva",
                            _ => "sin conexión",
                        };
                        format!("{} · {state}", clean(row["name"].as_str().unwrap_or("?")))
                    })
                    .collect(),
            ),
            Mode::Help => (
                "Guía del panel".into(),
                guide::TOPICS.iter().map(|t| t.name.to_owned()).collect(),
            ),
            Mode::Tasks => (
                format!("Tareas · {}", v.rows.len()),
                v.rows
                    .iter()
                    .map(|row| format!("{:11}  {}", status(row), title(row)))
                    .collect(),
            ),
        }
    }

    fn header(&mut self, frame: &mut Frame, head: Rect, bar: Rect) {
        let [accent, blue, warn] = self.settings.colors();
        let v = self.current();
        let alerts: usize = self.views.iter().map(|v| v.alerts.len()).sum();
        let total = v.rows.len();
        let progress = if head.width >= 80 {
            format!("{} / {total} hechas  ", v.done)
        } else {
            format!("{} / {total} ", v.done)
        };
        let [name, stats] = Layout::horizontal([
            Constraint::Min(35),
            Constraint::Length(progress.len() as u16),
        ])
        .areas(head);
        frame.render_widget(
            Line::from(vec![
                Span::styled(" HARNESS ", bold(BASE).bg(accent)),
                Span::styled(
                    if v.live {
                        " ● EN VIVO  "
                    } else {
                        " ○ LOCAL  "
                    },
                    bold(if v.live { warn } else { MUTED }),
                ),
                Span::styled(
                    format!("{}  /  ", v.project.kind.label().to_uppercase()),
                    bold(blue),
                ),
                Span::styled(v.folder.as_str(), bold(TEXT)),
            ]),
            name,
        );
        frame.render_widget(Line::styled(progress, bold(accent)).right_aligned(), stats);

        let active = match self.mode {
            Mode::Actions | Mode::Find => Mode::Categories,
            mode => mode,
        };
        let labels = [
            (Mode::Tasks, "Tareas".into()),
            (Mode::Categories, "Acciones".into()),
            (Mode::Inbox, format!("Avisos {alerts}")),
            (Mode::Sessions, "Terminales".into()),
            (Mode::Help, "Ayuda".into()),
        ];
        let mut x = bar.x;
        for (mode, label) in labels {
            let width = (label.len() as u16 + 2).min(bar.right().saturating_sub(x));
            let area = Rect::new(x, bar.y, width, 1);
            let style = if mode == active {
                bold(BASE).bg(blue)
            } else if mode == Mode::Inbox && alerts > 0 {
                bold(warn)
            } else {
                bold(MUTED)
            };
            frame.render_widget(Line::styled(format!(" {label} "), style), area);
            self.hit.tabs.push((area, mode));
            x += width + u16::from(bar.width >= 64);
        }
        if bar.width >= 75 && self.confirm.is_none() && self.input.is_none() {
            let search = Rect::new(bar.right() - 16, bar.y, 16, 1);
            frame.render_widget(Line::styled("Ctrl+K  Buscar  ", bold(accent)), search);
            self.hit.tabs.push((search, Mode::Find));
        }
    }

    fn footer(&self, frame: &mut Frame, area: Rect) {
        let [accent, blue, warn] = self.settings.colors();
        let primary: &[(&str, &str)] = if self.confirm.is_some() {
            &[("s", "confirmar"), ("Esc", "cancelar")]
        } else if self.input.is_some() {
            &[("Intro", "revisar"), ("Esc", "cancelar")]
        } else {
            match self.mode {
                Mode::Tasks if self.current().monitor.page.is_some() => {
                    &[("Esc", "volver"), ("r", "actualizar"), ("Tab", "acciones")]
                }
                Mode::Tasks if self.current().rows.is_empty() => {
                    &[("Tab", "acciones"), ("r", "actualizar"), ("i", "avisos")]
                }
                Mode::Tasks => &[
                    ("P", "asistente"),
                    ("A", "paralelo"),
                    ("Tab", "acciones"),
                    ("↑↓", "tarea"),
                    ("b", "encargo"),
                    ("i", "avisos"),
                    ("r", "actualizar"),
                ],
                Mode::Categories => &[
                    ("↑↓", "elegir"),
                    ("Intro", "ver acciones"),
                    ("Esc", "volver"),
                ],
                Mode::Actions => &[("↑↓", "elegir"), ("Intro", "abrir"), ("Esc", "categorías")],
                Mode::Find => &[
                    ("Escribe", "para filtrar"),
                    ("↑↓", "elegir"),
                    ("Intro", "abrir"),
                ],
                Mode::Inbox => &[
                    ("Intro", "revisar"),
                    ("x", "ocultar"),
                    ("r", "actualizar"),
                    ("Esc", "volver"),
                ],
                Mode::Sessions => &[
                    ("+", "crear"),
                    ("Intro", "conectar"),
                    ("x", "cerrar"),
                    ("Esc", "volver"),
                ],
                Mode::Help => &[("↑↓", "tema"), ("Intro", "ver acciones"), ("Esc", "volver")],
            }
        };
        let mut secondary = if self.confirm.is_some() {
            vec![("Confirma", "solo si reconoces esta acción.")]
        } else if self.input.is_some() {
            vec![("Escribe", "los datos y revisa el resultado.")]
        } else if self.mode == Mode::Find {
            vec![("Esc", "salir de la búsqueda")]
        } else {
            let mut nav = vec![("?", "ayuda"), ("q", "salir")];
            if area.width < 75 {
                nav.insert(0, ("Ctrl+K", "buscar"));
            }
            if self.views.len() > 1 {
                nav.push(("n", "proyecto"));
            }
            nav
        };
        if self.limit > 0 {
            secondary.insert(0, ("Re/Av Pág", "leer"));
        } else if self.mode == Mode::Tasks && self.confirm.is_none() && self.input.is_none() {
            secondary.push((
                "l",
                if self.current().live {
                    "modo local"
                } else {
                    "datos en vivo"
                },
            ));
        }
        let shortcuts = |items: &[(&str, &str)], color| {
            let mut line = Line::raw(" ");
            for &(key, label) in items {
                let keys = Span::styled(key.to_owned(), bold(color));
                let text = Span::styled(format!(" {label}  "), Style::default().fg(TEXT));
                if line.width() + keys.width() + text.width() > usize::from(area.width) + 2 {
                    break;
                }
                line.push_span(keys);
                line.push_span(text);
            }
            line
        };
        let last = if self.notice.is_empty() || self.confirm.is_some() {
            shortcuts(&secondary, blue)
        } else {
            Line::styled(format!(" {}", self.notice), bold(warn))
        };
        frame.render_widget(Paragraph::new(vec![shortcuts(primary, accent), last]), area);
    }

    fn card(&mut self, frame: &mut Frame, area: Rect, card: Card) {
        let [accent, blue, warn] = self.settings.colors();
        let mut block = panel(
            &card.heading,
            if self.confirm.is_some() { warn } else { accent },
        );
        let inner = block.inner(area).inner(Margin::new(1, 0));
        let content = Paragraph::new(card.lines).wrap(Wrap { trim: false });
        let lines = content.line_count(inner.width);
        self.limit = lines
            .saturating_sub(usize::from(inner.height))
            .min(usize::from(u16::MAX)) as u16;
        self.scroll = self.scroll.min(self.limit);
        if self.limit > 0 {
            let progress = format!(
                " {}–{} / {lines} ",
                1 + usize::from(self.scroll),
                usize::from(self.scroll) + usize::from(inner.height)
            );
            block = block.title_bottom(Line::styled(progress, bold(blue)).right_aligned());
        }
        frame.render_widget(block, area);
        frame.render_widget(content.scroll((self.scroll, 0)), inner);
        self.hit.detail = area;
    }

    pub(super) fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        self.hit = HitAreas::default();
        frame.render_widget(
            Block::default().style(Style::default().bg(BASE).fg(TEXT)),
            area,
        );
        if area.width < 54 || area.height < 13 {
            frame.render_widget(Paragraph::new("Amplía a 54×13 · q salir"), area);
            return;
        }
        let [_, blue, warn] = self.settings.colors();
        let [head, bar, body, foot] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(6),
            Constraint::Length(2),
        ])
        .areas(area);
        self.header(frame, head, bar);
        if self.confirm.is_some() || self.input.is_some() {
            let dialog = body.inner(Margin::new(
                body.width.saturating_sub(78) / 2,
                body.height.saturating_sub(22) / 2,
            ));
            self.card(frame, dialog, self.dialog());
            self.footer(frame, foot);
            return;
        }
        let body = if self.settings.sidebar && self.views.len() > 1 && body.width >= 98 {
            let [side, rest] = Layout::horizontal([
                Constraint::Length((body.width / 5).min(30)),
                Constraint::Min(76),
            ])
            .areas(body);
            let heading = if self.settings.alphabetical {
                "Proyectos A-Z"
            } else {
                "Prioridad"
            };
            let rows = self
                .order
                .iter()
                .map(|&i| {
                    let v = &self.views[i];
                    format!(
                        "{} {} {}",
                        if v.live { "●" } else { "○" },
                        v.badge(),
                        v.folder
                    )
                })
                .collect();
            let pos = self.order.iter().position(|i| *i == self.current).unwrap();
            (self.hit.sidebar, self.hit.side_start) = list(frame, side, heading, rows, pos, warn);
            rest
        } else {
            body
        };
        self.hit.wide = body.width >= 74;
        self.hit.body = body;
        let split = self.settings.split;
        let [left, right] = Layout::default()
            .direction(if self.hit.wide {
                Direction::Horizontal
            } else {
                Direction::Vertical
            })
            .constraints([
                Constraint::Percentage(split),
                Constraint::Percentage(100 - split),
            ])
            .areas(body);
        let (heading, items) = self.list_items();
        let empty = items.is_empty();
        (self.hit.list, self.hit.list_start) =
            list(frame, left, &heading, items, self.selection(), blue);
        if empty {
            let hint = match self.mode {
                Mode::Tasks => "P  Asistente   A  Paralelo   Tab  Acciones",
                Mode::Inbox => "Sin avisos",
                Mode::Sessions => "+  Nueva terminal",
                _ => "Sin resultados",
            };
            frame.render_widget(
                Line::styled(format!(" {hint}"), Style::default().fg(MUTED)),
                self.hit.list,
            );
        }
        self.card(frame, right, self.detail());
        self.footer(frame, foot);
    }
}
