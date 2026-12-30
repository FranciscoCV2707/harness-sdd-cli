use super::*;

/// Content is rebuilt from the local view. Only an explicit command can run a script.
pub(super) struct Card {
    pub heading: String,
    pub lines: Vec<Line<'static>>,
    accent: Color,
    blue: Color,
    warn: Color,
}

impl Card {
    fn new(heading: impl Into<String>, [accent, blue, warn]: [Color; 3]) -> Self {
        Self {
            heading: heading.into(),
            lines: Vec::new(),
            accent,
            blue,
            warn,
        }
    }
    fn text(&mut self, value: impl Into<String>) {
        self.lines.push(Line::raw(value.into()));
    }
    fn mark(&mut self, value: impl Into<String>, color: Color) {
        self.lines.push(Line::styled(value.into(), bold(color)));
    }
    fn field(&mut self, label: &'static str, value: impl Into<String>) {
        self.lines.push(Line::from(vec![
            Span::styled(format!("{label}  "), bold(self.blue)),
            Span::raw(value.into()),
        ]));
    }
    fn section(&mut self, label: &'static str, value: impl Into<String>) {
        self.text("");
        self.mark(label, self.blue);
        self.text(value);
    }
    fn entry(&mut self, entry: Entry, show_shortcut: bool) {
        self.mark(entry.name, self.accent);
        self.text(entry.summary);
        self.section("Cómo usarla", entry.how);
        self.text("");
        let effect = entry.effect;
        let network = if effect.network() {
            "Puede usar internet"
        } else if matches!(
            entry.action,
            Action::Script(_) | Action::Key('l' | 'h' | 'a' | 'p' | 'v' | 'f' | 'b' | 'R')
        ) {
            "La conexión depende del proyecto"
        } else {
            "Sin conexión prevista"
        };
        let attention =
            effect.changes() || effect.network() || matches!(entry.action, Action::Script(_));
        self.mark("Efecto", if attention { self.warn } else { self.blue });
        self.text(format!("{} · {network}", effect.label()));
        if matches!(entry.action, Action::Script(_)) {
            self.text("Ejecuta un script. Confirma solo si confías en la carpeta.");
        }
        self.section("Después", entry.next);
        if show_shortcut {
            self.text("");
            self.mark(entry.command(), MUTED);
        }
    }
    fn task(&mut self, v: &View) {
        if let Some(error) = &v.board_error {
            self.mark("No se pudo leer el tablero", self.warn);
            self.text(error);
            self.section("Qué revisar", "Comprueba feature_list.json en la carpeta del proyecto y pulsa r para volver a leerlo.");
        } else if let Some(row) = v.rows.get(v.index) {
            self.mark(title(row), self.accent);
            self.field("Estado", status(row));
            if let Some(id) = row["external_id"].as_str() {
                self.field("Referencia", clean(id));
            }
            if let Some(text) = row["description"].as_str().filter(|s| !s.is_empty()) {
                self.text("");
                self.text(clean(text));
            }
            for (key, label) in [
                ("depends_on", "Depende de"),
                ("acceptance_criteria", "Criterios de aceptación"),
                ("files_affected", "Archivos"),
            ] {
                if let Some(values) = row[key].as_array().filter(|a| !a.is_empty()) {
                    self.text("");
                    self.mark(label, self.blue);
                    for value in values {
                        let text = value
                            .as_str()
                            .map(clean)
                            .unwrap_or_else(|| value.to_string());
                        self.text(format!("• {text}"));
                    }
                }
            }
            let tip = match row["status"].as_str() {
                Some("done") => "Pulsa Tab y abre Pruebas para verificar el resultado.",
                Some("blocked" | "failed" | "paused" | "stopped") => {
                    "Pulsa i para ver qué impide avanzar antes de retomar la tarea."
                }
                Some("in_progress") => {
                    "Pulsa b para revisar el encargo o R para preparar un relevo."
                }
                Some("review" | "needs_review") => {
                    "Revisa las pruebas. En modo en vivo, v muestra las diferencias de Git."
                }
                _ => "Pulsa P para continuar con una IA o b para leer el encargo.",
            };
            self.section("Siguiente paso", tip);
        } else {
            self.mark("Tu tablero está vacío", self.accent);
            self.text(match v.project.kind {
                Kind::Roblox => "Revisa el diseño de tu juego antes de definir la primera tarea.",
                Kind::Sdd => {
                    "Define el objetivo del proyecto y divide el trabajo en tareas pequeñas."
                }
            });
            self.section(
                "Para empezar",
                "Pulsa P y confirma con s para planear con una IA o practicar con un ejemplo.",
            );
            self.section("Cuando añadas tareas", "Pulsa r para leer feature_list.json. Elige una tarea con ↑↓ para ver sus instrucciones.");
        }
        if v.live {
            self.text("");
            self.mark("Datos en vivo", self.blue);
            self.lines.extend(v.info.iter().cloned().map(Line::raw));
        } else {
            self.section("Modo local", "El panel lee el tablero. Pulsa l para consultar agentes y cuotas en un proyecto de confianza.");
        }
    }
}

