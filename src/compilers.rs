//! Project-specific compiler plans. Discovery is completely passive, including
//! for rustup proxies, package managers and Roblox projects.
mod probe;
mod scan;

use crate::{
    install,
    project::{self, Kind, Project},
};
use anyhow::{ensure, Context, Result};
use clap::Args;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    env,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Args, Default)]
pub struct Options {
    /// Instalar lo que falte con WinGet o con el setup del juego de confianza
    #[arg(long, conflicts_with = "json")]
    install: bool,
    /// Confirmar el plan, incluido el setup de Roblox. WinGet aún puede pedir permiso
    #[arg(long, requires = "install")]
    yes: bool,
    /// Ver la detección en JSON, sin instalar ni ejecutar código
    #[arg(long)]
    json: bool,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Kit {
    Base,
    Cpp,
    Cmake,
    Rust,
    Python,
    Node,
    Go,
    Java,
    Dotnet,
    Dotnet8,
    Dotnet9,
    Dotnet10,
    Roblox,
}
impl Kit {
    // Package identities and options cannot be supplied by a checkout.
    fn metadata(self) -> (&'static str, &'static str, Option<&'static str>) {
        match self {
            Self::Base => ("base", "Git, Bash y Python del harness", None),
            Self::Cpp => (
                "cpp",
                if cfg!(windows) {
                    "MSVC x64 y Windows SDK"
                } else {
                    "Compilador nativo C/C++"
                },
                Some("Microsoft.VisualStudio.2022.BuildTools"),
            ),
            Self::Cmake => ("cmake", "CMake", Some("Kitware.CMake")),
            Self::Rust => ("rust", "Rust y Cargo", Some("Rustlang.Rustup")),
            Self::Python => ("python", "Python 3", Some("Python.Python.3.13")),
            Self::Node => ("node", "Node.js LTS", Some("OpenJS.NodeJS.LTS")),
            Self::Go => ("go", "Go", Some("GoLang.Go")),
            Self::Java => ("java", "JDK para Java", Some("Microsoft.OpenJDK.21")),
            Self::Dotnet => ("dotnet", "SDK de .NET", Some("Microsoft.DotNet.SDK.10")),
            Self::Dotnet8 => ("dotnet-8", "SDK de .NET 8", Some("Microsoft.DotNet.SDK.8")),
            Self::Dotnet9 => ("dotnet-9", "SDK de .NET 9", Some("Microsoft.DotNet.SDK.9")),
            Self::Dotnet10 => (
                "dotnet-10",
                "SDK de .NET 10",
                Some("Microsoft.DotNet.SDK.10"),
            ),
            Self::Roblox => (
                "roblox",
                "Rojo, Lune, StyLua, Selene, Luau LSP y tipos de Roblox",
                None,
            ),
        }
    }
    fn winget_args(self) -> Option<Vec<&'static str>> {
        let id = self.metadata().2?;
        let mut args = vec![
            "install",
            "--id",
            id,
            "--exact",
            "--source",
            "winget",
            "--no-upgrade",
        ];
        if self == Self::Cpp {
            args.extend([
                "--override",
                "--wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended",
            ]);
        }
        Some(args)
    }
    fn action(self) -> String {
        match self {
            Self::Base => "harness deps --install".into(),
            Self::Roblox => "harness deps --install --tools".into(),
            _ if cfg!(windows) => format!("WinGet · {}", self.metadata().2.unwrap()),
            _ => format!("Instala {} con el gestor de tu sistema", self.metadata().1),
        }
    }
}

struct Plan {
    root: PathBuf,
    requirements: BTreeMap<Kit, (String, bool)>,
    warnings: Vec<String>,
}

impl Plan {
    fn read(base: &Path) -> Result<Self> {
        let project = Project::find(base, None).ok();
        let root = match &project {
            Some(p) => p.root.clone(),
            None => base
                .canonicalize()
                .context("No se encontró la carpeta del proyecto")?,
        };
        ensure!(root.is_dir(), "Elige una carpeta de proyecto");
        let mut files = BTreeMap::new();
        let mut warnings = vec![];
        if let Some(p) = &project {
            let manifest = match p.kind {
                Kind::Sdd => "init.config.sh",
                Kind::Roblox => {
                    files.insert(Kit::Roblox, "harness.py".to_owned());
                    "harness.py"
                }
            };
            files.insert(Kit::Base, manifest.to_owned());
        }
        scan::manifests(&root, &mut files, &mut warnings)?;
        // Python for the harness is also available to apps via harness python.
        if files.contains_key(&Kit::Base) {
            if let Some(source) = files.remove(&Kit::Python) {
                files.insert(Kit::Base, source);
            }
        }
        let requirements = files
            .into_iter()
            .map(|(kit, file)| (kit, (file, probe::present(kit, &root))))
            .collect();
        Ok(Self {
            root,
            requirements,
            warnings,
        })
    }

    fn has_app(&self) -> bool {
        self.requirements
            .iter()
            .any(|(kit, (file, _))| *kit != Kit::Base || file != "init.config.sh")
    }

    fn missing(&self) -> Vec<Kit> {
        self.requirements
            .iter()
            .filter_map(|(kit, (_, found))| (!found).then_some(*kit))
            .collect()
    }

