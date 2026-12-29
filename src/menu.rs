use crate::project::Kind;

pub type Entry = (&'static str, &'static [&'static str]);

pub fn entries(kind: Kind) -> Vec<Entry> {
    let mut sections: Vec<Entry> = vec![("Estado nativo", &["status"])];
    match kind {
        Kind::Sdd => {
            sections.push(("Contexto del proyecto", &["context"]));
            sections.push(("Diagnóstico de agentes", &["team", "doctor"]));
            sections.push(("Plan y dependencias", &["team", "plan"]));
            sections.push(("Estado de Herdr", &["team", "status"]));
            sections.push(("Preparar equipo", &["team", "propose"]));
            sections.push(("Recursos compartidos", &["resources"]));
            sections.push(("Rigor y controles", &["profile"]));
            sections.push(("Inventario de copias", &["team", "inventory"]));
            sections.push(("Catálogo de skills", &["skills", "list"]));
            sections.push(("Auditar contexto", &["skills", "audit"]));
            sections.push(("Verificar skills", &["skills", "verify"]));
            sections.push(("Revisar copias", &["skills", "sync-clients", "--check"]));
            sections.push(("Cuotas declaradas", &["team", "quota"]));
            sections.push(("Estado de OmniRoute", &["omniroute"]));
            sections.push(("Diagnóstico completo", &["doctor"]));
            sections.push(("Comprobar entrega", &["check", "--delivery"]));
            sections.push(("Verificación completa", &["check", "--fresh"]));
            sections.push(("Informe de pruebas", &["report"]));
            sections.push(("Rama de trabajo", &["branch"]));
            sections.push(("Integrar localmente", &["publish"]));
            sections.push((
                "Vista previa de limpieza",
                &["team", "cleanup", "--dry-run"],
            ));
            sections.push(("Activar hooks Git", &["hooks"]));
            sections.push(("Configurar pruebas", &["setup"]));
            sections.push(("Calidad · eco", &["profile", "eco"]));
            sections.push(("Calidad · lite", &["profile", "lite"]));
            sections.push(("Calidad · standard", &["profile", "standard"]));
            sections.push(("Calidad · full", &["profile", "full"]));
        }
        Kind::Roblox => {
            sections.push(("Revisar diseño", &["plan", "check"]));
            sections.push(("Diagnóstico de agentes", &["crew", "doctor"]));
            sections.push(("Simular reparto", &["crew", "start"]));
            sections.push(("Reservas de Herdr", &["crew", "status"]));
            sections.push(("Cola y bloqueos", &["queue", "show"]));
            sections.push(("Rendimiento", &["perf", "status"]));
            sections.push(("Medición anterior", &["perf", "report"]));
            sections.push(("Catálogo de guías", &["skills", "--list", "--offline"]));
            sections.push(("Auditar guías", &["skills", "--audit", "--offline"]));
            sections.push(("Cuotas del equipo", &["team", "quota", "--json"]));
            sections.push(("Presupuesto externo", &["budget", "status"]));
            sections.push(("Estado MCP", &["mcp", "status"]));
            sections.push((
                "Diagnóstico completo",
                &["doctor", "--profile", "all", "--json"],
            ));
            sections.push(("Comprobación rápida", &["quick", "--json"]));
            sections.push(("Verificación completa", &["verify"]));
            sections.push(("Compilar juego", &["build"]));
            sections.push(("Generar panel HTML", &["panel", "--html"]));
            sections.push(("Preparar herramientas", &["setup"]));
            sections.push(("Consumo · automático", &["perf", "set", "auto"]));
            sections.push(("Consumo · mínimo", &["perf", "set", "ultraeco"]));
            sections.push(("Consumo · eco", &["perf", "set", "eco"]));
            sections.push(("Consumo · equilibrado", &["perf", "set", "balanceado"]));
            sections.push(("Consumo · rendimiento", &["perf", "set", "rendimiento"]));
            sections.push((
                "Comparar arenas",
                &["gamekit", "compare", "--seed", "42", "--units", "4"],
            ));
        }
    }
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_excludes_paid_routes_and_approval_overrides() {
        for kind in [Kind::Sdd, Kind::Roblox] {
            for (_, args) in entries(kind) {
                assert!(!args.contains(&"--execute"));
                assert!(!args.contains(&"--authorized"));
                assert!(!args.contains(&"run"));
            }
        }
    }
}