impl Desk {
    pub(super) fn dialog(&self) -> Card {
        let mut card = Card::new("Confirmar acción", self.settings.colors());
        if let Some(req) = &self.confirm {
            card.mark(req.label(), card.warn);
            card.field(
                "Carpeta",
                clean(&self.current().project.root.to_string_lossy()),
            );
            card.text("");
            match req {
                Request::Live(_) => {
                    card.mark("¿Confías en este proyecto?", card.accent);
                    card.text("El panel ejecutará los scripts de esta carpeta periódicamente para leer agentes, recursos y cuotas. Esos scripts pueden modificar archivos o acceder a internet.");
                    card.section("Después", "Pulsa h para ver los agentes o l para volver al modo local. Al salir del panel se detienen las consultas.");
                }
                Request::Start(_) => {
                    card.text(
                        "Se abrirá una consola en esta carpeta. Quedará activa al salir del panel.",
                    );
                    card.section(
                        "Después",
                        "Selecciona su nombre y pulsa Intro para conectarte.",
                    );
                }
                Request::Attach(_) => {
                    card.text("Todo lo que escribas irá a la consola seleccionada.");
                    card.section("Para volver", "Pulsa Ctrl+] y la consola seguirá activa.");
                }
                Request::Stop(_) => {
                    card.text("Se interrumpirá el trabajo de esta consola. Puedes perder cambios sin guardar.");
                    card.section("Para conservarla", "Pulsa Esc para cancelar el cierre.");
                }
                _ => {
                    if let Some(entry) = self.request_entry(req) {
                        card.entry(entry, false);
                    }
                }
            }
        } else if let Some(input) = self.input {
            card.heading = "Completa los datos".into();
            card.mark(input.help(), card.accent);
            card.text("");
            card.mark(format!("› {}▏", self.search), card.blue);
            card.section("Instrucciones",match input{
                Input::Role => "Escribe una función (spec, implement, test, review o design), un espacio y el cliente. Usa auto para quitar una preferencia.",
                Input::Goal => "Escribe el número de tareas y el límite de aviso en tokens, separados por un espacio. La meta no limita el gasto.",
                Input::Shell => "Escribe un nombre corto sin espacios para distinguir la consola. Se abrirá en la carpeta del proyecto.",
            });
        }
        card
    }

    pub(super) fn detail(&self) -> Card {
        let v = self.current();
        let colors = self.settings.colors();
        let mut card = Card::new("Detalle", colors);
        match self.mode {
            Mode::Categories => {
                let category = CATEGORIES[self.choice];
                card.heading = "Explorar categoría".into();
                card.mark(category.name(), card.accent);
                card.text(category.summary());
                card.text("");
                let options = v.commands.iter().filter(|entry| entry.category == category);
                card.mark("Acciones disponibles", card.blue);
                for entry in options {
                    card.text(format!("• {}", entry.name));
                }
                card.text("");
                card.mark("Intro  Ver las instrucciones de cada acción", card.accent);
            }
            Mode::Actions | Mode::Find => {
                if let Some(entry) = self.selected_entry() {
                    card.heading = entry.category.name().into();
                    card.entry(entry, true);
                } else {
                    card.heading = "Buscar acciones".into();
                    card.mark("Sin coincidencias", card.warn);
                    card.text("Prueba con menos palabras. Puedes buscar por nombre, comando, categoría o instrucciones.");
                    card.section("Ejemplos", "requisitos · tareas · roles · pruebas");
                }
            }
            Mode::Inbox => {
                card.heading = "Resolver un aviso".into();
                if let Some((i, alert)) = self.queue().get(self.choice) {
                    card.mark(alert.text.clone(), card.warn);
                    card.field(
                        "Proyecto",
                        clean(&self.views[*i].project.root.to_string_lossy()),
                    );
                    card.section(
                        "Intro  Revisar",
                        "Abre el proyecto y selecciona la tarea si está disponible.",
                    );
                    card.section(
                        "x  Ocultar",
                        "Oculta el aviso en esta sesión sin cambiar el estado de la tarea.",
                    );
                } else {
                    card.mark("Sin avisos pendientes", card.accent);
                    card.text("Pulsa r para comprobar todos los proyectos o Esc para volver.");
                }
            }
            Mode::Sessions => {
                card.heading = "Terminales locales".into();
                if let Some(s) = v.monitor.sessions.get(self.choice) {
                    card.mark(clean(s["name"].as_str().unwrap_or("?")), card.accent);
                    card.field("Proceso", s["pid"].to_string());
                    if let Some(time) = s["last_activity"].as_u64() {
                        let elapsed = crate::journal::now().unwrap_or(time).saturating_sub(time);
                        card.text(format!("Actividad hace {elapsed} s"));
                    }
                    card.section(
                        "Intro  Conectar",
                        "Ctrl+] vuelve al panel y deja la consola activa.",
                    );
                    card.section(
                        "x  Cerrar",
                        "Detiene la consola y su trabajo después de confirmar.",
                    );
                } else {
                    card.mark("Crea tu primera consola", card.accent);
                    card.text("Pulsa +, escribe un nombre y pulsa Intro para revisar. Una terminal puede seguir activa al cerrar el panel.");
                }
                card.text("");
                card.lines
                    .extend(v.monitor.detail(Page::Sessions).into_iter().map(Line::raw));
            }
            Mode::Help => {
                let topic = &guide::TOPICS[self.choice];
                card.heading = topic.name.into();
                for (i, step) in topic.steps.iter().enumerate() {
                    if i > 0 {
                        card.text("");
                    }
                    card.lines.push(Line::from(vec![
                        Span::styled(format!("{}  ", i + 1), bold(card.accent)),
                        Span::raw(*step),
                    ]));
                }
            }
            Mode::Tasks => {
                if let Some(page) = v.monitor.page {
                    card.heading = page.title().trim().into();
                    card.lines
                        .extend(v.monitor.detail(page).into_iter().map(Line::raw));
                    if matches!(page, Page::Agents | Page::Accounts) {
                        card.lines.extend(v.info.iter().cloned().map(Line::raw));
                    }
                } else {
                    card.heading = if v.rows.is_empty() {
                        "Primeros pasos"
                    } else {
                        "Tarea seleccionada"
                    }
                    .into();
                    card.task(v);
                }
            }
        }
        card
    }
}