    fn report(&self) -> Value {
        let requirements = self
            .requirements
            .iter()
            .map(|(&kit, (file, found))| {
                let (id, name, winget) = kit.metadata();
                json!({"id":id,"name":name,"detected_by":file,"installed":found,
                 "winget_id":winget,"winget_args":kit.winget_args(),"action":kit.action()})
            })
            .collect::<Vec<_>>();
        json!({"root":project::native(&self.root),"requirements":requirements,
            "ready":self.has_app() && self.missing().is_empty() && self.warnings.is_empty(),
            "warnings":self.warnings,"os":env::consts::OS})
    }

    fn show(&self) {
        println!(
            "Herramientas de {}",
            project::clean(&project::native(&self.root).display().to_string())
        );
        println!("Revisión local de archivos. No ejecuta el proyecto ni comprueba las versiones.");
        for (&kit, (file, found)) in &self.requirements {
            println!(
                "  {} · {} · {}",
                if *found { "Presente" } else { "Falta" },
                kit.metadata().1,
                project::clean(file)
            );
            if !found {
                println!("    {}", kit.action());
            }
        }
        for warning in &self.warnings {
            println!("Atención · {warning}");
        }
        if !self.has_app() {
            println!("Aún no encontré un lenguaje de aplicación. Crea el primer archivo o usa -C RUTA y repite harness compilers.");
        } else if self.missing().is_empty() && self.warnings.is_empty() {
            if self.requirements.contains_key(&Kit::Roblox) {
                println!("Herramientas encontradas. Después de revisar el diseño, usa harness supervise build para generar el juego.");
            } else if self.root.join("ARRANQUE.md").is_file() {
                println!("Herramientas encontradas. Sigue las pruebas de ARRANQUE.md y configura las del proyecto con harness setup.");
            } else {
                println!(
                    "Herramientas encontradas. Revisa cómo se ejecutan las pruebas de tu proyecto."
                );
            }
        }
    }
}

/// Public report for the CLI and guided flow. No subprocess is started.
pub fn detect(base: &Path) -> Result<Value> {
    Ok(Plan::read(base)?.report())
}

pub fn wizard(base: &Path) -> Result<i32> {
    run(
        base,
        Options {
            install: cfg!(windows),
            ..Default::default()
        },
    )
}

pub fn run(base: &Path, opt: Options) -> Result<i32> {
    if opt.json {
        println!("{}", detect(base)?);
        return Ok(0);
    }
    let plan = Plan::read(base)?;
    plan.show();
    ensure!(
        !opt.install || plan.warnings.is_empty(),
        "Resuelve los avisos de detección antes de instalar"
    );
    let missing = plan.missing();
    if missing.is_empty() {
        return Ok(0);
    }
    if !opt.install {
        if cfg!(windows) || missing.contains(&Kit::Roblox) {
            println!("Para preparar lo que falta ejecuta harness compilers --install");
        }
        return Ok(0);
    }
    ensure!(
        cfg!(all(windows, target_arch = "x86_64")) || missing.iter().all(|kit| *kit == Kit::Roblox),
        "WinGet requiere Windows x64. Instala los requisitos indicados y repite harness compilers"
    );
    println!("El plan requiere descargas. Los instaladores pueden solicitar permisos, aceptar condiciones o reiniciar la terminal. La CLI no realiza compras.");
    if missing.contains(&Kit::Cpp) {
        println!("MSVC puede descargar varios GB. Revisa la licencia de Build Tools para tu uso. Si ya está instalado, abre Visual Studio Installer y añade Desarrollo para el escritorio con C++ y Windows SDK.");
    }
    if missing.contains(&Kit::Roblox) {
        println!("Se ejecutará harness.py setup en esta carpeta y se guardarán herramientas en .rbx. Acepta solo si confías en el proyecto.");
    }
    if !opt.yes && !install::confirm("¿Instalar lo indicado como pendiente?")? {
        println!("Cancelado. Puedes repetir harness compilers --install más adelante.");
        return Ok(0);
    }
    for kit in missing {
        if probe::present(kit, &plan.root) {
            continue;
        }
        println!("Preparando {}", kit.metadata().1);
        let mut cmd = if let Some(args) = kit.winget_args() {
            let local = PathBuf::from(env::var_os("LOCALAPPDATA").context("Falta LOCALAPPDATA")?);
            ensure!(
                local.is_absolute(),
                "LOCALAPPDATA debe ser una ruta absoluta"
            );
            let mut cmd = Command::new(local.join(r"Microsoft\WindowsApps\winget.exe"));
            cmd.current_dir(local).args(args);
            cmd
        } else {
            let mut cmd = Command::new(env::current_exe()?);
            cmd.arg("-C")
                .arg(project::native(&plan.root))
                .args(["deps", "--install", "--yes"]);
            if kit == Kit::Roblox {
                cmd.arg("--tools");
            }
            cmd
        };
        let result=project::execute(project::local(&mut cmd))
            .with_context(||format!("No se pudo iniciar {}. Si falta WinGet, revisa el Instalador de aplicación de Windows",kit.action()))?;
        ensure!(result==0,"{} terminó con código {result}. Revisa el mensaje del instalador y repite harness compilers",kit.action());
        #[cfg(windows)]
        if kit == Kit::Base {
            crate::deps::activate()?;
        }
    }
    let after = Plan::read(&plan.root)?;
    if after.missing().is_empty() {
        println!("Herramientas encontradas. Prueba tu proyecto desde una terminal nueva.");
    } else {
        after.show();
        println!("Todavía faltan herramientas en esta sesión. Vuelve a abrir la terminal y ejecuta harness compilers.");
        return Ok(2);
    }
    Ok(0)
}
