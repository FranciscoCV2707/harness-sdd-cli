//! Only the parent changes the journal, the checkout or the integration branch.
//! Finish one wave before validating the next so dependencies use tested commits.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    path::PathBuf,
    process::{Command, Stdio},
};
use worker::{Call, Outcome};

fn token() -> Result<String> {
    let mut bytes = [0; 10];
    getrandom::fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("No se pudo crear la copia temporal"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
fn inc(n: &mut Value) {
    *n = json!(n.as_u64().unwrap_or_default().saturating_add(1))
}
fn digest(diff: &str) -> String {
    format!("{:x}", Sha256::digest(diff.as_bytes()))
}

struct Session<'a> {
    p: &'a Project,
    root: PathBuf,
    s: Value,
    opt: Run,
    draft: bool,
}
impl Session<'_> {
    fn save(&mut self, phase: &str, msg: &str) -> Result<()> {
        state::persist(&self.root, &mut self.s, phase, msg)
    }
    fn paused(&self) -> bool {
        ["stop", "pause"]
            .iter()
            .any(|k| self.root.join(k).try_exists().unwrap_or(true))
    }
    fn ids(&self) -> Vec<String> {
        self.s["work"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect()
    }
    fn transition(&mut self, id: &str, phase: &str, msg: &str) -> Result<()> {
        self.s["work"][id]["state"] = json!(phase);
        self.save(phase, &format!("{id} · {msg}"))
    }
    fn safe(&self) -> Result<()> {
        policy_check(self.p)?;
        roadmap::ready_to_draft(self.p)?;
        ensure!(
            self.s["branch"] == trees::branch(self.p)?,
            "Vuelve a la rama inicial para continuar"
        );
        Ok(())
    }
    fn check(&self, id: &str) -> Result<(Task, String, PathBuf)> {
        self.safe()?;
        team::id(id)?;
        let w = &self.s["work"][id];
        let base = w["base"].as_str().context("Falta revisión base")?;
        let dir = state::work_path(&self.root, w)?;
        let row = self
            .p
            .board()?
            .into_iter()
            .find(|r| r["name"] == id)
            .context("Tarea eliminada")?;
        let files = scope_files(self.p, id, &row, self.draft)?;
        ensure!(json!(&files) == w["files"], "Cambió el alcance");
        if self.draft {
            ensure!(
                w["mode"] == "spec" && row["status"] == "pending",
                "Cambió el borrador"
            );
        } else {
            ensure!(
                w["mode"] == "implement" && w["scope"] == roadmap::scope(self.p, id)?,
                "Cambió la autorización"
            );
            roadmap::authorized(self.p, id)?;
        }
        let t = Task {
            id: id.into(),
            files,
            mode: w["mode"].as_str().unwrap().into(),
            preferred: String::new(),
            small: w["minimum"] == schedule::FLOOR,
            priority: w["priority"].as_u64().unwrap_or(3).min(3) as u8,
        };
        Ok((t, base.into(), dir))
    }
    fn diff(&self, id: &str) -> Result<String> {
        let (t, base, dir) = self.check(id)?;
        let read = if self.draft {
            trees::review_draft
        } else {
            trees::review
        };
        let patch = read(self.p, &dir, &base, &t.files)?;
        if self.draft {
            for path in &t.files {
                let meta = dir
                    .join(path)
                    .symlink_metadata()
                    .context("Borrador incompleto. Se necesitan los cuatro documentos")?;
                ensure!(
                    meta.is_file() && meta.len() > 0 && !self.p.root.join(path).try_exists()?,
                    "Borrador parcial o existente en {path}"
                );
            }
        }
        if let Some(hash) = self.s["work"][id]["digest"].as_str() {
            ensure!(
                hash == digest(&patch),
                "El cambio ya no coincide con la revisión"
            );
        }
        Ok(patch)
    }
    fn forget(&mut self, id: &str, msg: &str) -> Result<()> {
        let dir = state::work_path(&self.root, &self.s["work"][id])?;
        self.s["work"].as_object_mut().unwrap().remove(id);
        self.save("running", &format!("{id} · {msg}"))?;
        if trees::remove(self.p, &dir).is_err() {
            self.save("running", &format!("Copia conservada en {}", dir.display()))?;
        }
        Ok(())
    }
    fn submitted(&mut self, id: &str) -> Result<()> {
        let diff = self.diff(id)?;
        self.s["work"][id]["digest"] = json!(digest(&diff));
        self.transition(
            id,
            if self.draft { "accepted" } else { "submitted" },
            "Propuesta recibida. Archivos comprobados",
        )
    }
    fn reserve(&mut self, pick: &Pick, base: &str) -> Result<PathBuf> {
        let id = &pick.task.id;
        let mut w = pick.info();
        if !self.draft {
            roadmap::authorized(self.p, id)?;
            w["scope"] = json!(roadmap::scope(self.p, id)?);
        }
        let tree = token()?;
        let path = self.root.join(&tree);
        trees::create(self.p, &path, base)?;
        w["tree"] = json!(tree);
        w["base"] = json!(base);
        self.s["work"][id] = w;
        self.transition(
            id,
            "reserved",
            &format!("Copia preparada para {}", pick.agent),
        )?;
        Ok(path)
    }
    fn wave(&mut self, picks: Vec<Pick>) -> Result<()> {
        self.safe()?;
        let base = trees::baseline(self.p)?;
        let mut prepared = vec![];
        for pick in picks {
            if self.paused() {
                break;
            }
            let id = &pick.task.id;
            let dir = self.reserve(&pick, &base)?;
            match Call::prepare(
                self.p,
                &pick.task,
                &pick.agent,
                &dir,
                false,
                false,
                &self.opt,
            ) {
                Ok(c) => prepared.push((id.to_string(), c)),
                Err(e) => {
                    self.forget(id, &format!("Sin envío · {e}"))?;
                    self.s["quotas"][&pick.agent] = json!({"reason":e.to_string()});
                }
            }
        }
        if prepared.is_empty() {
            ensure!(
                self.paused(),
                "Ninguna cuenta mantuvo su cuota y acceso. Consulta auto quota"
            );
            return Ok(());
        }
        ensure!(
            trees::baseline(self.p)? == base,
            "El proyecto cambió antes de iniciar el lote"
        );
        for (id, _) in &prepared {
            self.check(id)?;
            self.s["work"][id]["state"] = json!("working");
            inc(&mut self.s["calls"]);
        }
        self.save(
            "working",
            &format!("Iniciando {} tareas en paralelo", prepared.len()),
        )?;
        let p = self.p;
        let results = std::thread::scope(|scope| {
            let jobs: Vec<_> = prepared
                .into_iter()
                .map(|(id, call)| (id, scope.spawn(move || call.execute(p))))
                .collect();
            jobs.into_iter()
                .map(|(id, j)| {
                    (
                        id,
                        j.join()
                            .unwrap_or_else(|_| Outcome::Failed("Proceso interrumpido".into())),
                    )
                })
                .collect::<Vec<_>>()
        });
        for (id, result) in results {
            let outcome = match result {
                Outcome::Changed => self.submitted(&id),
                Outcome::Limited => {
                    let w = &self.s["work"][&id];
                    let dir = state::work_path(&self.root, w)?;
                    if trees::empty(p, &dir, &base)? {
                        self.forget(&id, "Cuota agotada sin cambios. Volverá al reparto")?;
                        continue;
                    }
                    Err(anyhow::anyhow!("Cuota agotada con cambios parciales"))
                }
                Outcome::Failed(reason) => Err(anyhow::anyhow!(reason)),
                _ => Err(anyhow::anyhow!("Respuesta inesperada")),
            };
            if let Err(e) = outcome {
                self.transition(
                    &id,
                    "interrupted",
                    &format!("{e}. Revisa auto recover {id}"),
                )?;
            }
        }
        Ok(())
    }
    // A second identity must audit the exact diff. A single repair is allowed.
    fn next_call(&mut self, id: &str, repair: bool) -> Result<bool> {
        let (t, _, dir) = self.check(id)?;
        let patch = self.diff(id)?;
        let q = readings(self.p)?;
        self.s["quotas"] = q.clone();
        let author = self.s["work"][id]["agent"].clone();
        let mut candidates =
            schedule::eligible_agents(&q, if repair { t.cost() } else { schedule::FLOOR });
        let pref = roles::preferences(self.p)?;
        let preferred = if pref["review"] == "antigravity" {
            json!("agy")
        } else {
            pref["review"].clone()
        };
        if !repair {
            candidates.sort_by_key(|(v, _)| preferred != *v);
        }
        let Some((name, _)) = candidates.into_iter().find(|(a, _)| author != *a) else {
            self.save(
                "waiting",
                &format!("{id} · Falta otra cuenta con cuota suficiente"),
            )?;
            return Ok(false);
        };
        if self.paused() {
            return Ok(false);
        }
        let call = Call::prepare(self.p, &t, &name, &dir, !repair, repair, &self.opt)?;
        inc(&mut self.s["calls"]);
        if repair {
            self.s["work"][id]["repaired"] = json!(true);
            self.s["work"][id]["agent"] = json!(name);
            self.transition(id, "repairing", &format!("Corrección única por {name}"))?;
        } else {
            self.s["work"][id]["reviewer"] = json!(name);
            self.transition(
                id,
                "reviewing",
                &format!("Revisión independiente por {name}"),
            )?;
        }
        let result = call.execute(self.p);
        if !repair {
            ensure!(patch == self.diff(id)?, "El revisor cambió la propuesta");
        }
        match result {
            Outcome::Changed if repair => {
                self.s["work"][id]["digest"] = Value::Null;
                self.submitted(id)?;
            }
            Outcome::Approved if !repair => self.transition(id, "accepted", "Revisión aprobada")?,
            Outcome::Rejected if self.s["work"][id]["repaired"] != true => {
                self.transition(id, "repair", "El revisor pide cambios")?
            }
            Outcome::Limited if !repair => {
                self.transition(id, "submitted", "El revisor agotó su cuota")?;
                return Ok(false);
            }
            Outcome::Failed(reason) => bail!("{reason}"),
            _ => bail!("Propuesta sin aprobación después de la corrección"),
        }
        Ok(true)
    }
    fn land(&mut self, id: &str) -> Result<()> {
        let (task, base, dir) = self.check(id)?;
        let patch = self.diff(id)?;
        ensure!(
            self.s["work"][id]["digest"] == digest(&patch),
            "Falta la huella de la propuesta"
        );
        if !self.draft {
            let w = &self.s["work"][id];
            ensure!(
                w["agent"] != w["reviewer"] && w["reviewer"].is_string(),
                "Falta revisión independiente"
            );
        }
        self.transition(
            id,
            "integrating",
            if self.draft {
                "Guardando borrador"
            } else {
                "Verificando el candidato antes de integrar"
            },
        )?;
        let f = if self.draft {
            trees::integrate_draft
        } else {
            trees::integrate
        };
        let head = match f(self.p, &dir, &base, &task.files, &patch) {
            Err(e) if trees::test_failure(&e) && self.s["work"][id]["repaired"] != true => {
                return self.transition(
                    id,
                    "repair",
                    "Fallaron las pruebas. Se permite una corrección",
                )
            }
            result => result?,
        };
        self.s["work"][id]["commit"] = json!(head);
        self.transition(id, "integrated", &format!("Integrada en {head}"))?;
        if self.draft {
            inc(&mut self.s["drafts"]);
            self.forget(id, "Borrador listo para aprobación humana")
        } else {
            roadmap::complete(self.p, id)?;
            let receipt = trees::commit_board(self.p, id)?;
            inc(&mut self.s["completed"]);
            self.forget(id, &format!("Terminada y verificada · {receipt}"))
        }
    }
    fn finish(&mut self, id: &str) -> Result<()> {
        while !self.paused() {
            match self.s["work"][id]["state"].as_str() {
                Some("accepted") => self.land(id)?,
                Some("submitted") => {
                    if !self.next_call(id, false)? {
                        break;
                    }
                }
                Some("repair") => {
                    if !self.next_call(id, true)? {
                        break;
                    }
                }
                _ => break,
            }
        }
        Ok(())
    }
    fn wait(&mut self) -> Result<bool> {
        if self.opt.wait == 0 {
            return Ok(false);
        }
        let seconds = self.opt.wait.min(60);
        self.opt.wait -= seconds;
        self.save(
            "waiting",
            &format!("Esperando cuota o recursos · {seconds} s"),
        )?;
        for _ in 0..seconds {
            if self.paused() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        Ok(true)
    }
    fn pause(&mut self, message: &str) -> Result<i32> {
        self.save("paused", message)?;
        Ok(3)
    }
    fn dispatch(&mut self) -> Result<i32> {
        self.save("running", "Revisando trabajo pendiente y cuotas")?;
        let mut rounds = 0;
        loop {
            for id in self.ids() {
                if let Err(e) = self.finish(&id) {
                    let phase = if self.s["work"][&id]["commit"].is_string() {
                        "manual"
                    } else {
                        "interrupted"
                    };
                    self.transition(&id, phase, &format!("{e}. Revisa auto recover {id}"))?;
                }
            }
            if self.paused() {
                return self.pause("Pausa solicitada. Usa auto status y auto resume");
            }
            if !self.ids().is_empty() {
                if self.ids().iter().all(|id| {
                    matches!(
                        self.s["work"][id]["state"].as_str(),
                        Some("submitted" | "repair")
                    )
                }) {
                    if self.wait()? {
                        continue;
                    }
                    return self
                        .pause("Falta cuota para revisar o corregir. Reanuda con auto resume");
                }
                return self.pause(
                    "Hay copias pendientes de revisión. Consulta auto status y auto recover",
                );
            }
            self.safe()?;
            let q = readings(self.p)?;
            let batch = plan(
                self.p,
                self.draft,
                self.opt.workers.into(),
                &q,
                &self.s["work"],
            )?;
            for k in ["resources", "quotas", "remaining", "capacity", "blocked"] {
                self.s[k] = batch.report[k].clone();
            }
            if batch.report["remaining"] == 0 {
                self.save("verifying", "Comprobación final del proyecto")?;
                let mut cmd = Command::new(std::env::current_exe()?);
                project::local(&mut cmd)
                    .current_dir(project::native(&self.p.root))
                    .args([
                        "--kind",
                        self.p.kind.label(),
                        "supervise",
                        "verify",
                        "--timeout",
                        "1200",
                    ])
                    .stdin(Stdio::null());
                ensure!(
                    project::execute(&mut cmd)? == 0,
                    "Falló la verificación final"
                );
                self.save("done", "Tablero completo. Verificación final correcta")?;
                return Ok(0);
            }
            if self.draft && batch.report["eligible"] == 0 {
                self.save(
                    "approval",
                    "Revisa las especificaciones y usa harness auto approve",
                )?;
                return Ok(0);
            }
            if rounds >= self.opt.rounds {
                return self.pause("Límite de rondas alcanzado. Reanuda con auto resume");
            }
            if batch.picks.is_empty() {
                if batch.report["eligible"] != 0 && self.wait()? {
                    continue;
                }
                panel::preview(&batch.report);
                return self
                    .pause("Sin trabajo ejecutable. Consulta auto status, auto plan o auto quota");
            }
            rounds += 1;
            inc(&mut self.s["round"]);
            self.wave(batch.picks)?;
        }
    }
}

pub fn run(p: &Project, opt: Run, mode: &str) -> Result<i32> {
    let root = state::dir(p)?;
    let _guard = state::lock(&root.join("run.lock"))?;
    let journal = journal::Journal::open(p)?;
    ensure!(
        journal.data["starts"]
            .as_object()
            .unwrap()
            .values()
            .all(|v| v["state"] == "submitted"),
        "Revisa los envíos anteriores con harness history"
    );
    policy_check(p)?;
    state::policy(p)?;
    let mut s = state::load(p)?;
    let branch = trees::branch(p)?;
    ensure!(
        !matches!(branch.as_str(), "refs/heads/main" | "refs/heads/master"),
        "Usa una rama de trabajo. Abre harness auto checkpoint"
    );
    let resume = mode == "resume";
    let draft = mode == "draft" || (resume && s["draft"] == true);
    let pending = !s["work"].as_object().unwrap().is_empty();
    ensure!(
        !pending || (resume && s["branch"] == branch),
        "Hay copias pendientes. Vuelve a la rama inicial y usa auto resume o auto recover"
    );
    if !opt.yes&&!install::confirm("¿Iniciar clientes en este proyecto de confianza, consumir cuota incluida y crear commits locales?")?{return Ok(0)}
    for name in ["pause", "stop"] {
        let file = root.join(name);
        if file.try_exists()? {
            ensure!(resume, "Hay una pausa solicitada. Usa auto resume");
            fs::remove_file(file)?;
        }
    }
    s["draft"] = json!(draft);
    s["branch"] = json!(branch);
    let mut session = Session {
        p,
        root,
        s,
        opt,
        draft,
    };
    let result = session.dispatch();
    if let Err(e) = &result {
        session.save("error", &e.to_string())?;
    }
    result
}
