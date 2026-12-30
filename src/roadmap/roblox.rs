//! Delegate writes to the template's own revision guard, never to a custom
//! replacement for its locks, task IDs or human approvals.
use super::*;
use std::process::Stdio;

pub(super) fn example() -> Value {
    json!({
        "schema":1,"name":"Cosecha al amanecer","genre":"Cooperación",
        "vision":"Dos amigos cultivan semillas que iluminan la plaza al amanecer.",
        "audience":"Parejas que juegan en móvil o PC durante cinco minutos.",
        "loop":"Recoger una semilla, plantarla juntos y contar las flores.",
        "rules":"Tres flores activan el amanecer. Cada semilla se planta una sola vez.",
        "controls":"Botón de acción grande, accesible con toque o teclado.",
        "multiplayer":"Dos plazas. El servidor valida que ambos estén en la parcela.",
        "persistence":"El progreso solo vive en la partida y se descarta al salir.",
        "art":"Flores azules y fondo oscuro con señales de alto contraste.",
        "performance":"Mantener al menos 30 FPS con dos jugadores en la plaza.",
        "scope":"Una plaza y una cosecha breve, sin tienda ni compra de objetos.",
        "completion":"Terminar la cosecha con dos clientes y regresar a la plaza.",
        "risks":"El servidor comprueba cada ID para evitar semillas duplicadas.",
        "features":[{"slug":"plantar-semilla","goal":"Plantar una semilla al pulsar el botón y encender la plaza tras tres flores.","files":["src/server/Game.server.luau"],"depends_on":[],"criteria":[{"accept":"La tercera flor enciende la plaza una sola vez.","test":"Plantar tres semillas con dos clientes, repetir el último evento y verificar una sola transición.","mode":"studio"}]}]
    })
}

fn read_local(p: &Project, file: &str) -> Result<Value> {
    read::parse(&read::bytes(&p.root.join(file))?, file)
}

pub(super) fn state(p: &Project, plan: &Value, digest: &str, count: usize) -> Result<(bool, bool)> {
    let lock_file = "game.plan.lock.json";
    let approval_file = "game.approval.json";
    let has_approval = fs::symlink_metadata(p.root.join(approval_file)).is_ok();
    let current = read_local(p, "game.plan.json")?;
    if !p.root.join(lock_file).try_exists()? {
        ensure!(
            count == 0 && !has_approval,
            "El juego ya tiene tareas o una aprobación sin su plan original. Revisa el proyecto"
        );
        return Ok((false, false));
    }
    let lock = read_local(p, lock_file)?;
    ensure!(
        lock["digest"] == hash(&serde_json::to_vec(&current)?),
        "Hay cambios en game.plan.json. Consérvalos y revisa el diseño antes de importar"
    );
    if &current != plan {
        ensure!(!has_approval,"Ya hay un diseño aprobado. Revisa los cambios con harness python harness.py plan diff PLAN.harness.json antes de hacer una revisión manual");
        let mut expected = current.clone();
        let features = expected["features"]
            .as_array_mut()
            .context("Revisa las tareas originales de game.plan.json")?;
        ensure!(
            features.len() == count,
            "El tablero y el diseño anterior no coinciden"
        );
        features.extend_from_slice(&plan["features"].as_array().unwrap()[count..]);
        ensure!(&expected==plan,"No se reemplazarán decisiones del juego ni se reabrirán tareas. Revisa la propuesta con harness python harness.py plan diff PLAN.harness.json");
        return Ok((false, false));
    }
    ensure!(
        plan["features"].as_array().unwrap().len() == count && lock["digest"] == digest,
        "El tablero de Roblox no coincide con el diseño aplicado"
    );
    let approved = if has_approval {
        let value = read_local(p, approval_file)?;
        value["digest"] == digest
            && value["revision"] == lock["revision"]
            && value["date"].is_string()
    } else {
        false
    };
    Ok((true, approved))
}

fn native(p: &Project, args: &[&str]) -> Result<Vec<u8>> {
    let output = p
        .command()
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("No se pudo iniciar Roblox. Comprueba harness deps")?;
    if !output.status.success() {
        let useful = if output.stderr.is_empty() {
            &output.stdout
        } else {
            &output.stderr
        };
        anyhow::bail!(
            "El harness de Roblox rechazó el cambio · {}",
            project::clean(&String::from_utf8_lossy(useful))
                .chars()
                .take(2000)
                .collect::<String>()
        );
    }
    Ok(output.stdout)
}

pub(super) fn apply(p: &Project, preview: &Preview) -> Result<()> {
    let report = read::parse(&native(p, &["plan", "diff", FILE, "--json"])?, "plan diff")?;
    ensure!(report["digest"]==preview.digest && report["needs_revision"]==false && report["changed"]==json!([]) && report["dependents"]==json!([]) && report["fields"]==json!([]),"Se detectaron cambios o una revisión que requiere intervención manual. No se reabrirán tareas ni se reemplazarán aprobaciones");
    let revision = report["revision"]
        .as_str()
        .context("El harness no devolvió una huella de revisión")?;
    ensure!(
        revision.len() == 64 && revision.bytes().all(|b| b.is_ascii_hexdigit()),
        "Huella de revisión incorrecta"
    );
    let current = Preview::load(p)?;
    ensure!(
        current.original == preview.original && current.plan == preview.plan,
        "Cambió el plan o el tablero durante la revisión"
    );
    // The native writer recomputes this revision under .task-write.lock.
    native(p, &["plan", "apply", FILE, "--revision", revision])?;
    Ok(())
}

pub(super) fn approve(p: &Project, digest: &str) -> Result<()> {
    let current = Preview::load(p)?;
    ensure!(
        current.applied && current.digest == digest && !current.approved,
        "Comprueba la huella del plan antes de aprobar"
    );
    let name = p.root.join("game.approval.json");
    ensure!(
        !name.try_exists()?,
        "Se detectó una aprobación anterior. Revisa su validez antes de reemplazarla manualmente"
    );
    native(p, &["plan", "approve", "--digest", digest])?;
    ensure!(approved(p), "No se confirmó la aprobación del diseño");
    Ok(())
}
