//! Guided operation and read-only, local monitoring. Redraws never poll a model.
use super::*;
use clap::ValueEnum;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::{
    layout::{Constraint, Layout},
    style::{Color, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph, Wrap},
    Frame,
};
use std::{
    io::{Read, Seek},
    process::{Child, Command, Stdio},
};

const ITEMS:&[(&str,&str,&str)]=&[
    ("1  Elegir mis cuentas","Selecciona las IA con acceso incluido y uso extra desactivado. Se necesita otra cuenta para revisar el código.","Inicia sesión primero con harness ai. La autorización dura 24 horas. Consulta docs/cuotas.md para Claude y Go."),
    ("2  Comprobar las cuotas","Lee la ventana con menos capacidad de cada cliente. No inicia encargos.","Una cuota desconocida deja la cuenta en pausa. Si todos están en pausa revisa el acceso antes de seguir."),
    ("3  Preparar la base local","Confirma las decisiones del proyecto y guarda tu trabajo en Git. Abre una rama local para el lote.","Revisa los archivos antes de aceptar. Si ya estás en una rama de trabajo seguirá en esa rama."),
    ("4  Pedir borradores","Las IA redactan requisitos, diseño, pasos y pruebas pendientes a partir del plan. Usan tu cuota.","Revisa después el lote. Una IA no puede autorizar sus propias propuestas."),
    ("5  Aprobar el lote","Lee todas las especificaciones y aprueba juntas las que aceptes. Este permiso no envía solicitudes.","Comprueba archivos y dependencias. Introduce la frase solo si estás de acuerdo. Guarda el cambio en Git."),
    ("6  Ver reparto previsto","Muestra los encargos que pueden avanzar ahora. Consulta los scripts del proyecto sin iniciar una IA.","Si hay bloqueos, revisa las cuotas, los archivos compartidos y las dependencias."),
    ("7  Iniciar en paralelo","Hasta cuatro clientes trabajan en sus propias copias. Cada cambio necesita otro revisor y pruebas locales.","Consulta las tareas aquí. Usa p para pausar o s para detener los clientes. No se publica en GitHub."),
    ("Ver progreso en vivo","Abre el monitor de este proyecto. No consume cuota.","Si ya iniciaste el equipo en otra terminal, puedes pausarlo aquí."),
    ("Reanudar","Vuelve a comprobar permisos y cuotas. Continúa una pausa sin repetir envíos inciertos.","Si se interrumpió un envío, inspecciona la copia antes de liberar la reserva."),
    ("Cambiar prioridad","Elige una tarea por nombre y una prioridad entre 0 y 3. El cambio se aplica al próximo reparto.","0 es urgente, 3 puede esperar. Se respetan las dependencias y los permisos."),
    ("Revisar una interrupción","Muestra el directorio conservado y el último estado. No inicia clientes.","Revisa Git, la copia y el consumo antes de liberar la reserva. La copia se conserva."),
    ("Volver","Cierra este menú.","El estado se guarda fuera del proyecto."),
];

