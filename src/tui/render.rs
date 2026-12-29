use super::*;
use ratatui::{
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Gauge, List, ListState, Paragraph, Wrap},
    Frame,
};

fn panel(title: &str, color: Color) -> Block<'_> {
    Block::bordered()
        .title(title)
        .border_style(Style::default().fg(color))
}
fn list(
    frame: &mut Frame,
    area: Rect,
    heading: &str,
    items: Vec<String>,
    index: usize,
    color: Color,
) -> (Rect, usize) {
    let block = panel(heading, color);
    let inner = block.inner(area);
    let mut state = ListState::default().with_selected((!items.is_empty()).then_some(index));
    let widget = List::new(items)
        .block(block)
        .highlight_style(Style::default().fg(Color::Black).bg(color))
        .highlight_symbol("› ");
    frame.render_stateful_widget(widget, area, &mut state);
    (inner, state.offset())
}

impl Desk {
    fn list_items(&self) -> (String, Vec<String>) {
        let v = self.current();
        match self.mode {
            Mode::Actions | Mode::Find => {
                let heading = if self.mode == Mode::Find {
                    format!(" Buscar · {}▏ ", self.search)
                } else {
                    " Acciones ".into()
                };
                (
                    heading,
                    self.matches()
                        .iter()
                        .map(|(name, _)| name.to_string())
                        .collect(),
                )
            }
            Mode::Inbox => (
                " Avisos ".into(),
                self.queue()
                    .iter()
                    .map(|(i, a)| format!("{} · {}", self.views[*i].folder, a.text))
                    .collect(),
            ),
            Mode::Sessions => (
                " Sesiones ".into(),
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
                " Ayuda ".into(),
                vec![
                    "n  Proyecto siguiente".into(),
                    "i  Avisos de todos".into(),
                    "l  En vivo / local".into(),
                    "t  Terminales".into(),
                    "f  Auditoría".into(),
                    "v  Diferencias Git".into(),
                    "h  Agentes".into(),
                    "p  Reparto".into(),
                    "a  Cuotas".into(),
                    "u  Metas y consumo".into(),
                    "y  Historial".into(),
                    "e  Editar roles".into(),
                    "G  Fijar metas".into(),
                    "R  Preparar relevo".into(),
                    "b  Encargo".into(),
                    "r  Actualizar".into(),
                ],
            ),
            Mode::Tasks => (
                " Tareas ".into(),
                v.rows
                    .iter()
                    .map(|row| {
                        format!(
                            "{:10} {}",
                            clean(row["status"].as_str().unwrap_or("?")),
                            title(row)
                        )
                    })
                    .collect(),
            ),
        }
    }
    fn detail(&self) -> (&'static str, Vec<String>) {
        let v = self.current();
        let mut lines = vec![];
        let heading = match self.mode {
            Mode::Actions | Mode::Find => {
                if let Some((name, action)) = self.matches().get(self.choice) {
                    lines.push(name.to_string());
                    lines.push(String::new());
                    match action {
                        Action::Cli(args) => lines.push(format!("harness {}", args.join(" "))),
                        Action::Script(args) => {
                            lines.push(format!("Ejecutar → {}", args.join(" ")));
                            lines.push("Usará código del proyecto.".into());
                        }
                        Action::Key(ch) => lines.push(format!("Atajo · {ch}")),
                    }
                } else {
                    lines.push("Sin coincidencias. Prueba otro término.".into());
                }
                " Vista previa "
            }
            Mode::Inbox => {
                if let Some((i, alert)) = self.queue().get(self.choice) {
                    lines.push(clean(&self.views[*i].project.root.to_string_lossy()));
                    lines.push(alert.text.clone());
                    lines.push("Enter abre el proyecto y la tarea cuando está disponible.".into());
                    lines.push(
                        "x oculta este aviso hasta que se resuelva o salgas del panel.".into(),
                    );
                } else {
                    lines.push("Sin avisos pendientes en los datos disponibles.".into());
                }
                " Intervenciones "
            }
            Mode::Sessions => {
                lines.push("+ Crear  ·  Enter Conectar  ·  x Cerrar".into());
                lines.push("Ctrl+] vuelve al panel y deja la sesión activa.".into());
                if let Some(s) = v.monitor.sessions.get(self.choice) {
                    lines.push(format!(
                        "Proceso {} · {}",
                        s["pid"],
                        clean(s["name"].as_str().unwrap_or("?"))
                    ));
                    if let Some(time) = s["last_activity"].as_u64() {
                        let elapsed = crate::journal::now().unwrap_or(time).saturating_sub(time);
                        lines.push(format!("Actividad hace {elapsed} s"));
                    }
                } else {
                    lines.push("Pulsa + para nombrar tu primera terminal.".into());
                }
                lines.extend(v.monitor.detail(Page::Sessions));
                " Terminales "
            }
            Mode::Help => {
                lines=vec![
                    "Ctrl+K busca y Tab abre acciones.".into(),
                    "↑↓ o j/k seleccionan. Enter abre. Usa Re/Av Pág o la rueda para leer.".into(),
                    "El modo local lee el tablero. Pulsa l solo si confías en el proyecto y sus scripts.".into(),
                    "Ordena con o y muestra u oculta la barra con z. ! requiere atención, ▶ actividad, ~ sin cambios, ✓ entrega reciente.".into(),
                    "Cambia de tema con m. Arrastra la división o usa [ y ] para ajustar el panel.".into(),
                    "e admite spec, implement, test, review o design más codex, claude, opencode, antigravity, kilo (SDD) o auto.".into(),
                    "Pulsa Esc para volver y q para salir.".into(),
                ];
                " Primeros pasos "
            }
            Mode::Tasks => {
                if let Some(page) = v.monitor.page {
                    lines.extend(v.monitor.detail(page));
                    if matches!(page, Page::Agents | Page::Accounts) {
                        lines.extend(v.info.clone());
                    }
                    return (page.title(), lines);
                }
                if let Some(e) = &v.board_error {
                    lines.push(format!("Aviso · {e}"));
                }
                if let Some(row) = v.rows.get(v.index) {
                    if let Some(id) = row["external_id"].as_str() {
                        lines.push(clean(id));
                    }
                    lines.push(title(row));
                    if let Some(s) = row["description"].as_str() {
                        lines.push(clean(s));
                    }
                    if row["depends_on"].as_array().is_some_and(|v| !v.is_empty()) {
                        lines.push(format!("Depende de {}", row["depends_on"]));
                    }
                } else if v.board_error.is_none() {
                    lines.push("Todavía no hay tareas. Abre las acciones con Tab.".into());
                }
                lines.push(String::new());
                if v.live {
                    lines.extend(v.info.clone());
                } else {
                    lines.push("Pulsa l para consultar agentes y recursos solo si confías en los scripts de este proyecto.".into());
                }
                " Detalle "
            }
        };
        (heading, lines)
    }
    fn footer(&self) -> String {
        if let Some(req) = &self.confirm {
            return format!(
                " s confirmar · Esc cancelar\n {}\n {}",
                req.label(),
                self.current().folder
            );
        }
        if let Some(input) = self.input {
            return format!(
                " {}\n {}▏\n {}",
                input.help(),
                self.search,
                if self.notice.is_empty() {
                    "Enter revisar · Esc cancelar"
                } else {
                    &self.notice
                }
            );
        }
        let hints = match self.mode {
            Mode::Find => " Escribe para filtrar · ↑↓ elegir · Enter abrir",
            Mode::Inbox => " Enter revisar · x ocultar · r actualizar todos",
            Mode::Sessions => " + crear · Enter conectar · x cerrar · r actualizar",
            _ => " Tab acciones · ↑↓ elegir · Enter abrir · n proyecto",
        };
        let status = if !self.notice.is_empty() {
            self.notice.as_str()
        } else if self.current().live {
            "l local · h agentes · f auditoría · v Git · u uso"
        } else {
            "l en vivo · r leer · b encargo · Re/Av Pág detalle"
        };
        let global = if self.mode == Mode::Find {
            "Esc cancelar búsqueda"
        } else {
            "Ctrl+K buscar · i avisos · t terminales · ? ayuda · q salir"
        };
        format!("{hints}\n {status}\n {global}")
    }
    pub(super) fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        self.hit = HitAreas::default();
        if area.width < 54 || area.height < 13 {
            frame.render_widget(Paragraph::new("Amplía a 54×13 · q salir"), area);
            return;
        }
        let [accent, blue, warn] = self.settings.colors();
        let [head, bar, body, foot] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(6),
            Constraint::Length(3),
        ])
        .areas(area);
        let v = self.current();
        let alerts: usize = self.views.iter().map(|v| v.alerts.len()).sum();
        let total = v.rows.len();
        frame.render_widget(
            Line::from(vec![
                Span::styled(
                    " HARNESS ",
                    Style::default()
                        .fg(Color::Black)
                        .bg(accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    if v.live { " ● EN VIVO" } else { " ○ LOCAL" },
                    Style::default().fg(warn),
                ),
                Span::styled(format!("   {alerts} avisos   "), Style::default().fg(warn)),
                Span::styled(
                    format!("{} / {}", v.project.kind.label(), v.folder),
                    Style::default().fg(blue),
                ),
            ]),
            head,
        );
        frame.render_widget(
            Gauge::default()
                .gauge_style(Style::default().fg(accent).bg(Color::DarkGray))
                .ratio(v.done as f64 / total.max(1) as f64)
                .label(format!("{} / {total} completadas", v.done)),
            bar,
        );
        let body = if self.settings.sidebar && self.views.len() > 1 && body.width >= 98 {
            let [side, rest] = Layout::horizontal([
                Constraint::Length((body.width / 5).min(30)),
                Constraint::Min(76),
            ])
            .areas(body);
            let heading = if self.settings.alphabetical {
                " Proyectos A-Z "
            } else {
                " Prioridad "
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
        self.hit.detail = right;
        let (heading, items) = self.list_items();
        (self.hit.list, self.hit.list_start) =
            list(frame, left, &heading, items, self.selection(), blue);
        let (heading, lines) = self.detail();
        let text = Paragraph::new(lines.join("\n"))
            .block(panel(heading, accent))
            .scroll((self.scroll, 0))
            .wrap(Wrap { trim: false });
        frame.render_widget(text, right);
        frame.render_widget(
            Paragraph::new(self.footer()).style(Style::default().fg(warn)),
            foot,
        );
    }
}
