use crate::project::Kind;

pub type Entry = (&'static str, &'static [&'static str]);

pub fn entries(kind: Kind) -> Vec<Entry> {
    let mut sections: Vec<Entry> = vec![("Estado nativo", &["status"])];
    match kind {
        Kind::Sdd => {
            sections.push(("Contexto del proyecto", &["context"]));
            // sdd
        }
        Kind::Roblox => {
            sections.push(("Revisar diseño", &["plan", "check"]));
            // rbx
        }
    }
    sections
}