pub fn hub(p: &Project) -> Result<i32> {
    loop {
        let s = state::load(p)?;
        let at = if !s["work"].as_object().unwrap().is_empty() {
            if s["phase"] == "paused" {
                if s["work"]
                    .as_object()
                    .unwrap()
                    .values()
                    .any(|w| matches!(w["state"].as_str(), Some("interrupted" | "manual")))
                {
                    10
                } else {
                    8
                }
            } else {
                7
            }
        } else if state::policy(p).is_err() {
            0
        } else if !roadmap::ready(p)
            || roadmap::ready_to_draft(p).is_err()
            || trees::baseline(p).is_err()
        {
            2
        } else if p.board()?.iter().any(|r| {
            r["status"] == "pending"
                && r["name"]
                    .as_str()
                    .and_then(|n| team::id(n).ok())
                    .is_some_and(|id| {
                        !p.root
                            .join("specs")
                            .join(id)
                            .join("requirements.md")
                            .is_file()
                    })
        }) {
            3
        } else if p.board()?.iter().any(|r| {
            r["status"] != "done"
                && !roadmap::covered(p, r["name"].as_str().unwrap_or("")).unwrap_or(false)
        }) {
            4
        } else if s["phase"] == "paused" {
            8
        } else {
            5
        };
        let order = (0..ITEMS.len()).collect::<Vec<_>>();
        let labels = order
            .iter()
            .map(|i| {
                if *i == at {
                    format!("{}  ‹ sugerido", ITEMS[*i].0)
                } else {
                    ITEMS[*i].0.into()
                }
            })
            .collect::<Vec<_>>();
        let hints = order
            .iter()
            .map(|i| (ITEMS[*i].1, ITEMS[*i].2))
            .collect::<Vec<_>>();
        let Some(index) = home::choose_from("Trabajo en paralelo", &labels, &hints, at)? else {
            return Ok(0);
        };
        let n = order[index];
        if n == ITEMS.len() - 1 {
            return Ok(0);
        }
        let result = (|| -> Result<()> {
            match n {
                0 => setup(p, Setup::default())?,
                1 => quotas(&readings(p)?),
                2 => {
                    if !roadmap::ready(p) || (p.kind == Kind::Roblox && !roadmap::approved(p)) {
                        roadmap::wizard(p)?;
                    }
                    checkpoint(p, true)?;
                }
                3 | 6 | 8 => launch(
                    p,
                    match n {
                        3 => "draft",
                        6 => "run",
                        _ => "resume",
                    },
                )?,
                4 => {
                    if approve(p, &[])? && checkpoint(p, false)? == 0 && trees::baseline(p).is_ok()
                    {
                        let batch = plan(p, false, 4, &readings(p)?, &s["work"])?;
                        preview(&batch.report);
                        if !batch.picks.is_empty() {
                            launch(p, "run")?;
                        }
                    }
                }
                5 => preview(&plan(p, false, 4, &readings(p)?, &s["work"])?.report),
                7 => {
                    watch(p, None)?;
                }
                9 => {
                    let id = assistant::input("Nombre de la tarea")?;
                    let level = assistant::input("Prioridad de 0 a 3")?.parse::<u8>()?;
                    ensure!(level <= 3, "Usa 0, 1, 2 o 3");
                    priority(p, &id, level)?;
                }
                10 => {
                    status(p, &s);
                    let id = assistant::input("Nombre de la tarea que quieres revisar")?;
                    let id = team::id(&id)?;
                    let dir = state::work_path(&state::dir(p)?, &s["work"][id])?;
                    println!(
                        "Inspecciona esta copia antes de continuar · {}",
                        dir.display()
                    );
                    if install::confirm("¿Comprobaste que no hay procesos activos ni cambios por rescatar, y quieres liberar esta reserva?")?{
                        state::recover(p,id,true)?;
                    }
                }
                _ => unreachable!(),
            }
            Ok(())
        })();
        if let Err(e) = result {
            println!("Paso pendiente · {e:#}");
        }
        assistant::pause()?;
    }
}
fn launch(p: &Project, mode: &str) -> Result<()> {
    state::policy(p)?;
    if !install::confirm("¿Enviar trabajo a tus cuentas con cuota incluida y guardar commits en esta carpeta de confianza?")?{return Ok(())}
    let mut cmd = Command::new(std::env::current_exe()?);
    project::local(&mut cmd)
        .arg("-C")
        .arg(&p.root)
        .args(["--kind", p.kind.label()]);
    if let Some(power) = p.power {
        cmd.arg("--power")
            .arg(power.to_possible_value().unwrap().get_name());
    }
    if let Some(key) = std::env::var_os("HARNESS_GO_USAGE_KEY") {
        cmd.env("HARNESS_GO_USAGE_KEY", key);
    }
    let mut file = tempfile::tempfile()?;
    let child = cmd
        .args(["auto", mode, "--yes"])
        .stdin(Stdio::null())
        .stderr(file.try_clone()?)
        .stdout(Stdio::null())
        .spawn()?;
    let code = watch(p, Some(child))?;
    if code != 0 {
        file.seek(std::io::SeekFrom::End(
            -(file.metadata()?.len().min(2000) as i64),
        ))?;
        let mut bytes = vec![];
        file.take(2000).read_to_end(&mut bytes)?;
        for line in String::from_utf8_lossy(&bytes).lines() {
            println!("{}", project::clean(line));
        }
    }
    status(p, &state::load(p)?);
    Ok(())
}
fn label(phase: &Value) -> &str {
    match phase.as_str().unwrap_or_default() {
        "working" => "programando",
        "submitted" => "propuesta lista",
        "reserved" => "reservada",
        "waiting" => "esperando",
        "reviewing" => "en revisión",
        "accepted" => "revisada",
        "repair" => "por corregir",
        "repairing" => "corrigiendo",
        "manual" => "cierre manual",
        "integrating" => "verificando",
        "integrated" => "integrada",
        "interrupted" => "interrumpida",
        "running" => "planificando",
        "paused" => "en pausa",
        "verifying" => "pruebas finales",
        "approval" => "aprobar lote",
        "error" => "requiere atención",
        "done" => "completado",
        _ => "sin iniciar",
    }
}
fn measure(q: &Value) -> String {
    let now = journal::now().unwrap_or(u64::MAX);
    if q["expires"].as_u64().is_some_and(|t| t <= now)
        || q["observed"]
            .as_u64()
            .is_some_and(|t| now.saturating_sub(t) > 300)
    {
        return "actualizar".into();
    }
    match schedule::left(q) {
        Some(n) => format!("{n:.0} %"),
        None if q.is_null() => "sin activar".into(),
        None => "en pausa".into(),
    }
}
pub fn quotas(q: &Value) {
    println!("Cuota incluida · ventana más restrictiva");
    for name in providers::IDS {
        let row = &q[name];
        let info = if let Some(reset) = row["reset"].as_u64() {
            let m = reset
                .saturating_sub(journal::now().unwrap_or_default())
                .div_ceil(60);
            format!("Reinicio en {} h {} min", m / 60, m % 60)
        } else {
            row["reason"]
                .as_str()
                .map(project::clean)
                .unwrap_or_default()
        };
        println!("  {name:<10} {:>11}   {info}", measure(row));
    }
}
pub fn preview(s: &Value) {
    quotas(&s["quotas"]);
    println!(
        "\n{} pendientes · {} plazas · sin iniciar IA",
        s["remaining"], s["capacity"]
    );
    if let Some(reasons) = s["reasons"].as_array() {
        for reason in reasons.iter().filter_map(Value::as_str) {
            println!("  {reason}");
        }
    }
    if let Some(rows) = s["assignments"].as_array() {
        for a in rows {
            println!(
                "  P{}  {:<11} {} · mínimo {} %",
                a["priority"],
                a["agent"].as_str().unwrap_or("?"),
                a["task"],
                a["minimum"]
            );
        }
    }
    if let Some(blocks) = s["blocked"].as_object() {
        for (id, why) in blocks {
            println!(
                "  {} · {}",
                project::clean(id),
                project::clean(why.as_str().unwrap_or_default())
            );
        }
    }
}
fn headline(s: &Value) -> String {
    format!(
        "{}  ·  {} listas  ·  {} borradores  ·  {} solicitudes",
        label(&s["phase"]),
        s["completed"],
        s["drafts"],
        s["calls"]
    )
}
fn work(s: &Value) -> Vec<String> {
    let mut lines = vec![];
    if let Some(jobs) = s["work"].as_object() {
        for (name, t) in jobs {
            let owner = if t["state"] == "reviewing" {
                &t["reviewer"]
            } else {
                &t["agent"]
            };
            lines.push(project::clean(&format!(
                "{:<11} {:<17} {name}",
                owner.as_str().unwrap_or("?"),
                label(&t["state"])
            )));
        }
    }
    lines
}
pub fn status(_p: &Project, s: &Value) {
    println!("Trabajo en paralelo · {}", headline(s));
    for l in work(s) {
        println!("  {l}");
    }
    if let Some(events) = s["events"].as_array() {
        for e in events.iter().skip(events.len().saturating_sub(5)) {
            println!("  {}", project::clean(e["message"].as_str().unwrap_or("")));
        }
    }
    println!("Usa harness auto watch para seguir el trabajo o harness auto quota para actualizar las lecturas.");
}
fn draw(f: &mut Frame, s: &Value, tip: &str) {
    let cyan = Color::Rgb(73, 222, 196);
    let blue = Color::Rgb(145, 189, 255);
    let pale = Color::Rgb(220, 233, 249);
    let base = Color::Rgb(11, 20, 35);
    let block = |title: &str| {
        Block::bordered()
            .border_type(BorderType::Rounded)
            .title(format!(" {title} "))
            .border_style(Style::new().fg(blue))
    };
    let area = f.area();
    f.render_widget(Block::default().bg(base).fg(pale), area);
    let [head, stats, middle, log, foot] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Length(1),
        Constraint::Length(if area.width >= 72 { 6 } else { 11 }),
        Constraint::Min(1),
        Constraint::Length(2),
    ])
    .margin(1)
    .areas(area);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" HARNESS ", Style::new().bg(cyan).fg(base).bold()),
            Span::raw(format!("  {}", headline(s))),
        ]))
        .wrap(Wrap { trim: true }),
        head,
    );
    let r = &s["resources"];
    let mem = r["ram_available_mib"]
        .as_u64()
        .or_else(|| r["available_mib"].as_u64())
        .map_or("—".into(), |v| v.to_string());
    let cpu = r["cpu_pct"]
        .as_f64()
        .map_or("—".into(), |v| format!("{v:.0} %"));
    let slots = s["capacity"].as_u64().unwrap_or_default();
    f.render_widget(
        Paragraph::new(format!(
            "Ronda {}  ·  {slots} plazas  ·  CPU {cpu}  ·  RAM libre {mem} MiB",
            s["round"]
        ))
        .fg(blue),
        stats,
    );
    let [left, right] = if area.width >= 72 {
        Layout::horizontal([Constraint::Length(29), Constraint::Min(12)])
            .spacing(1)
            .areas(middle)
    } else {
        Layout::vertical([Constraint::Length(6), Constraint::Min(1)]).areas(middle)
    };
    let agents = providers::IDS
        .iter()
        .map(|id| {
            let q = &s["quotas"][id];
            let ok = schedule::left(q).is_some_and(|n| n >= schedule::FLOOR);
            Line::styled(
                format!(" {id:<11} {:>11}", measure(q)),
                Style::new().fg(if ok { cyan } else { Color::Yellow }),
            )
        })
        .collect::<Vec<_>>();
    f.render_widget(
        Paragraph::new(agents).block(block("Última cuota leída")),
        left,
    );
    let mut list = work(s);
    if list.is_empty() {
        list.push("Sin tareas activas".into())
    }
    f.render_widget(
        Paragraph::new(list.join("\n")).block(block("Cliente · etapa · tarea")),
        right,
    );
    let history = s["events"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .take(12)
        .map(|e| Line::raw(project::clean(e["message"].as_str().unwrap_or(""))))
        .collect::<Vec<_>>();
    f.render_widget(
        Paragraph::new(history)
            .wrap(Wrap { trim: true })
            .block(block("Lo más reciente")),
        log,
    );
    f.render_widget(Paragraph::new(tip).fg(cyan).wrap(Wrap { trim: true }), foot);
}
pub fn watch(p: &Project, mut child: Option<Child>) -> Result<i32> {
    ensure!(
        home::tty(),
        "Usa auto status para consultar desde una terminal sin interfaz"
    );
    let mut term = match ratatui::try_init() {
        Ok(t) => t,
        Err(e) => {
            if let Some(mut c) = child {
                let _ = signal(p, true);
                let _ = c.wait();
            }
            return Err(e.into());
        }
    };
    let result = (|| -> Result<i32> {
        let mut tip = if child.is_some() {
            "p  Pausar    s  Detener    El panel sigue abierto hasta terminar"
        } else {
            "p  Pausar    s  Detener    q  Volver"
        };
        loop {
            if let Some(c) = &mut child {
                if let Some(exit) = c.try_wait()? {
                    return Ok(exit.code().unwrap_or(130));
                }
            }
            let s = state::load(p)?;
            term.draw(|f| draw(f, &s, tip))?;
            if event::poll(Duration::from_millis(500))? {
                if let Event::Key(k) = event::read()? {
                    if k.kind == KeyEventKind::Release {
                        continue;
                    }
                    match k.code {
                        KeyCode::Char('q') | KeyCode::Esc if child.is_none() => return Ok(0),
                        KeyCode::Char('p') | KeyCode::Char('q') | KeyCode::Esc => {
                            state::put(&state::dir(p)?.join("pause"), &json!(true))?;
                            tip = "Pausa solicitada · Esperando las llamadas activas. s interrumpe";
                        }
                        KeyCode::Char('s') => {
                            state::put(&state::dir(p)?.join("stop"), &json!(true))?;
                            tip = "Detención solicitada · Se conservarán las copias";
                        }
                        KeyCode::Char('c')
                            if k.modifiers.contains(KeyModifiers::CONTROL) && child.is_none() =>
                        {
                            return Ok(0)
                        }
                        _ => {}
                    }
                }
            }
        }
    })();
    ratatui::restore();
    if result.is_err() {
        if let Some(mut c) = child {
            let _ = signal(p, true);
            let _ = c.wait();
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tiny_and_wide_panels_render() -> Result<()> {
        for (width, height) in [(22, 9), (55, 24), (95, 28)] {
            let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height))?;
            let s = json!({"phase":"running","work":{"buscar":{"agent":"codex","state":"submitted"}},"quotas":{"codex":{"remaining":64}}});
            t.draw(|f| draw(f, &s, "Pausa"))?;
            if width > 80 {
                let dump = format!("{:?}", t.backend().buffer());
                assert!(dump.contains("buscar") && dump.contains("64 %"));
            }
        }
        assert_eq!(measure(&json!({"remaining":85,"expires":1})), "actualizar");
        Ok(())
    }
}
